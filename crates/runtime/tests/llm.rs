mod support;
use futures::StreamExt;
use runtime::llm::{ChatRequest, LlmClient, Message};
use serde_json::json;
use support::*;

fn req() -> ChatRequest {
    ChatRequest { messages: vec![Message::user("hi")], tools: None, response_format: None, max_tokens: 16 }
}

#[tokio::test]
async fn parses_tool_calls() {
    let s = mock_llm(vec![tool_call("hybrid_search", json!({"query": "x"}))]).await;
    let r = LlmClient::new(&s.uri()).chat(&req()).await.unwrap();
    assert_eq!(r.tool_calls[0].name, "hybrid_search");
    assert_eq!(r.tool_calls[0].arguments["query"], "x");
}

#[tokio::test]
async fn streams_deltas() {
    let s = mock_llm(vec![stream(&["a", "b", "c"])]).await;
    let st = LlmClient::new(&s.uri()).chat_stream(&req()).await.unwrap();
    let out: Vec<String> = st.map(|r| r.unwrap()).collect().await;
    assert_eq!(out.concat(), "abc");
}

#[tokio::test]
async fn sends_temperature_zero() {
    let s = mock_llm(vec![content("ok")]).await;
    LlmClient::new(&s.uri()).chat(&req()).await.unwrap();
    assert_eq!(bodies(&s).await[0]["temperature"], 0);
}

#[tokio::test]
async fn http_500_is_err() {
    let s = mock_llm(vec![wiremock::ResponseTemplate::new(500)]).await;
    assert!(LlmClient::new(&s.uri()).chat(&req()).await.is_err());
}
