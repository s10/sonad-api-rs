use std::time::Duration;

use serde::de::DeserializeOwned;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::ekilex::wire::{ParadigmDetails, Search, WordDetails};
use crate::ekilex::{Client, Error, Request};
use crate::store::Store;

const MAX_CALLS_AT_ONCE: usize = 8;
const CALL_LIMIT: Duration = Duration::from_secs(7);
const OPTIONAL_CALL_LIMIT: Duration = Duration::from_secs(2);

/// Answers from the store while they are fresh, and from Ekilex otherwise.
pub struct Responses {
    client: Client,
    store: Store,
    fresh_for: Duration,
    calls: Semaphore,
}

impl Responses {
    pub fn new(client: Client, store: Store, fresh_for: Duration) -> Self {
        Self { client, store, fresh_for, calls: Semaphore::new(MAX_CALLS_AT_ONCE) }
    }

    pub async fn search(&self, word: &str) -> Result<Search, Error> {
        let found_something = |search: &Search| !search.words.is_empty();
        let search = self.get(&Request::Search(word.to_owned()), found_something).await?;
        Ok(search.unwrap_or_default())
    }

    pub async fn word_details(&self, word_id: u64) -> Result<Option<WordDetails>, Error> {
        self.get(&Request::WordDetails(word_id), |_| true).await
    }

    pub async fn paradigms(&self, word_id: u64) -> Result<Vec<ParadigmDetails>, Error> {
        let paradigms = self.get(&Request::Paradigms(word_id), |paradigms: &Vec<_>| !paradigms.is_empty()).await?;
        Ok(paradigms.unwrap_or_default())
    }

    async fn get<T: DeserializeOwned>(
        &self,
        request: &Request,
        worth_storing: impl Fn(&T) -> bool,
    ) -> Result<Option<T>, Error> {
        let path = request.path();
        let old = match self.load(&path).await {
            Some((response, age)) if age < self.fresh_for => return Ok(Some(response)),
            stored => stored,
        };
        let is_optional = old.is_some() || matches!(request, Request::Paradigms(_));
        let limit = if is_optional { OPTIONAL_CALL_LIMIT } else { CALL_LIMIT };
        match (self.fetch(request, limit, worth_storing).await, old) {
            (Err(error), Some((response, _))) => {
                tracing::warn!(path, %error, "Ekilex failed, using an old response");
                Ok(Some(response))
            }
            (result, _) => result,
        }
    }

    async fn load<T: DeserializeOwned>(&self, path: &str) -> Option<(T, Duration)> {
        let stored = match self.store.get(path).await {
            Ok(stored) => stored?,
            Err(error) => {
                tracing::warn!(path, %error, "could not read a stored response");
                return None;
            }
        };
        match serde_json::from_slice(&stored.body) {
            Ok(response) => Some((response, stored.age)),
            Err(error) => {
                tracing::warn!(path, %error, "a stored response has an unknown format");
                None
            }
        }
    }

    async fn fetch<T: DeserializeOwned>(
        &self,
        request: &Request,
        limit: Duration,
        worth_storing: impl Fn(&T) -> bool,
    ) -> Result<Option<T>, Error> {
        let body = self.call(request, limit).await?;
        let word_does_not_exist = body.is_empty() && matches!(request, Request::WordDetails(_));
        if word_does_not_exist {
            return Ok(None);
        }
        let response = serde_json::from_slice(&body)?;
        if worth_storing(&response)
            && let Err(error) = self.store.put(&request.path(), &body).await
        {
            tracing::warn!(path = request.path(), %error, "could not store a response");
        }
        Ok(Some(response))
    }

    async fn call(&self, request: &Request, limit: Duration) -> Result<Vec<u8>, Error> {
        let answer = async {
            let _permit = self.calls.acquire().await;
            timeout(limit, self.client.fetch(request)).await
        };
        timeout(CALL_LIMIT, answer).await.flatten().unwrap_or(Err(Error::Timeout))
    }
}
