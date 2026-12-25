mod sqlite;

use std::error::Error;
use std::time::Duration;

use futures_util::future::BoxFuture;

pub use sqlite::SqliteStore;

/// Keeps raw responses under their path.
pub trait Store: Send + Sync {
    fn get<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Option<StoredResponse>, StoreError>>;

    fn put<'a>(&'a self, path: &'a str, body: &'a [u8]) -> BoxFuture<'a, Result<(), StoreError>>;
}

pub struct StoredResponse {
    pub body: Vec<u8>,
    pub age: Duration,
}

pub type StoreError = Box<dyn Error + Send + Sync>;
