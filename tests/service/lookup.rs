use std::time::Duration;

use serde_json::{Value, json};
use sonad_api::dictionary::LookupError;
use wiremock::matchers::{any, path_regex};
use wiremock::{Mock, ResponseTemplate};

use crate::setup::{Setup, ok, recorded, recorded_details};

#[tokio::test]
async fn word_forms_have_links_to_their_recordings() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    let paradigms: Vec<Value> = serde_json::from_str(&recorded("aitah", "paradigms.json")).unwrap();
    for (details, paradigms) in recorded_details("aitah").iter().zip(&paradigms) {
        setup.answer(&format!("/paradigm/details/{}", details["word"]["wordId"]), paradigms).await;
    }

    let entries = setup.dictionary().lookup("aitäh").await.unwrap();

    let links: Vec<_> = entries.iter().map(|entry| entry.word_forms[0].audio_url.as_deref()).collect();
    assert_eq!(links, [Some("https://audio.example/h_11511.mp3"); 2]);
    let form_without_recording = serde_json::to_value(&entries[1].word_forms[1]).unwrap();
    assert_eq!(form_without_recording.get("audioUrl"), None);
}

#[tokio::test]
async fn a_word_survives_a_restart_while_ekilex_is_down() {
    let setup = Setup::new().await;
    setup.recorded_word("tallinn").await;
    let before = setup.dictionary().lookup("Tallinn").await.unwrap();
    setup.ekilex.reset().await;

    let after = setup.dictionary().lookup("Tallinn").await.unwrap();

    assert_eq!(after.len(), 1);
    assert_eq!(serde_json::to_value(&*after).unwrap(), serde_json::to_value(&*before).unwrap());
}

#[tokio::test]
async fn a_word_without_audio_is_still_returned() {
    let setup = Setup::new().await;
    let dictionary = setup.dictionary();
    setup.recorded_word("tallinn").await;
    Mock::given(path_regex("^/paradigm/")).respond_with(ResponseTemplate::new(503)).mount(&setup.ekilex).await;

    let entries = dictionary.lookup("Tallinn").await.unwrap();

    assert!(!entries.is_empty());
}

#[tokio::test]
async fn parallel_and_repeated_lookups_ask_ekilex_once() {
    let setup = Setup::new().await;
    let dictionary = setup.dictionary();
    let nothing = ok(&json!({ "words": [] })).set_delay(Duration::from_millis(50));
    Mock::given(any()).respond_with(nothing).expect(1).mount(&setup.ekilex).await;

    let (first, second) = tokio::join!(dictionary.lookup("xqzz"), dictionary.lookup("xqzz"));
    let third = dictionary.lookup("xqzz").await;

    for entries in [first, second, third] {
        assert!(entries.unwrap().is_empty());
    }
}

#[tokio::test]
async fn at_most_eight_entries_are_looked_up() {
    let setup = Setup::new().await;
    let dictionary = setup.dictionary();
    let words: Vec<_> = (1..=20).map(|id| json!({ "wordId": id })).collect();
    setup.answer("/word/search/maja/eki", &json!({ "words": words })).await;
    let gone = ResponseTemplate::new(200);
    Mock::given(path_regex("^/word/details/")).respond_with(gone).expect(8).mount(&setup.ekilex).await;

    let entries = dictionary.lookup("maja").await.unwrap();

    assert!(entries.is_empty());
}

#[tokio::test]
async fn words_that_would_change_the_search_are_refused() {
    let setup = Setup::new().await;
    let dictionary = setup.dictionary();
    Mock::given(any()).respond_with(ResponseTemplate::new(200)).expect(0).mount(&setup.ekilex).await;

    for word in ["", ".", "..", "a*", "ma?a", "maj_", "a;b", "km/h", "100%", "a\tb", "a\nb"] {
        assert_eq!(dictionary.lookup(word).await.unwrap_err(), LookupError::InvalidWord, "{word:?}");
    }
}

#[tokio::test]
async fn a_word_that_ekilex_refuses_is_invalid() {
    let setup = Setup::new().await;
    let dictionary = setup.dictionary();
    Mock::given(any()).respond_with(ResponseTemplate::new(400)).mount(&setup.ekilex).await;

    let error = dictionary.lookup("a\\b").await.unwrap_err();

    assert_eq!(error, LookupError::InvalidWord);
}

#[tokio::test]
async fn a_failure_of_ekilex_is_not_remembered() {
    let setup = Setup::new().await;
    let dictionary = setup.dictionary();
    Mock::given(any()).respond_with(ResponseTemplate::new(503)).up_to_n_times(2).mount(&setup.ekilex).await;
    setup.answer("/word/search/maja/eki", &json!({ "words": [] })).await;

    assert_eq!(dictionary.lookup("maja").await.unwrap_err(), LookupError::Unavailable);
    assert!(dictionary.lookup("maja").await.unwrap().is_empty());
}
