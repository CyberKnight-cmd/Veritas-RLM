//! Dense page vectors (fastembed; BGE-M3 by default) in a USearch HNSW index, opened with `view` (mmap).
//! The index records which embedder built it, so queries always use the same one.
use crate::types::{Page, PageId};
use anyhow::{anyhow, Result};
use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};
use std::path::Path;
use std::sync::Mutex;
use usearch::{Index, IndexOptions, MetricKind, ScalarKind};

pub const DEFAULT_MODEL: &str = "BAAI/bge-m3";

/// A fastembed text model by its Hugging Face name (case-insensitive) and its vector size.
pub fn model_info(code: &str) -> Result<(EmbeddingModel, usize)> {
    let all = TextEmbedding::list_supported_models();
    all.iter().find(|m| m.model_code.eq_ignore_ascii_case(code)).map(|m| (m.model.clone(), m.dim)).ok_or_else(|| {
        anyhow!("unknown embedding model {code}; supported: {}", all.iter().map(|m| m.model_code.as_str()).collect::<Vec<_>>().join(", "))
    })
}

/// The embedder for new indexes: `VERITAS_EMBED_MODEL` (set from `embed_model` in veritas.toml), else BGE-M3.
pub fn configured_model() -> String {
    std::env::var("VERITAS_EMBED_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.into())
}

/// The process-wide ONNX Runtime environment; ort allows only one, shared by fastembed and the verifier.
pub fn ort_env() -> Result<ort::environment::Environment> {
    static ENV: Mutex<Option<ort::environment::Environment>> = Mutex::new(None);
    let mut g = ENV.lock().map_err(|_| anyhow!("ort env poisoned"))?;
    if let Some(e) = g.as_ref() {
        return Ok(e.clone());
    }
    let e = ort::init().build().map_err(|e| anyhow!("ONNX Runtime: {e}"))?;
    *g = Some(e.clone());
    Ok(e)
}
const BATCH: usize = 16;
const MAX_CHARS: usize = 8_000;

/// Small GPU batches: BGE-M3 attention over 2k-token pages would not fit 6 GB at batch 16.
const GPU_BATCH: usize = 4;

pub struct Embedder {
    model: Mutex<TextEmbedding>,
    batch: usize,
    pub code: String,
    pub dim: usize,
}

impl Embedder {
    /// The configured model. `gpu` is for offline indexing; queries stay on CPU so they never compete for VRAM.
    pub fn new(cache_dir: &Path, gpu: bool) -> Result<Embedder> {
        Self::with_model(cache_dir, gpu, &configured_model())
    }

    pub fn with_model(cache_dir: &Path, gpu: bool, code: &str) -> Result<Embedder> {
        let (model, dim) = model_info(code)?;
        let mut opts = TextInitOptions::new(model).with_cache_dir(cache_dir.to_path_buf()).with_environment(ort_env()?);
        if gpu {
            // Without error_on_failure ort falls back to CPU when CUDA cannot load.
            opts = opts.with_execution_providers(vec![ort::ep::CUDA::default()
                .with_arena_extend_strategy(ort::ep::ArenaExtendStrategy::SameAsRequested)
                .build()]);
        }
        Ok(Embedder { model: Mutex::new(TextEmbedding::try_new(opts)?), batch: if gpu { GPU_BATCH } else { BATCH }, code: code.into(), dim })
    }

    pub fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        // fastembed's embed takes &mut self, so concurrent queries serialise here.
        let mut m = self.model.lock().map_err(|_| anyhow!("embedder poisoned"))?;
        Ok(m.embed(texts, Some(self.batch))?)
    }
}

const PROGRESS_CHUNK: usize = 256;

fn options(dim: usize) -> IndexOptions {
    IndexOptions { dimensions: dim, metric: MetricKind::Cos, quantization: ScalarKind::F16, ..Default::default() }
}

pub struct Dense {
    index: Index,
    keys: Vec<PageId>,
    /// The embedder that built the vectors; queries must use the same one.
    pub model: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Meta {
    model: String,
    dim: usize,
}

impl Dense {
    pub fn build(pages: &[Page], emb: &Embedder, dir: &Path, on: &mut dyn FnMut(usize, usize)) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let texts: Vec<String> = pages.iter().map(|p| p.body().chars().take(MAX_CHARS).collect()).collect();
        // Embed in length order so each batch pads to a similar length, then restore page order.
        let mut order: Vec<usize> = (0..texts.len()).collect();
        order.sort_by_key(|&i| texts[i].len());
        let sorted: Vec<String> = order.iter().map(|&i| texts[i].clone()).collect();
        let mut vecs = vec![Vec::new(); texts.len()];
        // Chunks only for progress; each is still embedded in length-sorted batches.
        for (k, (chunk, idx)) in sorted.chunks(PROGRESS_CHUNK).zip(order.chunks(PROGRESS_CHUNK)).enumerate() {
            for (v, &i) in emb.embed(chunk)?.into_iter().zip(idx) {
                vecs[i] = v;
            }
            on((k * PROGRESS_CHUNK + chunk.len()).min(texts.len()), texts.len());
        }
        let index = Index::new(&options(emb.dim))?;
        index.reserve(vecs.len())?;
        for (i, v) in vecs.iter().enumerate() {
            index.add(i as u64, v)?;
        }
        index.save(&dir.join("vectors.usearch").to_string_lossy())?;
        let keys: Vec<&str> = pages.iter().map(|p| p.page_id.as_str()).collect();
        std::fs::write(dir.join("vectors.keys.json"), serde_json::to_vec(&keys)?)?;
        std::fs::write(dir.join("vectors.meta.json"), serde_json::to_vec(&Meta { model: emb.code.clone(), dim: emb.dim })?)?;
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<Dense> {
        // Indexes from before the meta file were all BGE-M3.
        let meta = std::fs::read(dir.join("vectors.meta.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Meta { model: DEFAULT_MODEL.into(), dim: 1024 });
        let index = Index::new(&options(meta.dim))?;
        index.view(&dir.join("vectors.usearch").to_string_lossy())?;
        let keys = serde_json::from_slice(&std::fs::read(dir.join("vectors.keys.json"))?)?;
        Ok(Dense { index, keys, model: meta.model })
    }

    /// Nearest pages; score = 1 − cosine distance.
    pub fn search(&self, qvec: &[f32], k: usize) -> Result<Vec<(PageId, f32)>> {
        let m = self.index.search(qvec, k.min(self.keys.len()))?;
        Ok(m.keys
            .iter()
            .zip(&m.distances)
            .filter_map(|(&key, &d)| Some((self.keys.get(key as usize)?.clone(), 1.0 - d)))
            .collect())
    }
}
