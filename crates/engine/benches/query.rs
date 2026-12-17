use criterion::{criterion_group, criterion_main, Criterion};
use engine::Engine;
use std::path::Path;

fn bench(c: &mut Criterion) {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    std::env::set_var("VERITAS_EMBED_CACHE", root.join("models/fastembed"));
    let dir = tempfile::tempdir().unwrap();
    let fx = root.join("contracts/fixtures");
    Engine::build(&fx.join("pages.jsonl"), Some(&fx.join("facts.jsonl")), dir.path()).unwrap();
    let e = Engine::open(dir.path()).unwrap();
    let ids: Vec<String> = e.store().page_ids().iter().cycle().take(20).cloned().collect();
    c.bench_function("lexical_scan terms", |b| b.iter(|| e.lexical_scan(&["revenue"], None, None, 30).unwrap()));
    c.bench_function("lexical_scan regex", |b| {
        b.iter(|| e.lexical_scan(&[], Some(r"(?i)\b(unless|notwithstanding)\b"), None, 30).unwrap())
    });
    c.bench_function("hybrid_search incl. query embedding", |b| b.iter(|| e.hybrid_search("Acme revenue FY2023", 20, 4).unwrap()));
    c.bench_function("read_pages(20)", |b| b.iter(|| e.read_pages(&ids).unwrap()));
}

criterion_group!(benches, bench);
criterion_main!(benches);
