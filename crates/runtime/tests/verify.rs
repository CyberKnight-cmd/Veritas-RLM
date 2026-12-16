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
    V.get_or_init(|| Verifier::load(&root().join("models/minicheck"), runtime::verify::DEFAULT_TAU).unwrap())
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

#[test]
#[ignore = "needs models/minicheck + BGE-M3"]
fn multi_page_claim_verifies_against_joined_pages() {
    let mut c = vec![Claim::new(
        "Acme's FY2023 revenue from operations was first reported as ₹1,250 crore and later restated as ₹1,205 crore.",
        vec!["acme-ar-2023:p3".into(), "acme-ar-2024:p2".into()],
    )];
    verifier().verify(engine(), &mut c).unwrap();
    assert_eq!(c[0].verdict, Some(Verdict::Verified), "score {:?}", c[0].score);
}

/// Prints score distributions for labelled fixture claims; used to pick τ (RT-R6).
#[test]
#[ignore = "calibration report"]
fn calibration_report() {
    let t = |s: &str, p: &[&str]| Claim::new(s, p.iter().map(|x| x.to_string()).collect());
    let truths = vec![
        t("Acme's FY2023 revenue from operations was ₹1,250 crore.", &["acme-ar-2023:p3"]),
        t("Acme reported revenue from operations of ₹1,410 crore for FY2024.", &["acme-ar-2024:p4"]),
        t("Acme restated its FY2023 revenue from operations to ₹1,205 crore.", &["acme-ar-2024:p2"]),
        t("The delivery penalty does not apply when the delay is caused by force majeure as defined in clause 4.2(b).", &["acme-ar-2023:p7"]),
        t("Deliveries are due within 45 days of the purchase order.", &["acme-ar-2023:p7"]),
        t("Small enterprises with fewer than 50 employees are exempt.", &["state-policy-2022:p2"]),
        t("Acme's FY2023 revenue from operations was first reported as ₹1,250 crore and later restated as ₹1,205 crore.", &["acme-ar-2023:p3", "acme-ar-2024:p2"]),
        t("Acme's revenue from operations rose from ₹1,250 crore in FY2023 to ₹1,410 crore in FY2024.", &["acme-ar-2023:p3", "acme-ar-2024:p4"]),
    ];
    let falses = vec![
        t("Acme's FY2023 revenue was ₹3,000 crore.", &["acme-ar-2023:p3"]),
        t("Acme's FY2024 revenue from operations was ₹1,250 crore.", &["acme-ar-2024:p4"]),
        t("The delivery penalty applies even when the delay is caused by force majeure.", &["acme-ar-2023:p7"]),
        t("Deliveries are due within 90 days of the purchase order.", &["acme-ar-2023:p7"]),
        t("Small enterprises with fewer than 50 employees must pay the levy.", &["state-policy-2022:p2"]),
        t("The delivery penalty does not apply for small enterprises with fewer than 50 employees.", &["state-policy-2022:p2"]),
        t("Acme's FY2023 revenue was never restated.", &["acme-ar-2023:p3", "acme-ar-2024:p2"]),
        t("Acme's revenue fell from FY2023 to FY2024.", &["acme-ar-2023:p3", "acme-ar-2024:p4"]),
    ];
    for (label, mut set) in [("TRUE ", truths), ("FALSE", falses)] {
        verifier().verify(engine(), &mut set).unwrap();
        for c in &set {
            eprintln!("{label} {:.3}  {}", c.score.unwrap(), c.text);
        }
    }
}
