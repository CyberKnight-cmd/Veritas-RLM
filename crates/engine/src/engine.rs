//! The engine facade: everything the runtime calls (crates/engine/README.md).
use crate::dense::{Dense, Embedder};
use crate::facts::FactsIndex;
use crate::lexical::{self, snippet, Lexical};
use crate::rrf::rrf;
use crate::store::PageStore;
use crate::types::{load_jsonl, DocId, Fact, Hit, HitSource, Page, PageId};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::time::Instant;

const RRF_K: f32 = 60.0;
const FUSE_DEPTH: usize = 100;
const SNIPPET_RADIUS: usize = 100;

pub struct BuildStats {
    pub pages: usize,
    pub facts: usize,
    pub secs: f32,
}

pub struct Engine {
    store: PageStore,
    lex: Lexical,
    dense: Dense,
    emb: Embedder,
    facts: Option<FactsIndex>,
}

/// Where fastembed caches BGE-M3: `$VERITAS_EMBED_CACHE`, else `models/fastembed`.
fn embed_cache() -> PathBuf {
    std::env::var_os("VERITAS_EMBED_CACHE").map_or_else(|| PathBuf::from("models/fastembed"), PathBuf::from)
}

impl Engine {
    pub fn build(pages: &Path, facts: Option<&Path>, out: &Path) -> Result<BuildStats> {
        let t = Instant::now();
        let pages: Vec<Page> = load_jsonl(pages)?;
        PageStore::build(&pages, out)?;
        Lexical::build(&pages, &out.join("tantivy"))?;
        // GPU when free (offline indexing); a busy GPU (llama-server up) fails allocation at session init, so use CPU.
        let emb = Embedder::new(&embed_cache(), true).or_else(|e| {
            eprintln!("index: GPU embedding unavailable ({e}); using CPU");
            Embedder::new(&embed_cache(), false)
        })?;
        Dense::build(&pages, &emb, out)?;
        let n_facts = facts.map(|p| Engine::build_facts(p, out)).transpose()?.unwrap_or(0);
        Ok(BuildStats { pages: pages.len(), facts: n_facts, secs: t.elapsed().as_secs_f32() })
    }

    /// (Re)builds only the ledger index inside an existing engine dir; pages and vectors are untouched.
    pub fn build_facts(facts: &Path, out: &Path) -> Result<usize> {
        let facts: Vec<Fact> = load_jsonl(facts)?;
        FactsIndex::build(&facts, &out.join("facts"))?;
        Ok(facts.len())
    }

    pub fn open(dir: &Path) -> Result<Engine> {
        let facts_dir = dir.join("facts");
        Ok(Engine {
            store: PageStore::open(dir)?,
            lex: Lexical::open(&dir.join("tantivy"))?,
            dense: Dense::open(dir)?,
            emb: Embedder::new(&embed_cache(), false)?,
            facts: facts_dir.exists().then(|| FactsIndex::open(&facts_dir)).transpose()?,
        })
    }

    pub fn store(&self) -> &PageStore {
        &self.store
    }

    pub fn lexical_scan(&self, terms: &[&str], regex: Option<&str>, doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<Hit>> {
        lexical::lexical_scan(&self.lex, &self.store, terms, regex, doc_filter, limit)
    }

    pub fn hybrid_search(&self, query: &str, top_k: usize, per_doc_cap: usize) -> Result<Vec<Hit>> {
        let bm25 = self.lex.bm25(query, None, FUSE_DEPTH)?;
        let qvec = self.emb.embed(&[query.to_string()])?;
        let dense = self.dense.search(&qvec[0], FUSE_DEPTH)?;
        let words: Vec<String> = query.split_whitespace().filter(|w| w.len() > 2).map(regex::escape).collect();
        let word_re = regex::Regex::new(&format!("(?i){}", words.join("|"))).ok().filter(|_| !words.is_empty());
        Ok(rrf(&[bm25, dense], RRF_K, per_doc_cap, top_k)
            .into_iter()
            .filter_map(|(id, score, mask)| {
                let p = self.store.get(&id)?;
                let body = p.body();
                let pos = word_re.as_ref().and_then(|r| r.find(&body)).map_or(0, |m| m.start());
                let source = match mask {
                    0b11 => HitSource::Both,
                    0b01 => HitSource::Lexical,
                    _ => HitSource::Dense,
                };
                Some(Hit { snippet: snippet(&body, pos, SNIPPET_RADIUS), doc_id: p.doc_id, page_id: id, score, source })
            })
            .collect())
    }

    /// Dense-only nearest pages (no BM25, no fusion): the chunk-and-summarise baseline's retriever.
    pub fn dense_search(&self, query: &str, top_k: usize) -> Result<Vec<(PageId, f32)>> {
        let qvec = self.emb.embed(&[query.to_string()])?;
        self.dense.search(&qvec[0], top_k)
    }

    /// BM25-only page ranking (retrieval ablations).
    pub fn bm25_search(&self, query: &str, top_k: usize) -> Result<Vec<(PageId, f32)>> {
        self.lex.bm25(query, None, top_k)
    }

    /// Unknown ids are skipped.
    pub fn read_pages(&self, ids: &[PageId]) -> Result<Vec<Page>> {
        Ok(ids.iter().filter_map(|id| self.store.get(id)).collect())
    }

    /// Ledger-first facts for a raw question (see `FactsIndex::search`); empty without a ledger.
    pub fn ledger_search(&self, question: &str, limit: usize) -> Result<Vec<Fact>> {
        self.facts.as_ref().map_or(Ok(Vec::new()), |f| f.search(question, limit))
    }

    pub fn facts_lookup(&self, entity: Option<&str>, metric: Option<&str>, doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<Fact>> {
        match &self.facts {
            Some(f) => f.lookup(entity, metric, doc_filter, limit),
            None => Ok(Vec::new()),
        }
    }
}
