use std::sync::Arc;

use indexmap::IndexSet;
use percent_encoding::percent_decode_str;
use reqwest::Url;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    ErrorData, Implementation, ListResourceTemplatesResult, ListResourcesResult, PaginatedRequestParams, PromptMessage,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, ResourceTemplate,
    Role, ServerCapabilities, ServerConfig,
};
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{RoleServer, ServerHandler, prompt, prompt_handler, prompt_router, tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::dictionary::{Dictionary, LookupError};
use crate::etymology::Etymology;
use crate::model::{Entry, WordForm};

const GRAMMAR_CASES_URI: &str = "estonian://grammar/cases";
const WORDS_URI: &str = "estonian://words/";
const MAX_REQUEST_BYTES: usize = 64 * 1024;

pub type Service = StreamableHttpService<Server, NeverSessionManager>;

#[derive(Clone)]
pub struct Server {
    dictionary: Arc<Dictionary>,
    etymology: Arc<Etymology>,
}

#[derive(Deserialize, JsonSchema)]
struct Word {
    /// The Estonian word
    word: String,
}

#[derive(Deserialize, JsonSchema)]
struct Text {
    /// An Estonian sentence or short text to analyse
    text: String,
}

/// Other websites and host names are refused, so that a web page cannot use a server on the reader's computer.
pub fn service(
    dictionary: Arc<Dictionary>,
    etymology: Arc<Etymology>,
    allowed_hosts: &[String],
    allowed_origins: &[String],
) -> Service {
    let server = Server { dictionary, etymology };
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_allowed_hosts(allowed_hosts)
        .with_allowed_origins(allowed_origins.iter().map(|origin| with_port(origin)))
        .enforce_origin_validation()
        .with_max_request_body_bytes(MAX_REQUEST_BYTES);
    StreamableHttpService::new(move || Ok(server.clone()), Arc::default(), config)
}

#[tool_router]
impl Server {
    #[tool(
        title = "Look Up Estonian Word",
        description = "Fetch the full Ekilex dictionary entry for an Estonian word: word class, all meanings, usage examples, synonyms, and similar words.",
        annotations(read_only_hint = true, open_world_hint = true, idempotent_hint = true)
    )]
    async fn lookup_word(&self, Parameters(Word { word }): Parameters<Word>) -> Result<String, String> {
        let entries = self.entries(&word, "dictionary entry").await?;
        to_json(&*entries)
    }

    #[tool(
        title = "Get Estonian Word Forms",
        description = "Get the complete declension or conjugation table for an Estonian word — all 14 grammatical cases for nouns/adjectives, or all verb forms.",
        annotations(read_only_hint = true, open_world_hint = true, idempotent_hint = true)
    )]
    async fn get_word_forms(&self, Parameters(Word { word }): Parameters<Word>) -> Result<String, String> {
        let entries = self.entries(&word, "forms").await?;
        to_json(&forms(&entries))
    }

    #[tool(
        title = "Find Estonian Synonyms",
        description = "Find synonyms and semantically related words for an Estonian word from the Ekilex synonym groups.",
        annotations(read_only_hint = true, open_world_hint = true, idempotent_hint = true)
    )]
    async fn find_synonyms(&self, Parameters(Word { word }): Parameters<Word>) -> Result<String, String> {
        let entries = self.entries(&word, "synonyms").await?;
        let meanings = entries.iter().flat_map(|entry| &entry.meanings);
        let synonyms: IndexSet<_> = meanings.flat_map(|meaning| &meaning.synonyms).collect();
        let similar_words: IndexSet<_> = entries.iter().flat_map(|entry| &entry.similar_words).collect();
        to_json(&json!({ "synonyms": synonyms, "similarWords": similar_words }))
    }

    #[tool(
        title = "Get Estonian Word Etymology",
        description = "Look up the origin of an Estonian word in the EKI etymological dictionary: its meaning, related words in other languages, and notes on its history.",
        annotations(read_only_hint = true, open_world_hint = true, idempotent_hint = true)
    )]
    async fn get_etymology(&self, Parameters(Word { word }): Parameters<Word>) -> Result<String, String> {
        let origins = self.etymology.lookup(&word).await.map_err(|error| error.to_string())?;
        if origins.is_empty() {
            return Err(nothing_found("etymology", &word));
        }
        to_json(&*origins)
    }

    async fn entries(&self, word: &str, wanted: &str) -> Result<Arc<Vec<Entry>>, String> {
        let entries = self.dictionary.lookup(word).await.map_err(|error| error.to_string())?;
        if entries.is_empty() { Err(nothing_found(wanted, word)) } else { Ok(entries) }
    }
}

#[prompt_router]
impl Server {
    #[prompt(
        title = "Explain Estonian Word",
        description = "Comprehensive explanation of an Estonian word: meaning, all grammatical forms, synonyms, and usage examples."
    )]
    async fn explain_word(&self, Parameters(Word { word }): Parameters<Word>) -> Vec<PromptMessage> {
        user_message(&format!(include_str!("mcp/explain_word.md"), word = word))
    }

    #[prompt(
        title = "Estonian Grammar Drill",
        description = "Full declension or conjugation table for an Estonian word with example sentences for each case."
    )]
    async fn grammar_drill(&self, Parameters(Word { word }): Parameters<Word>) -> Vec<PromptMessage> {
        user_message(&format!(include_str!("mcp/grammar_drill.md"), word = word))
    }

    #[prompt(
        title = "Vocabulary in Context",
        description = "Explain the key Estonian vocabulary in a sentence or short text, with forms and meanings."
    )]
    async fn vocabulary_in_context(&self, Parameters(Text { text }): Parameters<Text>) -> Vec<PromptMessage> {
        user_message(&format!(include_str!("mcp/vocabulary_in_context.md"), text = text))
    }
}

#[tool_handler]
#[prompt_handler]
#[allow(clippy::unused_async_trait_impl)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder().enable_tools().enable_prompts().enable_resources().build();
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("estonian-language", env!("CARGO_PKG_VERSION")))
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let grammar_cases = Resource::new(GRAMMAR_CASES_URI, "grammar_cases")
            .with_description("Reference: all 14 Estonian grammatical cases with questions and usage.")
            .with_mime_type("text/markdown");
        Ok(ListResourcesResult::with_all_items(vec![grammar_cases]))
    }

    async fn list_resource_templates(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        let word_entry = ResourceTemplate::new(format!("{WORDS_URI}{{word}}"), "word_entry")
            .with_description("Full Ekilex dictionary entry for an Estonian word as structured JSON.")
            .with_mime_type("application/json");
        let word_forms = ResourceTemplate::new(format!("{WORDS_URI}{{word}}/forms"), "word_forms")
            .with_description(
                "Declension or conjugation table for an Estonian word — all grammatical forms with morph codes.",
            )
            .with_mime_type("application/json");
        Ok(ListResourceTemplatesResult::with_all_items(vec![word_entry, word_forms]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let uri = request.uri;
        let (text, mime_type) = if uri == GRAMMAR_CASES_URI {
            (include_str!("mcp/grammar_cases.md").to_owned(), "text/markdown")
        } else if let Some(word) = uri.strip_prefix(WORDS_URI) {
            (self.word_resource(word).await?, "application/json")
        } else {
            return Err(ErrorData::resource_not_found(format!("Resource {uri} not found"), None));
        };
        let contents = ResourceContents::text(text, uri).with_mime_type(mime_type);
        Ok(ReadResourceResult::new(vec![contents]).into())
    }
}

impl Server {
    /// The path is `{word}` or `{word}/forms`, with the word in URL encoding.
    async fn word_resource(&self, path: &str) -> Result<String, ErrorData> {
        let (word, only_forms) = path.strip_suffix("/forms").map_or((path, false), |word| (word, true));
        let word = percent_decode_str(word).decode_utf8().map_err(|_| resource_error(&LookupError::InvalidWord))?;
        let entries = self.dictionary.lookup(&word).await.map_err(|error| resource_error(&error))?;
        let json = if only_forms { to_json(&forms(&entries)) } else { to_json(&*entries) };
        json.map_err(|error| ErrorData::internal_error(error, None))
    }
}

/// Without a port, `rmcp` would allow the website on every port.
fn with_port(origin: &str) -> String {
    let url = Url::parse(origin).ok();
    let parts = url.as_ref().and_then(|url| Some((url.scheme(), url.host_str()?, url.port_or_known_default()?)));
    parts.map_or_else(|| origin.to_owned(), |(scheme, host, port)| format!("{scheme}://{host}:{port}"))
}

fn forms(entries: &[Entry]) -> Vec<&WordForm> {
    entries.iter().flat_map(|entry| &entry.word_forms).collect()
}

fn to_json(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

fn nothing_found(wanted: &str, word: &str) -> String {
    format!("No {wanted} found for \"{word}\".")
}

fn user_message(text: &str) -> Vec<PromptMessage> {
    vec![PromptMessage::new_text(Role::User, text.trim_end())]
}

fn resource_error(error: &LookupError) -> ErrorData {
    let message = error.to_string();
    match error {
        LookupError::InvalidWord | LookupError::NoTranslation(_) => ErrorData::invalid_params(message, None),
        LookupError::Unavailable | LookupError::Timeout => ErrorData::internal_error(message, None),
    }
}
