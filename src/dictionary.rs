use std::sync::Arc;
use std::time::Duration;

use futures_util::future::try_join_all;
use moka::future::Cache;
use reqwest::StatusCode;
use serde::Serialize;

use crate::download;
use crate::ekilex;
use crate::map::{self, AudioUrls};
use crate::model::{Entry, WordAnswer, WordTranslations};
use crate::responses::Responses;
use crate::translate::{self, Language};

const MAX_ENTRIES: usize = 8;
const CACHE_TIME: Duration = Duration::from_mins(10);
const MAX_CACHED_JSON_BYTES: u64 = 50_000_000;

pub struct Dictionary {
    responses: Responses,
    audio_base_url: String,
    answers: Cache<String, Arc<Vec<Entry>>>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LookupError {
    #[error("This word cannot be looked up")]
    InvalidWord,
    #[error("No Translation found for {0}")]
    NoTranslation(String),
    #[error("The dictionary of EKI is not available")]
    Unavailable,
    #[error("The dictionary of EKI did not answer in time")]
    Timeout,
}

impl Dictionary {
    pub fn new(responses: Responses, audio_base_url: String) -> Self {
        let answers = Cache::builder()
            .time_to_live(CACHE_TIME)
            .max_capacity(MAX_CACHED_JSON_BYTES)
            .weigher(|word: &String, entries: &Arc<Vec<Entry>>| json_size(&(word, entries.as_slice())))
            .build();
        Self { responses, audio_base_url, answers }
    }

    pub async fn answer(&self, word: &str, language: Language) -> Result<WordAnswer, LookupError> {
        let translations = translate::translations(word, language);
        let estonian_word = match language {
            Language::Estonian => Some(word.to_owned()),
            Language::English if translations.is_empty() => return Err(LookupError::NoTranslation(word.to_owned())),
            Language::English => translate::estonian_word(&translations),
        };
        let entries = match &estonian_word {
            Some(estonian_word) => self.lookup(estonian_word).await?,
            None => Arc::default(),
        };
        Ok(WordAnswer {
            requested_word: word.to_owned(),
            estonian_word: estonian_word.unwrap_or_default(),
            search_result: entries,
            translations: [WordTranslations::new(word, language, translations)],
        })
    }

    pub async fn lookup(&self, word: &str) -> Result<Arc<Vec<Entry>>, LookupError> {
        if !is_searchable(word) {
            return Err(LookupError::InvalidWord);
        }
        let entries = async {
            let result = self.entries(word).await;
            result.map(Arc::new).inspect_err(|error| tracing::warn!(word, %error, "lookup failed"))
        };
        self.answers.try_get_with_by_ref(word, entries).await.map_err(|error| LookupError::from(error.as_ref()))
    }

    async fn entries(&self, word: &str) -> Result<Vec<Entry>, ekilex::Error> {
        let found = self.responses.search(word).await?.words;
        if found.len() > MAX_ENTRIES {
            tracing::info!(word, found = found.len(), "using only the first {MAX_ENTRIES} entries");
        }
        let entries = try_join_all(found.iter().take(MAX_ENTRIES).map(|found| self.entry(found.word_id))).await?;
        Ok(entries.into_iter().flatten().collect())
    }

    async fn entry(&self, word_id: u64) -> Result<Option<Entry>, ekilex::Error> {
        let (details, audio_urls) = tokio::join!(self.responses.word_details(word_id), self.audio_urls(word_id));
        Ok(details?.and_then(|details| map::entry(details, &audio_urls)))
    }

    async fn audio_urls(&self, word_id: u64) -> AudioUrls {
        let paradigms = self.responses.paradigms(word_id).await.unwrap_or_else(|error| {
            tracing::warn!(word_id, %error, "no audio links");
            Vec::new()
        });
        let forms = paradigms.into_iter().flat_map(|paradigm| paradigm.paradigm_forms);
        forms.filter_map(|form| Some((form.form_id, format!("{}{}", self.audio_base_url, form.audio_file?)))).collect()
    }
}

impl From<&ekilex::Error> for LookupError {
    fn from(error: &ekilex::Error) -> Self {
        match error {
            &ekilex::Error::Download(download::Error::Status(StatusCode::BAD_REQUEST)) => Self::InvalidWord,
            ekilex::Error::Download(error) => error.into(),
            ekilex::Error::ApiKey(_) | ekilex::Error::Format(_) => Self::Unavailable,
        }
    }
}

impl From<&download::Error> for LookupError {
    fn from(error: &download::Error) -> Self {
        match error {
            download::Error::Timeout => Self::Timeout,
            download::Error::Status(_) | download::Error::Request(_) => Self::Unavailable,
        }
    }
}

/// Ekilex reads `*`, `?` and `_` as wildcards. The other refused characters and words change the path of the URL.
pub fn is_searchable(word: &str) -> bool {
    let is_path_step = matches!(word, "" | "." | "..");
    !is_path_step && !word.contains(['*', '?', '_', '/', '%', ';']) && !word.contains(char::is_control)
}

fn json_size(value: &impl Serialize) -> u32 {
    let size = serde_json::to_vec(value).map_or(0, |json| json.len());
    u32::try_from(size).unwrap_or(u32::MAX)
}
