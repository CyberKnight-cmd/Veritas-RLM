from contracts.validate import validate_obj
from ledger.contradictions import find_contradictions


def f(fid, doc, value_num, metric="revenue | Net sales | income statement", period="FY2017", unit="USD", entity="3M"):
    return {"fact_id": fid, "page_id": fid.rsplit(":", 1)[0], "doc_id": doc, "kind": "number", "entity": entity, "metric": metric,
            "value": str(value_num), "value_num": value_num, "unit": unit, "period": period, "qualifier": "none", "qualifier_text": None, "quote": "q"}


def test_restatement_across_filings_is_a_value_mismatch():
    out = find_contradictions([f("a:p1:f1", "a", 31_657e6), f("b:p9:f3", "b", 31_000e6)])
    assert len(out) == 1
    c = out[0]
    validate_obj(c, "contradictions")
    assert c["conflict_type"] == "value_mismatch"
    assert c["fact_ids"] == ["a:p1:f1", "b:p9:f3"]
    assert c["key"] == {"entity": "3M", "metric": "revenue | Net sales | income statement", "period": "FY2017"}


def test_within_half_percent_is_agreement():
    assert find_contradictions([f("a:p1:f1", "a", 1000.0), f("b:p1:f1", "b", 1004.0)]) == []


def test_same_filing_is_not_a_contradiction():
    assert find_contradictions([f("a:p1:f1", "a", 1000.0), f("a:p7:f2", "a", 2000.0)]) == []


def test_different_period_unit_or_interim_never_conflict():
    assert find_contradictions([f("a:p1:f1", "a", 1.0), f("b:p1:f1", "b", 2.0, period="FY2018")]) == []
    assert find_contradictions([f("a:p1:f1", "a", 1.0), f("b:p1:f1", "b", 2.0, unit="%")]) == []
    assert find_contradictions([f("a:p1:f1", "a", 1.0, period="2023 (a)"), f("b:p1:f1", "b", 2.0, period="2023 (a)")]) == []


def test_only_primary_statement_rows():
    # Segment and MD&A tables reuse statement labels for partial figures; only statement pages are comparable.
    seg = "operating income | Operating income"
    assert find_contradictions([f("a:p1:f1", "a", 1.0, metric=seg), f("b:p1:f1", "b", 2.0, metric=seg)]) == []


def test_generic_other_rows_are_ignored():
    other = "Other, net | cash flow statement"
    assert find_contradictions([f("a:p1:f1", "a", 1.0, metric=other), f("b:p1:f1", "b", 2.0, metric=other)]) == []


def test_different_line_items_sharing_a_label_are_not_conflicts():
    eps = "diluted eps | Diluted | income statement"
    # $0.28 per share vs 436,456 thousand shares: same label, different rows.
    assert find_contradictions([f("a:p1:f1", "a", 0.28, metric=eps), f("b:p1:f1", "b", 436_456.0, metric=eps)]) == []
    prod = "Products | income statement"
    assert find_contradictions([f("a:p1:f1", "a", -48_996.0, metric=prod), f("b:p1:f1", "b", 54_928.0, metric=prod)]) == []


def test_bare_labels_are_ignored():
    for label in ("Total", "Basic", "Diluted", "Products", "Services"):
        m = f"{label} | income statement"
        assert find_contradictions([f("a:p1:f1", "a", 100.0, metric=m), f("b:p1:f1", "b", 105.0, metric=m)]) == [], label


def test_small_restatement_is_kept():
    m = "net income | Net income | cash flow statement"
    assert len(find_contradictions([f("a:p68:f1", "a", 512e6, metric=m, period="FY2020"), f("b:p61:f1", "b", 523e6, metric=m, period="FY2020")])) == 1
