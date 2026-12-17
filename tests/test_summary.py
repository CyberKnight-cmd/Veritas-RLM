import json
import sys

from contracts.validate import validate_obj
from ledger import summary


def fake_veritas(tmp_path, body: str) -> str:
    """A stand-in `veritas` binary running `body` (Python, with os and sys imported), on Linux and Windows alike."""
    script = tmp_path / "veritas.py"
    script.write_text("import os, sys\n" + body, encoding="utf-8")
    if sys.platform == "win32":
        fake = tmp_path / "veritas.cmd"
        fake.write_text(f'@"{sys.executable}" "{script}" %*\n', encoding="utf-8")
    else:
        fake = tmp_path / "veritas"
        fake.write_text(f"#!/bin/sh\nexec '{sys.executable}' '{script}' \"$@\"\n")
        fake.chmod(0o755)
    return str(fake)


def fact(fid, metric, value, period="FY2018", kind="number", qualifier="none"):
    return {"fact_id": fid, "page_id": fid.rsplit(":", 1)[0], "doc_id": fid.split(":")[0], "kind": kind, "entity": "3M",
            "metric": metric, "value": value, "value_num": None, "unit": "USD", "period": period, "qualifier": qualifier,
            "qualifier_text": None, "quote": value}


FACTS = [
    fact("3m-2018-10k:p60:f7", "capital expenditure | Purchases of PP&E | cash flow statement", "(1,577)"),
    fact("3m-2018-10k:p56:f1", "revenue | Net sales | income statement", "32,765"),
    fact("3m-2018-10k:p56:f2", "revenue | Net sales | income statement", "31,657", period="FY2017"),
    fact("3m-2018-10k:p12:f1001", "penalty waiver", "waived", kind="exception", qualifier="unless"),
]


def chat_with(bullets):
    seen = []

    def chat(messages, schema=None, max_tokens=600):
        seen.append(messages[-1]["content"])
        return json.dumps({"bullets": bullets})
    chat.seen = seen
    return chat


def test_bullets_cite_known_facts_only_and_pages_are_derived():
    chat = chat_with([{"text": "3M spent $1,577 million on capex in FY2018.", "fact_ids": ["3m-2018-10k:p60:f7"]},
                      {"text": "Invented.", "fact_ids": ["nope:p1:f1"]}])
    sec = summary.summarise_doc(chat, "3m-2018-10k", "3M 2018 10K", FACTS)
    assert [b["text"] for b in sec["bullets"]] == ["3M spent $1,577 million on capex in FY2018."]
    assert sec["bullets"][0]["page_ids"] == ["3m-2018-10k:p60"]
    assert sec["doc_id"] == "3m-2018-10k" and sec["title"] == "3M 2018 10K"


def test_doc_prompt_keeps_own_year_statement_rows_and_narrative_facts():
    chat = chat_with([])
    summary.summarise_doc(chat, "3m-2018-10k", "3M 2018 10K", FACTS)
    prompt = chat.seen[0]
    assert "3m-2018-10k:p60:f7" in prompt and "3m-2018-10k:p12:f1001" in prompt
    assert "3m-2018-10k:p56:f2" not in prompt, "prior-year comparatives are left to the filing that reports them"


def test_contradiction_becomes_bullet():
    c = {"contradiction_id": "c1", "key": {"entity": "Corning", "metric": "net income | Net income | cash flow statement", "period": "FY2020"},
         "conflict_type": "value_mismatch", "fact_ids": ["corning-2021-10k:p68:f3", "corning-2022-10k:p61:f9"],
         "note": "corning-2021-10k reports 512, corning-2022-10k reports 523"}
    sec = summary.summarise_corpus(chat_with([]), [], [c])
    (b,) = sec["bullets"]
    assert "512" in b["text"] and "523" in b["text"] and "FY2020" in b["text"]
    assert b["page_ids"] == ["corning-2021-10k:p68", "corning-2022-10k:p61"]
    assert b["conflict"] is True, "no single page states a disagreement, so the TUI shows it as a conflict, not unverified"


def test_verifier_skips_conflict_bullets(tmp_path):
    fake = fake_veritas(tmp_path, (  # answers "verified" for every claim it is sent: --index I verify --in SRC --out DST
        "a = sys.argv[1:]\n"
        "n = len(open(a[4], encoding='utf-8').readlines())\n"
        "open(a[6], 'w', encoding='utf-8').write('{\"verdict\": \"verified\", \"score\": 0.9}\\n' * n)\n"))
    s = {"corpus": {"title": "c", "bullets": [
        {"text": "A and B disagree.", "fact_ids": ["a:p1:f1", "b:p1:f1"], "page_ids": ["a:p1", "b:p1"], "conflict": True},
        {"text": "Capex was 1,577.", "fact_ids": ["a:p2:f1"], "page_ids": ["a:p2"]}]}, "documents": []}
    conflict, doc = summary.verify_bullets(s, veritas_bin=str(fake))["corpus"]["bullets"]
    assert conflict["verdict"] == "unverified" and doc["verdict"] == "verified"


def test_missing_verifier_marks_unverified(tmp_path):
    s = {"corpus": {"title": "c", "bullets": [{"text": "t", "fact_ids": ["a:p1:f1"], "page_ids": ["a:p1"]}]}, "documents": []}
    out = summary.verify_bullets(s, veritas_bin=str(tmp_path / "missing-veritas"))
    assert out["corpus"]["bullets"][0]["verdict"] == "unverified"


def test_verifier_reads_the_given_index(tmp_path):
    fake = fake_veritas(tmp_path, (  # records its arguments, answers "verified"
        "open(os.path.join(os.path.dirname(sys.argv[0]), 'args'), 'w').write(' '.join(sys.argv[1:]))\n"
        "open(sys.argv[-1], 'w').write('{\"verdict\": \"verified\", \"score\": 0.9}\\n')\n"))
    s = {"corpus": {"title": "c", "bullets": [{"text": "t", "fact_ids": ["a:p1:f1"], "page_ids": ["a:p1"]}]}, "documents": []}
    summary.verify_bullets(s, veritas_bin=str(fake), index="data/workspaces/x/index")
    assert (tmp_path / "args").read_text().split()[:3] == ["--index", "data/workspaces/x/index", "verify"]


def test_output_validates():
    chat = chat_with([{"text": "3M spent $1,577 million on capex in FY2018.", "fact_ids": ["3m-2018-10k:p60:f7"]}])
    doc = summary.summarise_doc(chat, "3m-2018-10k", "3M 2018 10K", FACTS)
    c = {"key": {"entity": "3M", "metric": "revenue | Net sales | income statement", "period": "FY2017"},
         "fact_ids": ["3m-2018-10k:p56:f2", "3m-2019-10k:p50:f2"], "note": "differ"}
    s = summary.assemble(summary.summarise_corpus(chat, [doc], [c]), [doc], page_count=12013, fact_count=4)
    s = summary.verify_bullets(s, veritas_bin="/nonexistent")
    validate_obj(s, "summary")
