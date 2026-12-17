use engine::{lexical, load_jsonl, Lexical, Page, PageStore};
use std::collections::HashSet;
use std::path::Path;

fn setup() -> (tempfile::TempDir, Lexical, PageStore) {
    let p = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../contracts/fixtures/pages.jsonl"));
    let pages: Vec<Page> = load_jsonl(p).unwrap();
    let dir = tempfile::tempdir().unwrap();
    PageStore::build(&pages, dir.path()).unwrap();
    Lexical::build(&pages, &dir.path().join("tantivy")).unwrap();
    let lex = Lexical::open(&dir.path().join("tantivy")).unwrap();
    let store = PageStore::open(dir.path()).unwrap();
    (dir, lex, store)
}

fn ids(h: &[engine::Hit]) -> HashSet<String> {
    h.iter().map(|h| h.page_id.clone()).collect()
}

#[test]
fn tokenizer_keeps_numbers_and_clauses() {
    let t = lexical::tokens("Revenue was ₹1,250 crore under clause 4.2(b)");
    assert!(t.contains(&"1,250".to_string()), "{t:?}");
    assert!(t.contains(&"4.2(b)".to_string()), "{t:?}");
}

#[test]
fn finds_exact_number() {
    let (_d, lex, store) = setup();
    let h = lexical::lexical_scan(&lex, &store, &["1,250"], None, None, 10).unwrap();
    assert_eq!(h[0].page_id, "acme-ar-2023:p3");
}

#[test]
fn regex_sweep_finds_exceptions() {
    let (_d, lex, store) = setup();
    let h = lexical::lexical_scan(&lex, &store, &[], Some(r"(?i)\b(unless|notwithstanding)\b"), None, 10).unwrap();
    let want: HashSet<String> = ["acme-ar-2023:p7", "state-policy-2022:p2"].iter().map(|s| s.to_string()).collect();
    assert_eq!(ids(&h), want);
}

#[test]
fn doc_filter_restricts() {
    let (_d, lex, store) = setup();
    let f = vec!["state-policy-2022".to_string()];
    let h = lexical::lexical_scan(&lex, &store, &[], Some(r"(?i)\b(unless|notwithstanding)\b"), Some(&f), 10).unwrap();
    assert_eq!(ids(&h), HashSet::from(["state-policy-2022:p2".to_string()]));
}

#[test]
fn terms_and_regex_combine() {
    let (_d, lex, store) = setup();
    let h = lexical::lexical_scan(&lex, &store, &["revenue"], Some(r"FY2024"), None, 10).unwrap();
    assert_eq!(ids(&h), HashSet::from(["acme-ar-2024:p4".to_string()]));
    assert!(h[0].snippet.contains("FY2024"));
}

#[test]
fn invalid_regex_is_error() {
    let (_d, lex, store) = setup();
    assert!(lexical::lexical_scan(&lex, &store, &[], Some("("), None, 10).is_err());
}

#[test]
fn snippet_handles_multibyte() {
    let text = "₹".repeat(300);
    let s = lexical::snippet(&text, 150, 80);
    assert!(s.chars().count() <= 161);
    let s2 = lexical::snippet(&text, 151, 80); // not a char boundary
    assert!(s2.chars().count() <= 161);
}
