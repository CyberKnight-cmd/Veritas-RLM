//! `sub_llm_batch`: parallel extraction over locked page_id handles (FR-RT-2, FR-RT-3).
use crate::answer::Conflict;
use crate::deadline::within;
use crate::llm::{ChatRequest, LlmClient, Message};
use crate::prompts;
use engine::{lexical::doc_of, Hit, PageId, PageStore};
use futures::future::join_all;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::time::Instant;

pub const MAX_TASKS: usize = 4;
pub const MAX_PAGES: usize = 3;
/// 3 facts x 150 chars ≈ 150 tokens of JSON; the cap leaves headroom so the JSON never truncates.
const MAX_TOKENS: u32 = 220;
const MAX_FACTS: usize = 3;
const FACT_CHARS: usize = 150;
const CONTRA_TOKENS: u32 = 300;

#[derive(Debug, Clone)]
pub struct SubTask {
    pub instruction: String,
    pub page_ids: Vec<PageId>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Extracted {
    pub text: String,
    pub page_id: PageId,
}

fn schema(name: &str, items: Value, key: &str, max_items: usize) -> Value {
    json!({"type": "json_schema", "json_schema": {"name": name, "schema": {
        "type": "object", "required": [key],
        "properties": {key: {"type": "array", "items": items, "maxItems": max_items}}}}})
}

async fn run_task(llm: &LlmClient, store: &PageStore, t: &SubTask, system: &str, format: Value, max_tokens: u32) -> Option<Value> {
    let pages: Vec<_> = t.page_ids.iter().filter_map(|id| store.get(id)).collect();
    let user = format!("Instruction: {}\n\n{}", t.instruction, prompts::render_pages(&pages, &t.instruction));
    let req = ChatRequest { messages: vec![Message::system(system), Message::user(user)], tools: None, response_format: Some(format), max_tokens };
    let r = llm.chat(&req).await.ok()?;
    serde_json::from_str(&r.content?).ok()
}

/// ≤ 4 tasks × ≤ 3 pages, run concurrently; facts citing pages outside their task are dropped;
/// tasks still running at `until` contribute nothing.
pub async fn sub_llm_batch(llm: &LlmClient, store: &PageStore, mut tasks: Vec<SubTask>, until: Instant) -> Vec<Extracted> {
    tasks.truncate(MAX_TASKS);
    for t in &mut tasks {
        t.page_ids.truncate(MAX_PAGES);
    }
    let runs = tasks.iter().map(|t| async move {
        // No verbatim quote here: MiniCheck checks each final claim against its page, and quotes doubled the output.
        let item = json!({"type": "object", "required": ["text", "page_id"], "properties": {
            "text": {"type": "string", "maxLength": FACT_CHARS}, "page_id": {"type": "string", "enum": t.page_ids}}});
        let v = within(until, run_task(llm, store, t, prompts::SUBTASK, schema("facts", item, "facts", MAX_FACTS), MAX_TOKENS)).await.flatten()?;
        let facts: Vec<Extracted> = serde_json::from_value(v["facts"].clone()).ok()?;
        Some(facts.into_iter().filter(|f| t.page_ids.contains(&f.page_id)).collect::<Vec<_>>())
    });
    join_all(runs).await.into_iter().flatten().flatten().collect()
}

/// Cross-document diff over one task; conflicts must cite pages shown to the model.
pub async fn run_contradiction(llm: &LlmClient, store: &PageStore, mut t: SubTask, until: Instant) -> Vec<Conflict> {
    t.page_ids.truncate(MAX_PAGES);
    let item = json!({"type": "object", "required": ["claim_a", "page_a", "claim_b", "page_b", "conflict_type"], "properties": {
        "claim_a": {"type": "string"}, "page_a": {"type": "string", "enum": t.page_ids},
        "claim_b": {"type": "string"}, "page_b": {"type": "string", "enum": t.page_ids},
        "conflict_type": {"enum": ["value_mismatch", "date_mismatch", "rule_conflict", "exception_conflict"]}}});
    let Some(v) = within(until, run_task(llm, store, &t, prompts::CONTRADICTION, schema("conflicts", item, "conflicts", 2), CONTRA_TOKENS)).await.flatten() else {
        return Vec::new();
    };
    let all: Vec<Conflict> = serde_json::from_value(v["conflicts"].clone()).unwrap_or_default();
    all.into_iter().filter(|c| t.page_ids.contains(&c.page_a) && t.page_ids.contains(&c.page_b) && c.page_a != c.page_b).collect()
}

/// Top 8 hits as 4 tasks of 2 pages.
pub fn default_plan(hits: &[Hit], question: &str) -> Vec<SubTask> {
    let ids: Vec<PageId> = hits.iter().take(8).map(|h| h.page_id.clone()).collect();
    ids.chunks(2)
        .map(|c| SubTask { instruction: format!("Extract every fact that helps answer: {question}"), page_ids: c.to_vec() })
        .collect()
}

/// Best page from each of the top 3 documents, if the hits span ≥ 2 documents.
pub fn contradiction_task(hits: &[Hit], question: &str) -> Option<SubTask> {
    let mut docs: Vec<&str> = Vec::new();
    let mut ids = Vec::new();
    for h in hits {
        let d = doc_of(&h.page_id);
        if !docs.contains(&d) && docs.len() < 3 {
            docs.push(d);
            ids.push(h.page_id.clone());
        }
    }
    (docs.len() >= 2).then(|| SubTask { instruction: format!("Do these documents disagree about: {question}"), page_ids: ids })
}
