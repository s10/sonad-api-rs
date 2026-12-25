use std::fs;
use std::time::Duration;

use serde_json::{Value, json};
use sonad_api::dictionary::{Dictionary, LookupError};
use sonad_api::ekilex::Client;
use sonad_api::responses::Responses;
use sonad_api::store::Store;
use tempfile::TempDir;
use wiremock::matchers::{any, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn a_word_has_its_entries_with_links_to_the_recordings() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    setup.audio(&json!([{ "paradigmForms": [{ "formId": first_form("aitah")["id"], "audioFile": "h_1.mp3" }] }])).await;

    let entries = setup.dictionary.lookup("aitäh").await.unwrap();

    let forms = &serde_json::to_value(&entries[0]).unwrap()["wordForms"];
    assert_eq!(forms[0]["value"], first_form("aitah")["value"]);
    assert_eq!(forms[0]["audioUrl"], "https://audio.example/h_1.mp3");
    assert_eq!(forms[1].get("audioUrl"), None);
}

#[tokio::test]
async fn a_word_without_audio_is_still_returned() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    let slow = ResponseTemplate::new(200).set_body_json(json!([])).set_delay(Duration::from_secs(20));
    Mock::given(path_regex("^/paradigm/")).respond_with(slow).mount(&setup.ekilex).await;

    let entries = setup.dictionary.lookup("aitäh").await.unwrap();

    assert!(!entries.is_empty());
}

#[tokio::test]
async fn parallel_and_repeated_lookups_ask_ekilex_once() {
    let setup = Setup::new().await;
    let nothing = ResponseTemplate::new(200).set_body_json(json!({ "words": [] })).set_delay(Duration::from_millis(50));
    Mock::given(any()).respond_with(nothing).expect(1).mount(&setup.ekilex).await;

    let (first, second) = tokio::join!(setup.dictionary.lookup("xqzz"), setup.dictionary.lookup("xqzz"));
    let third = setup.dictionary.lookup("xqzz").await;

    for entries in [first, second, third] {
        assert!(entries.unwrap().is_empty());
    }
}

#[tokio::test]
async fn at_most_eight_entries_are_looked_up() {
    let setup = Setup::new().await;
    let words: Vec<_> = (1..=20).map(|id| json!({ "wordId": id })).collect();
    setup.answer("/word/search/maja/eki", &json!({ "words": words })).await;
    let gone = ResponseTemplate::new(200);
    Mock::given(path_regex("^/word/details/")).respond_with(gone).expect(8).mount(&setup.ekilex).await;

    let entries = setup.dictionary.lookup("maja").await.unwrap();

    assert!(entries.is_empty());
}

#[tokio::test]
async fn words_that_would_change_the_search_are_refused() {
    let setup = Setup::new().await;
    Mock::given(any()).respond_with(ResponseTemplate::new(200)).expect(0).mount(&setup.ekilex).await;

    for word in ["", ".", "..", "a*", "ma?a", "a\tb", "a\nb"] {
        assert_eq!(setup.dictionary.lookup(word).await.unwrap_err(), LookupError::InvalidWord, "{word:?}");
    }
}

#[tokio::test]
async fn a_word_that_ekilex_refuses_is_invalid() {
    let setup = Setup::new().await;
    Mock::given(any()).respond_with(ResponseTemplate::new(400)).mount(&setup.ekilex).await;

    let error = setup.dictionary.lookup("km/h").await.unwrap_err();

    assert_eq!(error, LookupError::InvalidWord);
}

#[tokio::test]
async fn a_failure_of_ekilex_is_not_remembered() {
    let setup = Setup::new().await;
    Mock::given(any()).respond_with(ResponseTemplate::new(503)).up_to_n_times(2).mount(&setup.ekilex).await;
    setup.answer("/word/search/maja/eki", &json!({ "words": [] })).await;

    assert_eq!(setup.dictionary.lookup("maja").await.unwrap_err(), LookupError::Unavailable);
    assert!(setup.dictionary.lookup("maja").await.unwrap().is_empty());
}

struct Setup {
    ekilex: MockServer,
    dictionary: Dictionary,
    _folder: TempDir,
}

impl Setup {
    async fn new() -> Self {
        let ekilex = MockServer::start().await;
        let client = Client::new(ekilex.uri().parse().unwrap(), &"key".into(), Duration::from_secs(5)).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(&folder.path().join("cache.sqlite"), 10).unwrap();
        let responses = Responses::new(client, store, Duration::from_hours(1));
        let dictionary = Dictionary::new(responses, "https://audio.example/".to_owned());
        Self { ekilex, dictionary, _folder: folder }
    }

    async fn recorded_word(&self, name: &str) {
        let details = first_details(name);
        let word_id = &details["word"]["wordId"];
        let search = json!({ "words": [{ "wordId": word_id }] });
        Mock::given(path_regex("^/word/search/")).respond_with(ok(&search)).mount(&self.ekilex).await;
        self.answer(&format!("/word/details/{word_id}/eki"), &details).await;
    }

    async fn audio(&self, body: &Value) {
        Mock::given(path_regex("^/paradigm/")).respond_with(ok(body)).mount(&self.ekilex).await;
    }

    async fn answer(&self, url_path: &str, body: &Value) {
        Mock::given(path(url_path)).respond_with(ok(body)).mount(&self.ekilex).await;
    }
}

fn ok(body: &Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn first_details(name: &str) -> Value {
    let recorded = fs::read_to_string(format!("tests/recorded/{name}/details.json")).unwrap();
    serde_json::from_str::<Vec<Value>>(&recorded).unwrap().remove(0)
}

fn first_form(name: &str) -> Value {
    first_details(name)["word"]["paradigms"][0]["forms"][0].clone()
}
