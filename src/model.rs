use std::sync::Arc;

use indexmap::IndexMap;
use serde::{Serialize, Serializer};

use crate::translate::Language;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordAnswer {
    pub requested_word: String,
    pub estonian_word: String,
    pub search_result: Arc<Vec<Entry>>,
    pub translations: [WordTranslations; 1],
}

#[derive(Debug, Serialize)]
pub struct WordTranslations {
    from: &'static str,
    to: &'static str,
    input: String,
    pub translations: Vec<&'static str>,
}

impl WordTranslations {
    pub fn new(word: &str, language: Language, translations: Vec<&'static str>) -> Self {
        let (from, to) = match language {
            Language::Estonian => ("et", "en"),
            Language::English => ("en", "et"),
        };
        Self { from, to, input: word.to_owned(), translations }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub word_id: u64,
    pub word_classes: Vec<Option<String>>,
    pub word_forms: Vec<WordForm>,
    pub meanings: Vec<Meaning>,
    pub similar_words: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordForm {
    pub inflection_type: Option<String>,
    pub code: String,
    pub morph_value: String,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_url: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meaning {
    pub lexeme_id: u64,
    pub meaning_id: u64,
    pub definition: String,
    pub part_of_speech: Vec<PartOfSpeech>,
    pub rection: String,
    pub examples: Vec<String>,
    pub synonyms: Vec<String>,
    pub translations: IndexMap<String, Vec<Translation>>,
}

#[derive(Debug, Serialize)]
pub struct PartOfSpeech {
    pub code: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
pub struct Translation {
    pub words: String,
    pub weight: Option<Weight>,
}

/// Prints whole numbers without a fraction: `1`, not `1.0`.
#[derive(Debug)]
pub struct Weight(pub f64);

impl Serialize for Weight {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0.to_string().parse::<i64>() {
            Ok(whole) => serializer.serialize_i64(whole),
            Err(_) => serializer.serialize_f64(self.0),
        }
    }
}
