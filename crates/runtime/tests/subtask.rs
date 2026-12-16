mod support;
use runtime::llm::LlmClient;
use runtime::subtask::{contradiction_task, default_plan, run_contradiction, sub_llm_batch, SubTask};
use serde_json::json;
use std::time::Duration;
use support::*;
use tokio::time::Instant;

fn task(ids: &[&str]) -> SubTask {
    SubTask { instruction: "Extract revenue".into(), page_ids: ids.iter().map(|s| s.to_string()).collect() }
}

#[tokio::test]
async fn subtask_drops_foreign_page_ids() {
    let reply = json!({"facts": [
        {"text": "FY2023 revenue ₹1,250 crore", "page_id": "acme-ar-2023:p3", "quote": "₹1,250 crore"},
        {"text": "made up", "page_id": "x:p9", "quote": "q"}
    ]});
    let s = mock_llm(vec![content(&reply.to_string())]).await;
    let (_d, store) = fixture_store();
    let out = sub_llm_batch(&LlmClient::new(&s.uri()), &store, vec![task(&["acme-ar-2023:p3"])], Instant::now() + Duration::from_secs(5)).await;
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].page_id, "acme-ar-2023:p3");
}

#[tokio::test]
async fn subtask_caps_4_tasks_3_pages() {
    let empty = json!({"facts": []}).to_string();
    let s = mock_llm((0..6).map(|_| content(&empty)).collect()).await;
    let (_d, store) = fixture_store();
    let five = ["acme-ar-2023:p3", "acme-ar-2023:p7", "acme-ar-2024:p2", "acme-ar-2024:p4", "state-policy-2022:p2"];
    let tasks = (0..6).map(|_| task(&five)).collect();
    sub_llm_batch(&LlmClient::new(&s.uri()), &store, tasks, Instant::now() + Duration::from_secs(5)).await;
    let reqs = bodies(&s).await;
    assert_eq!(reqs.len(), 4);
    for r in reqs {
        let user = r["messages"][1]["content"].as_str().unwrap();
        assert_eq!(user.matches("<page id=").count(), 3);
    }
}

#[tokio::test]
async fn subtask_cancelled_at_until() {
    let s = mock_llm(vec![delayed(content(r#"{"facts": []}"#), Duration::from_secs(5))]).await;
    let (_d, store) = fixture_store();
    let t = Instant::now();
    let out = sub_llm_batch(&LlmClient::new(&s.uri()), &store, vec![task(&["acme-ar-2023:p3"])], t + Duration::from_millis(200)).await;
    assert!(out.is_empty());
    assert!(t.elapsed() < Duration::from_millis(300));
}

#[test]
fn default_plan_shape() {
    let hits: Vec<_> = (1..=10).map(|i| hit(&format!("d{i}:p1"))).collect();
    let plan = default_plan(&hits, "q");
    assert_eq!(plan.len(), 4);
    assert!(plan.iter().all(|t| t.page_ids.len() == 2));
}

#[test]
fn contradiction_task_needs_two_docs() {
    assert!(contradiction_task(&[hit("a:p1"), hit("a:p2")], "q").is_none());
    let t = contradiction_task(&[hit("a:p1"), hit("a:p2"), hit("b:p1"), hit("c:p4"), hit("d:p1")], "q").unwrap();
    assert_eq!(t.page_ids, vec!["a:p1", "b:p1", "c:p4"]);
}

#[tokio::test]
async fn contradiction_output_keeps_shown_pages_only() {
    let reply = json!({"conflicts": [
        {"claim_a": "FY2023 revenue ₹1,250 crore", "page_a": "acme-ar-2023:p3", "claim_b": "FY2023 revenue ₹1,205 crore", "page_b": "acme-ar-2024:p2", "conflict_type": "value_mismatch"},
        {"claim_a": "x", "page_a": "zz:p1", "claim_b": "y", "page_b": "acme-ar-2024:p2", "conflict_type": "value_mismatch"}
    ]});
    let s = mock_llm(vec![content(&reply.to_string())]).await;
    let (_d, store) = fixture_store();
    let c = run_contradiction(&LlmClient::new(&s.uri()), &store, task(&["acme-ar-2023:p3", "acme-ar-2024:p2"]), Instant::now() + Duration::from_secs(5)).await;
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].page_b, "acme-ar-2024:p2");
}

#[tokio::test]
async fn subtask_output_is_bounded_to_fit_max_tokens() {
    let s = mock_llm(vec![content(r#"{"facts": []}"#)]).await;
    let (_d, store) = fixture_store();
    sub_llm_batch(&LlmClient::new(&s.uri()), &store, vec![task(&["acme-ar-2023:p3"])], Instant::now() + Duration::from_secs(5)).await;
    let r = &bodies(&s).await[0];
    let facts = &r["response_format"]["json_schema"]["schema"]["properties"]["facts"];
    assert_eq!(facts["maxItems"], 3);
    let item = &facts["items"];
    assert_eq!(item["required"], json!(["text", "page_id"]), "no verbatim quote: MiniCheck checks claims against the page");
    assert_eq!(item["properties"]["text"]["maxLength"], 150);
    // 3 facts x (150 chars + page_id) must fit under max_tokens, or the JSON truncates and every fact is lost.
    assert!(r["max_tokens"].as_u64().unwrap() >= 200, "{}", r["max_tokens"]);
}
