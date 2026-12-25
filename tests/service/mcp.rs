use axum_client_ip::ClientIpSource;
use reqwest::{Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use wiremock::matchers::{any, path};
use wiremock::{Mock, ResponseTemplate};

use crate::setup::{Api, MCP_ORIGIN, Setup, json_body, recorded};

const TOOLS: [&str; 4] = ["lookup_word", "get_word_forms", "find_synonyms", "get_etymology"];

#[tokio::test]
async fn an_older_client_starts_without_a_session() {
    let mcp = Mcp::start(&Setup::new().await).await;
    let client = json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } });

    let response = mcp.request("initialize", &client).send().await.unwrap();

    assert!(!response.headers().contains_key("mcp-session-id"));
    let result = &json_body(response).await["result"];
    assert_eq!(result["protocolVersion"], "2025-06-18");
    assert_eq!(result["serverInfo"]["name"], "estonian-language");
    assert_eq!(result["capabilities"], json!({ "tools": {}, "prompts": {}, "resources": {} }));
}

#[tokio::test]
async fn a_client_of_the_newest_version_can_call_a_tool() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    let mcp = Mcp::start(&setup).await;
    let params = json!({
        "name": "lookup_word",
        "arguments": { "word": "aitäh" },
        "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
            "io.modelcontextprotocol/clientCapabilities": {},
        },
    });

    let request = mcp.request("tools/call", &params).header("mcp-protocol-version", "2026-07-28");
    let response = request.header("mcp-method", "tools/call").header("mcp-name", "lookup_word").send().await.unwrap();

    assert_eq!(content(&json_body(response).await["result"]), expected_entries());
}

#[tokio::test]
async fn every_tool_only_reads_and_needs_a_word() {
    let mcp = Mcp::start(&Setup::new().await).await;

    let result = mcp.ask("tools/list", json!({})).await;

    assert_eq!(names(&result["tools"]), sorted(&TOOLS));
    for tool in result["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["required"], json!(["word"]), "{tool}");
        assert_eq!(tool["annotations"]["readOnlyHint"], true, "{tool}");
        assert!(tool["title"].is_string() && tool["description"].is_string(), "{tool}");
    }
}

#[tokio::test]
async fn the_tools_return_parts_of_the_dictionary_entries() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    let mcp = Mcp::start(&setup).await;
    let entries = expected_entries();
    let forms: Vec<_> =
        entries.as_array().unwrap().iter().flat_map(|entry| entry["wordForms"].as_array().unwrap()).collect();

    assert_eq!(content(&mcp.call("lookup_word", "aitäh").await), entries);
    assert_eq!(content(&mcp.call("get_word_forms", "aitäh").await), json!(forms));
    assert_eq!(
        content(&mcp.call("find_synonyms", "aitäh").await),
        json!({
            "synonyms": ["aitüma", "aituma", "tänan", "tänud", "tänu", "tänusõnad"],
            "similarWords": ["aitüma", "tänusõnad"],
        })
    );
}

#[tokio::test]
async fn the_etymology_tool_returns_the_origins() {
    let setup = Setup::new().await;
    let page = ResponseTemplate::new(200).set_body_raw(include_str!("etymology.html"), "text/html");
    Mock::given(path("/ety")).respond_with(page).mount(&setup.ekilex).await;
    let mcp = Mcp::start(&setup).await;

    let origins = content(&mcp.call("get_etymology", "näidis").await);

    let over_http = mcp.api.get("/v2/etymology/n%C3%A4idis").await;
    assert_eq!(origins[0]["headword"], "näidis");
    assert_eq!(origins, json_body(over_http).await);
}

#[tokio::test]
async fn a_word_without_a_result_is_an_error_for_the_model() {
    let setup = Setup::new().await;
    setup.answer("/word/search/xqzz/eki", &json!({ "words": [] })).await;
    let page = r#"<P class="inf">P&auml;ring ei andnud tulemusi!</P>"#;
    Mock::given(path("/ety"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html"))
        .mount(&setup.ekilex)
        .await;
    let mcp = Mcp::start(&setup).await;

    for (tool, nothing) in TOOLS.into_iter().zip(["dictionary entry", "forms", "synonyms", "etymology"]) {
        let result = mcp.call(tool, "xqzz").await;

        assert_eq!(result["isError"], true, "{tool}");
        assert_eq!(text(&result), format!("No {nothing} found for \"xqzz\"."));
    }
}

#[tokio::test]
async fn a_failed_lookup_tells_the_model_the_reason() {
    let setup = Setup::new().await;
    Mock::given(any()).respond_with(ResponseTemplate::new(500)).mount(&setup.ekilex).await;
    let mcp = Mcp::start(&setup).await;

    for tool in TOOLS {
        for (word, reason) in
            [("maja", "The dictionary of EKI is not available"), ("ma*", "This word cannot be looked up")]
        {
            let result = mcp.call(tool, word).await;

            assert_eq!(result["isError"], true, "{tool} {word}");
            assert_eq!(text(&result), reason, "{tool} {word}");
        }
    }
}

#[tokio::test]
async fn the_resources_are_listed() {
    let mcp = Mcp::start(&Setup::new().await).await;

    let resources = &mcp.ask("resources/list", json!({})).await["resources"];
    let templates = &mcp.ask("resources/templates/list", json!({})).await["resourceTemplates"];

    assert_eq!(names(resources), ["grammar_cases"]);
    assert_eq!(resources[0]["uri"], "estonian://grammar/cases");
    assert_eq!(names(templates), ["word_entry", "word_forms"]);
    assert_eq!(templates[0]["uriTemplate"], "estonian://words/{word}");
    assert_eq!(templates[1]["uriTemplate"], "estonian://words/{word}/forms");
}

#[tokio::test]
async fn the_resources_can_be_read() {
    let setup = Setup::new().await;
    setup.recorded_word("aitah").await;
    let mcp = Mcp::start(&setup).await;

    let cases = mcp.read("estonian://grammar/cases").await["result"]["contents"][0].clone();
    assert_eq!(cases["mimeType"], "text/markdown");
    assert!(cases["text"].as_str().unwrap().contains("| 14 | Kaasaütlev | Comitative |"));

    for word in ["ait%C3%A4h", "aitäh"] {
        let uri = format!("estonian://words/{word}");
        let entry = mcp.read(&uri).await["result"]["contents"][0].clone();
        assert_eq!(entry["uri"], uri);
        assert_eq!(entry["mimeType"], "application/json");
        assert_eq!(parsed(&entry["text"]), expected_entries());

        let forms = mcp.read(&format!("{uri}/forms")).await["result"]["contents"][0].clone();
        assert_eq!(parsed(&forms["text"]), content(&mcp.call("get_word_forms", "aitäh").await));
    }
}

#[tokio::test]
async fn a_resource_that_cannot_be_read_is_an_error() {
    let setup = Setup::new().await;
    Mock::given(any()).respond_with(ResponseTemplate::new(500)).mount(&setup.ekilex).await;
    let mcp = Mcp::start(&setup).await;

    for (uri, code) in [
        ("estonian://nothing", -32002),
        ("estonian://words/ma*", -32602),
        ("estonian://words/a/b", -32602),
        ("estonian://words/%FF", -32602),
        ("estonian://words/maja", -32603),
    ] {
        assert_eq!(mcp.read(uri).await["error"]["code"], code, "{uri}");
    }
}

#[tokio::test]
async fn the_prompts_contain_the_argument() {
    let mcp = Mcp::start(&Setup::new().await).await;

    let prompts = mcp.ask("prompts/list", json!({})).await;

    assert_eq!(names(&prompts["prompts"]), ["explain_word", "grammar_drill", "vocabulary_in_context"]);
    for (prompt, argument, expected) in [
        ("explain_word", "word", "3. Call find_synonyms(\"aitäh\") to find related words."),
        ("grammar_drill", "word", "1. Call get_word_forms(\"aitäh\") to retrieve all grammatical forms."),
        ("vocabulary_in_context", "text", "Analyse the vocabulary in this Estonian text: \"aitäh\""),
    ] {
        let result = mcp.ask("prompts/get", json!({ "name": prompt, "arguments": { argument: "aitäh" } })).await;

        let message = &result["messages"][0];
        let text = message["content"]["text"].as_str().unwrap();
        assert_eq!(message["role"], "user");
        assert!(text.contains(expected), "{text}");
        assert_eq!(text, text.trim_end());
    }
}

#[tokio::test]
async fn only_post_is_allowed() {
    let mcp = Mcp::start(&Setup::new().await).await;

    for (method, path) in [(Method::GET, "/mcp"), (Method::DELETE, "/mcp"), (Method::GET, "/mcp/")] {
        let response = mcp.api.request(method, path).send().await.unwrap();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(response.headers()["allow"], "POST");
    }
}

#[tokio::test]
async fn unknown_websites_and_host_names_are_refused() {
    let mcp = Mcp::start(&Setup::new().await).await;

    for (header, value, status) in [
        ("origin", MCP_ORIGIN, StatusCode::OK),
        ("origin", "https://other.example", StatusCode::FORBIDDEN),
        ("origin", "https://mcp.example:8443", StatusCode::FORBIDDEN),
        ("host", "127.0.0.1", StatusCode::OK),
        ("host", "other.example", StatusCode::FORBIDDEN),
    ] {
        let response = mcp.request("tools/list", &json!({})).header(header, value).send().await.unwrap();

        assert_eq!(response.status(), status, "{header}: {value}");
    }
}

#[tokio::test]
async fn an_empty_list_of_websites_refuses_every_website() {
    let setup = Setup::new().await;
    let mcp = Mcp { api: Api::start_with_mcp_origins(&setup, ClientIpSource::ConnectInfo, &[]).await };

    let from_website = mcp.request("ping", &json!({})).header("origin", MCP_ORIGIN).send().await.unwrap();
    let from_program = mcp.request("ping", &json!({})).send().await.unwrap();

    assert_eq!(from_website.status(), StatusCode::FORBIDDEN);
    assert_eq!(from_program.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_very_long_request_is_refused() {
    let mcp = Mcp::start(&Setup::new().await).await;
    let params = json!({ "name": "lookup_word", "arguments": { "word": "a".repeat(100_000) } });

    let response = mcp.request("tools/call", &params).send().await.unwrap();

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn mcp_requests_count_for_the_limit() {
    let mcp = Mcp::start(&Setup::new().await).await;

    for _ in 0..60 {
        assert_eq!(mcp.request("ping", &json!({})).send().await.unwrap().status(), StatusCode::OK);
    }

    assert_eq!(mcp.request("ping", &json!({})).send().await.unwrap().status(), StatusCode::TOO_MANY_REQUESTS);
}

fn expected_entries() -> Value {
    serde_json::from_str(&recorded("aitah", "expected.json")).unwrap()
}

fn names(items: &Value) -> Vec<&str> {
    let mut names: Vec<_> = items.as_array().unwrap().iter().map(|item| item["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    names
}

fn sorted<'a>(names: &[&'a str]) -> Vec<&'a str> {
    let mut names = names.to_vec();
    names.sort_unstable();
    names
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

fn content(result: &Value) -> Value {
    parsed(&result["content"][0]["text"])
}

fn parsed(text: &Value) -> Value {
    serde_json::from_str(text.as_str().unwrap()).unwrap()
}

struct Mcp {
    api: Api,
}

impl Mcp {
    async fn start(setup: &Setup) -> Self {
        Self { api: Api::start(setup, ClientIpSource::ConnectInfo).await }
    }

    fn request(&self, method: &str, params: &Value) -> RequestBuilder {
        let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let request = self.api.request(Method::POST, "/mcp").header("accept", "application/json, text/event-stream");
        request.header("content-type", "application/json").body(message.to_string())
    }

    async fn ask(&self, method: &str, params: Value) -> Value {
        json_body(self.request(method, &params).send().await.unwrap()).await["result"].clone()
    }

    async fn call(&self, tool: &str, word: &str) -> Value {
        self.ask("tools/call", json!({ "name": tool, "arguments": { "word": word } })).await
    }

    async fn read(&self, uri: &str) -> Value {
        json_body(self.request("resources/read", &json!({ "uri": uri })).send().await.unwrap()).await
    }
}
