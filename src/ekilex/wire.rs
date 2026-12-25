use serde::{Deserialize, Deserializer};

#[derive(Debug, Default, Deserialize)]
pub struct Search {
    pub words: Vec<FoundWord>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundWord {
    pub word_id: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordDetails {
    pub word: Word,
    pub lexemes: Vec<Lexeme>,
    pub word_relation_details: WordRelationDetails,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub word_id: u64,
    pub paradigms: Option<Vec<Paradigm>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Paradigm {
    pub word_class: Option<String>,
    pub inflection_type: Option<String>,
    pub forms: Vec<Form>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Form {
    pub id: u64,
    pub value: String,
    pub morph_code: String,
    pub morph_value: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lexeme {
    pub lexeme_id: u64,
    pub meaning_id: u64,
    pub dataset_code: String,
    pub meaning: Meaning,
    pub usages: Vec<Text>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub pos: Vec<PartOfSpeech>,
    pub governments: Vec<Text>,
    pub synonym_lang_groups: Vec<SynonymLangGroup>,
}

#[derive(Debug, Deserialize)]
pub struct Meaning {
    pub definitions: Vec<Text>,
}

#[derive(Debug, Deserialize)]
pub struct Text {
    pub value: String,
}

#[derive(Debug, Deserialize)]
pub struct PartOfSpeech {
    pub code: String,
    pub value: String,
}

#[derive(Debug, Deserialize)]
pub struct SynonymLangGroup {
    pub lang: String,
    pub synonyms: Vec<Synonym>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Synonym {
    pub word_lang: String,
    pub weight: Option<f64>,
    pub words: Vec<RelatedWord>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedWord {
    pub word_value: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordRelationDetails {
    #[serde(default, deserialize_with = "null_as_empty")]
    pub level1_word_relation_groups: Vec<WordRelationGroup>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub level2_word_relation_groups: Vec<WordRelationGroup>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub level3_word_relation_groups: Vec<WordRelationGroup>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordRelationGroup {
    pub group_type_label: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub members: Vec<RelatedWord>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParadigmDetails {
    pub paradigm_forms: Vec<ParadigmForm>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParadigmForm {
    pub form_id: u64,
    pub audio_file: Option<String>,
}

fn null_as_empty<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer).map(Option::unwrap_or_default)
}
