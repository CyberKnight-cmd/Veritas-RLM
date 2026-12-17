//! Root-model tools (ARCHITECTURE.md §4) and dispatch of the engine-backed ones.
use crate::answer::TraceEntry;
use crate::llm::ToolCall;
use anyhow::{anyhow, Result};
use engine::{Engine, Hit, PageId};
use serde_json::{json, Value};
use std::time::Instant;

const MAX_HITS: usize = 20;
const MAX_SCAN: usize = 30;
const MAX_FACTS: usize = 30;

fn tool(name: &str, desc: &str, params: Value) -> Value {
    json!({"type": "function", "function": {"name": name, "description": desc, "parameters": params}})
}

pub fn tool_schemas() -> Vec<Value> {
    let strs = json!({"type": "array", "items": {"type": "string"}});
    vec![
        tool("hybrid_search", "Keyword + semantic search over all pages. Returns page_ids with snippets.", json!({
            "type": "object", "required": ["query"],
            "properties": {"query": {"type": "string"}, "top_k": {"type": "integer"}, "per_doc_cap": {"type": "integer"}}})),
        tool("lexical_scan", "Exact search: terms (numbers, clause ids, phrases) and/or a regex, optionally limited to doc_ids.", json!({
            "type": "object",
            "properties": {"terms": strs, "regex": {"type": "string"}, "doc_filter": strs}})),
        tool("facts_lookup", "Look up extracted ledger facts by entity and/or metric.", json!({
            "type": "object",
            "properties": {"entity": {"type": "string"}, "metric": {"type": "string"}, "doc_filter": strs}})),
        tool("sub_llm_batch", "Read pages and extract facts. At most 4 tasks of at most 3 page_ids each.", json!({
            "type": "object", "required": ["tasks"],
            "properties": {"tasks": {"type": "array", "items": {"type": "object", "required": ["instruction", "page_ids"],
                "properties": {"instruction": {"type": "string"}, "page_ids": strs}}}}})),
        tool("answer", "Stop searching and write the answer.", json!({"type": "object", "properties": {}})),
    ]
}

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
}

fn hits_text(hits: &[Hit]) -> String {
    hits.iter().map(|h| format!("{} | {}\n", h.page_id, h.snippet.replace('\n', " "))).collect()
}

/// Runs an engine tool. Returns (text for the model, trace entry, page_ids hit).
pub fn dispatch(engine: &Engine, call: &ToolCall) -> Result<(String, TraceEntry, Vec<PageId>)> {
    let t = Instant::now();
    let a = &call.arguments;
    let cap = |k: &str, d: usize, max: usize| a[k].as_u64().map_or(d, |n| (n as usize).clamp(1, max));
    let (text, ids, n) = match call.name.as_str() {
        "hybrid_search" => {
            let q = a["query"].as_str().filter(|q| !q.trim().is_empty()).ok_or_else(|| anyhow!("hybrid_search needs query"))?;
            let hits = engine.hybrid_search(q, cap("top_k", MAX_HITS, MAX_HITS), cap("per_doc_cap", 4, MAX_HITS))?;
            let ids = hits.iter().map(|h| h.page_id.clone()).collect();
            (hits_text(&hits), ids, hits.len())
        }
        "lexical_scan" => {
            let terms = strings(&a["terms"]).unwrap_or_default();
            let terms: Vec<&str> = terms.iter().map(String::as_str).collect();
            let docs = strings(&a["doc_filter"]);
            let hits = engine.lexical_scan(&terms, a["regex"].as_str(), docs.as_deref(), MAX_SCAN)?;
            let ids = hits.iter().map(|h| h.page_id.clone()).collect();
            (hits_text(&hits), ids, hits.len())
        }
        "facts_lookup" => {
            let docs = strings(&a["doc_filter"]);
            let facts = engine.facts_lookup(a["entity"].as_str(), a["metric"].as_str(), docs.as_deref(), MAX_FACTS)?;
            let text = facts
                .iter()
                .map(|f| format!("{} | {} | {} | {} | {}\n", f.page_id, f.entity, f.metric, f.value, f.period.as_deref().unwrap_or("")))
                .collect();
            let ids = facts.iter().map(|f| f.page_id.clone()).collect();
            (text, ids, facts.len())
        }
        other => return Err(anyhow!("unknown tool {other}")),
    };
    let entry = TraceEntry { tool: call.name.clone(), args: a.clone(), elapsed_ms: t.elapsed().as_millis() as u64, result_count: n };
    Ok((if text.is_empty() { "no results".into() } else { text }, entry, ids))
}
