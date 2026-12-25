use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::http::header::ORIGIN;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use axum_client_ip::{ClientIp, ClientIpSource};
use moka::future::Cache;
use serde_json::json;
use tower_http::cors::CorsLayer;

use crate::dictionary::{Dictionary, LookupError};
use crate::model::{WordAnswer, WordTranslations};
use crate::translate::{self, Language};

const REQUESTS_PER_MINUTE: u32 = 60;
const MAX_COUNTED_ADDRESSES: u64 = 100_000;
const IPV6_NETWORK_MASK: u128 = !0 << 64;

#[derive(Clone)]
struct RequestLimit {
    counts: Cache<IpAddr, Arc<AtomicU32>>,
    unlimited_origins: Arc<[String]>,
}

struct Error {
    status: StatusCode,
    message: String,
}

pub fn router(dictionary: Arc<Dictionary>, client_ip_source: ClientIpSource, unlimited_origins: Vec<String>) -> Router {
    Router::new()
        .route("/v2/{word}", get(word))
        .route("/v2/{word}/", get(word))
        .with_state(dictionary)
        .fallback(async || Error::new(StatusCode::NOT_FOUND, "There is nothing at this address"))
        .method_not_allowed_fallback(async || Error::new(StatusCode::METHOD_NOT_ALLOWED, "Use GET for this address"))
        .layer(middleware::from_fn_with_state(RequestLimit::new(unlimited_origins), limit_requests))
        .layer(client_ip_source.into_extension())
        .layer(CorsLayer::permissive())
}

async fn word(
    State(dictionary): State<Arc<Dictionary>>,
    word: Result<Path<String>, PathRejection>,
    Query(parameters): Query<HashMap<String, String>>,
) -> Result<Response, Error> {
    let Path(word) = word.map_err(|_| LookupError::InvalidWord)?;
    let language = match parameters.get("lg").map(String::as_str) {
        Some("en") => Language::English,
        _ => Language::Estonian,
    };
    let translations = translate::translations(&word, language);
    let estonian_word = match language {
        Language::Estonian => Some(word.clone()),
        Language::English if translations.is_empty() => {
            return Err(Error::new(StatusCode::BAD_REQUEST, format!("No Translation found for {word}")));
        }
        Language::English => translate::estonian_word(&translations),
    };
    let entries = match &estonian_word {
        Some(estonian_word) => dictionary.lookup(estonian_word).await?,
        None => Arc::default(),
    };

    let answer = WordAnswer {
        requested_word: &word,
        estonian_word: estonian_word.as_deref().unwrap_or_default(),
        search_result: &entries,
        translations: [WordTranslations::new(&word, language, translations)],
    };
    Ok(Json(answer).into_response())
}

async fn limit_requests(
    State(limit): State<RequestLimit>,
    client_ip: Result<ClientIp, axum_client_ip::Rejection>,
    request: Request,
    next: Next,
) -> Result<Response, Error> {
    let ClientIp(address) = client_ip.map_err(|error| {
        tracing::error!(%error, "no client address, check CLIENT_IP_SOURCE");
        Error::new(StatusCode::INTERNAL_SERVER_ERROR, "The server is not set up correctly")
    })?;
    let origin = request.headers().get(ORIGIN);
    let is_unlimited = origin.is_some_and(|origin| limit.unlimited_origins.iter().any(|unlimited| origin == unlimited));
    if !is_unlimited && limit.is_exceeded_by(address).await {
        return Err(Error::new(StatusCode::TOO_MANY_REQUESTS, "Too many requests, try again in a minute"));
    }
    Ok(next.run(request).await)
}

impl RequestLimit {
    fn new(unlimited_origins: Vec<String>) -> Self {
        let counts = Cache::builder().time_to_live(Duration::from_mins(1)).max_capacity(MAX_COUNTED_ADDRESSES).build();
        Self { counts, unlimited_origins: unlimited_origins.into() }
    }

    async fn is_exceeded_by(&self, address: IpAddr) -> bool {
        let count = self.counts.get_with(counted_address(address), async { Arc::default() }).await;
        count.fetch_add(1, Ordering::Relaxed) >= REQUESTS_PER_MINUTE
    }
}

/// One IPv6 client usually has a whole /64 network, so its addresses count as one.
fn counted_address(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => Ipv6Addr::from_bits(address.to_bits() & IPV6_NETWORK_MASK).into(),
        ipv4 @ IpAddr::V4(_) => ipv4,
    }
}

impl Error {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
}

impl From<LookupError> for Error {
    fn from(error: LookupError) -> Self {
        let status = match error {
            LookupError::InvalidWord => StatusCode::BAD_REQUEST,
            LookupError::Unavailable => StatusCode::BAD_GATEWAY,
            LookupError::Timeout => StatusCode::GATEWAY_TIMEOUT,
        };
        Self::new(status, error.to_string())
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "message": self.message, "status": self.status.as_u16() }))).into_response()
    }
}
