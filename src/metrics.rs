use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{MatchedPath, Request, State};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use prometheus_client::encoding::EncodeLabelSet;
use prometheus_client::encoding::text::encode;
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::histogram::Histogram;
use prometheus_client::registry::{Registry, Unit};

const DURATION_BUCKETS: [f64; 9] = [0.005, 0.025, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0];
const EKILEX_RESPONSE_SOURCES: [&str; 4] = ["cache", "ekilex", "expired_cache", "missing"];
/// Not a real answer: the client closed the connection before there was one.
const CLIENT_GAVE_UP: u16 = 499;
const OPENMETRICS: &str = "application/openmetrics-text; version=1.0.0; charset=utf-8";

pub struct Metrics {
    registry: Registry,
    request_durations: Family<RequestLabels, Histogram, fn() -> Histogram>,
    ekilex_responses: Family<ResponseLabels, Counter>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct RequestLabels {
    route: String,
    status: u16,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct ResponseLabels {
    source: &'static str,
}

impl Default for Metrics {
    fn default() -> Self {
        let mut registry = Registry::with_prefix("sonad_api");
        let request_durations = Family::new_with_constructor((|| Histogram::new(DURATION_BUCKETS)) as fn() -> _);
        registry.register_with_unit(
            "http_request_duration",
            "Time until the answer to a public request",
            Unit::Seconds,
            request_durations.clone(),
        );
        let ekilex_responses = Family::<ResponseLabels, Counter>::default();
        for source in EKILEX_RESPONSE_SOURCES {
            ekilex_responses.get_or_create(&ResponseLabels { source }).inc_by(0);
        }
        registry.register(
            "ekilex_responses",
            "Responses of Ekilex that lookups needed, by source: cache, ekilex, expired_cache (Ekilex failed) \
             or missing (Ekilex failed, and the cache had nothing)",
            ekilex_responses.clone(),
        );
        Self { registry, request_durations, ekilex_responses }
    }
}

impl Metrics {
    pub fn count_ekilex_response(&self, source: &'static str) {
        self.ekilex_responses.get_or_create(&ResponseLabels { source }).inc();
    }

    pub fn text(&self) -> Result<String, fmt::Error> {
        let mut text = String::new();
        encode(&mut text, &self.registry)?;
        Ok(text)
    }
}

pub async fn metrics_page(State(metrics): State<Arc<Metrics>>) -> Result<impl IntoResponse, StatusCode> {
    let text = metrics.text().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(([(CONTENT_TYPE, OPENMETRICS)], text))
}

pub async fn measure_request(
    State(metrics): State<Arc<Metrics>>,
    route: Option<MatchedPath>,
    request: Request,
    next: Next,
) -> Response {
    let route = route.as_ref().map_or("other", |route| route.as_str().trim_end_matches('/')).to_owned();
    let labels = RequestLabels { route, status: CLIENT_GAVE_UP };
    let mut measurement = Measurement { metrics, labels, start: Instant::now() };
    let response = next.run(request).await;
    measurement.labels.status = response.status().as_u16();
    response
}

/// Adds the duration when it is dropped, because the server drops a request that the client gives up.
struct Measurement {
    metrics: Arc<Metrics>,
    labels: RequestLabels,
    start: Instant,
}

impl Drop for Measurement {
    fn drop(&mut self) {
        let seconds = self.start.elapsed().as_secs_f64();
        self.metrics.request_durations.get_or_create(&self.labels).observe(seconds);
    }
}
