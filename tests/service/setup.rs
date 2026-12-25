use std::fs;
use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use axum_client_ip::ClientIpSource;
use reqwest::header::HeaderMap;
use reqwest::{Method, Response};
use serde_json::{Value, json};
use sonad_api::dictionary::Dictionary;
use sonad_api::download::HttpDownload;
use sonad_api::ekilex::Client;
use sonad_api::etymology::Etymology;
use sonad_api::metrics::Metrics;
use sonad_api::responses::Responses;
use sonad_api::store::SqliteStore;
use sonad_api::{api, http, mcp};
use tempfile::TempDir;
use tokio::net::TcpListener;
use wiremock::matchers::{path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const UNLIMITED_ORIGIN: &str = "https://unlimited.example";
pub const MCP_ORIGIN: &str = "https://mcp.example";

pub struct Setup {
    pub ekilex: MockServer,
    pub metrics: Arc<Metrics>,
    folder: TempDir,
}

impl Setup {
    pub async fn new() -> Self {
        Self {
            ekilex: MockServer::start().await,
            metrics: Arc::new(Metrics::default()),
            folder: tempfile::tempdir().unwrap(),
        }
    }

    /// Every dictionary of one setup uses the same cache file.
    pub fn dictionary(&self) -> Dictionary {
        let client = Client::new(self.ekilex.uri().parse().unwrap(), download());
        let store = SqliteStore::open(&self.folder.path().join("cache.sqlite"), 10).unwrap();
        let responses = Responses::new(client, store, Duration::ZERO, self.metrics.clone());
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

pub async fn json_body(response: Response) -> Value {
    serde_json::from_slice(&response.bytes().await.unwrap()).unwrap()
}

pub struct Api {
    base_url: String,
    client: reqwest::Client,
}

impl Api {
    pub async fn start(setup: &Setup, client_ip_source: ClientIpSource) -> Self {
        Self::start_with_mcp_origins(setup, client_ip_source, &[MCP_ORIGIN.into()]).await
    }

    pub async fn start_with_mcp_origins(
        setup: &Setup,
        client_ip_source: ClientIpSource,
        mcp_origins: &[String],
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let dictionary = Arc::new(setup.dictionary());
        let etymology = Arc::new(setup.etymology());
        let mcp = mcp::service(dictionary.clone(), etymology.clone(), &["127.0.0.1".into()], mcp_origins);
        let router = api::router(
            dictionary,
            etymology,
            mcp,
            client_ip_source,
            vec![UNLIMITED_ORIGIN.to_owned()],
            setup.metrics.clone(),
        );
        tokio::spawn(http::serve(listener, router, pending(), Duration::ZERO));
        Self { base_url, client: reqwest::Client::new() }
    }

    pub fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.client.request(method, format!("{}{path}", self.base_url))
    }

    pub async fn get(&self, path: &str) -> Response {
        self.request(Method::GET, path).send().await.unwrap()
    }
}
