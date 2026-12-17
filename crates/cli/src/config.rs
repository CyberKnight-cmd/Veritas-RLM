//! `veritas.toml` with defaults; CLI flags override it.
use anyhow::Result;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub llm_url: String,
    pub slots: usize,
    pub deadline_ms: u64,
    pub tau: f32,
    pub index_dir: PathBuf,
    pub minicheck_dir: PathBuf,
    pub embed_cache_dir: PathBuf,
    /// Source PDFs for the demo's page viewer (`pages.source_path` is relative to it).
    pub corpus_dir: PathBuf,
    pub eval_dir: PathBuf,
    pub summary_path: PathBuf,
    /// Root planner turns (0 = deterministic default plan).
    pub planner_turns: usize,
    /// > 0: synthesis reads this many page excerpts directly (no extraction calls).
    pub direct_pages: usize,
    /// When set (with `model`), veritas starts llama-server itself if nothing answers at `llm_url`.
    pub llama_server: Option<PathBuf>,
    pub model: Option<PathBuf>,
    /// Extra llama-server flags for that model (veritas adds -m, -np and --port). The default suits Qwen3-style
    /// models: drop `--reasoning-budget 0` for a model without a thinking mode, lower `-c` for a short-context one.
    pub llama_args: Vec<String>,
    /// fastembed model for new indexes (Hugging Face name); each index remembers its own, so changing this
    /// needs a re-index (`veritas add` on the workspace) to take effect.
    pub embed_model: String,
    /// Parallel slots for a llama-server veritas starts; background work leaves two free (one when only two).
    /// More than two leaves the 6 GB card no room for the verifier, which then falls back to the slow CPU.
    pub llm_slots: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            llm_url: "http://127.0.0.1:8080".into(),
            slots: 2,
            deadline_ms: 20_000,
            tau: runtime::verify::DEFAULT_TAU,
            index_dir: "data/index".into(),
            minicheck_dir: "models/minicheck".into(),
            embed_cache_dir: "models/fastembed".into(),
            corpus_dir: "data/corpus".into(),
            eval_dir: "data/eval".into(),
            summary_path: "data/summary.json".into(),
            // The best-scoring settings on FinanceBench (docs/EVAL.md): read 8 pages directly, no planner turns.
            planner_turns: 0,
            direct_pages: 8,
            llama_server: None,
            model: None,
            llama_args: ["-ngl", "99", "-c", "16384", "-ub", "256", "--jinja", "--reasoning-budget", "0"].map(String::from).to_vec(),
            embed_model: engine::dense::DEFAULT_MODEL.into(),
            llm_slots: 2,
        }
    }
}

impl Config {
    /// Points the per-document-set paths at `dir` (corpus/, index/, summary.json).
    pub fn at_workspace(&mut self, dir: &Path) {
        self.index_dir = dir.join("index");
        self.corpus_dir = dir.join("corpus");
        self.summary_path = dir.join("summary.json");
    }

    /// Reads `path` if it exists, otherwise defaults.
    pub fn load(path: &Path) -> Result<Config> {
        if path.exists() {
            Ok(toml::from_str(&std::fs::read_to_string(path)?)?)
        } else {
            Ok(Config::default())
        }
    }
}
