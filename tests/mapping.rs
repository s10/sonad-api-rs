use std::fs;

use serde_json::{Value, json};
use sonad_api::ekilex::wire::WordDetails;
use sonad_api::map::{self, AudioUrls};

#[test]
fn recorded_words_map_to_the_same_json_as_in_typescript() {
    for word in ["aitah", "eesti", "house", "jaatis", "km", "tallinn"] {
        let details: Vec<WordDetails> = serde_json::from_str(&read(word, "details.json")).unwrap();

        let entries: Vec<_> =
            details.into_iter().filter_map(|details| map::entry(details, &AudioUrls::new())).collect();

        let actual = serde_json::to_string_pretty(&entries).unwrap();
        let expected = read(word, "expected.json");
        for (number, (actual, expected)) in actual.lines().zip(expected.lines()).enumerate() {
            assert_eq!(actual, expected, "{word}, line {}", number + 1);
        }
        assert_eq!(actual.lines().count(), expected.lines().count(), "{word}");
    }
}

#[test]
fn only_lexemes_of_the_eki_dataset_become_meanings() {
    let mut details = first_details("aitah");
    details["lexemes"][0]["datasetCode"] = json!("other");
    let lexemes = details["lexemes"].as_array().unwrap().len();

    let entry = map::entry(serde_json::from_value(details).unwrap(), &AudioUrls::new()).unwrap();

    assert_eq!(entry.meanings.len(), lexemes - 1);
}

#[test]
fn a_merged_form_has_the_first_recording() {
    let details = first_details("house");
    let forms = &details["word"]["paradigms"][0]["forms"];
    let [first_id, second_id] = [17, 18].map(|position| forms[position]["id"].as_u64().unwrap());
    let both = AudioUrls::from([(first_id, "first.mp3".to_owned()), (second_id, "second.mp3".to_owned())]);
    let only_second = AudioUrls::from([(second_id, "second.mp3".to_owned())]);

    for (audio_urls, expected) in [(both, "first.mp3"), (only_second, "second.mp3")] {
        let entry = map::entry(serde_json::from_value(details.clone()).unwrap(), &audio_urls).unwrap();

        let merged = entry.word_forms.iter().find(|form| form.value == "house'e,house'isid").unwrap();
        assert_eq!(merged.audio_url.as_deref(), Some(expected));
    }
}

#[test]
fn a_missing_weight_stays_null() {
    let mut details = first_details("aitah");
    let groups = details["lexemes"][0]["synonymLangGroups"].as_array_mut().unwrap();
    let foreign_group = groups.iter_mut().find(|group| group["lang"] != "est").unwrap();
    foreign_group["synonyms"][0]["weight"] = Value::Null;

    let entry = map::entry(serde_json::from_value(details).unwrap(), &AudioUrls::new()).unwrap();

    let translations = serde_json::to_value(&entry.meanings[0].translations[0]).unwrap();
    assert_eq!(translations[0]["weight"], Value::Null);
}

#[test]
fn a_word_without_relation_groups_has_no_similar_words() {
    let mut details = first_details("aitah");
    details["wordRelationDetails"] = json!({ "level2WordRelationGroups": null });

    let entry = map::entry(serde_json::from_value(details).unwrap(), &AudioUrls::new()).unwrap();

    assert_eq!(entry.similar_words, Vec::<String>::new());
}

fn first_details(word: &str) -> Value {
    serde_json::from_str::<Vec<Value>>(&read(word, "details.json")).unwrap().remove(0)
}

fn read(word: &str, file: &str) -> String {
    fs::read_to_string(format!("tests/recorded/{word}/{file}")).unwrap()
}
