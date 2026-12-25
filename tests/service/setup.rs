use std::fs;
use std::time::Duration;

use reqwest::header::HeaderMap;
use serde_json::{Value, json};
use sonad_api::dictionary::Dictionary;
use sonad_api::download::HttpDownload;
use sonad_api::ekilex::Client;
use sonad_api::etymology::Etymology;
use sonad_api::responses::Responses;
use sonad_api::store::SqliteStore;
use tempfile::TempDir;
use wiremock::matchers::{path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub struct Setup {
    pub ekilex: MockServer,
    folder: TempDir,
}

impl Setup {
    pub async fn new() -> Self {
        Self { ekilex: MockServer::start().await, folder: tempfile::tempdir().unwrap() }
    }

    /// Every dictionary of one setup uses the same cache file.
    pub fn dictionary(&self) -> Dictionary {
        let client = Client::new(self.ekilex.uri().parse().unwrap(), download());
        let store = SqliteStore::open(&self.folder.path().join("cache.sqlite"), 10).unwrap();
        let responses = Responses::new(client, store, Duration::ZERO);
        Dictionary::new(responses, "https://audio.example/".to_owned())
    }

    pub fn etymology(&self) -> Etymology {
        Etymology::new(format!("{}/ety", self.ekilex.uri()).parse().unwrap(), download())
    }

    pub async fn recorded_word(&self, name: &str) {
        let details = recorded_details(name);
        let ids: Vec<_> = details.iter().map(|details| &details["word"]["wordId"]).collect();
        let words: Vec<_> = ids.iter().map(|id| json!({ "wordId": id })).collect();
        Mock::given(path_regex("^/word/search/"))
            .respond_with(ok(&json!({ "words": words })))
            .mount(&self.ekilex)
            .await;
        for (id, details) in ids.iter().zip(&details) {
            self.answer(&format!("/word/details/{id}/eki"), details).await;
        }
    }

    pub async fn answer(&self, url_path: &str, body: &Value) {
        Mock::given(path(url_path)).respond_with(ok(body)).mount(&self.ekilex).await;
    }
}

fn download() -> HttpDownload {
    HttpDownload::new(HeaderMap::new(), Duration::from_millis(500)).unwrap()
}

pub fn ok(body: &Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

pub fn recorded_details(name: &str) -> Vec<Value> {
    serde_json::from_str(&recorded(name, "details.json")).unwrap()
}

pub fn recorded(name: &str, file: &str) -> String {
    fs::read_to_string(format!("tests/recorded/{name}/{file}")).unwrap()
}
