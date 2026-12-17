use engine::{load_jsonl, Page, PageStore};
use std::path::Path;

fn pages() -> Vec<Page> {
    let p = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../contracts/fixtures/pages.jsonl"));
    load_jsonl(p).unwrap()
}

fn built() -> (tempfile::TempDir, PageStore, Vec<Page>) {
    let pages = pages();
    let dir = tempfile::tempdir().unwrap();
    PageStore::build(&pages, dir.path()).unwrap();
    let store = PageStore::open(dir.path()).unwrap();
    (dir, store, pages)
}

#[test]
fn roundtrip_get() {
    let (_d, store, _) = built();
    let p = store.get("acme-ar-2023:p7").unwrap();
    assert!(p.text.contains("clause 4.2(b)"));
}

#[test]
fn missing_id_is_none() {
    let (_d, store, _) = built();
    assert!(store.get("nope:p1").is_none());
}

#[test]
fn page_ids_preserve_input_order() {
    let (_d, store, pages) = built();
    let want: Vec<_> = pages.iter().map(|p| p.page_id.clone()).collect();
    assert_eq!(store.page_ids(), want.as_slice());
    assert_eq!(store.iter().count(), pages.len());
}
