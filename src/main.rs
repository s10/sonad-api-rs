use std::env;
use std::error::Error;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use reqwest::header::HeaderMap;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use sonad_api::config::Config;
use sonad_api::dictionary::Dictionary;
use sonad_api::download::HttpDownload;
use sonad_api::ekilex::{Client, api_key_header};
use sonad_api::etymology::Etymology;
use sonad_api::metrics::Metrics;
use sonad_api::responses::Responses;
use sonad_api::store::SqliteStore;
use sonad_api::{api, http, mcp};

const EKILEX_URL: &str = "https://ekilex.ee/api/";
const ETYMOLOGY_URL: &str = "https://arhiiv.eki.ee/dict/ety/index.cgi";
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(3);
const FRESH_FOR: Duration = Duration::from_hours(7 * 24);
const DRAIN_LIMIT: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() -> ExitCode {
    let log_filter = env::var("RUST_LOG").ok().filter(|filter| !filter.is_empty());
    let log_filter = log_filter.unwrap_or_else(|| "info,rmcp=warn".to_owned());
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

    let metrics = Arc::new(Metrics::default());
    let ekilex_download = HttpDownload::new(api_key_header(&config.ekilex_api_key)?, ATTEMPT_TIMEOUT)?;
    let ekilex = Client::new(EKILEX_URL.parse()?, ekilex_download);
    config
        .create_default_cache_folder()
        .map_err(|error| format!("could not create the folder of {}: {error}", config.cache_file.display()))?;
    let store = SqliteStore::open(&config.cache_file, config.cache_max_mb)
        .map_err(|error| format!("could not open {}: {error}", config.cache_file.display()))?;
    let dictionary =
        Arc::new(Dictionary::new(Responses::new(ekilex, store, FRESH_FOR, metrics.clone()), config.audio_base_url));
    let etymology_download = HttpDownload::new(HeaderMap::new(), ATTEMPT_TIMEOUT)?;
    let etymology = Arc::new(Etymology::new(ETYMOLOGY_URL.parse()?, etymology_download));
    let mcp =
        mcp::service(dictionary.clone(), etymology.clone(), &config.mcp_allowed_hosts, &config.mcp_allowed_origins);
    let public_router =
        api::router(dictionary, etymology, mcp, config.client_ip_source, config.unlimited_origins, metrics.clone());

    let public_listener = listen(config.public_addr).await?;
    let internal_listener = listen(config.internal_addr).await?;
    tracing::info!(public = %config.public_addr, internal = %config.internal_addr, "started");
    tokio::try_join!(
        http::serve(public_listener, public_router, shutdown.clone(), DRAIN_LIMIT),
        http::serve(internal_listener, http::internal_router(metrics), shutdown, DRAIN_LIMIT),
    )?;
    Ok(())
}

async fn listen(address: SocketAddr) -> Result<TcpListener, String> {
    TcpListener::bind(address).await.map_err(|error| format!("could not listen on {address}: {error}"))
}
