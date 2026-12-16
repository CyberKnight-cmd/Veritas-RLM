"""The fixture canon (contracts/README.md). Both members' tests assert on these files,
so these checks also pin the properties Member A's engine tests rely on (Plan A Tasks 2-5)."""

import json
import re
from collections import Counter
from pathlib import Path

import pytest

from contracts.validate import validate_jsonl

FIX = Path(__file__).resolve().parents[1] / "contracts" / "fixtures"

# page_id -> (route, verbatim string, where it must appear)
CANON = {
    "acme-ar-2023:p3": ("digital", "Revenue from operations for FY2023 was ₹1,250 crore.", "text"),
    "acme-ar-2023:p5": ("digital", "| Net profit | 210 |", "tables_md"),
    "acme-ar-2023:p7": ("digital", "The penalty shall apply unless the delay is caused by force majeure as defined in clause 4.2(b).", "text"),
    "acme-ar-2024:p2": ("digital", "Revenue from operations for FY2023 (restated) was ₹1,205 crore.", "text"),
    "acme-ar-2024:p4": ("digital", "Revenue from operations for FY2024 was ₹1,410 crore.", "text"),
    "state-policy-2022:p2": ("scanned", "Notwithstanding section 3, small enterprises with fewer than 50 employees are exempt.", "text"),
    "state-policy-2022:p3": ("digital", "Employers must pay the levy within 30 days of notice.", "text"),
}

# Filler pages must not mention revenue, penalties or levies (contracts/README.md).
FILLER_FORBIDDEN = re.compile(r"(?i)\b(revenue\w*|penalt\w*|lev(y|ies|ied))\b")
# Plan A Task 3 `regex_sweep_finds_exceptions` expects exactly these two pages.
EXCEPTION_SWEEP = re.compile(r"(?i)\b(unless|notwithstanding)\b")


def load(name: str) -> list[dict]:
    with open(FIX / name, encoding="utf-8") as f:
        return [json.loads(line) for line in f]


def body(page: dict) -> str:
    return "\n\n".join([page["text"], *page["tables_md"]])


@pytest.fixture(scope="module")
def pages() -> list[dict]:
    return load("pages.jsonl")


@pytest.fixture(scope="module")
def by_id(pages) -> dict[str, dict]:
    return {p["page_id"]: p for p in pages}


def test_pages_validate():
    assert validate_jsonl(FIX / "pages.jsonl", "pages") == 20


def test_page_counts(pages):
    counts = Counter(p["doc_id"] for p in pages)
    assert counts == {"acme-ar-2023": 8, "acme-ar-2024": 8, "state-policy-2022": 4}
    for doc_id, n in counts.items():
        assert [p["page_no"] for p in pages if p["doc_id"] == doc_id] == list(range(1, n + 1))


def test_ids_consistent_unique_and_sorted(pages):
    assert all(p["page_id"] == f"{p['doc_id']}:p{p['page_no']}" for p in pages)
    assert len({p["page_id"] for p in pages}) == len(pages)
    assert pages == sorted(pages, key=lambda p: (p["doc_id"], p["page_no"]))


def test_one_sha_and_source_per_doc(pages):
    for doc_id in {p["doc_id"] for p in pages}:
        doc_pages = [p for p in pages if p["doc_id"] == doc_id]
        assert len({p["doc_sha256"] for p in doc_pages}) == 1
        assert {p["source_path"] for p in doc_pages} == {f"{doc_id}.pdf"}


@pytest.mark.parametrize("page_id", CANON)
def test_canon_rows_present(by_id, page_id):
    route, verbatim, where = CANON[page_id]
    page = by_id[page_id]
    assert page["route"] == route
    if where == "text":
        assert verbatim in page["text"]
    else:
        assert any(verbatim in table for table in page["tables_md"])


def test_only_canon_pages_are_scanned(pages):
    assert {p["page_id"] for p in pages if p["route"] == "scanned"} == {"state-policy-2022:p2"}


def test_filler_pages_are_clean(pages):
    for p in pages:
        if p["page_id"] in CANON:
            continue
        words = len(body(p).split())
        assert 150 <= words <= 400, f"{p['page_id']} has {words} words"
        assert not FILLER_FORBIDDEN.search(body(p)), f"{p['page_id']}: {FILLER_FORBIDDEN.search(body(p))}"


def test_exception_sweep_hits_exactly_two_pages(pages):
    hits = {p["page_id"] for p in pages if EXCEPTION_SWEEP.search(body(p))}
    assert hits == {"acme-ar-2023:p7", "state-policy-2022:p2"}


def test_exact_number_is_unique(pages):
    # Plan A Task 3 `finds_exact_number`: lexical_scan("1,250") must rank acme-ar-2023:p3 first.
    assert {p["page_id"] for p in pages if "1,250" in body(p)} == {"acme-ar-2023:p3"}


def test_clause_id_on_contract_page(by_id):
    # Plan A Task 2 `roundtrip_get`.
    assert "clause 4.2(b)" in by_id["acme-ar-2023:p7"]["text"]


def test_tables_are_not_in_text(pages):
    # ING-R4: tables live in tables_md only.
    for p in pages:
        assert "|---" not in p["text"] and "| ---" not in p["text"], p["page_id"]


# ---------------------------------------------------------------- facts + contradictions

REVENUE_PAIR = {"acme-ar-2023:p3:f1": 12500000000, "acme-ar-2024:p2:f1": 12050000000}


@pytest.fixture(scope="module")
def facts() -> list[dict]:
    return load("facts.jsonl")


def test_facts_validate():
    assert validate_jsonl(FIX / "facts.jsonl", "facts") >= len(CANON)


def test_every_canon_page_has_a_fact(facts):
    assert set(CANON) <= {f["page_id"] for f in facts}


def test_fact_ids_follow_page_ids(facts, by_id):
    seen: dict[str, int] = {}
    for f in facts:
        page = by_id[f["page_id"]]
        assert f["doc_id"] == page["doc_id"]
        seen[f["page_id"]] = seen.get(f["page_id"], 0) + 1
        assert f["fact_id"] == f"{f['page_id']}:f{seen[f['page_id']]}"


def test_fact_quotes_are_verbatim(facts, by_id):
    # LED-R2/R3: a quote is an exact substring of the page text or of one table.
    for f in facts:
        page = by_id[f["page_id"]]
        assert f["quote"] in page["text"] or any(f["quote"] in t for t in page["tables_md"]), f["fact_id"]


def test_planted_revenue_pair(facts):
    pair = {f["fact_id"]: f for f in facts if f["fact_id"] in REVENUE_PAIR}
    assert set(pair) == set(REVENUE_PAIR)
    for fact_id, f in pair.items():
        assert (f["entity"], f["metric"], f["period"], f["unit"]) == ("Acme Ltd", "revenue from operations", "FY2023", "INR")
        assert f["value_num"] == REVENUE_PAIR[fact_id]


def test_exception_facts_carry_their_qualifier(facts):
    qualifiers = {f["page_id"]: f["qualifier"] for f in facts if f["kind"] == "exception"}
    assert qualifiers == {"acme-ar-2023:p7": "unless", "state-policy-2022:p2": "notwithstanding"}


def test_one_planted_contradiction(facts):
    assert validate_jsonl(FIX / "contradictions.jsonl", "contradictions") == 1
    (c,) = load("contradictions.jsonl")
    assert c["conflict_type"] == "value_mismatch"
    assert set(c["fact_ids"]) == set(REVENUE_PAIR)
    assert c["key"] == {"entity": "Acme Ltd", "metric": "revenue from operations", "period": "FY2023"}
    assert set(c["fact_ids"]) <= {f["fact_id"] for f in facts}
