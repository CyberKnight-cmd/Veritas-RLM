use engine::{lexical, Engine};
use std::path::Path;
use std::sync::OnceLock;

fn engine() -> &'static Engine {
    static E: OnceLock<(tempfile::TempDir, Engine)> = OnceLock::new();
    &E.get_or_init(|| {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        std::env::set_var("VERITAS_EMBED_CACHE", root.join("models/fastembed"));
        let dir = tempfile::tempdir().unwrap();
        let fx = root.join("contracts/fixtures");
        Engine::build(&fx.join("pages.jsonl"), Some(&fx.join("facts.jsonl")), dir.path()).unwrap();
        let e = Engine::open(dir.path()).unwrap();
        (dir, e)
    })
    .1
}

#[test]
#[ignore = "needs BGE-M3"]
fn hybrid_returns_both_acme_years() {
    let h = engine().hybrid_search("Acme revenue FY2023", 10, 4).unwrap();
    let ids: Vec<_> = h.iter().map(|h| h.page_id.as_str()).collect();
    assert!(ids.contains(&"acme-ar-2023:p3") && ids.contains(&"acme-ar-2024:p2"), "{ids:?}");
}

#[test]
#[ignore = "needs BGE-M3"]
fn no_lexical_hits_still_returns_dense() {
    let e = engine();
    assert_eq!(e.hybrid_search("zzqx unrelated gibberish", 5, 4).unwrap().len(), 5);
    assert!(e.lexical_scan(&["zzqx"], None, None, 10).unwrap().is_empty());
}

#[test]
#[ignore = "needs BGE-M3"]
fn facts_lookup_by_metric() {
    assert!(engine().facts_lookup(None, Some("revenue"), None, 10).unwrap().len() >= 2);
}

#[test]
#[ignore = "needs BGE-M3"]
fn read_pages_skips_unknown() {
    let p = engine().read_pages(&["acme-ar-2023:p7".into(), "nope:p1".into()]).unwrap();
    assert_eq!(p.len(), 1);
    assert!(lexical::tokens(&p[0].text).contains(&"4.2(b)".to_string()));
}

#[test]
#[ignore = "needs BGE-M3"]
fn build_reports_embedding_progress_up_to_every_page() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    std::env::set_var("VERITAS_EMBED_CACHE", root.join("models/fastembed"));
    let (dir, fx) = (tempfile::tempdir().unwrap(), root.join("contracts/fixtures"));
    let mut seen = Vec::new();
    Engine::build_with(&fx.join("pages.jsonl"), None, dir.path(), &mut |done, total| seen.push((done, total))).unwrap();
    let total = seen.last().unwrap().1;
    assert_eq!(seen.last(), Some(&(total, total)));
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "{seen:?}");
}

#[test]
fn opening_a_workspace_with_no_index_says_what_to_do() {
    let t = tempfile::tempdir().unwrap();
    let e = engine::Engine::open(&t.path().join("index")).err().expect("no index must fail");
    assert!(e.to_string().contains("veritas add"), "{e}");
}
