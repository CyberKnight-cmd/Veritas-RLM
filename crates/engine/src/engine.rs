//! The engine facade: everything the runtime calls (crates/engine/README.md).
use crate::dense::{Dense, Embedder};
use crate::facts::FactsIndex;
use crate::lexical::{self, snippet, Lexical};
use crate::rrf::rrf_weighted;
use crate::store::PageStore;
use crate::types::{load_jsonl, DocId, Fact, Hit, HitSource, Page, PageId};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::time::Instant;

const RRF_K: f32 = 60.0;
/// Dense weighted 3:1 over BM25: on 12k 10-K pages equal weights fell below dense alone (R@5 35% vs 49%), 1:3 restored 47%.
const BM25_WEIGHT: f32 = 1.0;
const DENSE_WEIGHT: f32 = 3.0;
const FUSE_DEPTH: usize = 100;
const SNIPPET_RADIUS: usize = 100;

/// What the demo's corpus panel shows.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CorpusStats {
    pub pages: usize,
    pub docs: usize,
    pub scanned: usize,
    pub facts: u64,
    pub conflicts: usize,
}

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
        Self::build_with(pages, facts, out, &mut |_, _| {})
    }

    /// `build`, calling `on(pages embedded, total)` as the embedding (the slow part) goes.
    pub fn build_with(pages: &Path, facts: Option<&Path>, out: &Path, on: &mut dyn FnMut(usize, usize)) -> Result<BuildStats> {
        let t = Instant::now();
        let pages: Vec<Page> = load_jsonl(pages)?;
        PageStore::build(&pages, out)?;
        Lexical::build(&pages, &out.join("tantivy"))?;
        // GPU when free (offline indexing); a busy GPU (llama-server up) fails allocation at session init, so use CPU.
        // A GPU busy with llama-server fails here; the CPU is ~50 s per 1,000 pages, so fall back quietly.
        let emb = Embedder::new(&embed_cache(), true).or_else(|_| Embedder::new(&embed_cache(), false))?;
        Dense::build(&pages, &emb, out, on)?;
        let n_facts = facts.map(|p| Engine::build_facts(p, out)).transpose()?.unwrap_or(0);
        Ok(BuildStats { pages: pages.len(), facts: n_facts, secs: t.elapsed().as_secs_f32() })
    }

    /// (Re)builds only the ledger index inside an existing engine dir; pages and vectors are untouched.
    /// A `contradictions.jsonl` next to the facts file is loaded too.
    pub fn build_facts(facts_path: &Path, out: &Path) -> Result<usize> {
        let facts: Vec<Fact> = load_jsonl(facts_path)?;
        let dir = out.join("facts");
        FactsIndex::build(&facts, &dir)?;
        let contra = facts_path.with_file_name("contradictions.jsonl");
        let groups: Vec<Vec<String>> = if contra.exists() {
            load_jsonl::<serde_json::Value>(&contra)?
                .iter()
                .map(|c| c["fact_ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .collect()
        } else {
            Vec::new()
        };
        FactsIndex::write_conflicts(&groups, &dir)?;
        Ok(facts.len())
    }

    pub fn open(dir: &Path) -> Result<Engine> {
        anyhow::ensure!(
            dir.join("pages.bin").exists(),
            "no search index at {} yet: add documents first (veritas add <PDFs> --workspace <dir>), or wait for the one being added",
            dir.display()
        );
        let facts_dir = dir.join("facts");
        let dense = Dense::open(dir)?;
        Ok(Engine {
            store: PageStore::open(dir)?,
            lex: Lexical::open(&dir.join("tantivy"))?,
            emb: Embedder::with_model(&embed_cache(), false, &dense.model)?,
            dense,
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
        Ok(rrf_weighted(&[bm25, dense], &[BM25_WEIGHT, DENSE_WEIGHT], RRF_K, per_doc_cap, top_k)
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

    /// What a person typing into the ledger wants: the entity-aware lookup when the query names an entity,
    /// otherwise every fact whose metric or entity contains the words.
    pub fn ledger_browse(&self, query: &str, limit: usize) -> Result<Vec<Fact>> {
        let Some(f) = &self.facts else { return Ok(Vec::new()) };
        let hits = f.search(query, limit)?;
        if hits.is_empty() { f.browse(query, limit) } else { Ok(hits) }
    }

    /// Distinct documents (page ids only, no text: about a millisecond per 10k pages).
    pub fn doc_count(&self) -> usize {
        self.store.page_ids().iter().map(|id| crate::lexical::doc_of(id)).collect::<std::collections::HashSet<_>>().len()
    }

    /// Reads every page once (about 0.1 s per 10k pages); callers cache it.
    pub fn stats(&self) -> CorpusStats {
        let ids = self.store.page_ids();
        let docs: std::collections::HashSet<&str> = ids.iter().map(|id| crate::lexical::doc_of(id)).collect();
        CorpusStats {
            pages: ids.len(),
            docs: docs.len(),
            scanned: self.store.iter().filter(|p| p.route == crate::types::Route::Scanned).count(),
            facts: self.facts.as_ref().map_or(0, FactsIndex::len),
            conflicts: self.facts.as_ref().map_or(0, |f| f.conflict_pairs().len()),
        }
    }

    /// Every ledger contradiction as (fact, conflicting fact).
    pub fn all_conflicts(&self) -> Result<Vec<(Fact, Fact)>> {
        let Some(ix) = &self.facts else { return Ok(Vec::new()) };
        ix.conflict_pairs().into_iter().filter_map(|(a, b)| Some(Ok((ix.get(&a).transpose()?.ok()?, ix.get(&b).transpose()?.ok()?)))).collect()
    }

    /// Cross-document contradictions touching these ledger rows, as (row, conflicting row), each pair once.
    pub fn ledger_conflicts(&self, facts: &[Fact]) -> Result<Vec<(Fact, Fact)>> {
        let Some(ix) = &self.facts else { return Ok(Vec::new()) };
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for a in facts {
            for b in ix.conflicts_of(&a.fact_id)? {
                let key = if a.fact_id < b.fact_id { (a.fact_id.clone(), b.fact_id.clone()) } else { (b.fact_id.clone(), a.fact_id.clone()) };
                if seen.insert(key) {
                    out.push((a.clone(), b));
                }
            }
        }
        Ok(out)
    }

    pub fn facts_lookup(&self, entity: Option<&str>, metric: Option<&str>, doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<Fact>> {
        match &self.facts {
            Some(f) => f.lookup(entity, metric, doc_filter, limit),
            None => Ok(Vec::new()),
        }
    }
}
