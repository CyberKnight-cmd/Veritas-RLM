//! Thin wrapper over async-openai's raw-JSON ("byot") chat API, pointed at llama-server.
use anyhow::{anyhow, Result};
use async_openai::{config::OpenAIConfig, Client};
use futures::stream::{BoxStream, StreamExt};
use serde_json::{json, Value};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone)]
pub struct Message {
    pub role: String,
    pub content: String,
    pub tool_call_id: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

impl Message {
    fn new(role: &str, content: impl Into<String>) -> Message {
        Message { role: role.into(), content: content.into(), tool_call_id: None, tool_calls: Vec::new() }
    }
    pub fn system(c: impl Into<String>) -> Message {
        Self::new("system", c)
    }
    pub fn user(c: impl Into<String>) -> Message {
        Self::new("user", c)
    }
    pub fn assistant_tools(calls: Vec<ToolCall>) -> Message {
        Message { tool_calls: calls, ..Self::new("assistant", "") }
    }
    pub fn tool(id: &str, c: impl Into<String>) -> Message {
        Message { tool_call_id: Some(id.into()), ..Self::new("tool", c) }
    }

    fn to_json(&self) -> Value {
        let mut m = json!({"role": self.role, "content": self.content});
        if let Some(id) = &self.tool_call_id {
            m["tool_call_id"] = json!(id);
        }
        if !self.tool_calls.is_empty() {
            m["tool_calls"] = self
                .tool_calls
                .iter()
                .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.arguments.to_string()}}))
                .collect();
        }
        m
    }
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub messages: Vec<Message>,
    pub tools: Option<Vec<Value>>,
    pub response_format: Option<Value>,
    pub max_tokens: u32,
}

impl ChatRequest {
    fn to_json(&self, stream: bool) -> Value {
        let mut r = json!({
            "model": "local",
            "messages": self.messages.iter().map(Message::to_json).collect::<Vec<_>>(),
            "max_tokens": self.max_tokens,
            "temperature": 0,
            "stream": stream,
        });
        if let Some(t) = &self.tools {
            r["tools"] = json!(t);
        }
        if let Some(f) = &self.response_format {
            r["response_format"] = f.clone();
        }
        r
    }
}

#[derive(Debug, Clone)]
pub struct ChatResponse {
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    pub completion_tokens: u32,
}

#[derive(Clone)]
pub struct LlmClient {
    client: Client<OpenAIConfig>,
}

impl LlmClient {
    /// `base_url` is the server root, e.g. `http://127.0.0.1:8080`.
    pub fn new(base_url: &str) -> LlmClient {
        let cfg = OpenAIConfig::new().with_api_base(format!("{}/v1", base_url.trim_end_matches('/'))).with_api_key("none");
        LlmClient { client: Client::with_config(cfg) }
    }

    pub async fn chat(&self, req: &ChatRequest) -> Result<ChatResponse> {
        let v: Value = self.client.chat().create_byot(req.to_json(false)).await?;
        let msg = &v["choices"][0]["message"];
        let tool_calls = msg["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| {
                let args = c["function"]["arguments"].as_str().unwrap_or("{}");
                ToolCall {
                    id: c["id"].as_str().unwrap_or_default().into(),
                    name: c["function"]["name"].as_str().unwrap_or_default().into(),
                    // Unparseable arguments become Null so the caller can treat the call as invalid.
                    arguments: serde_json::from_str(args).unwrap_or(Value::Null),
                }
            })
            .collect();
        Ok(ChatResponse {
            content: msg["content"].as_str().map(str::to_string),
            tool_calls,
            completion_tokens: v["usage"]["completion_tokens"].as_u64().unwrap_or(0) as u32,
        })
    }

    /// Content deltas; dropping the stream cancels the request.
    pub async fn chat_stream(&self, req: &ChatRequest) -> Result<BoxStream<'static, Result<String>>> {
        let s = self.client.chat().create_stream_byot::<Value, Value>(req.to_json(true)).await?;
        Ok(s.filter_map(|r| async move {
            match r {
                Ok(v) => v["choices"][0]["delta"]["content"].as_str().filter(|s| !s.is_empty()).map(|s| Ok(s.to_string())),
                Err(e) => Some(Err(anyhow!(e))),
            }
        })
        .boxed())
    }

    /// One short generation, timed, to size synthesis `max_tokens` (RT-R8).
    pub async fn measure_decode_tok_s(&self) -> Result<f32> {
        let req = ChatRequest { messages: vec![Message::user("Count from 1 to 40.")], tools: None, response_format: None, max_tokens: 64 };
        let t = Instant::now();
        let r = self.chat(&req).await?;
        Ok(r.completion_tokens as f32 / t.elapsed().as_secs_f32().max(1e-3))
    }
}
