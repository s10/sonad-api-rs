use std::time::Duration;

use reqwest::{StatusCode, Url};
use sonad_api::download::{Error, HttpDownload, TIME_LIMIT};
use sonad_api::ekilex::{Client, Request, api_key_header};
use tokio::net::TcpListener;
use tokio::time::timeout;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const API_KEY: &str = "0123456789abcdef0123456789abcdef";
const ONE_WORD: &str = r#"{"totalCount": 1, "words": [{"wordId": 199880, "wordValue": "maja"}]}"#;

#[tokio::test]
async fn search_sends_the_key_and_the_escaped_word() {
    let ekilex = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/word/search/k%C3%BC%20%3F%23/eki"))
        .and(header("ekilex-api-key", API_KEY))
        .respond_with(json(ONE_WORD))
        .expect(1)
        .mount(&ekilex)
        .await;

    let body = client(&ekilex).fetch(&search("kü ?#"), TIME_LIMIT).await.unwrap();

    assert_eq!(body, ONE_WORD.as_bytes());
}

#[tokio::test]
async fn a_temporary_failure_is_tried_once_more() {
    for status in [429, 500, 503] {
        let ekilex = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(status)).up_to_n_times(1).mount(&ekilex).await;
        Mock::given(method("GET")).respond_with(json(ONE_WORD)).expect(1).mount(&ekilex).await;

        let body = client(&ekilex).fetch(&search("maja"), TIME_LIMIT).await.unwrap();

        assert_eq!(body, ONE_WORD.as_bytes(), "after status {status}");
    }
}

#[tokio::test]
async fn a_refused_connection_is_named_in_the_error() {
    let unused_port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
    let base_url = format!("http://{unused_port}/api/").parse().unwrap();
    let client = client_at(base_url, Duration::from_secs(5));

    let error = client.fetch(&search("maja"), TIME_LIMIT).await.unwrap_err().to_string();

    assert!(error.contains("Connection refused"), "{error}");
}

#[tokio::test]
async fn a_lost_connection_is_tried_once_more() {
    let ekilex = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/api/", ekilex.local_addr().unwrap()).parse().unwrap();
    let client = client_at(base_url, Duration::from_secs(5));
    let request = search("maja");
    let close_two_connections = timeout(Duration::from_secs(5), async {
        for _ in 0..2 {
            drop(ekilex.accept().await.unwrap());
        }
    });

    let (two_attempts, answer) = tokio::join!(close_two_connections, client.fetch(&request, TIME_LIMIT));

    two_attempts.expect("there was no second attempt");
    assert!(matches!(answer, Err(Error::Request(_))));
}

#[tokio::test]
async fn the_error_is_returned_after_the_second_failure() {
    let ekilex = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(503)).expect(2).mount(&ekilex).await;

    let error = client(&ekilex).fetch(&search("maja"), TIME_LIMIT).await.unwrap_err();

    assert!(matches!(error, Error::Status(StatusCode::SERVICE_UNAVAILABLE)), "{error}");
}

#[tokio::test]
async fn a_permanent_failure_is_not_tried_again() {
    let ekilex = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(403)).expect(1).mount(&ekilex).await;

    let error = client(&ekilex).fetch(&search("maja"), TIME_LIMIT).await.unwrap_err();

    assert!(matches!(error, Error::Status(StatusCode::FORBIDDEN)), "{error}");
}

#[tokio::test]
async fn a_slow_answer_is_a_timeout() {
    let ekilex = MockServer::start().await;
    let slow_answer = json(ONE_WORD).set_delay(Duration::from_secs(10));
    Mock::given(method("GET")).respond_with(slow_answer).expect(2).mount(&ekilex).await;

    let error =
        client_with_timeout(&ekilex, Duration::from_millis(100)).fetch(&search("maja"), TIME_LIMIT).await.unwrap_err();

    assert!(matches!(error, Error::Timeout), "{error}");
}

#[tokio::test]
async fn the_key_does_not_follow_a_redirect() {
    let elsewhere = MockServer::start().await;
    Mock::given(method("GET")).respond_with(json(ONE_WORD)).expect(0).mount(&elsewhere).await;
    let ekilex = MockServer::start().await;
    let redirect = ResponseTemplate::new(302).insert_header("location", elsewhere.uri());
    Mock::given(method("GET")).respond_with(redirect).expect(1).mount(&ekilex).await;

    let error = client(&ekilex).fetch(&search("maja"), TIME_LIMIT).await.unwrap_err();

    assert!(matches!(error, Error::Status(StatusCode::FOUND)), "{error}");
}

fn search(word: &str) -> Request {
    Request::Search(word.to_owned())
}

fn client(ekilex: &MockServer) -> Client {
    client_with_timeout(ekilex, Duration::from_secs(5))
}

fn client_with_timeout(ekilex: &MockServer, attempt_timeout: Duration) -> Client {
    client_at(format!("{}/api/", ekilex.uri()).parse().unwrap(), attempt_timeout)
}

fn client_at(base_url: Url, attempt_timeout: Duration) -> Client {
    let headers = api_key_header(&API_KEY.into()).unwrap();
    Client::new(base_url, HttpDownload::new(headers, attempt_timeout).unwrap())
}

fn json(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "application/json")
}
