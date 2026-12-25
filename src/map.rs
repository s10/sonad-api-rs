use std::collections::HashMap;

use indexmap::{IndexMap, IndexSet};

use crate::ekilex::wire;
use crate::model::{Entry, Meaning, PartOfSpeech, Translation, Weight, WordForm};

const EKI_DATASET: &str = "eki";
const ESTONIAN: &str = "est";
const SIMILAR_WORDS_LABEL: &str = "veel sarnaseid sõnu";

/// Links to recordings, by the ID of the word form.
pub type AudioUrls = HashMap<u64, String>;

pub fn entry(details: wire::WordDetails, audio_urls: &AudioUrls) -> Option<Entry> {
    let paradigms = details.word.paradigms?;
    let word_classes: IndexSet<_> = paradigms.iter().map(|paradigm| paradigm.word_class.clone()).collect();
    let eki_lexemes = details.lexemes.into_iter().filter(|lexeme| lexeme.dataset_code == EKI_DATASET);

    Some(Entry {
        word_id: details.word.word_id,
        word_classes: word_classes.into_iter().collect(),
        word_forms: paradigms.into_iter().flat_map(|paradigm| word_forms(paradigm, audio_urls)).collect(),
        meanings: eki_lexemes.map(meaning).collect(),
        similar_words: similar_words(details.word_relation_details),
    })
}

fn word_forms(paradigm: wire::Paradigm, audio_urls: &AudioUrls) -> Vec<WordForm> {
    let mut word_forms: Vec<WordForm> = Vec::new();
    for form in paradigm.forms {
        let audio_url = audio_urls.get(&form.id).cloned();
        match word_forms.iter_mut().find(|earlier| earlier.code == form.morph_code) {
            Some(earlier) => {
                earlier.value = format!("{},{}", earlier.value, form.value);
                earlier.audio_url = earlier.audio_url.take().or(audio_url);
            }
            None => word_forms.push(WordForm {
                inflection_type: paradigm.inflection_type.clone(),
                code: form.morph_code,
                morph_value: form.morph_value,
                value: form.value,
                audio_url,
            }),
        }
    }
    word_forms
}

fn meaning(lexeme: wire::Lexeme) -> Meaning {
    let (estonian, foreign): (Vec<_>, Vec<_>) =
        lexeme.synonym_lang_groups.into_iter().partition(|group| group.lang == ESTONIAN);

    Meaning {
        lexeme_id: lexeme.lexeme_id,
        meaning_id: lexeme.meaning_id,
        definition: comma_separated(lexeme.meaning.definitions.into_iter().map(|definition| definition.value)),
        part_of_speech: lexeme.pos.into_iter().map(|pos| PartOfSpeech { code: pos.code, value: pos.value }).collect(),
        rection: comma_separated(lexeme.governments.into_iter().map(|government| government.value)),
        examples: lexeme.usages.into_iter().map(|usage| usage.value).collect(),
        synonyms: synonyms(estonian),
        translations: translations(foreign),
    }
}

fn synonyms(estonian: Vec<wire::SynonymLangGroup>) -> Vec<String> {
    let first_group = estonian.into_iter().take(1);
    first_group.flat_map(|group| group.synonyms).map(|synonym| words(synonym.words)).collect()
}

fn translations(foreign: Vec<wire::SynonymLangGroup>) -> IndexMap<String, Vec<Translation>> {
    let mut translations: IndexMap<String, Vec<Translation>> = IndexMap::new();
    for synonym in foreign.into_iter().flat_map(|group| group.synonyms) {
        let translation = Translation { words: words(synonym.words), weight: synonym.weight.map(Weight) };
        translations.entry(synonym.word_lang).or_default().push(translation);
    }
    translations
}

fn similar_words(relations: wire::WordRelationDetails) -> Vec<String> {
    let mut groups = relations
        .level1_word_relation_groups
        .into_iter()
        .chain(relations.level2_word_relation_groups)
        .chain(relations.level3_word_relation_groups);
    let similar = groups.find(|group| group.group_type_label.to_lowercase() == SIMILAR_WORDS_LABEL);
    similar.into_iter().flat_map(|group| group.members).map(|member| member.word_value).collect()
}

fn words(words: Vec<wire::RelatedWord>) -> String {
    comma_separated(words.into_iter().map(|word| word.word_value))
}

fn comma_separated(values: impl Iterator<Item = String>) -> String {
    values.collect::<Vec<_>>().join(",")
}
