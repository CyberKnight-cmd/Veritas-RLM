//! `sub_llm_batch`: parallel extraction over locked page_id handles (FR-RT-2, FR-RT-3).
//! Contradictions are not found here: they come from the ledger (`Engine::ledger_conflicts`).
use crate::deadline::within;
use crate::llm::{ChatRequest, LlmClient, Message};
use crate::prompts;
use engine::{Hit, PageId, PageStore};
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

/// Top 12 hits as 4 tasks of 3 pages (the v1 eval found gold pages at ranks 8–16).
pub fn default_plan(hits: &[Hit], question: &str) -> Vec<SubTask> {
    let ids: Vec<PageId> = hits.iter().take(MAX_TASKS * MAX_PAGES).map(|h| h.page_id.clone()).collect();
    ids.chunks(MAX_PAGES)
        .map(|c| SubTask { instruction: format!("Extract every fact that helps answer: {question}"), page_ids: c.to_vec() })
        .collect()
}

/// Pages to read: at most `ledger_max` ledger pages interleaved with the search hits, deduplicated.
pub fn reading_order(ledger_pages: &[PageId], hits: &[Hit], ledger_max: usize) -> Vec<Hit> {
    let ledger = ledger_pages.iter().take(ledger_max).map(|id| Hit {
        doc_id: engine::lexical::doc_of(id).to_string(),
        page_id: id.clone(),
        snippet: String::new(),
        score: 0.0,
        source: engine::HitSource::Lexical,
    });
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut sources: [Box<dyn Iterator<Item = Hit>>; 2] = [Box::new(ledger), Box::new(hits.iter().cloned())];
    let mut live = [true, true];
    while live.iter().any(|&x| x) {
        for (i, src) in sources.iter_mut().enumerate() {
            // A duplicate does not use up this source's turn.
            match src.find(|h| !seen.contains(&h.page_id)) {
                Some(h) => {
                    seen.insert(h.page_id.clone());
                    out.push(h);
                }
                None => live[i] = false,
            }
        }
    }
    out
}
