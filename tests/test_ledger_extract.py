import json

from contracts.validate import validate_obj
from ledger import extract

PAGE = {"page_id": "acme-ar-2023:p7", "doc_id": "acme-ar-2023", "doc_title": "ACME 2023 10K", "page_no": 7,
        "text": "Supply agreements\nThe company sources resin from three suppliers under multi-year contracts reviewed annually.\n"
                "Delivery delays incur a penalty of 2% per week,\nunless caused by force majeure under clause 4.2(b)."}


def reply(*facts):
    return json.dumps({"facts": list(facts)})


GOOD = {"kind": "exception", "metric": "delivery penalty", "value": "2% per week", "period": None, "qualifier": "unless",
        "qualifier_text": "unless caused by force majeure under clause 4.2(b)",
        "quote": "penalty of 2% per week, unless caused by force majeure"}


def test_quote_check_normalises_whitespace():
    assert extract.quote_ok("penalty of 2% per week, unless caused", PAGE["text"])
    assert not extract.quote_ok("penalty of 5% per day", PAGE["text"])


def test_page_facts_validate_and_drop_invented_quotes():
    invented = dict(GOOD, quote="a quote that is not on the page")
    facts = extract.page_facts(PAGE, lambda _msgs: reply(GOOD, invented))
    assert len(facts) == 1
    f = facts[0]
    validate_obj(f, "facts")
    assert f["fact_id"] == "acme-ar-2023:p7:f1001"  # f1–f999 belong to the table pass
    assert f["entity"] == "Acme" and f["qualifier"] == "unless"


def test_failed_page_is_retried_then_recorded():
    calls = []

    def bad(_msgs):
        calls.append(1)
        return "{not json"

    assert extract.page_facts(PAGE, bad) is None
    assert len(calls) == 2


def test_statement_pages_are_skipped():
    stmt = dict(PAGE, text="Acme Ltd\nConsolidated Balance Sheet\n(Millions) 2023 2022\nTotal assets 10 9")
    assert not extract.wants(stmt)
    assert extract.wants(PAGE)


def test_run_reports_progress_per_page(tmp_path, capsys):
    pages = tmp_path / "pages.jsonl"
    pages.write_text(json.dumps(PAGE) + "\n")
    extract.run(pages, tmp_path / "out.jsonl", tmp_path / "failed.txt", lambda _m: reply(GOOD), workers=1)
    assert "[1/1] acme-ar-2023:p7: 1 facts" in capsys.readouterr().err.splitlines()


def test_pages_without_facts_are_not_asked_again(tmp_path):
    pages = tmp_path / "pages.jsonl"
    pages.write_text(json.dumps(PAGE) + "\n")
    out, failed, asked = tmp_path / "out.jsonl", tmp_path / "failed.txt", []

    def chat(msgs):
        asked.append(1)
        return reply()

    extract.run(pages, out, failed, chat, workers=1)
    extract.run(pages, out, failed, chat, workers=1)
    assert len(asked) == 1, "a page read once is remembered even when it held no facts"


def test_run_resumes_and_records_failures(tmp_path):
    pages = tmp_path / "pages.jsonl"
    p2 = dict(PAGE, page_id="acme-ar-2023:p8", page_no=8)
    pages.write_text(json.dumps(PAGE) + "\n" + json.dumps(p2) + "\n")
    out, failed = tmp_path / "facts.llm.jsonl", tmp_path / "failed.txt"
    seen = []

    def chat(msgs):
        seen.append(msgs[-1]["content"])
        return "{bad" if "acme-ar-2023:p8" in msgs[-1]["content"] else reply(GOOD)

    extract.run(pages, out, failed, chat, workers=2)
    assert [json.loads(l)["page_id"] for l in out.open()] == ["acme-ar-2023:p7"]
    assert failed.read_text().split() == ["acme-ar-2023:p8"]
    seen.clear()
    extract.run(pages, out, failed, chat, workers=2)  # resume: only the failed page is retried
    assert len(seen) == 2 and all("acme-ar-2023:p8" in s for s in seen)


def test_boilerplate_pages_are_skipped():
    sig = dict(PAGE, text="SIGNATURES\nPursuant to the requirements of Section 13 or 15(d) of the Securities Exchange Act of 1934, "
                          "the registrant has duly caused this report to be signed on its behalf by the undersigned. " * 2)
    cert = dict(PAGE, text="Exhibit 32.1\nCERTIFICATION PURSUANT TO 18 U.S.C. SECTION 1350\n" + "I certify that the report fully complies. " * 6)
    assert not extract.wants(sig) and not extract.wants(cert)


def test_output_is_compact():
    facts = extract.SCHEMA["properties"]["facts"]
    assert facts["maxItems"] == 4
    assert facts["items"]["properties"]["quote"]["maxLength"] == 100
    assert facts["items"]["properties"]["qualifier_text"]["maxLength"] == 100


def test_table_rows_with_a_guessed_year_are_left_to_the_table_pass():
    page = dict(PAGE, text="Fiscal Deficit 1574431 1568936 1558492 1695768\n"
                           "In Revised Estimates (RE) 2025-26, the total expenditure is estimated at 4964842 crore.\n"
                           "For 1958-59, production of foodgrains is placed at 73 million tons.")
    row = dict(GOOD, kind="number", metric="Fiscal Deficit", value="1574431", period="2025-26", qualifier="none", qualifier_text=None,
               quote="Fiscal Deficit 1574431 1568936 1558492 1695768")
    prose = dict(row, metric="total expenditure", value="4964842", period="2025-26",
                 quote="In Revised Estimates (RE) 2025-26, the total expenditure is estimated at 4964842 crore")
    no_year = dict(row, metric="foodgrains", value="73 million tons", period="1958-59", quote="production of foodgrains is placed at 73 million tons")
    got = [f["metric"] for f in extract.page_facts(page, lambda _m: reply(row, prose, no_year))]
    assert got == ["total expenditure", "foodgrains"], "a multi-number row gives no evidence for which column the year is"
