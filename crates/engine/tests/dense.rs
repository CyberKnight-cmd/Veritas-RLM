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

#[test]
fn embedders_are_chosen_by_name_with_their_dimensions() {
    assert_eq!(engine::dense::model_info("BAAI/bge-m3").unwrap().1, 1024);
    assert_eq!(engine::dense::model_info("xenova/BGE-small-en-v1.5").unwrap().1, 384, "names match case-insensitively");
    let e = engine::dense::model_info("no/such-model").unwrap_err().to_string();
    assert!(e.contains("BAAI/bge-m3"), "the error lists what is supported: {e}");
}
