use engine::FactsIndex;
use engine::Fact;
use serde_json::json;

fn fact(n: u32, entity: &str, doc: &str, metric: &str, period: &str, value: &str) -> Fact {
    serde_json::from_value(json!({"fact_id": format!("{doc}:p1:f{n}"), "page_id": format!("{doc}:p1"), "doc_id": doc, "kind": "number",
        "entity": entity, "metric": metric, "value": value, "period": period, "quote": value})).unwrap()
}

fn index() -> (tempfile::TempDir, FactsIndex) {
    let capex = "capital expenditure | Purchases of property, plant and equipment (PP&E)";
    let facts = vec![
        fact(1, "3M", "3m-2018-10k", capex, "FY2017", "(1,373)"),
        fact(2, "3M", "3m-2018-10k", capex, "FY2018", "(1,577)"),
        fact(3, "3M", "3m-2018-10k", "revenue | Net sales", "FY2018", "32,765"),
        fact(4, "Amcor", "amcor-2020-10k", capex, "FY2018", "(400)"),
        fact(5, "3M", "3m-2018-10k", capex, "FY2015", "(1,461)"),
    ];
    let d = tempfile::tempdir().unwrap();
    FactsIndex::build(&facts, d.path()).unwrap();
    let ix = FactsIndex::open(d.path()).unwrap();
    (d, ix)
}

#[test]
fn ledger_search_scopes_entity_and_year() {
    let (_d, ix) = index();
    let got = ix.search("What is the FY2018 capital expenditure amount (in USD millions) for 3M?", 10).unwrap();
    let ids: Vec<&str> = got.iter().map(|f| f.fact_id.as_str()).collect();
    assert_eq!(ids.first(), Some(&"3m-2018-10k:p1:f2"), "{ids:?}");
    assert!(ids.contains(&"3m-2018-10k:p1:f1"), "prior year kept for growth questions: {ids:?}");
    assert!(!ids.iter().any(|i| i.starts_with("amcor")), "other companies excluded: {ids:?}");
    assert!(!ids.contains(&"3m-2018-10k:p1:f5"), "unrelated years excluded: {ids:?}");
}

#[test]
fn ledger_search_needs_a_known_entity() {
    let (_d, ix) = index();
    assert!(ix.search("What was capital expenditure in FY2018?", 10).unwrap().is_empty());
}

#[test]
fn ledger_search_without_year_keeps_all_periods() {
    let (_d, ix) = index();
    let got = ix.search("How has 3M capital expenditure trended?", 10).unwrap();
    assert_eq!(got.iter().filter(|f| f.metric.starts_with("capital")).count(), 3);
}

#[test]
fn ledger_search_ignores_boilerplate_and_expands_abbreviations() {
    let facts = vec![
        fact(1, "3M", "3m-2018-10k", "Information shown for the year end balance used by public analysts", "FY2018", "1"),
        fact(2, "3M", "3m-2018-10k", "net ppe | Property, plant and equipment — net", "FY2018", "8,738"),
    ];
    let d = tempfile::tempdir().unwrap();
    FactsIndex::build(&facts, d.path()).unwrap();
    let ix = FactsIndex::open(d.path()).unwrap();
    let q = "Assume that you are a public equities analyst. Answer the following question by primarily using information \
             that is shown in the balance sheet: what is the year end FY2018 net PPNE for 3M? Answer in USD billions.";
    let got = ix.search(q, 10).unwrap();
    assert_eq!(got.first().map(|f| f.fact_id.as_str()), Some("3m-2018-10k:p1:f2"), "{:?}", got.iter().map(|f| &f.fact_id).collect::<Vec<_>>());
}

#[test]
fn ledger_search_prefers_the_named_statement() {
    let facts = vec![
        fact(1, "3M", "3m-2018-10k", "revenue | Net sales", "FY2018", "32,765"),
        fact(2, "3M", "3m-2018-10k", "revenue | Net sales | income statement", "FY2018", "32,765"),
    ];
    let d = tempfile::tempdir().unwrap();
    FactsIndex::build(&facts, d.path()).unwrap();
    let ix = FactsIndex::open(d.path()).unwrap();
    let got = ix.search("What is 3M's FY2018 net revenue? Use the details shown in the income statement.", 10).unwrap();
    assert_eq!(got[0].fact_id, "3m-2018-10k:p1:f2");
}

#[test]
fn browse_finds_facts_by_words_without_naming_an_entity() {
    let d = tempfile::tempdir().unwrap();
    let facts = vec![
        fact(1, "Government of India", "budget-2026", "Fiscal Deficit", "FY2027", "1695768"),
        fact(2, "Government of India", "budget-2026", "Revenue Deficit", "FY2027", "592344"),
        fact(3, "Reserve Bank of India", "rbi-1958", "production of foodgrains", "FY1959", "73 million tons"),
    ];
    FactsIndex::build(&facts, d.path()).unwrap();
    let ix = FactsIndex::open(d.path()).unwrap();
    assert!(ix.search("fiscal deficit", 10).unwrap().is_empty(), "the runtime lookup still needs an entity");
    let ids = |q: &str| ix.browse(q, 10).unwrap().into_iter().map(|f| f.fact_id).collect::<Vec<_>>();
    assert_eq!(ids("fiscal deficit"), ["budget-2026:p1:f1"]);
    assert_eq!(ids("foodgrains"), ["rbi-1958:p1:f3"]);
    assert_eq!(ids("deficit").len(), 2);
    assert_eq!(ids("reserve bank"), ["rbi-1958:p1:f3"], "entity words count too");
}
