use std::future::pending;
use std::time::Duration;

use axum_client_ip::ClientIpSource;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use sonad_api::{api, http};
use tokio::net::TcpListener;
use wiremock::matchers::{any, path, query_param};
use wiremock::{Mock, ResponseTemplate};

use crate::setup::{Setup, ok, recorded};

const UNLIMITED_ORIGIN: &str = "https://unlimited.example";

#[tokio::test]
async fn a_word_has_the_same_json_as_in_typescript() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    let response = api.get("/v2/ait%C3%A4h").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/json");
    let body = response.text().await.unwrap();
    assert!(body.starts_with(r#"{"requestedWord":"aitäh","estonianWord":"aitäh","searchResult":[{"#), "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({
            "requestedWord": "aitäh",
            "estonianWord": "aitäh",
            "searchResult": serde_json::from_str::<Value>(&recorded("aitah", "expected.json")).unwrap(),
            "translations": [{ "from": "et", "to": "en", "input": "aitäh", "translations": ["ta", "thank you", "thanks", "ty"] }],
        })
    );
}

#[tokio::test]
async fn an_unknown_word_has_an_empty_result_also_with_a_trailing_slash() {
    let setup = Setup::new().await;
    setup.answer("/word/search/xqzz/eki", &json!({ "words": [] })).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    for path in ["/v2/xqzz", "/v2/xqzz/"] {
        let response = api.get(path).await;

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(json_body(response).await["searchResult"], json!([]), "{path}");
    }
}

#[tokio::test]
async fn an_english_word_has_the_entries_of_its_first_translation() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    let response = api.get("/v2/thank%20you?lg=en").await;

    let entries: Value = serde_json::from_str(&recorded("aitah", "expected.json")).unwrap();
    assert_eq!(
        json_body(response).await,
        json!({
            "requestedWord": "thank you",
            "estonianWord": "aitäh",
            "searchResult": entries,
            "translations": [{ "from": "en", "to": "et", "input": "thank you", "translations": ["aitäh"] }],
        })
    );
}

#[tokio::test]
async fn every_other_language_means_estonian() {
    let setup = Setup::new().await;
    setup.answer("/word/search/house/eki", &json!({ "words": [] })).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    for language in ["et", "EN", ""] {
        let body = json_body(api.get(&format!("/v2/house?lg={language}")).await).await;

        assert_eq!((&body["estonianWord"], &body["translations"][0]["from"]), (&json!("house"), &json!("et")));
    }
}

#[tokio::test]
async fn an_english_word_that_only_has_a_note_is_not_looked_up() {
    let setup = Setup::new().await;
    Mock::given(any()).respond_with(ResponseTemplate::new(200)).expect(0).mount(&setup.ekilex).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    let body = json_body(api.get("/v2/the?lg=en").await).await;

    assert_eq!((&body["estonianWord"], &body["searchResult"]), (&json!(""), &json!([])));
    assert_eq!(body["translations"][0]["translations"], json!(["- (määrav artikkel)"]));
}

#[tokio::test]
async fn an_unknown_english_word_is_an_error() {
    let setup = Setup::new().await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    let response = api.get("/v2/xqzz?lg=en").await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let error = json!({ "message": "No Translation found for xqzz", "status": 400 });
    assert_eq!(json_body(response).await, error);
}

#[tokio::test]
async fn a_word_as_a_text_table_is_the_same_as_in_typescript() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    let response = api.get("/v2/ascii/ait%C3%A4h").await;

    assert_eq!(response.headers()["content-type"], "text/plain; charset=utf-8");
    assert_eq!(response.text().await.unwrap(), recorded("aitah", "table.txt"));
}

#[tokio::test]
async fn a_table_without_entries_is_a_short_text() {
    let setup = Setup::new().await;
    setup.answer("/word/search/xqzz/eki", &json!({ "words": [] })).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    for path in ["/v2/ascii/xqzz", "/v2/ascii/xqzz/", "/v2/ascii/xqzz?lg=en"] {
        let response = api.get(path).await;

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.text().await.unwrap(), "no ascii for you!\n", "{path}");
    }
}

#[tokio::test]
async fn etymology_is_read_from_the_page_of_eki() {
    let setup = Setup::new().await;
    let page = ResponseTemplate::new(200).set_body_raw(include_str!("etymology.html"), "text/html");
    let request = Mock::given(path("/ety")).and(query_param("Q", "näidis"));
    request.respond_with(page).expect(1).mount(&setup.ekilex).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;
    let cognate = |language, words: &[&str], meanings: &[&str], questionable| json!({ "language": language, "words": words, "meanings": meanings, "questionable": questionable });
    let expected = json!([
        {
            "headword": "näidis",
            "inflectionForms": ["näidise", "näidist"],
            "definitions": ["väljamõeldud sõna", "katse & proov"],
            "cognates": [
                cognate("esimene keel", &["naida"], &["näitama"], true),
                cognate("teine keel", &["naito", "naite"], &["näide", "kuju"], false),
                cognate("kolmas keel", &["nait", "naid"], &[], true),
                cognate("viies keel", &["nad"], &[], false),
            ],
            "etymNote": "Väljamõeldud tüvi, vrd neljas keel nai 'pilt'.",
            "seeAlso": ["näide"],
        },
        {
            "headword": "näidis",
            "inflectionForms": [],
            "definitions": ["teine artikkel"],
            "cognates": [],
            "etymNote": "",
            "seeAlso": [],
        },
    ]);

    for _ in 0..2 {
        assert_eq!(json_body(api.get("/v2/etymology/n%C3%A4idis").await).await, expected);
    }
}

#[tokio::test]
async fn etymology_follows_a_redirect_of_the_archive() {
    let setup = Setup::new().await;
    let page = ResponseTemplate::new(200).set_body_raw(include_str!("etymology.html"), "text/html");
    let redirect = ResponseTemplate::new(302).insert_header("location", "/moved");
    Mock::given(path("/ety")).respond_with(redirect).mount(&setup.ekilex).await;
    Mock::given(path("/moved")).respond_with(page).mount(&setup.ekilex).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    let response = api.get("/v2/etymology/n%C3%A4idis").await;

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_word_without_etymology_is_not_found() {
    let nothing_found = r#"<P class="inf">P&auml;ring ei andnud tulemusi!</P>"#;
    let similar_words = include_str!("etymology.html");
    for page in [nothing_found, similar_words] {
        let setup = Setup::new().await;
        let page = ResponseTemplate::new(200).set_body_raw(page, "text/html");
        Mock::given(path("/ety")).respond_with(page).mount(&setup.ekilex).await;
        let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

        let response = api.get("/v2/etymology/xqzz/").await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let error = json!({ "message": "No etymology found for \"xqzz\"", "status": 404 });
        assert_eq!(json_body(response).await, error);
    }
}

#[tokio::test]
async fn a_failure_of_the_etymology_archive_is_reported() {
    for (answer, status) in [
        (ResponseTemplate::new(503), 502),
        (ResponseTemplate::new(400), 502),
        (ResponseTemplate::new(200).set_body_raw("<h1>Internal error</h1>", "text/html"), 502),
        (ResponseTemplate::new(200).set_delay(Duration::from_secs(5)), 504),
    ] {
        let setup = Setup::new().await;
        Mock::given(path("/ety")).respond_with(answer).mount(&setup.ekilex).await;
        let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

        assert_is_error(api.get("/v2/etymology/maja").await, status).await;
        assert_is_error(api.get("/v2/etymology/ma*").await, 400).await;
    }
}

#[tokio::test]
async fn wrong_requests_get_a_json_error() {
    let setup = Setup::new().await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    for (path, status) in [("/v2/ma*", 400), ("/v2/%E0%A4", 400), ("/v2/", 404), ("/nothing", 404)] {
        assert_is_error(api.get(path).await, status).await;
    }
    assert_is_error(api.request(Method::POST, "/v2/maja").send().await.unwrap(), 405).await;
}

#[tokio::test]
async fn a_request_without_the_header_of_the_proxy_gets_a_json_error() {
    let setup = Setup::new().await;
    let api = Api::start(&setup, ClientIpSource::XRealIp).await;

    assert_is_error(api.get("/v2/maja").await, 500).await;
}

#[tokio::test]
async fn a_failure_of_ekilex_is_a_bad_gateway() {
    let setup = Setup::new().await;
    Mock::given(any()).respond_with(ResponseTemplate::new(503)).mount(&setup.ekilex).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    assert_is_error(api.get("/v2/maja").await, 502).await;
}

#[tokio::test]
async fn a_slow_ekilex_is_a_gateway_timeout() {
    let setup = Setup::new().await;
    let slow = ok(&json!({ "words": [] })).set_delay(Duration::from_secs(5));
    Mock::given(any()).respond_with(slow).mount(&setup.ekilex).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    assert_is_error(api.get("/v2/maja").await, 504).await;
}

#[tokio::test]
async fn a_browser_may_call_the_api_from_any_page() {
    let setup = Setup::new().await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;

    let preflight = api.request(Method::OPTIONS, "/v2/maja").header("access-control-request-method", "GET");

    let response = preflight.header("origin", "https://page.example").send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["access-control-allow-origin"], "*");
}

#[tokio::test]
async fn an_address_can_send_sixty_requests_per_minute() {
    let setup = Setup::new().await;
    setup.answer("/word/search/xqzz/eki", &json!({ "words": [] })).await;
    let api = Api::start(&setup, ClientIpSource::XRealIp).await;
    let get_from = |address| api.request(Method::GET, "/v2/xqzz").header("x-real-ip", address).send();

    for _ in 0..60 {
        assert_eq!(get_from("192.0.2.1").await.unwrap().status(), StatusCode::OK);
    }

    assert_is_error(get_from("192.0.2.1").await.unwrap(), 429).await;
    assert_eq!(get_from("192.0.2.2").await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn a_chosen_website_has_no_limit() {
    let setup = Setup::new().await;
    setup.answer("/word/search/xqzz/eki", &json!({ "words": [] })).await;
    let api = Api::start(&setup, ClientIpSource::ConnectInfo).await;
    let get_from = |origin| api.request(Method::GET, "/v2/xqzz").header("origin", origin).send();

    for _ in 0..60 {
        assert_eq!(get_from("https://other.example").await.unwrap().status(), StatusCode::OK);
    }

    assert_is_error(get_from("https://other.example").await.unwrap(), 429).await;
    assert_eq!(get_from(UNLIMITED_ORIGIN).await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn addresses_of_one_ipv6_network_share_the_limit() {
    let setup = Setup::new().await;
    setup.answer("/word/search/xqzz/eki", &json!({ "words": [] })).await;
    let api = Api::start(&setup, ClientIpSource::XRealIp).await;
    let get_from = |address: String| api.request(Method::GET, "/v2/xqzz").header("x-real-ip", address).send();

    for host in 1..=60 {
        assert_eq!(get_from(format!("2001:db8:0:1::{host}")).await.unwrap().status(), StatusCode::OK);
    }

    assert_is_error(get_from("2001:db8:0:1:ffff::1".to_owned()).await.unwrap(), 429).await;
    assert_eq!(get_from("2001:db8:0:2::1".to_owned()).await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn ipv4_addresses_in_ipv6_form_are_counted_one_by_one() {
    let setup = Setup::new().await;
    setup.answer("/word/search/xqzz/eki", &json!({ "words": [] })).await;
    let api = Api::start(&setup, ClientIpSource::XRealIp).await;
    let get_from = |address| api.request(Method::GET, "/v2/xqzz").header("x-real-ip", address).send();

    for _ in 0..60 {
        assert_eq!(get_from("::ffff:192.0.2.1").await.unwrap().status(), StatusCode::OK);
    }

    assert_is_error(get_from("192.0.2.1").await.unwrap(), 429).await;
    assert_eq!(get_from("::ffff:192.0.2.2").await.unwrap().status(), StatusCode::OK);
}

async fn assert_is_error(response: Response, status: u16) {
    let url = response.url().to_string();
    assert_eq!(response.status(), status, "{url}");
    assert_eq!(response.headers()["access-control-allow-origin"], "*", "{url}");
    let body = json_body(response).await;
    assert_eq!(body["status"], status, "{url}");
    assert_ne!(body["message"].as_str().unwrap(), "", "{url}");
}

async fn json_body(response: Response) -> Value {
    serde_json::from_slice(&response.bytes().await.unwrap()).unwrap()
}

struct Api {
    base_url: String,
    client: reqwest::Client,
}

impl Api {
    async fn start(setup: &Setup, client_ip_source: ClientIpSource) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let router =
            api::router(setup.dictionary(), setup.etymology(), client_ip_source, vec![UNLIMITED_ORIGIN.to_owned()]);
        tokio::spawn(http::serve(listener, router, pending(), Duration::ZERO));
        Self { base_url, client: reqwest::Client::new() }
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.client.request(method, format!("{}{path}", self.base_url))
    }

    async fn get(&self, path: &str) -> Response {
        self.request(Method::GET, path).send().await.unwrap()
    }
}
