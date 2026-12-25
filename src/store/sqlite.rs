use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{fs, io};

use futures_util::future::BoxFuture;
use futures_util::{FutureExt, TryFutureExt};
use rusqlite::{Connection, OptionalExtension, params};
use tokio::task::{JoinError, spawn_blocking};

use super::{Store, StoreError, StoredResponse};

const COMPRESSION_LEVEL: i32 = 9;
const BYTES_PER_MEGABYTE: i64 = 1_000_000;

const CREATE_TABLE: &str = "
    CREATE TABLE IF NOT EXISTS responses (
        path TEXT NOT NULL UNIQUE,
        fetched_at INTEGER NOT NULL,
        body BLOB NOT NULL
    ) STRICT";
const SELECT: &str = "SELECT body, max(0, unixepoch() - fetched_at) FROM responses WHERE path = ?";
const INSERT: &str = "INSERT OR REPLACE INTO responses (path, fetched_at, body) VALUES (?, unixepoch(), ?)";
const USED_BYTES: &str = "
    SELECT (page_count - freelist_count) * page_size
    FROM pragma_page_count, pragma_freelist_count, pragma_page_size";
// A replaced row gets a new rowid, so the lowest rowid is the oldest response.
const DELETE_OLDEST: &str = "DELETE FROM responses WHERE rowid = (SELECT min(rowid) FROM responses)";

pub struct SqliteStore {
    connection: Arc<Mutex<Connection>>,
    max_bytes: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("its folder could not be created: {0}")]
    Folder(#[source] io::Error),
    #[error("the cache file failed: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("a cached response could not be compressed or decompressed: {0}")]
    Compression(#[from] io::Error),
    #[error("the work on the cache file was interrupted: {0}")]
    Interrupted(#[from] JoinError),
}

impl SqliteStore {
    pub fn open(file: &Path, max_megabytes: u32) -> Result<Self, Error> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(Error::Folder)?;
        }
        let connection = Connection::open(file)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.execute(CREATE_TABLE, [])?;
        let max_bytes = i64::from(max_megabytes) * BYTES_PER_MEGABYTE;
        Ok(Self { connection: Arc::new(Mutex::new(connection)), max_bytes })
    }

    async fn read(&self, path: &str) -> Result<Option<StoredResponse>, Error> {
        let path = path.to_owned();
        self.run(move |connection| {
            let row =
                connection.query_row(SELECT, [path], |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, u32>(1)?)));
            let Some((compressed, age)) = row.optional()? else { return Ok(None) };
            let body = zstd::decode_all(compressed.as_slice())?;
            Ok(Some(StoredResponse { body, age: Duration::from_secs(u64::from(age)) }))
        })
        .await
    }

    async fn write(&self, path: &str, body: &[u8]) -> Result<(), Error> {
        let (path, body, max_bytes) = (path.to_owned(), body.to_owned(), self.max_bytes);
        self.run(move |connection| {
            let compressed = zstd::encode_all(body.as_slice(), COMPRESSION_LEVEL)?;
            connection.execute(INSERT, params![path, compressed])?;
            while connection.query_row(USED_BYTES, [], |row| row.get::<_, i64>(0))? > max_bytes {
                if connection.execute(DELETE_OLDEST, [])? == 0 {
                    break;
                }
            }
            Ok(())
        })
        .await
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let connection = self.connection.clone();
        spawn_blocking(move || work(&connection.lock().unwrap_or_else(PoisonError::into_inner))).await?
    }
}

impl Store for SqliteStore {
    fn get<'a>(&'a self, path: &'a str) -> BoxFuture<'a, Result<Option<StoredResponse>, StoreError>> {
        self.read(path).err_into().boxed()
    }

    fn put<'a>(&'a self, path: &'a str, body: &'a [u8]) -> BoxFuture<'a, Result<(), StoreError>> {
        self.write(path, body).err_into().boxed()
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Read;

    use super::*;

    #[test]
    fn a_missing_folder_is_created() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("share/sonad-api-rs/cache.sqlite");

        SqliteStore::open(&file, 10).unwrap();

        assert!(file.exists());
    }

    #[tokio::test]
    async fn a_response_survives_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("cache.sqlite");
        let store = SqliteStore::open(&file, 10).unwrap();
        store.put("word/search/maja/eki", b"old").await.unwrap();
        store.put("word/search/maja/eki", b"new").await.unwrap();
        drop(store);

        let store = SqliteStore::open(&file, 10).unwrap();

        let stored = store.get("word/search/maja/eki").await.unwrap().expect("nothing is stored");
        assert_eq!(stored.body, b"new");
        assert!(stored.age < Duration::from_secs(60), "{:?}", stored.age);
        assert!(store.get("word/search/koer/eki").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn the_oldest_responses_make_room_for_new_ones() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("cache.sqlite");
        let store = SqliteStore::open(&file, 1).unwrap();

        for id in 0..30 {
            store.put(&format!("word/details/{id}/eki"), &incompressible_bytes(100_000)).await.unwrap();
        }

        assert!(store.get("word/details/0/eki").await.unwrap().is_none());
        assert!(store.get("word/details/29/eki").await.unwrap().is_some());
        drop(store);
        let file_size = fs::metadata(&file).unwrap().len();
        assert!((500_000..1_500_000).contains(&file_size), "{file_size} bytes");
    }

    fn incompressible_bytes(length: usize) -> Vec<u8> {
        let mut bytes = vec![0; length];
        File::open("/dev/urandom").unwrap().read_exact(&mut bytes).unwrap();
        bytes
    }
}
