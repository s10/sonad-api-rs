mod http;

use std::time::Duration;

use futures_util::future::BoxFuture;
use reqwest::{StatusCode, Url};

pub use http::HttpDownload;

/// The longest time for one download, with the wait for other downloads.
pub const TIME_LIMIT: Duration = Duration::from_secs(7);

/// Reads web addresses.
pub trait Download: Send + Sync {
    /// The body of an answer with status 200. The limit starts after the wait for other downloads.
    fn get(&self, url: Url, limit: Duration) -> BoxFuture<'_, Result<Vec<u8>, Error>>;
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the answer has status {0}")]
    Status(StatusCode),
    #[error("there was no answer in time")]
    Timeout,
    #[error("the request failed: {0}")]
    Request(String),
}
