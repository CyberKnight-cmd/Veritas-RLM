//! `veritas serve`: POST /ask (SSE), GET /page/{page_id}, GET /search, GET /health (contracts/README.md).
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
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;

#[derive(Clone)]
struct AppState {
    ctx: Arc<Ctx>,
    default_deadline_ms: u64,
}

#[derive(Deserialize)]
struct AskReq {
    question: String,
    deadline_ms: Option<u64>,
}

pub fn app(ctx: Arc<Ctx>, default_deadline_ms: u64) -> Router {
    Router::new()
        .route("/ask", post(ask_handler))
        .route("/page/{page_id}", get(page_handler))
        .route("/health", get(health_handler))
        .route("/search", get(search_handler))
        .with_state(AppState { ctx, default_deadline_ms })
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
