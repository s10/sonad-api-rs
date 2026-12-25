use std::error::Error;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::Duration;

use futures_util::FutureExt;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tracing::level_filters::LevelFilter;
use tracing_subscriber::EnvFilter;

use sonad_api::config::Config;
use sonad_api::dictionary::Dictionary;
use sonad_api::ekilex::Client;
use sonad_api::etymology::Etymology;
use sonad_api::responses::Responses;
use sonad_api::store::Store;
use sonad_api::{api, http};

const EKILEX_URL: &str = "https://ekilex.ee/api/";
const ETYMOLOGY_URL: &str = "https://arhiiv.eki.ee/dict/ety/index.cgi";
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(3);
const FRESH_FOR: Duration = Duration::from_hours(7 * 24);
const DRAIN_LIMIT: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() -> ExitCode {
    let log_filter = EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env_lossy();
    tracing_subscriber::fmt().json().with_env_filter(log_filter).init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "could not run");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let config = Config::from_env()?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let shutdown = async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
        tracing::info!("shutting down");
    }
    .shared();

    let ekilex = Client::new(EKILEX_URL.parse()?, &config.ekilex_api_key, UPSTREAM_TIMEOUT)?;
    let store = Store::open(&config.cache_file, config.cache_max_mb)
        .map_err(|error| format!("could not open {}: {error}", config.cache_file.display()))?;
    let dictionary = Dictionary::new(Responses::new(ekilex, store, FRESH_FOR), config.audio_base_url);
    let etymology = Etymology::new(ETYMOLOGY_URL.parse()?, UPSTREAM_TIMEOUT)?;
    let public_router = api::router(dictionary, etymology, config.client_ip_source, config.unlimited_origins);

    let public_listener = listen(config.public_addr).await?;
    let internal_listener = listen(config.internal_addr).await?;
    tracing::info!(public = %config.public_addr, internal = %config.internal_addr, "started");
    tokio::try_join!(
        http::serve(public_listener, public_router, shutdown.clone(), DRAIN_LIMIT),
        http::serve(internal_listener, http::internal_router(), shutdown, DRAIN_LIMIT),
    )?;
    Ok(())
}

async fn listen(address: SocketAddr) -> Result<TcpListener, String> {
    TcpListener::bind(address).await.map_err(|error| format!("could not listen on {address}: {error}"))
}
