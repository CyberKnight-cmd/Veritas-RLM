//! Scripted llama-server stand-in built on wiremock: replies are served in order.
#![allow(dead_code)]
use serde_json::{json, Value};
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub fn content(text: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
    }))
}

pub fn tool_call(name: &str, args: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "choices": [{"index": 0, "finish_reason": "tool_calls", "message": {"role": "assistant", "content": null,
            "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": name, "arguments": args.to_string()}}]}}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
    }))
}

pub fn stream(deltas: &[&str]) -> ResponseTemplate {
    let mut body = String::new();
    for d in deltas {
        let chunk = json!({"choices": [{"index": 0, "delta": {"content": d}, "finish_reason": null}]});
        body.push_str(&format!("data: {chunk}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    ResponseTemplate::new(200).insert_header("content-type", "text/event-stream").set_body_string(body)
}

pub fn delayed(r: ResponseTemplate, d: Duration) -> ResponseTemplate {
    r.set_delay(d)
}

/// Each reply is served once, in order.
pub async fn mock_llm(replies: Vec<ResponseTemplate>) -> MockServer {
    let server = MockServer::start().await;
    for r in replies {
        Mock::given(method("POST")).and(path("/v1/chat/completions")).respond_with(r).up_to_n_times(1).mount(&server).await;
    }
    server
}

pub async fn bodies(server: &MockServer) -> Vec<Value> {
    server.received_requests().await.unwrap_or_default().iter().map(|r| r.body_json().unwrap()).collect()
}

pub fn fixture_store() -> (tempfile::TempDir, engine::PageStore) {
    let p = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../contracts/fixtures/pages.jsonl"));
    let pages: Vec<engine::Page> = engine::load_jsonl(p).unwrap();
    let d = tempfile::tempdir().unwrap();
    engine::PageStore::build(&pages, d.path()).unwrap();
    let s = engine::PageStore::open(d.path()).unwrap();
    (d, s)
}

pub fn hit(page_id: &str) -> engine::Hit {
    engine::Hit {
        page_id: page_id.into(),
        doc_id: engine::lexical::doc_of(page_id).into(),
        snippet: String::new(),
        score: 1.0,
        source: engine::HitSource::Both,
    }
}

/// `ordered` replies are served once each, first; then any non-streaming request gets `json_default`
/// and any streaming request gets `stream_reply`.
pub async fn mock_script(ordered: Vec<ResponseTemplate>, json_default: ResponseTemplate, stream_reply: ResponseTemplate) -> MockServer {
    use wiremock::matchers::body_partial_json;
    let server = MockServer::start().await;
    for r in ordered {
        Mock::given(method("POST")).and(path("/v1/chat/completions")).and(body_partial_json(json!({"stream": false})))
            .respond_with(r).up_to_n_times(1).with_priority(1).mount(&server).await;
    }
    Mock::given(method("POST")).and(body_partial_json(json!({"stream": true}))).respond_with(stream_reply).with_priority(2).mount(&server).await;
    Mock::given(method("POST")).and(body_partial_json(json!({"stream": false}))).respond_with(json_default).with_priority(3).mount(&server).await;
    server
}

pub fn fixture_engine() -> std::sync::Arc<engine::Engine> {
    use std::sync::{Arc, OnceLock};
    static E: OnceLock<(tempfile::TempDir, Arc<engine::Engine>)> = OnceLock::new();
    E.get_or_init(|| {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        std::env::set_var("VERITAS_EMBED_CACHE", root.join("models/fastembed"));
        let d = tempfile::tempdir().unwrap();
        let fx = root.join("contracts/fixtures");
        engine::Engine::build(&fx.join("pages.jsonl"), Some(&fx.join("facts.jsonl")), d.path()).unwrap();
        let e = Arc::new(engine::Engine::open(d.path()).unwrap());
        (d, e)
    })
    .1
    .clone()
}
