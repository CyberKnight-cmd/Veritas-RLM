//! BGE-M3 dense vectors (fastembed) in a USearch HNSW index, opened with `view` (mmap).
use crate::types::{Page, PageId};
use anyhow::{anyhow, Result};
use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};
use std::path::Path;
use std::sync::Mutex;
use usearch::{Index, IndexOptions, MetricKind, ScalarKind};

const DIMS: usize = 1024;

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

pub struct Embedder(Mutex<TextEmbedding>, usize);

impl Embedder {
    /// `gpu` is for offline indexing (llama-server stopped); queries stay on CPU so they never compete for VRAM.
    pub fn new(cache_dir: &Path, gpu: bool) -> Result<Embedder> {
        let mut opts = TextInitOptions::new(EmbeddingModel::BGEM3)
            .with_cache_dir(cache_dir.to_path_buf())
            .with_environment(ort_env()?);
        if gpu {
            // Without error_on_failure ort falls back to CPU when CUDA cannot load.
            opts = opts.with_execution_providers(vec![ort::ep::CUDA::default()
                .with_arena_extend_strategy(ort::ep::ArenaExtendStrategy::SameAsRequested)
                .build()]);
        }
        Ok(Embedder(Mutex::new(TextEmbedding::try_new(opts)?), if gpu { GPU_BATCH } else { BATCH }))
    }

    pub fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        // fastembed's embed takes &mut self, so concurrent queries serialise here.
        let mut m = self.0.lock().map_err(|_| anyhow!("embedder poisoned"))?;
        Ok(m.embed(texts, Some(self.1))?)
    }
}

const PROGRESS_CHUNK: usize = 256;

fn options() -> IndexOptions {
    IndexOptions { dimensions: DIMS, metric: MetricKind::Cos, quantization: ScalarKind::F16, ..Default::default() }
}

pub struct Dense {
    index: Index,
    keys: Vec<PageId>,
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
        let index = Index::new(&options())?;
        index.reserve(vecs.len())?;
        for (i, v) in vecs.iter().enumerate() {
            index.add(i as u64, v)?;
        }
        index.save(&dir.join("vectors.usearch").to_string_lossy())?;
        let keys: Vec<&str> = pages.iter().map(|p| p.page_id.as_str()).collect();
        std::fs::write(dir.join("vectors.keys.json"), serde_json::to_vec(&keys)?)?;
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<Dense> {
        let index = Index::new(&options())?;
        index.view(&dir.join("vectors.usearch").to_string_lossy())?;
        let keys = serde_json::from_slice(&std::fs::read(dir.join("vectors.keys.json"))?)?;
        Ok(Dense { index, keys })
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
