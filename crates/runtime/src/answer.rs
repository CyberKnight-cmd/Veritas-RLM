//! Types mirroring `contracts/answer.schema.json`.
use engine::PageId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Verified,
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Claim {
    pub text: String,
    pub page_ids: Vec<PageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f32>,
}

impl Claim {
    pub fn new(text: impl Into<String>, page_ids: Vec<PageId>) -> Claim {
        Claim { text: text.into(), page_ids, verdict: None, score: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictType {
    ValueMismatch,
    DateMismatch,
    RuleConflict,
    ExceptionConflict,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub claim_a: String,
    pub page_a: PageId,
    pub claim_b: String,
    pub page_b: PageId,
    pub conflict_type: ConflictType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Complete,
    DeadlineCut,
    Error,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Timings {
    pub engine: u64,
    pub plan: u64,
    pub sub_llm: u64,
    pub synthesis: u64,
    pub verify: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceEntry {
    pub tool: String,
    pub args: serde_json::Value,
    pub elapsed_ms: u64,
    pub result_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub question: String,
    pub deadline_ms: u64,
    pub elapsed_ms: u64,
    pub status: Status,
    pub claims: Vec<Claim>,
    pub conflicts: Vec<Conflict>,
    pub timings_ms: Timings,
    pub trace: Vec<TraceEntry>,
}
