use engine::{Page, Route};
use runtime::prompts::{render_pages, MAX_PAGE_CHARS};

fn page(text: String) -> Page {
    Page {
        page_id: "d:p1".into(),
        doc_id: "d".into(),
        doc_title: None,
        page_no: 1,
        text,
        tables_md: vec![],
        route: Route::Digital,
        source_path: "d.pdf".into(),
        doc_sha256: "0".repeat(64),
        parse_ms: None,
    }
}

#[test]
fn short_page_is_rendered_whole() {
    let out = render_pages(&[page("Revenue was 1,250 crore.".into())], "revenue");
    assert!(out.contains("Revenue was 1,250 crore."));
}

#[test]
fn long_page_is_capped_around_focus_terms() {
    let filler = "lorem ipsum dolor ".repeat(1000);
    let text = format!("{filler} Purchases of property, plant and equipment 1,577 capital expenditure {filler}");
    let out = render_pages(&[page(text)], "FY2018 capital expenditure purchases of property plant");
    assert!(out.contains("1,577"), "focus window lost the figure");
    assert!(out.chars().count() < MAX_PAGE_CHARS + 200, "{}", out.chars().count());
}

#[test]
fn long_page_without_match_keeps_the_start() {
    let text = format!("HEADER {}", "x ".repeat(5000));
    let out = render_pages(&[page(text)], "nothing matches");
    assert!(out.contains("HEADER"));
    assert!(out.chars().count() < MAX_PAGE_CHARS + 200);
}
