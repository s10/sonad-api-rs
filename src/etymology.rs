use std::mem;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use moka::future::Cache;
use reqwest::Url;
use scraper::{ElementRef, Html, Selector};
use serde::Serialize;

use crate::dictionary::{LookupError, is_searchable};

const CACHE_TIME: Duration = Duration::from_hours(24);
const MAX_CACHED_WORDS: u64 = 1000;
const LONGEST_LABEL: usize = 5;
const UNCERTAIN: char = '?';
const NOTHING_FOUND: &str = "ei andnud tulemusi";
const NOTE_PARTS: [&str; 4] = ["kp_e_k", "e_x", "e_gl", "e_co"];

static ARTICLE: LazyLock<Selector> = LazyLock::new(|| selector(".tervikart"));
static PARAGRAPH: LazyLock<Selector> = LazyLock::new(|| selector("p"));
static HEADWORD: LazyLock<Selector> = LazyLock::new(|| selector(".e_m"));
static INFLECTION_FORM: LazyLock<Selector> = LazyLock::new(|| selector(".e_mv"));
static WORD_FORM: LazyLock<Selector> = LazyLock::new(|| selector(".e_m, .e_mv, .e_mx, .e_dx"));
static LINK: LazyLock<Selector> = LazyLock::new(|| selector("a"));

/// The etymological dictionary in the archive of EKI, which has only web pages.
pub struct Etymology {
    http: reqwest::Client,
    url: Url,
    cache: Cache<String, Arc<Vec<Origin>>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    headword: String,
    inflection_forms: Vec<String>,
    definitions: Vec<String>,
    cognates: Vec<Cognate>,
    etym_note: String,
    see_also: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Cognate {
    language: String,
    words: Vec<String>,
    meanings: Vec<String>,
    questionable: bool,
}

impl Etymology {
    pub fn new(url: Url, timeout: Duration) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder().timeout(timeout).build()?;
        let cache = Cache::builder().time_to_live(CACHE_TIME).max_capacity(MAX_CACHED_WORDS).build();
        Ok(Self { http, url, cache })
    }

    pub async fn lookup(&self, word: &str) -> Result<Arc<Vec<Origin>>, LookupError> {
        if !is_searchable(word) {
            return Err(LookupError::InvalidWord);
        }
        let origins = async { self.origins(word).await.map(Arc::new) };
        self.cache.try_get_with_by_ref(word, origins).await.map_err(|error| LookupError::clone(&error))
    }

    async fn origins(&self, word: &str) -> Result<Vec<Origin>, LookupError> {
        let page = self.page(word).await.map_err(|error| {
            tracing::warn!(word, %error, "no etymology page");
            if error.is_timeout() { LookupError::Timeout } else { LookupError::Unavailable }
        })?;
        origins(&page, word).ok_or_else(|| {
            tracing::warn!(word, "an etymology page has an unknown format");
            LookupError::Unavailable
        })
    }

    async fn page(&self, word: &str) -> Result<String, reqwest::Error> {
        let mut url = self.url.clone();
        url.query_pairs_mut().extend_pairs([("Q", word), ("F", "M"), ("C06", "et")]);
        self.http.get(url).send().await?.error_for_status()?.text().await
    }
}

/// The articles about this word. The archive also returns articles about similar words.
fn origins(page: &str, word: &str) -> Option<Vec<Origin>> {
    let page = Html::parse_document(page);
    let articles: Vec<_> = page.select(&ARTICLE).filter_map(|article| article.select(&PARAGRAPH).next()).collect();
    if articles.is_empty() && !page.root_element().text().any(|text| text.contains(NOTHING_FOUND)) {
        return None;
    }
    let word = word.to_lowercase();
    let is_about_word =
        |article: &ElementRef| article.select(&WORD_FORM).any(|form| text_of(form).to_lowercase() == word);
    Some(articles.into_iter().filter(is_about_word).map(origin).collect())
}

fn origin(paragraph: ElementRef) -> Origin {
    let mut definitions = Vec::new();
    let mut cognates: Vec<Cognate> = Vec::new();
    let mut note = String::new();
    let mut see_also = Vec::new();
    let mut is_uncertain = false;

    for node in paragraph.children() {
        if let Some(text) = node.value().as_text() {
            is_uncertain |= text.contains(UNCERTAIN);
            if !note.is_empty() {
                note.push_str(text);
            }
        }
        let Some(element) = ElementRef::wrap(node) else { continue };
        let class = element.attr("class").unwrap_or_default();
        let text: String = element.text().collect();

        if class.is_empty() {
            let is_line_end = element.value().name() == "br";
            is_uncertain = !is_line_end && (is_uncertain || text.contains(UNCERTAIN));
            continue;
        }
        let follows_uncertain = mem::take(&mut is_uncertain);
        if class.contains("e_m") {
            continue;
        }
        if class.contains("e_gl") && cognates.is_empty() {
            definitions.push(trimmed(&text));
        } else if !note.is_empty() && NOTE_PARTS.iter().any(|part| class.contains(part)) {
            note.push_str(&text);
        } else if class.contains("kp_e_k") {
            cognates.push(Cognate {
                questionable: follows_uncertain,
                language: trimmed(&text),
                words: Vec::new(),
                meanings: Vec::new(),
            });
        } else if class.contains("e_x") {
            if let Some(cognate) = cognates.last_mut() {
                cognate.words.push(trimmed(&text));
            }
        } else if class.contains("e_gl") {
            if let Some(cognate) = cognates.last_mut() {
                cognate.meanings.push(trimmed(&text));
            }
        } else if class.contains("e_co") && text.trim().chars().count() > LONGEST_LABEL {
            note = text;
        } else if class.contains("cvt") && class.contains("lingike") && !class.contains("cvt_e_cvtl") {
            see_also.extend(element.select(&LINK).next().map(text_of));
        }
    }

    let texts = |selector| paragraph.select(selector).map(text_of);
    Origin {
        headword: texts(&HEADWORD).next().unwrap_or_default(),
        inflection_forms: texts(&INFLECTION_FORM).collect(),
        definitions,
        cognates,
        etym_note: trimmed(&note),
        see_also,
    }
}

fn text_of(element: ElementRef) -> String {
    trimmed(&element.text().collect::<String>())
}

fn trimmed(text: &str) -> String {
    text.trim().to_owned()
}

fn selector(css: &'static str) -> Selector {
    Selector::parse(css).expect("the selector is valid")
}
