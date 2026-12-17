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
    serve_with(cli::serve::Dirs::default()).await
}

async fn serve_with(dirs: cli::serve::Dirs) -> (String, MockServer) {
    let m = llm().await;
    let ctx = Ctx { engine: engine(), llm: LlmClient::new(&m.uri()), verifier: None, cfg: RuntimeCfg::default() };
    let app = cli::serve::app(Arc::new(ctx), 20_000, dirs);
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

async fn get_json(url: String) -> serde_json::Value {
    reqwest::get(url).await.unwrap().json().await.unwrap()
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn stats_describe_the_corpus() {
    let (url, _m) = serve().await;
    let v = get_json(format!("{url}/stats")).await;
    assert_eq!(v, json!({"pages": 5, "docs": 3, "scanned": 1, "facts": 3, "conflicts": 1}));
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn contradictions_list_ledger_pairs() {
    let (url, _m) = serve().await;
    let v = get_json(format!("{url}/contradictions")).await;
    let pairs = v.as_array().unwrap();
    assert_eq!(pairs.len(), 1);
    let mut pages = [pairs[0]["a"]["page_id"].as_str().unwrap(), pairs[0]["b"]["page_id"].as_str().unwrap()];
    pages.sort();
    assert_eq!(pages, ["acme-ar-2023:p3", "acme-ar-2024:p2"]);
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn pdf_served_from_corpus_dir() {
    let corpus = tempfile::tempdir().unwrap();
    std::fs::write(corpus.path().join("acme-ar-2023.pdf"), b"%PDF-1.4 fake").unwrap();
    let (url, _m) = serve_with(cli::serve::Dirs { corpus: corpus.path().into(), ..Default::default() }).await;
    let r = reqwest::get(format!("{url}/pdf/acme-ar-2023")).await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "application/pdf");
    assert_eq!(reqwest::get(format!("{url}/pdf/acme-ar-2024")).await.unwrap().status(), 404, "file missing");
    assert_eq!(reqwest::get(format!("{url}/pdf/..%2F..%2Fetc")).await.unwrap().status(), 404, "only known doc_ids");
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn eval_results_served_from_eval_dir() {
    let ev = tempfile::tempdir().unwrap();
    std::fs::write(ev.path().join("results.summary.json"), r#"{"n": 150}"#).unwrap();
    std::fs::write(ev.path().join("results.jsonl"), "{\"id\": \"q1\"}\n").unwrap();
    std::fs::create_dir(ev.path().join("passes")).unwrap();
    std::fs::write(ev.path().join("passes/v2.json"), r#"{"pass": "v2"}"#).unwrap();
    std::fs::write(ev.path().join("passes/v1.json"), r#"{"pass": "v1"}"#).unwrap();
    let (url, _m) = serve_with(cli::serve::Dirs { eval: ev.path().into(), ..Default::default() }).await;
    let v = get_json(format!("{url}/eval")).await;
    assert_eq!(v["summary"], json!({"n": 150}));
    assert_eq!(v["rows"], json!([{"id": "q1"}]));
    assert_eq!(v["passes"], json!([{"pass": "v1"}, {"pass": "v2"}]), "pass history in order");
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn demo_page_at_root() {
    let (url, _m) = serve().await;
    let r = reqwest::get(format!("{url}/")).await.unwrap();
    assert!(r.headers()["content-type"].to_str().unwrap().starts_with("text/html"));
    assert!(r.text().await.unwrap().contains("Veritas"));
}

#[tokio::test]
#[ignore = "needs BGE-M3"]
async fn summary_served_when_present() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("summary.json");
    let (url, _m) = serve_with(cli::serve::Dirs { summary: path.clone(), ..Default::default() }).await;
    assert_eq!(reqwest::get(format!("{url}/summary")).await.unwrap().status(), 404);
    std::fs::write(&path, r#"{"corpus": {"title": "t", "bullets": []}}"#).unwrap();
    assert_eq!(get_json(format!("{url}/summary")).await["corpus"]["title"], "t");
}
