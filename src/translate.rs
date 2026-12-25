use std::cmp::Ordering;

use crate::dictionary::is_searchable;

static FROM_ENGLISH: &str = include_str!("../data/en-et.tsv");
static FROM_ESTONIAN: &str = include_str!("../data/et-en.tsv");

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Language {
    Estonian,
    English,
}

/// Translations between Estonian and English, from the language of the word to the other one.
pub fn translations(word: &str, language: Language) -> Vec<&'static str> {
    let list = match language {
        Language::Estonian => FROM_ESTONIAN,
        Language::English => FROM_ENGLISH,
    };
    find(list, word).into_iter().flat_map(|translations| translations.split('\t')).collect()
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

/// Halves the list until the line of the word is left. The lines have to be sorted by the bytes of their word.
fn find(list: &'static str, word: &str) -> Option<&'static str> {
    let (mut low, mut high) = (0, list.len());
    while low < high {
        let middle = low.midpoint(high);
        let newline_before = list.as_bytes()[..middle].iter().rposition(|&byte| byte == b'\n');
        let start = newline_before.map_or(0, |newline| newline + 1);
        let end = start + list[start..].find('\n')?;
        let line = &list[start..end];
        let (line_word, translations) = line.strip_suffix('\r').unwrap_or(line).split_once('\t')?;
        match word.cmp(line_word) {
            Ordering::Less => high = start,
            Ordering::Equal => return Some(translations),
            Ordering::Greater => low = end + 1,
        }
    }
    None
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
    fn every_word_of_the_lists_is_found() {
        for list in [FROM_ENGLISH, FROM_ESTONIAN] {
            for line in list.lines() {
                let (word, translations) = line.split_once('\t').unwrap();
                assert_eq!(find(list, word), Some(translations), "{word}");
            }
        }
    }

    #[test]
    fn windows_line_ends_are_not_part_of_a_translation() {
        let list = "koer\tdog\r\nmaja\tbuilding\thouse\r\npuu\ttree\r\n";
        assert_eq!(find(list, "koer"), Some("dog"));
        assert_eq!(find(list, "maja"), Some("building\thouse"));
        assert_eq!(find(list, "puu"), Some("tree"));
        for missing in ["aed", "laud", "õun"] {
            assert_eq!(find(list, missing), None);
        }
    }

    #[test]
    fn only_the_line_end_is_removed() {
        let list = "koer\tdog \nmaja\t\npuu\ttree\n";
        assert_eq!(find(list, "koer"), Some("dog "));
        assert_eq!(find(list, "maja"), Some(""));
        assert_eq!(find(list, "puu"), Some("tree"));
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
