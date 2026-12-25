use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::HeaderMap;
use sonad_api::download::{self, HttpDownload};
use sonad_api::ekilex::{Client, Error};
use sonad_api::metrics::Metrics;
use sonad_api::responses::Responses;
use sonad_api::store::SqliteStore;
use tempfile::TempDir;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ONE_WORD: &str = r#"{"words": [{"wordId": 1}]}"#;
const OTHER_WORD: &str = r#"{"words": [{"wordId": 2}]}"#;
const NO_WORDS: &str = r#"{"words": []}"#;
const WEEK: Duration = Duration::from_hours(7 * 24);

#[tokio::test]
async fn a_fresh_response_comes_from_the_store() {
    let setup = Setup::new(WEEK).await;
    ekilex_answers(json(ONE_WORD)).expect(1).mount(&setup.ekilex).await;

    let first = setup.responses.search("maja").await.unwrap();
    let second = setup.responses.search("maja").await.unwrap();

    assert_eq!((first.words[0].word_id, second.words[0].word_id), (1, 1));
}

#[tokio::test]
async fn an_old_response_is_fetched_again() {
    let setup = Setup::new(Duration::ZERO).await;
    ekilex_answers(json(ONE_WORD)).up_to_n_times(1).mount(&setup.ekilex).await;
    ekilex_answers(json(OTHER_WORD)).expect(1).mount(&setup.ekilex).await;

    setup.responses.search("maja").await.unwrap();
    let second = setup.responses.search("maja").await.unwrap();

    assert_eq!(second.words[0].word_id, 2);
}

#[tokio::test]
async fn an_old_response_is_used_when_ekilex_is_down() {
    let setup = Setup::new(Duration::ZERO).await;
    ekilex_answers(json(ONE_WORD)).up_to_n_times(1).mount(&setup.ekilex).await;
    ekilex_answers(ResponseTemplate::new(503)).mount(&setup.ekilex).await;

    setup.responses.search("maja").await.unwrap();
    let second = setup.responses.search("maja").await.unwrap();

    assert_eq!(second.words[0].word_id, 1);
}

#[tokio::test]
async fn a_failure_without_a_stored_response_is_an_error() {
    let setup = Setup::new(WEEK).await;
    ekilex_answers(ResponseTemplate::new(503)).mount(&setup.ekilex).await;

    let error = setup.responses.search("maja").await.unwrap_err();

    assert!(matches!(error, Error::Download(download::Error::Status(_))), "{error}");
}

#[tokio::test]
async fn responses_are_counted_by_source() {
    for (fresh_for, source_of_second) in [(WEEK, "cache"), (Duration::ZERO, "expired_cache")] {
        let setup = Setup::new(fresh_for).await;
        ekilex_answers(json(ONE_WORD)).up_to_n_times(1).mount(&setup.ekilex).await;
        ekilex_answers(ResponseTemplate::new(503)).mount(&setup.ekilex).await;

        setup.responses.search("maja").await.unwrap();
        setup.responses.search("maja").await.unwrap();
        setup.responses.search("puu").await.unwrap_err();

        let metrics = setup.metrics.text().unwrap();
        for source in ["ekilex", source_of_second, "missing"] {
            let line = format!("sonad_api_ekilex_responses_total{{source=\"{source}\"}} 1\n");
            assert!(metrics.contains(&line), "{line}{metrics}");
        }
    }
}

#[tokio::test]
async fn a_refused_word_is_not_counted_as_a_failure_of_ekilex() {
    let setup = Setup::new(WEEK).await;
    ekilex_answers(ResponseTemplate::new(400)).mount(&setup.ekilex).await;

    setup.responses.search("a\\b").await.unwrap_err();

    let metrics = setup.metrics.text().unwrap();
    assert!(metrics.contains("sonad_api_ekilex_responses_total{source=\"ekilex\"} 1\n"), "{metrics}");
}

#[tokio::test]
async fn empty_lists_are_not_stored() {
    let setup = Setup::new(WEEK).await;
    let search = Mock::given(path("/word/search/maja/eki")).respond_with(json(NO_WORDS));
    search.expect(2).mount(&setup.ekilex).await;
    let paradigms = Mock::given(path("/paradigm/details/1")).respond_with(json("[]"));
    paradigms.expect(2).mount(&setup.ekilex).await;

    for _ in 0..2 {
        setup.responses.search("maja").await.unwrap();
        setup.responses.paradigms(1).await.unwrap();
    }
}

#[tokio::test]
async fn an_empty_answer_means_that_the_word_does_not_exist() {
    let setup = Setup::new(WEEK).await;
    Mock::given(path("/word/details/1/eki"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&setup.ekilex)
        .await;

    let details = setup.responses.word_details(1).await.unwrap();

    assert!(details.is_none());
}

#[tokio::test]
async fn paradigms_carry_the_audio_files() {
    let setup = Setup::new(WEEK).await;
    let body = r#"[{"paradigmForms": [{"formId": 7, "audioFile": "h_10753.mp3"}, {"formId": 8, "audioFile": null}]}]"#;
    Mock::given(path("/paradigm/details/1")).respond_with(json(body)).mount(&setup.ekilex).await;

    let paradigms = setup.responses.paradigms(1).await.unwrap();

    let forms = &paradigms[0].paradigm_forms;
    assert_eq!((forms[0].form_id, forms[0].audio_file.as_deref()), (7, Some("h_10753.mp3")));
    assert_eq!((forms[1].form_id, forms[1].audio_file.as_deref()), (8, None));
}

#[tokio::test]
async fn an_old_response_is_used_when_ekilex_is_slow() {
    let setup = Setup::new(Duration::ZERO).await;
    ekilex_answers(json(ONE_WORD)).up_to_n_times(1).mount(&setup.ekilex).await;
    ekilex_answers(json(OTHER_WORD).set_delay(Duration::from_secs(4))).mount(&setup.ekilex).await;
    setup.responses.search("maja").await.unwrap();
    let start = Instant::now();

    let second = setup.responses.search("maja").await.unwrap();

    assert_eq!(second.words[0].word_id, 1);
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
}

#[tokio::test]
async fn slow_audio_files_are_not_waited_for() {
    let setup = Setup::new(WEEK).await;
    ekilex_answers(json("[]").set_delay(Duration::from_secs(4))).mount(&setup.ekilex).await;
    let start = Instant::now();

    let error = setup.responses.paradigms(1).await.unwrap_err();

    assert!(matches!(error, Error::Download(download::Error::Timeout)), "{error}");
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
}

#[tokio::test]
async fn waiting_for_other_calls_does_not_use_up_the_time_for_audio_files() {
    let setup = Setup::new(WEEK).await;
    let answer_time = Duration::from_millis(1200);
    let search = json(ONE_WORD).set_delay(answer_time);
    Mock::given(path_regex("^/word/search/")).respond_with(search).mount(&setup.ekilex).await;
    let paradigms = json("[]").set_delay(answer_time);
    Mock::given(path("/paradigm/details/1")).respond_with(paradigms).mount(&setup.ekilex).await;
    let words: Vec<_> = (0..8).map(|number| format!("word{number}")).collect();
    let searches = futures_util::future::join_all(words.iter().map(|word| setup.responses.search(word)));

    let (_, paradigms) = tokio::join!(searches, setup.responses.paradigms(1));

    paradigms.unwrap();
}

#[tokio::test]
async fn an_empty_answer_to_a_search_is_an_error() {
    let setup = Setup::new(WEEK).await;
    ekilex_answers(ResponseTemplate::new(200)).mount(&setup.ekilex).await;

    let error = setup.responses.search("maja").await.unwrap_err();

    assert!(matches!(error, Error::Format(_)), "{error}");
}

#[tokio::test]
async fn at_most_eight_calls_run_at_the_same_time() {
    let setup = Setup::new(WEEK).await;
    let answer_time = Duration::from_millis(200);
    ekilex_answers(json(ONE_WORD).set_delay(answer_time)).expect(9).mount(&setup.ekilex).await;
    let words: Vec<_> = (0..9).map(|number| format!("word{number}")).collect();
    let start = Instant::now();

    futures_util::future::try_join_all(words.iter().map(|word| setup.responses.search(word))).await.unwrap();

    assert!(start.elapsed() >= 2 * answer_time, "{:?}", start.elapsed());
}

struct Setup {
    ekilex: MockServer,
    responses: Responses,
    metrics: Arc<Metrics>,
    _folder: TempDir,
}

impl Setup {
    async fn new(fresh_for: Duration) -> Self {
        let ekilex = MockServer::start().await;
        let download = HttpDownload::new(HeaderMap::new(), Duration::from_secs(5)).unwrap();
        let client = Client::new(ekilex.uri().parse().unwrap(), download);
        let folder = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&folder.path().join("cache.sqlite"), 10).unwrap();
        let metrics = Arc::new(Metrics::default());
        let responses = Responses::new(client, store, fresh_for, metrics.clone());
        Self { ekilex, responses, metrics, _folder: folder }
    }
}

fn ekilex_answers(answer: ResponseTemplate) -> Mock {
    Mock::given(method("GET")).respond_with(answer)
}

fn json(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "application/json")
}
