//! SSE events, in the order listed in contracts/README.md.
use crate::answer::{Answer, Claim, TraceEntry, Verdict};
use engine::PageId;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Started,
    Tool(TraceEntry),
    Hits { page_ids: Vec<PageId> },
    Claim(Claim),
    Verdict { index: usize, verdict: Verdict, score: f32 },
    Error { message: String },
    Done(Answer),
}

impl Event {
    /// SSE `event:` name.
    pub fn name(&self) -> &'static str {
        match self {
            Event::Started => "started",
            Event::Tool(_) => "tool",
            Event::Hits { .. } => "hits",
            Event::Claim(_) => "claim",
            Event::Verdict { .. } => "verdict",
            Event::Error { .. } => "error",
            Event::Done(_) => "done",
        }
    }
}
