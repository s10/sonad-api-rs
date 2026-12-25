use std::collections::HashMap;
use std::sync::LazyLock;

use crate::dictionary::is_searchable;

type WordList = HashMap<&'static str, &'static str>;

static FROM_ENGLISH: LazyLock<WordList> = LazyLock::new(|| word_list(include_str!("../data/en-et.tsv")));
static FROM_ESTONIAN: LazyLock<WordList> = LazyLock::new(|| word_list(include_str!("../data/et-en.tsv")));

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Language {
    Estonian,
    English,
}

/// Translations between Estonian and English, from the language of the word to the other one.
pub fn translations(word: &str, language: Language) -> Vec<&'static str> {
    let list = match language {
        Language::Estonian => &FROM_ESTONIAN,
        Language::English => &FROM_ENGLISH,
    };
    list.get(word).into_iter().flat_map(|translations| translations.split('\t')).collect()
}

/// The Estonian word to look up for an English word with these translations.
pub fn estonian_word(translations: &[&str]) -> Option<String> {
    let is_word = |text: &&str| text.contains(char::is_alphanumeric) && is_searchable(text);
    translations.iter().find_map(|translation| {
        let without_notes: String = translation.split(['(', ')']).step_by(2).collect();
        let mut words = without_notes.split_whitespace().map(|word| word.trim_matches(['!', '"', '«', '»']));
        words.find(is_word).map(str::to_owned)
    })
}

fn word_list(lines: &'static str) -> WordList {
    lines.lines().filter_map(|line| line.split_once('\t')).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_translated_in_both_directions() {
        let house = ["maja", "elamu", "publik", "koda", "majutama", "mahutama"];
        assert_eq!(translations("house", Language::English), house);
        let maja = ["building", "full house (pokkeris)", "gaff", "house"];
        assert_eq!(translations("maja", Language::Estonian), maja);
    }

    #[test]
    fn an_unknown_word_has_no_translations() {
        assert_eq!(translations("xqzz", Language::English), Vec::<&str>::new());
        assert_eq!(translations("house", Language::Estonian), Vec::<&str>::new());
    }

    #[test]
    fn an_entry_that_points_to_another_has_its_translations() {
        let other = translations("sixty-four-dollar question", Language::English);
        assert_ne!(other, Vec::<&str>::new());
        assert_eq!(translations("$64 question", Language::English), other);

        let through_another_pointer = translations("Ganapati", Language::English);
        assert_eq!(through_another_pointer, translations("Ganesha", Language::English));
        assert!(translations("lob", Language::English).contains(&"süsikas"));
    }

    #[test]
    fn notes_keep_their_place() {
        let calligram = ["kalligramm (sõna v fraas, mis on kujundatud sama eset/nähtust iseloomustava pildina"];
        assert_eq!(translations("calligram", Language::English), calligram);
        let abbey_lubber = ["(halv) abbey-lubber (priiskavalt jõude elav munk)"];
        assert_eq!(translations("kloostrirott", Language::Estonian), abbey_lubber);
        assert_ne!(translations("maisipuder", Language::Estonian), Vec::<&str>::new());
        assert_eq!(translations("-", Language::Estonian), Vec::<&str>::new());
    }

    #[test]
    fn the_first_estonian_word_is_looked_up() {
        for (translations, word) in [
            (&["helge peaga"][..], Some("helge")),
            (&["tänu", "aitäh"], Some("tänu")),
            (&["(Br) hädaabinumber"], Some("hädaabinumber")),
            (&["maisi(manna)puder"], Some("maisipuder")),
            (&["\"tarkpea\""], Some("tarkpea")),
            (&["hei!"], Some("hei")),
            (&["- (üks, umbmäärane artikkel)", "keegi"], Some("keegi")),
            (&["- (määrav artikkel)"], None),
            (&["ja/või"], None),
        ] {
            assert_eq!(estonian_word(translations).as_deref(), word, "{translations:?}");
        }
    }
}
