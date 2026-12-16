use runtime::answer::{Claim, Verdict};
use runtime::verify::Verifier;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

fn root() -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).to_path_buf()
}

fn verifier() -> &'static Verifier {
    static V: OnceLock<Verifier> = OnceLock::new();
    V.get_or_init(|| Verifier::load(&root().join("models/minicheck"), 0.5).unwrap())
}

fn engine() -> &'static engine::Engine {
    static E: OnceLock<(tempfile::TempDir, engine::Engine)> = OnceLock::new();
    &E.get_or_init(|| {
        std::env::set_var("VERITAS_EMBED_CACHE", root().join("models/fastembed"));
        let d = tempfile::tempdir().unwrap();
        engine::Engine::build(&root().join("contracts/fixtures/pages.jsonl"), None, d.path()).unwrap();
        let e = engine::Engine::open(d.path()).unwrap();
        (d, e)
    })
    .1
}

#[test]
#[ignore = "needs models/minicheck"]
fn chunks_are_bounded() {
    let v = verifier();
    let text = "word ".repeat(2000);
    let chunks = v.chunk(&text);
    assert!(chunks.len() >= 5);
    assert!(chunks.iter().all(|c| v.token_len(c) <= 400));
}

fn one(text: &str) -> Claim {
    let mut c = vec![Claim::new(text, vec!["acme-ar-2023:p3".into()])];
    verifier().verify(engine(), &mut c).unwrap();
    c.remove(0)
}

#[test]
#[ignore = "needs models/minicheck + BGE-M3"]
fn supported_claim_verifies() {
    let c = one("Acme's FY2023 revenue from operations was ₹1,250 crore.");
    assert_eq!(c.verdict, Some(Verdict::Verified), "score {:?}", c.score);
}

#[test]
#[ignore = "needs models/minicheck + BGE-M3"]
fn false_claim_fails() {
    let c = one("Acme's FY2023 revenue was ₹3,000 crore.");
    assert_eq!(c.verdict, Some(Verdict::Unverified), "score {:?}", c.score);
}

#[test]
#[ignore = "needs models/minicheck + BGE-M3"]
fn forty_claims_under_budget() {
    let mut claims: Vec<Claim> = (0..40)
        .map(|i| Claim::new(format!("Acme revenue claim number {i} was ₹1,250 crore."), vec!["acme-ar-2023:p3".into()]))
        .collect();
    verifier().verify(engine(), &mut claims[..1]).unwrap(); // warm-up
    let t = Instant::now();
    verifier().verify(engine(), &mut claims).unwrap();
    let ms = t.elapsed().as_millis();
    eprintln!("40 claims: {ms} ms");
    assert!(ms < 1500, "{ms} ms");
}
