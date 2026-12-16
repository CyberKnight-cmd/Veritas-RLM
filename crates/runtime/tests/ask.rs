mod support;
use runtime::answer::Status;
use runtime::ask::{ask, Ctx, RuntimeCfg};
use runtime::events::Event;
use runtime::llm::LlmClient;
use serde_json::json;
use std::time::Duration;
use support::*;
use tokio::sync::mpsc;
use tokio::time::Instant;

fn facts_reply() -> wiremock::ResponseTemplate {
    content(&json!({"facts": [{"text": "FY2023 revenue ₹1,250 crore", "page_id": "acme-ar-2023:p3", "quote": "₹1,250 crore"}], "conflicts": []}).to_string())
}

fn synth_reply() -> wiremock::ResponseTemplate {
    stream(&["{\"text\": \"Acme FY2023 revenue was ₹1,250 crore.\", \"page_ids\": [\"acme-ar-2023:p3\"]}\n"])
}

fn ctx(url: &str) -> Ctx {
    Ctx { engine: fixture_engine(), llm: LlmClient::new(url), verifier: None, cfg: RuntimeCfg::default() }
}

async fn run(c: &Ctx, deadline: Duration) -> (runtime::answer::Answer, Vec<Event>) {
    let (tx, mut rx) = mpsc::channel(256);
    let a = ask(c, "What was Acme's FY2023 revenue?", deadline, tx).await;
    let mut ev = Vec::new();
    while let Ok(e) = rx.try_recv() {
        ev.push(e);
    }
    (a, ev)
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn happy_path_events_in_order() {
    let root1 = tool_call("hybrid_search", json!({"query": "Acme revenue FY2023"}));
    let root2 = tool_call("sub_llm_batch", json!({"tasks": [{"instruction": "Extract revenue", "page_ids": ["acme-ar-2023:p3"]}]}));
    let s = mock_script(vec![root1, root2], facts_reply(), synth_reply()).await;
    let (a, ev) = run(&ctx(&s.uri()), Duration::from_secs(20)).await;
    let names: Vec<&str> = ev.iter().map(Event::name).collect();
    assert_eq!(names.first(), Some(&"started"));
    assert_eq!(names.last(), Some(&"done"));
    let pos = |n: &str| names.iter().position(|x| *x == n).unwrap_or_else(|| panic!("no {n} in {names:?}"));
    assert!(pos("tool") < pos("hits") && pos("hits") < pos("claim") && pos("claim") < pos("verdict"), "{names:?}");
    assert_eq!(a.status, Status::Complete);
    assert_eq!(a.claims.len(), 1);
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn invalid_tool_call_falls_back_to_default_plan() {
    let s = mock_script(vec![tool_call("nonexistent", json!({}))], facts_reply(), synth_reply()).await;
    let (a, _) = run(&ctx(&s.uri()), Duration::from_secs(20)).await;
    assert!(!a.claims.is_empty());
    assert!(a.trace.iter().any(|t| t.tool == "hybrid_search"));
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn tiny_deadline_returns_on_time() {
    let slow = |r: wiremock::ResponseTemplate| delayed(r, Duration::from_secs(2));
    let s = mock_script(vec![], slow(facts_reply()), slow(synth_reply())).await;
    let c = ctx(&s.uri()); // engine fixture build is not part of the measured time
    let t = Instant::now();
    let (a, _) = run(&c, Duration::from_secs(3)).await;
    assert!(t.elapsed() <= Duration::from_millis(3_050), "{:?}", t.elapsed());
    assert_eq!(a.status, Status::DeadlineCut);
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn llm_down_returns_error_answer() {
    let c = ctx("http://127.0.0.1:9");
    let t = Instant::now();
    let (a, ev) = run(&c, Duration::from_secs(20)).await;
    assert_eq!(a.status, Status::Error);
    let names: Vec<&str> = ev.iter().map(Event::name).collect();
    assert_eq!(&names[names.len() - 2..], &["error", "done"]);
    assert!(t.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn root_prompt_prefix_is_stable() {
    let root1 = tool_call("hybrid_search", json!({"query": "Acme revenue"}));
    let root2 = tool_call("answer", json!({}));
    let s = mock_script(vec![root1, root2], facts_reply(), synth_reply()).await;
    run(&ctx(&s.uri()), Duration::from_secs(20)).await;
    let b = bodies(&s).await;
    assert_eq!(b[0]["messages"][0], b[1]["messages"][0]);
    assert_eq!(b[0]["tools"], b[1]["tools"]);
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn ledger_facts_reach_synthesis() {
    let s = mock_script(vec![tool_call("answer", json!({}))], facts_reply(), synth_reply()).await;
    let (a, _) = run(&ctx(&s.uri()), Duration::from_secs(20)).await;
    let ledger = a.trace.iter().find(|t| t.tool == "ledger").expect("ledger lookup traced");
    assert!(ledger.result_count >= 2, "both FY2023 revenue rows (original and restated): {}", ledger.result_count);
    let synth = bodies(&s).await.into_iter().find(|b| b["stream"] == true).expect("synthesis request");
    let user = synth["messages"][1]["content"].as_str().unwrap();
    // The sub-LLM mock only knows ₹1,250 crore; the restated ₹1,205 crore can only come from the ledger.
    assert!(user.contains("1,205"), "{user}");
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn ledger_contradictions_are_reported_without_an_llm_diff() {
    let s = mock_script(vec![tool_call("answer", json!({}))], facts_reply(), synth_reply()).await;
    let (a, _) = run(&ctx(&s.uri()), Duration::from_secs(20)).await;
    let pages: Vec<(&str, &str)> = a.conflicts.iter().map(|c| (c.page_a.as_str(), c.page_b.as_str())).collect();
    assert_eq!(pages, [("acme-ar-2023:p3", "acme-ar-2024:p2")], "{:?}", a.conflicts);
    assert!(a.conflicts[0].claim_a.contains("1,250") && a.conflicts[0].claim_b.contains("1,205"), "{:?}", a.conflicts);
    let diffs = bodies(&s).await.into_iter().filter(|b| b["messages"][0]["content"].as_str().unwrap_or("").contains("Find statements that disagree")).count();
    assert_eq!(diffs, 0, "contradictions come from the ledger, not a runtime LLM call");
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn planner_can_be_switched_off() {
    let s = mock_script(vec![tool_call("answer", json!({}))], facts_reply(), synth_reply()).await;
    let mut c = ctx(&s.uri());
    c.cfg.root_turns = 0;
    let (a, _) = run(&c, Duration::from_secs(20)).await;
    assert!(bodies(&s).await.iter().all(|b| b.get("tools").is_none()), "no planner request");
    assert_eq!(a.timings_ms.plan, 0);
    assert!(!a.claims.is_empty(), "default plan still answers");
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn direct_read_puts_page_text_in_synthesis() {
    let s = mock_script(vec![tool_call("answer", json!({}))], facts_reply(), synth_reply()).await;
    let mut c = ctx(&s.uri());
    c.cfg.root_turns = 0;
    c.cfg.direct_pages = 6;
    let (a, _) = run(&c, Duration::from_secs(20)).await;
    let reqs = bodies(&s).await;
    assert!(reqs.iter().all(|b| b["stream"] == true), "one streamed synthesis call, no extraction calls");
    let user = reqs[0]["messages"][1]["content"].as_str().unwrap();
    assert!(user.contains("Growth was driven by the domestic segment"), "raw page text, not extracted facts: {user}");
    assert!(!a.claims.is_empty());
}
