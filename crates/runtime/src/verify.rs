//! MiniCheck-DeBERTa-v3-Large (ONNX via ort) claim verifier (FR-VER-1…3).
use crate::answer::{Claim, Verdict};
use anyhow::{anyhow, Result};
use engine::Engine;
use ort::session::Session;
use ort::value::Tensor;
use std::path::Path;
use std::sync::Mutex;
use tokenizers::{PaddingParams, Tokenizer, TruncationParams, TruncationStrategy};

/// Calibrated on 16 labelled fixture claims (false ≤ 0.041, true ≥ 0.256); re-check on the real corpus.
pub const DEFAULT_TAU: f32 = 0.15;
const CHUNK_TOKENS: usize = 400;
const MAX_LEN: usize = 512;
const BATCH: usize = 8;

pub struct Verifier {
    session: Mutex<Session>,
    tok: Tokenizer,
    /// Same tokenizer without truncation/padding, for counting and chunking whole pages.
    raw: Tokenizer,
    inputs: Vec<String>,
    tau: f32,
}

impl Verifier {
    pub fn load(model_dir: &Path, tau: f32) -> Result<Verifier> {
        // CUDA when onnxruntime can load it, otherwise ort falls back to CPU.
        let model = model_dir.join("model.onnx");
        let env = engine::ort_env()?;
        // GPU first; when llama-server leaves too little VRAM the CUDA session fails to allocate, so retry on CPU.
        let gpu = Session::builder(&env)?
            .with_execution_providers([ort::ep::CUDA::default()
                // 6 GB card shared with llama-server: grow the arena only as needed.
                .with_arena_extend_strategy(ort::ep::ArenaExtendStrategy::SameAsRequested)
                .build()
                .error_on_failure()])
            .map_err(|e| anyhow!("ort: {e}"))
            .and_then(|mut b| b.commit_from_file(&model).map_err(|e| anyhow!("ort: {e}")));
        let session = match gpu {
            Ok(s) => s,
            Err(e) => {
                eprintln!("verifier: CUDA unavailable ({e}); using CPU");
                Session::builder(&env)?.commit_from_file(&model)?
            }
        };
        let inputs = session.inputs().iter().map(|o| o.name().to_string()).collect();
        let mut raw = Tokenizer::from_file(model_dir.join("tokenizer.json")).map_err(|e| anyhow!(e))?;
        raw.with_truncation(None).map_err(|e| anyhow!(e))?; // the exported tokenizer.json ships with truncation at 512
        let mut tok = raw.clone();
        tok.with_truncation(Some(TruncationParams { max_length: MAX_LEN, strategy: TruncationStrategy::OnlyFirst, ..Default::default() }))
            .map_err(|e| anyhow!(e))?;
        tok.with_padding(Some(PaddingParams::default()));
        Ok(Verifier { session: Mutex::new(session), tok, raw, inputs, tau })
    }

    pub fn token_len(&self, text: &str) -> usize {
        self.raw.encode(text, false).map_or(0, |e| e.len())
    }

    /// Windows of ≤ 400 tokens, cut at token offsets.
    pub fn chunk(&self, text: &str) -> Vec<String> {
        let Ok(enc) = self.raw.encode(text, false) else { return vec![text.to_string()] };
        let offs = enc.get_offsets();
        if offs.len() <= CHUNK_TOKENS {
            return vec![text.to_string()];
        }
        offs.chunks(CHUNK_TOKENS)
            .filter_map(|w| text.get(w.first()?.0..w.last()?.1))
            .map(str::to_string)
            .collect()
    }

    /// P(supported) for each `(premise chunk, claim)` pair.
    pub fn score(&self, pairs: &[(String, String)]) -> Result<Vec<f32>> {
        let mut out = Vec::with_capacity(pairs.len());
        for batch in pairs.chunks(BATCH) {
            let encs = self.tok.encode_batch(batch.to_vec(), true).map_err(|e| anyhow!(e))?;
            let (b, l) = (encs.len(), encs[0].len());
            let col = |f: &dyn Fn(&tokenizers::Encoding) -> &[u32]| -> Vec<i64> {
                encs.iter().flat_map(|e| f(e).iter().map(|&x| x as i64)).collect()
            };
            let mut feed = Vec::new();
            for name in &self.inputs {
                let data = match name.as_str() {
                    "input_ids" => col(&|e| e.get_ids()),
                    "attention_mask" => col(&|e| e.get_attention_mask()),
                    "token_type_ids" => col(&|e| e.get_type_ids()),
                    other => return Err(anyhow!("unexpected model input {other}")),
                };
                feed.push((name.clone(), Tensor::from_array(([b, l], data))?));
            }
            let mut s = self.session.lock().map_err(|_| anyhow!("verifier poisoned"))?;
            let res = s.run(feed)?;
            // fp32 or fp16 export (the fp16 one fits beside llama-server in 6 GB).
            let logits: Vec<f32> = match res["logits"].try_extract_tensor::<f32>() {
                Ok((_, l)) => l.to_vec(),
                Err(_) => res["logits"].try_extract_tensor::<half::f16>()?.1.iter().map(|x| x.to_f32()).collect(),
            };
            out.extend(logits.chunks(2).map(|z| 1.0 / (1.0 + (z[0] - z[1]).exp()))); // softmax(z)[1]
        }
        Ok(out)
    }

    /// Score = max over every chunk of every cited page (each prefixed with its document title) and, for
    /// claims citing several pages, over the best chunk of each page joined into one premise.
    pub fn verify(&self, engine: &Engine, claims: &mut [Claim]) -> Result<()> {
        // Pass 1: single chunks. owner = (claim, page index within the claim).
        let mut pairs = Vec::new();
        let mut owner = Vec::new();
        for (i, c) in claims.iter().enumerate() {
            for (j, p) in engine.read_pages(&c.page_ids)?.into_iter().enumerate() {
                // Pages rarely repeat who they are about; the title supplies the entity.
                let title = p.doc_title.as_deref().unwrap_or(&p.doc_id).to_string();
                for ch in self.chunk(&p.body()) {
                    pairs.push((format!("Document: {title}\n\n{ch}"), c.text.clone()));
                    owner.push((i, j));
                }
            }
        }
        let scores = self.score(&pairs)?;
        let mut best = vec![0.0f32; claims.len()];
        let mut best_chunk: std::collections::BTreeMap<(usize, usize), (f32, usize)> = Default::default();
        for (k, (&(i, j), &s)) in owner.iter().zip(&scores).enumerate() {
            best[i] = best[i].max(s);
            let e = best_chunk.entry((i, j)).or_insert((s, k));
            if s > e.0 {
                *e = (s, k);
            }
        }
        // Pass 2: multi-page claims against their pages' best chunks joined.
        let mut joined = Vec::new();
        let mut joined_owner = Vec::new();
        for (i, c) in claims.iter().enumerate() {
            let parts: Vec<&str> = best_chunk.range((i, 0)..(i + 1, 0)).map(|(_, &(_, k))| pairs[k].0.as_str()).collect();
            if parts.len() >= 2 {
                joined.push((parts.join("\n\n"), c.text.clone()));
                joined_owner.push(i);
            }
        }
        for (i, s) in joined_owner.into_iter().zip(self.score(&joined)?) {
            best[i] = best[i].max(s);
        }
        for (c, s) in claims.iter_mut().zip(best) {
            c.score = Some(s);
            c.verdict = Some(if s >= self.tau { Verdict::Verified } else { Verdict::Unverified });
        }
        Ok(())
    }
}
