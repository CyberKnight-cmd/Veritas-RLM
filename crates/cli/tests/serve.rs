use futures::StreamExt;
use runtime::ask::{Ctx, RuntimeCfg};
use runtime::llm::LlmClient;
use serde_json::json;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use wiremock::matchers::{body_partial_json, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn engine() -> Arc<engine::Engine> {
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

async fn llm() -> MockServer {
    let s = MockServer::start().await;
    let facts = json!({"facts": [{"text": "FY2023 revenue ₹1,250 crore", "page_id": "acme-ar-2023:p3", "quote": "₹1,250 crore"}], "conflicts": []});
    let reply = json!({"choices": [{"index": 0, "message": {"role": "assistant", "content": facts.to_string()}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}});
    let chunk = json!({"choices": [{"index": 0, "delta": {"content": "{\"text\": \"Acme FY2023 revenue was ₹1,250 crore.\", \"page_ids\": [\"acme-ar-2023:p3\"]}\n"}}]});
    Mock::given(method("POST"))
        .and(body_partial_json(json!({"stream": true})))
        .respond_with(ResponseTemplate::new(200).insert_header("content-type", "text/event-stream").set_body_string(format!("data: {chunk}\n\ndata: [DONE]\n\n")))
        .mount(&s)
        .await;
    Mock::given(method("POST")).respond_with(ResponseTemplate::new(200).set_body_json(reply)).mount(&s).await;
    s
}

async fn serve() -> (String, MockServer) {
    let m = llm().await;
    let ctx = Ctx { engine: engine(), llm: LlmClient::new(&m.uri()), verifier: None, cfg: RuntimeCfg::default() };
    let app = cli::serve::app(Arc::new(ctx), 20_000);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (url, m)
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn health_reports_pages() {
    let (url, _m) = serve().await;
    let v: serde_json::Value = reqwest::get(format!("{url}/health")).await.unwrap().json().await.unwrap();
    assert_eq!(v, json!({"ok": true, "pages": 5}));
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn page_404_for_unknown() {
    let (url, _m) = serve().await;
    assert_eq!(reqwest::get(format!("{url}/page/nope:p1")).await.unwrap().status(), 404);
    assert_eq!(reqwest::get(format!("{url}/page/acme-ar-2023:p3")).await.unwrap().status(), 200);
}

async fn ask_events(url: &str) -> (Vec<String>, Duration) {
    let t = Instant::now();
    let r = reqwest::Client::new()
        .post(format!("{url}/ask"))
        .json(&json!({"question": "Acme FY2023 revenue?", "deadline_ms": 20000}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.headers()["content-type"], "text/event-stream");
    let mut first = None;
    let mut body = String::new();
    let mut s = r.bytes_stream();
    while let Some(b) = s.next().await {
        first.get_or_insert(t.elapsed());
        body.push_str(&String::from_utf8_lossy(&b.unwrap()));
    }
    let names = body.lines().filter_map(|l| l.strip_prefix("event:")).map(|s| s.trim().to_string()).collect();
    (names, first.unwrap())
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn ask_streams_started_first_and_done_last() {
    let (url, _m) = serve().await;
    let (names, _) = ask_events(&url).await;
    assert_eq!(names.first().map(String::as_str), Some("started"), "{names:?}");
    assert_eq!(names.last().map(String::as_str), Some("done"), "{names:?}");
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn first_event_under_300ms() {
    let (url, _m) = serve().await;
    engine(); // build outside the measured request
    let (_, first) = ask_events(&url).await;
    assert!(first < Duration::from_millis(300), "{first:?}");
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn search_returns_dense_pages() {
    let (url, _m) = serve().await;
    let v: serde_json::Value = reqwest::get(format!("{url}/search?q=Acme%20FY2023%20revenue&k=2")).await.unwrap().json().await.unwrap();
    let hits = v.as_array().unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits[0]["page_id"].as_str().unwrap().contains(":p"), "{v}");
    assert!(hits[0]["score"].as_f64().is_some());
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn search_modes_rank_the_revenue_page() {
    let (url, _m) = serve().await;
    for mode in ["dense", "bm25", "hybrid", "ledger"] {
        let v: serde_json::Value = reqwest::get(format!("{url}/search?q=Acme%20FY2023%20revenue%201%2C250%20crore&k=3&mode={mode}")).await.unwrap().json().await.unwrap();
        let ids: Vec<&str> = v.as_array().unwrap().iter().map(|h| h["page_id"].as_str().unwrap()).collect();
        assert!(ids.contains(&"acme-ar-2023:p3"), "{mode}: {ids:?}");
    }
}
