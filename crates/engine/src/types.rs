//! Types mirroring `contracts/*.schema.json`.
use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::Path;

pub type PageId = String;
pub type DocId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    Digital,
    Scanned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub page_id: PageId,
    pub doc_id: DocId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_title: Option<String>,
    pub page_no: u32,
    pub text: String,
    pub tables_md: Vec<String>,
    pub route: Route,
    pub source_path: String,
    pub doc_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parse_ms: Option<u64>,
}

impl Page {
    /// Text plus tables: what gets indexed, embedded and verified against.
    pub fn body(&self) -> String {
        let mut s = self.text.clone();
        for t in &self.tables_md {
            s.push_str("\n\n");
            s.push_str(t);
        }
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FactKind {
    Number,
    Date,
    Obligation,
    Exception,
    Definition,
    Statement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Qualifier {
    #[default]
    None,
    Unless,
    Except,
    Notwithstanding,
    SubjectTo,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    pub fact_id: String,
    pub page_id: PageId,
    pub doc_id: DocId,
    pub kind: FactKind,
    pub entity: String,
    pub metric: String,
    pub value: String,
    #[serde(default)]
    pub value_num: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub qualifier: Qualifier,
    #[serde(default)]
    pub qualifier_text: Option<String>,
    pub quote: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HitSource {
    Lexical,
    Dense,
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hit {
    pub page_id: PageId,
    pub doc_id: DocId,
    pub snippet: String,
    pub score: f32,
    pub source: HitSource,
}

/// Read a JSON-lines file; errors name the 1-based line number.
pub fn load_jsonl<T: DeserializeOwned>(path: &Path) -> Result<Vec<T>> {
    let data = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    data.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| {
            serde_json::from_str(l).with_context(|| format!("{}: line {}", path.display(), i + 1))
        })
        .collect()
}
