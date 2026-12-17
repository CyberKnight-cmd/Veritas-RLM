mod support;
use runtime::llm::LlmClient;
use runtime::subtask::{default_plan, sub_llm_batch, SubTask};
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
    let hits: Vec<_> = (1..=14).map(|i| hit(&format!("d{i}:p1"))).collect();
    let plan = default_plan(&hits, "q");
    assert_eq!(plan.len(), 4);
    assert!(plan.iter().all(|t| t.page_ids.len() == 3), "v1 eval: gold pages sat at rank 8-16; read the top 12");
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

#[test]
fn reading_order_caps_and_interleaves_ledger_pages() {
    let ledger: Vec<String> = (1..=6).map(|i| format!("l:p{i}")).collect();
    let hybrid: Vec<_> = ["h:p1", "l:p2", "h:p2", "h:p3"].iter().map(|s| hit(s)).collect();
    let order: Vec<String> = runtime::subtask::reading_order(&ledger, &hybrid, 3).into_iter().map(|h| h.page_id).collect();
    // v3 eval: up to 20 ledger rows filled every reading slot and pushed the hybrid hits (and the gold page) out.
    assert_eq!(order, ["l:p1", "h:p1", "l:p2", "h:p2", "l:p3", "h:p3"]);
}
