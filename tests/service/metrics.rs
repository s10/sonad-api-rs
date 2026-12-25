use std::time::Duration;

use axum_client_ip::ClientIpSource;
use reqwest::Method;
use serde_json::json;
use wiremock::Mock;
use wiremock::matchers::any;

use crate::setup::{Api, Setup, ok};

#[tokio::test]
async fn requests_are_counted_by_route_and_status() {
    let setup = Setup::new().await;
    setup.recorded_word("tallinn").await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    api.get("/v2/Tallinn").await;
    api.get("/v2/Tallinn/").await;
    api.get("/v2/a%2Fb").await;
    api.request(Method::DELETE, "/v2/Tallinn").send().await.unwrap();
    api.get("/unknown/address").await;

    let metrics = setup.metrics.text().unwrap();
    assert_eq!(requests(&metrics, "/v2/{word}", 200), Some("2"), "{metrics}");
    assert_eq!(requests(&metrics, "/v2/{word}", 400), Some("1"), "{metrics}");
    assert_eq!(requests(&metrics, "/v2/{word}", 405), Some("1"), "{metrics}");
    assert_eq!(requests(&metrics, "other", 404), Some("1"), "{metrics}");
    assert!(!metrics.contains("Tallinn") && !metrics.contains("unknown"), "{metrics}");
}

#[tokio::test]
async fn requests_over_the_limit_are_counted() {
    let setup = Setup::new().await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    for _ in 0..61 {
        api.get("/").await;
    }

    let metrics = setup.metrics.text().unwrap();
    assert_eq!(requests(&metrics, "other", 429), Some("1"), "{metrics}");
}

#[tokio::test]
async fn a_request_that_the_client_gives_up_is_counted() {
    let setup = Setup::new().await;
    let slow_answer = ok(&json!({ "words": [] })).set_delay(Duration::from_millis(400));
    Mock::given(any()).respond_with(slow_answer).mount(&setup.ekilex).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    let impatient_request = api.request(Method::GET, "/v2/maja").timeout(Duration::from_millis(100));
    assert!(impatient_request.send().await.unwrap_err().is_timeout());
    api.get("/v2/maja").await;

    let metrics = setup.metrics.text().unwrap();
    assert_eq!(requests(&metrics, "/v2/{word}", 499), Some("1"), "{metrics}");
    let sum = r#"sonad_api_http_request_duration_seconds_sum{route="/v2/{word}",status="200"} "#;
    let seconds: f64 = metrics.lines().find_map(|line| line.strip_prefix(sum)).unwrap().parse().unwrap();
    assert!((0.4..5.0).contains(&seconds), "{metrics}");
}

fn requests<'a>(metrics: &'a str, route: &str, status: u16) -> Option<&'a str> {
    let name = "sonad_api_http_request_duration_seconds_count";
    let start = format!(r#"{name}{{route="{route}",status="{status}"}} "#);
    metrics.lines().find_map(|line| line.strip_prefix(&start))
}
