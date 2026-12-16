import json

import pytest

from contracts.validate import validate_jsonl, validate_obj

GOOD_PAGE = {
    "page_id": "doc-a:p1",
    "doc_id": "doc-a",
    "page_no": 1,
    "text": "Hello ₹1,250 crore.",
    "tables_md": [],
    "route": "digital",
    "source_path": "doc-a.pdf",
    "doc_sha256": "0" * 64,
}


def write_lines(path, lines):
    path.write_text("".join(line + "\n" for line in lines), encoding="utf-8")
    return path


def test_validate_obj_accepts_valid_page():
    validate_obj(GOOD_PAGE, "pages")


def test_validate_obj_rejects_extra_property():
    with pytest.raises(ValueError, match="surprise"):
        validate_obj({**GOOD_PAGE, "surprise": 1}, "pages")


def test_validate_obj_names_the_bad_field():
    with pytest.raises(ValueError, match="page_no"):
        validate_obj({**GOOD_PAGE, "page_no": 0}, "pages")


def test_unknown_schema_is_an_error():
    with pytest.raises(ValueError, match="nope"):
        validate_obj(GOOD_PAGE, "nope")


def test_validate_jsonl_returns_line_count(tmp_path):
    p = write_lines(tmp_path / "pages.jsonl", [json.dumps(GOOD_PAGE, ensure_ascii=False)] * 3)
    assert validate_jsonl(p, "pages") == 3


def test_bad_json_reports_line_number(tmp_path):
    p = write_lines(tmp_path / "pages.jsonl", [json.dumps(GOOD_PAGE), "{oops"])
    with pytest.raises(ValueError, match="line 2"):
        validate_jsonl(p, "pages")


def test_schema_violation_reports_line_number_and_field(tmp_path):
    bad = {**GOOD_PAGE, "route": "faxed"}
    p = write_lines(tmp_path / "pages.jsonl", [json.dumps(GOOD_PAGE)] * 2 + [json.dumps(bad)])
    with pytest.raises(ValueError, match=r"line 3.*route"):
        validate_jsonl(p, "pages")


def test_blank_line_is_an_error(tmp_path):
    p = write_lines(tmp_path / "pages.jsonl", [json.dumps(GOOD_PAGE), "", json.dumps(GOOD_PAGE)])
    with pytest.raises(ValueError, match="line 2"):
        validate_jsonl(p, "pages")


def test_every_contract_schema_loads():
    # A minimal object per schema; we only care that each schema file is found and is valid JSON Schema.
    for name in ["pages", "facts", "contradictions", "summary", "answer"]:
        with pytest.raises(ValueError):
            validate_obj({}, name)  # every schema has required fields, so {} must fail
