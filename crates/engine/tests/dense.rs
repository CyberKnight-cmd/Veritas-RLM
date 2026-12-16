use engine::{load_jsonl, Dense, Embedder, Page};
use std::path::Path;

#[test]
#[ignore = "downloads BGE-M3 (~2.3 GB)"]
fn paraphrase_finds_revenue_page() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let pages: Vec<Page> = load_jsonl(&root.join("contracts/fixtures/pages.jsonl")).unwrap();
    let emb = Embedder::new(&root.join("models/fastembed"), false).unwrap();
    let dir = tempfile::tempdir().unwrap();
    Dense::build(&pages, &emb, dir.path(), &mut |_, _| {}).unwrap();
    let dense = Dense::open(dir.path()).unwrap();
    let q = emb.embed(&["how much did Acme earn from sales in 2024".to_string()]).unwrap();
    let hits = dense.search(&q[0], 3).unwrap();
    assert!(hits.iter().any(|(id, _)| id == "acme-ar-2024:p4"), "{hits:?}");
}
