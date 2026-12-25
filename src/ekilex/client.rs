use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, InvalidHeaderValue};
use reqwest::{StatusCode, Url};
use secrecy::{ExposeSecret, SecretString};

use crate::download::{self, Download};

const API_KEY_HEADER: HeaderName = HeaderName::from_static("ekilex-api-key");
const DATASET: &str = "eki";

pub enum Request {
    Search(String),
    WordDetails(u64),
    Paradigms(u64),
}

pub struct Client {
    base_url: Url,
    download: Box<dyn Download>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the Ekilex API key cannot be sent in a header")]
    ApiKey(#[from] InvalidHeaderValue),
    #[error("Ekilex failed: {0}")]
    Download(#[from] download::Error),
    #[error("Ekilex sent an answer in an unknown format: {0}")]
    Format(#[from] serde_json::Error),
}

pub fn api_key_header(api_key: &SecretString) -> Result<HeaderMap, Error> {
    let mut api_key = HeaderValue::from_str(api_key.expose_secret())?;
    api_key.set_sensitive(true);
    Ok(HeaderMap::from_iter([(API_KEY_HEADER, api_key)]))
}

impl Error {
    /// Ekilex works, but does not accept the word.
    pub fn is_refused_word(&self) -> bool {
        matches!(self, Self::Download(download::Error::Status(StatusCode::BAD_REQUEST)))
    }
}

impl Client {
    /// The download has to send the header from [`api_key_header`].
    pub fn new(base_url: Url, download: impl Download + 'static) -> Self {
        Self { base_url, download: Box::new(download) }
    }

    pub async fn fetch(&self, request: &Request, limit: Duration) -> Result<Vec<u8>, download::Error> {
        let mut url = self.base_url.clone();
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.pop_if_empty().extend(request.segments());
        }
        self.download.get(url, limit).await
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
