//! MiniCheck-DeBERTa-v3-Large (ONNX via ort) claim verifier (FR-VER-1…3).
use crate::answer::{Claim, Verdict};
use anyhow::{anyhow, Result};
use engine::Engine;
use ort::session::Session;
use ort::value::Tensor;
use std::path::Path;
use std::sync::Mutex;
use tokenizers::{PaddingParams, Tokenizer, TruncationParams, TruncationStrategy};

const CHUNK_TOKENS: usize = 400;
const MAX_LEN: usize = 512;
const BATCH: usize = 16;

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
        let ort_err = |e: ort::Error<ort::session::builder::SessionBuilder>| anyhow!("ort: {e}");
        let session = Session::builder(&engine::ort_env()?)?
            .with_execution_providers([ort::ep::CUDA::default().build()])
            .map_err(ort_err)?
            .commit_from_file(model_dir.join("model.onnx"))?;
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
            let (_, logits) = res["logits"].try_extract_tensor::<f32>()?;
            out.extend(logits.chunks(2).map(|z| 1.0 / (1.0 + (z[0] - z[1]).exp()))); // softmax(z)[1]
        }
        Ok(out)
    }

    /// Max score over all chunks of the cited pages (each prefixed with its document title); sets `score` and `verdict`.
    pub fn verify(&self, engine: &Engine, claims: &mut [Claim]) -> Result<()> {
        let mut pairs = Vec::new();
        let mut owner = Vec::new();
        for (i, c) in claims.iter().enumerate() {
            for p in engine.read_pages(&c.page_ids)? {
                // Pages rarely repeat who they are about; the title supplies the entity.
                let title = p.doc_title.as_deref().unwrap_or(&p.doc_id);
                for ch in self.chunk(&p.body()) {
                    pairs.push((format!("Document: {title}\n\n{ch}"), c.text.clone()));
                    owner.push(i);
                }
            }
        }
        let scores = self.score(&pairs)?;
        let mut best = vec![0.0f32; claims.len()];
        for (i, s) in owner.into_iter().zip(scores) {
            best[i] = best[i].max(s);
        }
        for (c, s) in claims.iter_mut().zip(best) {
            c.score = Some(s);
            c.verdict = Some(if s >= self.tau { Verdict::Verified } else { Verdict::Unverified });
        }
        Ok(())
    }
}
