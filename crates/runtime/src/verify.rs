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
const GPU_RETRY: std::time::Duration = std::time::Duration::from_secs(60);

fn gpu_session(model: &Path) -> Result<Session> {
    Session::builder(&engine::ort_env()?)?
        .with_execution_providers([ort::ep::CUDA::default()
            // 6 GB card shared with llama-server: grow the arena only as needed.
            .with_arena_extend_strategy(ort::ep::ArenaExtendStrategy::SameAsRequested)
            .build()
            .error_on_failure()])
        .map_err(|e| anyhow!("ort: {e}"))
        .and_then(|mut b| b.commit_from_file(model).map_err(|e| anyhow!("ort: {e}")))
}

pub struct Verifier {
    session: Mutex<Session>,
    /// The CPU model, to rebuild the session on when the GPU runs out of memory mid-run.
    model: std::path::PathBuf,
    on_cpu: std::sync::atomic::AtomicBool,
    /// The GPU model, when the GPU is wanted (questions), and when to try it again after a fallback: one busy
    /// moment must not leave a whole session on the slow CPU.
    gpu_model: Option<std::path::PathBuf>,
    retry_gpu_at: Mutex<Option<std::time::Instant>>,
    tok: Tokenizer,
    /// Same tokenizer without truncation/padding, for counting and chunking whole pages.
    raw: Tokenizer,
    inputs: Vec<String>,
    tau: f32,
}

/// The model the CPU runs: an fp32 export in `<dir>-fp32` when there is one (ONNX Runtime has no fast fp16
/// kernels on CPU, so the fp16 export that fits the GPU is ~3x slower there), else the same model.
pub fn cpu_model(model_dir: &Path) -> std::path::PathBuf {
    let name = model_dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let fp32 = model_dir.with_file_name(format!("{name}-fp32")).join("model.onnx");
    if fp32.exists() { fp32 } else { model_dir.join("model.onnx") }
}

fn logits(s: &mut Session, feed: Vec<(String, Tensor<i64>)>) -> Result<Vec<f32>> {
    let res = s.run(feed)?;
    // fp32 or fp16 export (the fp16 one fits beside llama-server in 6 GB).
    Ok(match res["logits"].try_extract_tensor::<f32>() {
        Ok((_, l)) => l.to_vec(),
        Err(_) => res["logits"].try_extract_tensor::<half::f16>()?.1.iter().map(|x| x.to_f32()).collect(),
    })
}

/// The first line of an ort error, cut short: the full text is a page of CUDA internals.
fn brief(e: &dyn std::fmt::Display) -> String {
    e.to_string().lines().next().unwrap_or_default().chars().take(80).collect()
}

impl Verifier {
    /// GPU first, CPU when the GPU is busy: for questions, where the deadline needs the GPU.
    pub fn load(model_dir: &Path, tau: f32) -> Result<Verifier> {
        Self::load_on(model_dir, tau, true)
    }

    /// CPU only: for background work (summaries), so it never takes the GPU from the app's questions.
    pub fn load_cpu(model_dir: &Path, tau: f32) -> Result<Verifier> {
        Self::load_on(model_dir, tau, false)
    }

    fn load_on(model_dir: &Path, tau: f32, gpu: bool) -> Result<Verifier> {
        // CUDA when onnxruntime can load it, otherwise ort falls back to CPU.
        let model = model_dir.join("model.onnx");
        let env = engine::ort_env()?;
        if !gpu {
            let session = Session::builder(&env)?.commit_from_file(cpu_model(model_dir))?;
            return Self::finish(model_dir, tau, session, true, None);
        }
        // GPU first; when llama-server leaves too little VRAM the CUDA session fails to allocate, so retry on CPU.
        let (session, on_cpu) = match gpu_session(&model) {
            Ok(s) => (s, false),
            Err(e) => {
                // The full ort error is a page of text; the cause is nearly always llama-server holding the VRAM.
                eprintln!("verifier: GPU busy, using CPU ({})", brief(&e));
                (Session::builder(&env)?.commit_from_file(cpu_model(model_dir))?, true)
            }
        };
        Self::finish(model_dir, tau, session, on_cpu, Some(model))
    }

    fn finish(model_dir: &Path, tau: f32, session: Session, on_cpu: bool, gpu_model: Option<std::path::PathBuf>) -> Result<Verifier> {
        let retry = (on_cpu && gpu_model.is_some()).then(|| std::time::Instant::now() + GPU_RETRY);
        let inputs = session.inputs().iter().map(|o| o.name().to_string()).collect();
        let mut raw = Tokenizer::from_file(model_dir.join("tokenizer.json")).map_err(|e| anyhow!(e))?;
        raw.with_truncation(None).map_err(|e| anyhow!(e))?; // the exported tokenizer.json ships with truncation at 512
        let mut tok = raw.clone();
        tok.with_truncation(Some(TruncationParams { max_length: MAX_LEN, strategy: TruncationStrategy::OnlyFirst, ..Default::default() }))
            .map_err(|e| anyhow!(e))?;
        tok.with_padding(Some(PaddingParams::default()));
        Ok(Verifier { session: Mutex::new(session), model: cpu_model(model_dir), on_cpu: on_cpu.into(), gpu_model, retry_gpu_at: Mutex::new(retry), tok, raw, inputs, tau })
    }

    /// After a fallback, tries the GPU again once its retry time has come (a failed try costs about a second).
    fn back_to_gpu(&self) {
        use std::sync::atomic::Ordering::SeqCst;
        let (Some(model), Ok(mut at)) = (&self.gpu_model, self.retry_gpu_at.lock()) else { return };
        if !self.on_cpu.load(SeqCst) || at.is_none_or(|t| std::time::Instant::now() < t) {
            return;
        }
        match (gpu_session(model), self.session.lock()) {
            (Ok(g), Ok(mut s)) => {
                *s = g;
                self.on_cpu.store(false, SeqCst);
                *at = None;
                eprintln!("verifier: back on the GPU");
            }
            _ => *at = Some(std::time::Instant::now() + GPU_RETRY),
        }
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
        self.back_to_gpu();
        let mut out = Vec::with_capacity(pairs.len());
        for batch in pairs.chunks(BATCH) {
            let encs = self.tok.encode_batch(batch.to_vec(), true).map_err(|e| anyhow!(e))?;
            let (b, l) = (encs.len(), encs[0].len());
            let col = |f: &dyn Fn(&tokenizers::Encoding) -> &[u32]| -> Vec<i64> {
                encs.iter().flat_map(|e| f(e).iter().map(|&x| x as i64)).collect()
            };
            let feed = || -> Result<Vec<(String, Tensor<i64>)>> {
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
                Ok(feed)
            };
            let mut s = self.session.lock().map_err(|_| anyhow!("verifier poisoned"))?;
            let logits = match logits(&mut s, feed()?) {
                Ok(l) => l,
                // The GPU session can start fine and still run out of memory: move to the CPU, and try the GPU again later.
                Err(e) if !self.on_cpu.swap(true, std::sync::atomic::Ordering::SeqCst) => {
                    eprintln!("verifier: GPU out of memory, continuing on CPU ({})", brief(&e));
                    *s = Session::builder(&engine::ort_env()?)?.commit_from_file(&self.model)?;
                    if let Ok(mut at) = self.retry_gpu_at.lock() {
                        *at = Some(std::time::Instant::now() + GPU_RETRY);
                    }
                    logits(&mut s, feed()?)?
                }
                Err(e) => return Err(e),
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
        let mut bodies = vec![Vec::new(); claims.len()];
        for (i, c) in claims.iter().enumerate() {
            for (j, p) in engine.read_pages(&c.page_ids)?.into_iter().enumerate() {
                bodies[i].push(p.body());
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
        for ((c, s), pages) in claims.iter_mut().zip(best).zip(&bodies) {
            // MiniCheck reads table rows poorly; a claim whose every figure sits on a matching line is supported.
            let s = if s < self.tau && figures_on_page(&c.text, pages) { self.tau } else { s };
            c.score = Some(s);
            c.verdict = Some(if s >= self.tau { Verdict::Verified } else { Verdict::Unverified });
        }
        Ok(())
    }
}

const STOP: [&str; 20] = ["with", "were", "that", "from", "this", "have", "been", "which", "their", "they", "period", "ending",
    "year", "years", "fiscal", "million", "billion", "thousand", "thousands", "company"];

/// Figures in `s` other than years, commas dropped ("(27,819)" -> "27819"). Fiscal years ("2026-27") are years.
fn figures(s: &str) -> Vec<String> {
    static FY: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\b(19|20)\d\d[-–/](\d\d){1,2}\b").expect("static"));
    FY.replace_all(s, " ")
        .split(|ch: char| !(ch.is_ascii_digit() || ch == ',' || ch == '.'))
        .map(|t| t.trim_matches(|ch| ch == ',' || ch == '.').replace(',', ""))
        .filter(|t| t.starts_with(|ch: char| ch.is_ascii_digit()))
        .filter(|t| !(t.len() == 4 && (t.starts_with("19") || t.starts_with("20"))))
        .collect()
}

fn words(s: &str) -> std::collections::HashSet<String> {
    s.split(|ch: char| !ch.is_alphabetic()).filter(|w| w.len() >= 4).map(str::to_lowercase).filter(|w| !STOP.contains(&w.as_str())).collect()
}

/// Years in `s` as written, "FY" dropped: "2019", "2026-27".
fn years(s: &str) -> Vec<String> {
    static Y: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\b(?:FY)?((?:19|20)\d\d(?:[-–/](?:\d\d){1,2})?)\b").expect("static"));
    Y.captures_iter(s).map(|c| c[1].replace('–', "-").replace('/', "-")).collect()
}

/// True when the claim has a figure and each one appears on a page line that shares a word with the claim,
/// so "Revenue was $52" does not pass on a "Sales 52" row. A claim that names years must also place each
/// figure in one of them: the year is on the row itself, or the figure sits under that year in the nearest
/// header line above (columns counted from the right), so "2024 was 80" fails where 80 is the 2023 column.
/// shortcut: a claim naming two years accepts a figure under either; pair figures with years if swaps show up.
pub fn figures_on_page(claim: &str, pages: &[impl AsRef<str>]) -> bool {
    let (nums, cw, cy) = (figures(claim), words(claim), years(claim));
    let placed = |lines: &[&str], i: usize, n: &str| {
        if cy.is_empty() || years(lines[i]).iter().any(|y| cy.contains(y)) {
            return true;
        }
        let row = figures(lines[i]);
        let Some(header) = lines[..i].iter().rev().take(40).map(|l| years(l)).find(|y| y.len() >= 2) else { return false };
        row.iter().rev().enumerate().any(|(r, f)| f == n && header.iter().rev().nth(r).is_some_and(|y| cy.contains(y)))
    };
    !nums.is_empty()
        && nums.iter().all(|n| {
            pages.iter().any(|p| {
                let lines: Vec<&str> = p.as_ref().lines().collect();
                // A table row's figures may wrap onto the line below its label.
                (0..lines.len()).any(|i| {
                    figures(lines[i]).contains(n) && lines[i.saturating_sub(1)..=i].iter().any(|l| !words(l).is_disjoint(&cw)) && placed(&lines, i, n)
                })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::{brief, cpu_model, figures_on_page, Verifier, DEFAULT_TAU};
    use anyhow::anyhow;

    #[test]
    #[ignore = "needs models/minicheck"]
    fn background_verifier_never_takes_the_gpu() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/minicheck");
        let v = Verifier::load_cpu(&dir, DEFAULT_TAU).unwrap();
        assert!(v.on_cpu.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    #[ignore = "needs models/minicheck and a free GPU"]
    fn a_verifier_that_fell_back_returns_to_the_gpu_when_it_is_free() {
        use std::sync::atomic::Ordering::SeqCst;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/minicheck");
        let v = Verifier::load(&dir, DEFAULT_TAU).unwrap();
        v.on_cpu.store(true, SeqCst);
        *v.retry_gpu_at.lock().unwrap() = Some(std::time::Instant::now());
        v.score(&[("Revenue was 5.".into(), "Revenue was 5.".into())]).unwrap();
        assert!(!v.on_cpu.load(SeqCst));
        assert!(v.retry_gpu_at.lock().unwrap().is_none());
    }

    #[test]
    fn gpu_errors_are_cut_to_one_short_line() {
        let e = anyhow!("CUDA failure 2: out of memory {}\nstack trace...", "x".repeat(200));
        let b = brief(&e);
        assert!(b.starts_with("CUDA failure 2") && b.chars().count() == 80 && !b.contains('\n'));
    }

    #[test]
    fn the_cpu_fallback_prefers_an_fp32_export_beside_the_fp16_one() {
        let t = tempfile::tempdir().unwrap();
        let (fp16, fp32) = (t.path().join("minicheck"), t.path().join("minicheck-fp32"));
        std::fs::create_dir_all(&fp16).unwrap();
        assert_eq!(cpu_model(&fp16), fp16.join("model.onnx"), "no fp32 export: the CPU runs the one there is");
        std::fs::create_dir_all(&fp32).unwrap();
        std::fs::write(fp32.join("model.onnx"), b"").unwrap();
        assert_eq!(cpu_model(&fp16), fp32.join("model.onnx"));
    }

    const BESTBUY: &str = "Square Footage 2019 2018\nTotal square footage 38,658 39,011\nStores 1,238";
    const JPM: &str = "Reductions:\nSales 52 9\nTotal reductions 1,036 1,194";

    #[test]
    fn figures_on_a_line_sharing_a_claim_word_count() {
        assert!(figures_on_page("Fiscal 2019 total square footage was 38,658 (in thousands).", &[BESTBUY]));
        assert!(figures_on_page("Net loss was $1.5 billion, or (27,819) thousand.", &["Net loss of $1.5 billion\nNet loss (27,819)"]));
    }

    #[test]
    fn a_figure_on_an_unrelated_line_does_not() {
        assert!(!figures_on_page("Revenue was $52 USD for the period ending 2023.", &[JPM]));
    }

    #[test]
    fn every_figure_must_be_found() {
        assert!(!figures_on_page("Total square footage was 38,658 and stores were 1,300.", &[BESTBUY]));
        assert!(!figures_on_page("Capital expenditure was 1,600.", &["Capital expenditure (1,577)"]));
    }

    #[test]
    fn fiscal_years_are_years_and_a_row_may_wrap_onto_the_next_line() {
        let page = "2024-25 2025-26 2025-26 2026-27\nFiscal Deficit 1574431 1568936 1558492 1695768\n(4.8) (4.4) (4.4) (4.3)\nRevenue Deficit 564296";
        assert!(figures_on_page("The fiscal deficit for 2026-27 (Budget Estimates) is ₹1695768 crore, which is 4.3% of GDP.", &[page]));
        assert!(!figures_on_page("The fiscal deficit for 2026-27 is 4.9% of GDP.", &[page]));
    }

    #[test]
    fn years_alone_prove_nothing() {
        assert!(!figures_on_page("Square footage grew in 2019.", &["Square footage 2019 2018"]));
    }

    #[test]
    fn a_figure_from_another_years_column_does_not_count() {
        let page = "Revenue       2024    2023\n               100      80\n";
        assert!(!figures_on_page("Revenue in 2024 was 80.", &[page]), "80 sits under 2023");
        assert!(figures_on_page("Revenue in 2024 was 100.", &[page]));
        assert!(figures_on_page("Revenue in 2023 was 80.", &[page]));
    }

    #[test]
    fn a_dated_claim_needs_the_year_on_its_line_or_a_header_to_place_it() {
        assert!(!figures_on_page("Revenue in 2024 was 100.", &["Revenue 100 80"]), "no header: which column is 2024 is unknown");
        assert!(figures_on_page("Revenue in 2024 was 100.", &["In 2024 revenue reached 100."]));
        let page = "2024-25 2025-26 2025-26 2026-27\nFiscal Deficit 1574431 1568936 1558492 1695768";
        assert!(!figures_on_page("The fiscal deficit for 2026-27 is ₹1574431 crore.", &[page]), "that is the 2024-25 column");
    }
}
