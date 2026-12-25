use std::fs;
use std::time::Duration;

use reqwest::StatusCode;
use sonad_api::ekilex::{Client, Error};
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

    let found = client(&ekilex).search("kü ?#").await.unwrap();

    assert_eq!(found.words[0].word_id, 199_880);
}

#[tokio::test]
async fn word_details_reads_a_recorded_response() {
    let recorded = fs::read_to_string("tests/recorded/aitah/details.json").unwrap();
    let first: serde_json::Value = serde_json::from_str::<Vec<_>>(&recorded).unwrap().remove(0);
    let word_id = first["word"]["wordId"].as_u64().unwrap();
    let ekilex = MockServer::start().await;
    Mock::given(path(format!("/api/word/details/{word_id}/eki")))
        .respond_with(json(&first.to_string()))
        .expect(1)
        .mount(&ekilex)
        .await;

    let details = client(&ekilex).word_details(word_id).await.unwrap().unwrap();

    assert_eq!(details.word.word_id, word_id);
}

#[tokio::test]
async fn a_temporary_failure_is_tried_once_more() {
    for status in [429, 500, 503] {
        let ekilex = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(status)).up_to_n_times(1).mount(&ekilex).await;
        Mock::given(method("GET")).respond_with(json(ONE_WORD)).expect(1).mount(&ekilex).await;

        let found = client(&ekilex).search("maja").await.unwrap();

        assert_eq!(found.words.len(), 1, "after status {status}");
    }
}

#[tokio::test]
async fn a_lost_connection_is_tried_once_more() {
    let ekilex = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/api/", ekilex.local_addr().unwrap()).parse().unwrap();
    let client = Client::new(base_url, &API_KEY.into(), Duration::from_secs(5)).unwrap();
    let close_two_connections = timeout(Duration::from_secs(5), async {
        for _ in 0..2 {
            drop(ekilex.accept().await.unwrap());
        }
    });

    let (two_attempts, answer) = tokio::join!(close_two_connections, client.search("maja"));

    two_attempts.expect("there was no second attempt");
    assert!(matches!(answer, Err(Error::Request(_))));
}

#[tokio::test]
async fn an_empty_answer_means_that_the_word_does_not_exist() {
    let ekilex = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(200)).mount(&ekilex).await;

    let details = client(&ekilex).word_details(1).await.unwrap();

    assert!(details.is_none());
}

#[tokio::test]
async fn the_error_is_returned_after_the_second_failure() {
    let ekilex = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(503)).expect(2).mount(&ekilex).await;

    let error = client(&ekilex).search("maja").await.unwrap_err();

    assert!(matches!(error, Error::Status(StatusCode::SERVICE_UNAVAILABLE)), "{error}");
}

#[tokio::test]
async fn a_permanent_failure_is_not_tried_again() {
    let ekilex = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(403)).expect(1).mount(&ekilex).await;

    let error = client(&ekilex).search("maja").await.unwrap_err();

    assert!(matches!(error, Error::Status(StatusCode::FORBIDDEN)), "{error}");
}

#[tokio::test]
async fn a_slow_answer_is_a_timeout() {
    let ekilex = MockServer::start().await;
    let slow_answer = json(ONE_WORD).set_delay(Duration::from_secs(10));
    Mock::given(method("GET")).respond_with(slow_answer).expect(2).mount(&ekilex).await;

    let error = client_with_timeout(&ekilex, Duration::from_millis(100)).search("maja").await.unwrap_err();

    assert!(matches!(error, Error::Timeout), "{error}");
}

#[tokio::test]
async fn the_key_does_not_follow_a_redirect() {
    let elsewhere = MockServer::start().await;
    Mock::given(method("GET")).respond_with(json(ONE_WORD)).expect(0).mount(&elsewhere).await;
    let ekilex = MockServer::start().await;
    let redirect = ResponseTemplate::new(302).insert_header("location", elsewhere.uri());
    Mock::given(method("GET")).respond_with(redirect).expect(1).mount(&ekilex).await;

    let error = client(&ekilex).search("maja").await.unwrap_err();

    assert!(matches!(error, Error::Status(StatusCode::FOUND)), "{error}");
}

fn client(ekilex: &MockServer) -> Client {
    client_with_timeout(ekilex, Duration::from_secs(5))
}

fn client_with_timeout(ekilex: &MockServer, attempt_timeout: Duration) -> Client {
    let base_url = format!("{}/api/", ekilex.uri()).parse().unwrap();
    Client::new(base_url, &API_KEY.into(), attempt_timeout).unwrap()
}

fn json(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "application/json")
}
