use engine::{load_jsonl, Page};
use std::path::Path;

fn fixtures() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../contracts/fixtures"))
}

#[test]
fn loads_fixture_pages() {
    let pages: Vec<Page> = load_jsonl(&fixtures().join("pages.jsonl")).unwrap();
    assert!(pages.len() >= 5);
    for p in &pages {
        assert_eq!(p.page_id, format!("{}:p{}", p.doc_id, p.page_no));
    }
    let p3 = pages.iter().find(|p| p.page_id == "acme-ar-2023:p3").unwrap();
    assert!(p3.text.contains("₹1,250 crore"));
}

#[test]
fn bad_line_reports_line_number() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.jsonl");
    let good = std::fs::read_to_string(fixtures().join("pages.jsonl")).unwrap();
    let first = good.lines().next().unwrap();
    std::fs::write(&path, format!("{first}\n{{oops\n")).unwrap();
    let err = load_jsonl::<Page>(&path).unwrap_err();
    assert!(format!("{err:#}").contains("line 2"), "got: {err:#}");
}
