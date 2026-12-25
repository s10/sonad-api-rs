use std::array;

use crate::model::{Entry, WordAnswer};

const NOUN_FORMS: Pairs = [["SgN", "PlN"], ["SgG", "PlG"], ["SgP", "PlP"]];
const VERB_FORMS: Pairs = [["Sup", "IndIpfSg3"], ["Inf", "PtsPtIps"], ["IndPrSg3", "PtsPtPs"]];

type Pairs<'a> = [[&'a str; 2]; 3];

struct Column {
    label: &'static str,
    cells: [String; 3],
}

/// One table with box-drawing characters for each entry.
pub fn text(answer: &WordAnswer) -> String {
    let [translations] = &answer.translations;
    let tables = answer.search_result.iter().map(|entry| entry_table(entry, &translations.translations));
    tables.collect::<Vec<_>>().join("\n")
}

fn entry_table(entry: &Entry, translations: &[&str]) -> String {
    let columns = [
        Column { label: "Forms", cells: two_columns(main_forms(entry)) },
        Column { label: "Similar Words", cells: two_columns(similar_words(entry)) },
        Column { label: "Examples", cells: first(examples(entry)).map(padded) },
        Column { label: "Translations", cells: first(translations.iter().copied()).map(padded) },
    ];
    let line = "─".repeat(columns.iter().map(Column::width).sum::<usize>() + columns.len() - 1);
    let labels = columns.each_ref().map(|column| format!("{:^width$}", padded(column.label), width = column.width()));
    let rows = [0, 1, 2].map(|row| {
        let cells = columns.each_ref().map(|column| format!("{:width$}", column.cells[row], width = column.width()));
        format!("│{}│\n", cells.join("│"))
    });
    format!("┌{line}┐\n│{}│\n├{line}┤\n{}└{line}┘\n", labels.join("│"), rows.concat())
}

impl Column {
    fn width(&self) -> usize {
        let widest_cell = self.cells.iter().map(|cell| cell.chars().count()).max().unwrap_or_default();
        widest_cell.max(padded(self.label).len())
    }
}

fn main_forms(entry: &Entry) -> Pairs<'_> {
    let has_class = |name| entry.word_classes.iter().any(|class| class.as_deref() == Some(name));
    let form = |code| entry.word_forms.iter().find(|form| form.code == code).map_or("", |form| &form.value);

    let mut forms = Pairs::default();
    if has_class("noomen") {
        forms = NOUN_FORMS.map(|pair| pair.map(form));
    }
    if has_class("verb") {
        forms = VERB_FORMS.map(|pair| pair.map(form));
    }
    if has_class("muutumatu") {
        forms[0][0] = form("ID");
    }
    forms
}

fn similar_words(entry: &Entry) -> Pairs<'_> {
    let mut words = entry.similar_words.iter().map(String::as_str);
    array::from_fn(|_| first(&mut words))
}

/// The first example of each meaning, then the second of each, and so on.
fn examples(entry: &Entry) -> impl Iterator<Item = &str> {
    let most_examples = entry.meanings.iter().map(|meaning| meaning.examples.len()).max().unwrap_or_default();
    (0..most_examples)
        .flat_map(|position| entry.meanings.iter().filter_map(move |meaning| meaning.examples.get(position)))
        .map(String::as_str)
        .filter(|example| !example.is_empty())
}

fn first<'a, const N: usize>(mut texts: impl Iterator<Item = &'a str>) -> [&'a str; N] {
    array::from_fn(|_| texts.next().unwrap_or_default())
}

fn two_columns(pairs: Pairs) -> [String; 3] {
    let width = pairs.iter().map(|[left, _]| left.chars().count()).max().unwrap_or_default();
    pairs.map(|[left, right]| padded(format!("{left:width$}  {right}")))
}

fn padded(text: impl AsRef<str>) -> String {
    format!(" {} ", text.as_ref())
}
