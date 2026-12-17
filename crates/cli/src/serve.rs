//! `veritas serve`: POST /ask (SSE), GET /page/{page_id}, GET /search, GET /health (contracts/README.md),
//! plus the demo: GET / (UI), /stats, /contradictions, /pdf/{doc_id}, /eval, /summary.
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::Stream;
use runtime::ask::{ask, Ctx};
use serde::Deserialize;
use serde_json::json;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;

/// Where the demo finds source PDFs (`pages.source_path` is relative to `corpus`) and eval outputs.
#[derive(Debug, Clone)]
pub struct Dirs {
    pub corpus: PathBuf,
    pub eval: PathBuf,
    /// `summary.json` from `python -m ledger summarise`.
    pub summary: PathBuf,
}

impl Default for Dirs {
    fn default() -> Self {
        Dirs { corpus: "data/corpus".into(), eval: "data/eval".into(), summary: "data/summary.json".into() }
    }
}

#[derive(Clone)]
struct AppState {
    ctx: Arc<Ctx>,
    default_deadline_ms: u64,
    dirs: Arc<Dirs>,
    stats: Arc<OnceLock<engine::CorpusStats>>,
}

const INDEX_HTML: &str = include_str!("../../../demo/web/index.html");

#[derive(Deserialize)]
struct AskReq {
    question: String,
    deadline_ms: Option<u64>,
}

pub fn app(ctx: Arc<Ctx>, default_deadline_ms: u64, dirs: Dirs) -> Router {
    Router::new()
        .route("/", get(|| async { axum::response::Html(INDEX_HTML) }))
        .route("/stats", get(stats_handler))
        .route("/contradictions", get(contradictions_handler))
        .route("/pdf/{doc_id}", get(pdf_handler))
        .route("/eval", get(eval_handler))
        .route("/summary", get(summary_handler))
        .route("/ask", post(ask_handler))
        .route("/page/{page_id}", get(page_handler))
        .route("/health", get(health_handler))
        .route("/search", get(search_handler))
        .with_state(AppState { ctx, default_deadline_ms, dirs: Arc::new(dirs), stats: Arc::new(OnceLock::new()) })
}

async fn ask_handler(State(s): State<AppState>, Json(req): Json<AskReq>) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let (tx, rx) = mpsc::channel(256);
    let deadline = Duration::from_millis(req.deadline_ms.unwrap_or(s.default_deadline_ms));
    tokio::spawn(async move {
        ask(&s.ctx, &req.question, deadline, tx).await;
    });
    let stream = ReceiverStream::new(rx).map(|e| Ok(SseEvent::default().event(e.name()).json_data(&e).unwrap_or_default()));
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn page_handler(State(s): State<AppState>, Path(id): Path<String>) -> Response {
    match s.ctx.engine.store().get(&id) {
        Some(p) => Json(p).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn health_handler(State(s): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({"ok": true, "pages": s.ctx.engine.store().page_ids().len()}))
}

#[derive(Deserialize)]
struct SearchReq {
    q: String,
    k: Option<usize>,
    /// dense (default) | bm25 | hybrid (RRF, no per-doc cap) | ledger (pages of matching ledger rows)
    mode: Option<String>,
}

/// Page search for the baseline (dense) and retrieval ablations (bm25, hybrid).
async fn search_handler(State(s): State<AppState>, Query(req): Query<SearchReq>) -> Response {
    let engine = s.ctx.engine.clone();
    let k = req.k.unwrap_or(5).clamp(1, 50);
    let run = move || match req.mode.as_deref().unwrap_or("dense") {
        "bm25" => engine.bm25_search(&req.q, k),
        "ledger" => engine.ledger_search(&req.q, k).map(|fs| {
            let mut seen = std::collections::HashSet::new();
            fs.into_iter().filter(|f| seen.insert(f.page_id.clone())).map(|f| (f.page_id, 0.0)).collect()
        }),
        "hybrid" => engine.hybrid_search(&req.q, k, k).map(|h| h.into_iter().map(|h| (h.page_id, h.score)).collect()),
        _ => engine.dense_search(&req.q, k),
    };
    match tokio::task::spawn_blocking(run).await {
        Ok(Ok(hits)) => Json(hits.into_iter().map(|(page_id, score)| json!({"page_id": page_id, "score": score})).collect::<Vec<_>>()).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn stats_handler(State(s): State<AppState>) -> Json<engine::CorpusStats> {
    if let Some(st) = s.stats.get() {
        return Json(st.clone());
    }
    let engine = s.ctx.engine.clone();
    let st = tokio::task::spawn_blocking(move || engine.stats()).await.unwrap_or(engine::CorpusStats { pages: 0, docs: 0, scanned: 0, facts: 0, conflicts: 0 });
    Json(s.stats.get_or_init(|| st).clone())
}

async fn contradictions_handler(State(s): State<AppState>) -> Response {
    match s.ctx.engine.all_conflicts() {
        Ok(pairs) => Json(pairs.into_iter().map(|(a, b)| json!({"a": a, "b": b})).collect::<Vec<_>>()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// The source PDF of a known doc_id; the browser's viewer opens `#page=N`.
async fn pdf_handler(State(s): State<AppState>, Path(doc_id): Path<String>) -> Response {
    let store = s.ctx.engine.store();
    let prefix = format!("{doc_id}:p");
    let Some(page) = store.page_ids().iter().find(|id| id.starts_with(&prefix)).and_then(|id| store.get(id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if page.source_path.split(['/', '\\']).any(|c| c == "..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(s.dirs.corpus.join(&page.source_path)).await {
        Ok(bytes) => ([(axum::http::header::CONTENT_TYPE, "application/pdf")], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Measured results for the "ours vs baseline" tab: summary, per-question rows, retrieval recall.
async fn eval_handler(State(s): State<AppState>) -> Json<serde_json::Value> {
    let dir = &s.dirs.eval;
    let read_json = |name: &str| std::fs::read(dir.join(name)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    let rows: Vec<serde_json::Value> = std::fs::read_to_string(dir.join("results.jsonl"))
        .map(|t| t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
        .unwrap_or_default();
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir.join("passes"))
        .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
        .unwrap_or_default();
    names.sort();
    let passes: Vec<serde_json::Value> = names.iter().filter_map(|p| serde_json::from_slice(&std::fs::read(p).ok()?).ok()).collect();
    Json(json!({"summary": read_json("results.summary.json"), "retrieval": read_json("retrieval.json"), "rows": rows, "passes": passes}))
}

async fn summary_handler(State(s): State<AppState>) -> Response {
    match tokio::fs::read(&s.dirs.summary).await {
        Ok(bytes) => ([(axum::http::header::CONTENT_TYPE, "application/json")], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
