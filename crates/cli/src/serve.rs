//! `veritas serve`: POST /ask (SSE), GET /page/{page_id}, GET /health (contracts/README.md).
use axum::extract::{Path, State};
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
