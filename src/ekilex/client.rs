use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, InvalidHeaderValue};
use reqwest::redirect::Policy;
use reqwest::{StatusCode, Url};
use secrecy::{ExposeSecret, SecretString};

const API_KEY_HEADER: HeaderName = HeaderName::from_static("ekilex-api-key");
const DATASET: &str = "eki";
const MAX_RETRIES: usize = 1;
const RETRY_DELAY: Duration = Duration::from_millis(100);

pub enum Request {
    Search(String),
    WordDetails(u64),
    Paradigms(u64),
}

pub struct Client {
    http: reqwest::Client,
    base_url: Url,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the Ekilex API key cannot be sent in a header")]
    ApiKey(#[from] InvalidHeaderValue),
    #[error("Ekilex answered with status {0}")]
    Status(StatusCode),
    #[error("Ekilex did not answer in time")]
    Timeout,
    #[error("the request to Ekilex failed: {}", root_cause(.0))]
    Request(#[source] reqwest::Error),
    #[error("Ekilex sent an answer in an unknown format: {0}")]
    Format(#[from] serde_json::Error),
}

impl Client {
    pub fn new(base_url: Url, api_key: &SecretString, attempt_timeout: Duration) -> Result<Self, Error> {
        let mut api_key = HeaderValue::from_str(api_key.expose_secret())?;
        api_key.set_sensitive(true);
        let http = reqwest::Client::builder()
            .default_headers(HeaderMap::from_iter([(API_KEY_HEADER, api_key)]))
            .redirect(Policy::none())
            .timeout(attempt_timeout)
            .build()?;
        Ok(Self { http, base_url })
    }

    pub async fn fetch(&self, request: &Request) -> Result<Vec<u8>, Error> {
        let mut url = self.base_url.clone();
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.pop_if_empty().extend(request.segments());
        }

        let retry_once =
            ExponentialBuilder::default().with_min_delay(RETRY_DELAY).with_max_times(MAX_RETRIES).with_jitter();
        (|| self.attempt(url.clone())).retry(retry_once).when(Error::is_temporary).await
    }

    async fn attempt(&self, url: Url) -> Result<Vec<u8>, Error> {
        let response = self.http.get(url).send().await?;
        match response.status() {
            StatusCode::OK => Ok(response.bytes().await?.into()),
            status => Err(Error::Status(status)),
        }
    }
}

impl Request {
    pub fn path(&self) -> String {
        self.segments().join("/")
    }

    fn segments(&self) -> Vec<String> {
        match self {
            Self::Search(word) => vec!["word".into(), "search".into(), word.clone(), DATASET.into()],
            Self::WordDetails(id) => vec!["word".into(), "details".into(), id.to_string(), DATASET.into()],
            Self::Paradigms(id) => vec!["paradigm".into(), "details".into(), id.to_string()],
        }
    }
}

impl Error {
    fn is_temporary(&self) -> bool {
        match self {
            Self::Status(status) => status.is_server_error() || *status == StatusCode::TOO_MANY_REQUESTS,
            Self::Timeout | Self::Request(_) => true,
            Self::ApiKey(_) | Self::Format(_) => false,
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() { Self::Timeout } else { Self::Request(error) }
    }
}

fn root_cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}
