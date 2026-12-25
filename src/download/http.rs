use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use reqwest::header::HeaderMap;
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode, Url};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use super::{Download, Error, TIME_LIMIT};

const MAX_CALLS_AT_ONCE: usize = 8;
const MAX_RETRIES: usize = 1;
const RETRY_DELAY: Duration = Duration::from_millis(100);

pub struct HttpDownload {
    client: Client,
    calls: Semaphore,
}

impl HttpDownload {
    /// Every request carries the headers, so use one `HttpDownload` for each service with a key.
    /// With headers it follows no redirects, because they could take a key to another host.
    pub fn new(headers: HeaderMap, attempt_timeout: Duration) -> Result<Self, reqwest::Error> {
        let redirects = if headers.is_empty() { Policy::default() } else { Policy::none() };
        let client = Client::builder().default_headers(headers).redirect(redirects).timeout(attempt_timeout).build()?;
        Ok(Self { client, calls: Semaphore::new(MAX_CALLS_AT_ONCE) })
    }

    async fn get_with_retry(&self, url: Url) -> Result<Vec<u8>, Error> {
        let retry_once =
            ExponentialBuilder::default().with_min_delay(RETRY_DELAY).with_max_times(MAX_RETRIES).with_jitter();
        (|| self.attempt(url.clone())).retry(retry_once).when(is_temporary).await
    }

    async fn attempt(&self, url: Url) -> Result<Vec<u8>, Error> {
        let response = self.client.get(url).send().await?;
        match response.status() {
            StatusCode::OK => Ok(response.bytes().await?.into()),
            status => Err(Error::Status(status)),
        }
    }
}

impl Download for HttpDownload {
    fn get(&self, url: Url, limit: Duration) -> BoxFuture<'_, Result<Vec<u8>, Error>> {
        let answer = async move {
            let _permit = self.calls.acquire().await;
            timeout(limit, self.get_with_retry(url)).await
        };
        async { timeout(TIME_LIMIT, answer).await.flatten().unwrap_or(Err(Error::Timeout)) }.boxed()
    }
}

fn is_temporary(error: &Error) -> bool {
    match error {
        Error::Status(status) => status.is_server_error() || *status == StatusCode::TOO_MANY_REQUESTS,
        Error::Timeout | Error::Request(_) => true,
    }
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() { Self::Timeout } else { Self::Request(root_cause(&error)) }
    }
}

fn root_cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}
