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
