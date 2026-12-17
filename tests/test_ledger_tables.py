from contracts.validate import validate_obj
from ledger.tables import canonical_metric, doc_meta, statement_facts

CASH_FLOW = """Table of Contents
3M Company and Subsidiaries
Consolidated Statement of Cash Flows
Years ended December 31
(Millions) 2018 2017 2016
Cash Flows from Operating Activities
Net income including noncontrolling interest $ 5,363 $ 4,869 $ 5,058
Depreciation and amortization 1,488 1,544 1,474
Purchases of property, plant and equipment (PP&E) (1,577) (1,373) (1,420)
Proceeds from sale of businesses, net of cash sold
846 1,065 142
Other — net 9 (6) (4)
In 2018 the company bought 12 plants across 3 regions.
The accompanying Notes are an integral part of this statement.
60"""


def page(text, doc_id="3m-2018-10k", n=60):
    return {"page_id": f"{doc_id}:p{n}", "doc_id": doc_id, "doc_title": "3M 2018 10K", "page_no": n, "text": text}


def facts():
    return statement_facts(page(CASH_FLOW), "3M", annual=True)


def test_doc_meta_from_title():
    assert doc_meta("3M 2018 10K") == ("3M", True)
    assert doc_meta("JOHNSON JOHNSON 2023Q2 EARNINGS") == ("Johnson Johnson", False)


def test_capex_row_extracted_with_scale_and_sign():
    capex = [f for f in facts() if "property, plant" in f["metric"] and f["period"] == "FY2018"]
    assert len(capex) == 1
    f = capex[0]
    assert f["value"] == "(1,577)"
    assert f["value_num"] == -1_577_000_000
    assert f["unit"] == "USD"
    assert f["metric"] == "capital expenditure | Purchases of property, plant and equipment (PP&E) | cash flow statement"
    assert f["quote"] in CASH_FLOW
    assert f["entity"] == "3M" and f["kind"] == "number"


def test_one_fact_per_year_column():
    da = sorted((f["period"], f["value_num"]) for f in facts() if "Depreciation" in f["metric"])
    assert da == [("FY2016", 1_474e6), ("FY2017", 1_544e6), ("FY2018", 1_488e6)]


def test_wrapped_label_joins_number_line():
    f = [f for f in facts() if "sale of businesses" in f["metric"] and f["period"] == "FY2017"]
    assert f and f[0]["value_num"] == 1_065e6
    assert f[0]["quote"] in CASH_FLOW


def test_narrative_lines_are_not_facts():
    assert not [f for f in facts() if "plants" in f["metric"]]


def test_fact_ids_unique_and_valid():
    fs = facts()
    assert len({f["fact_id"] for f in fs}) == len(fs) >= 15
    for f in fs:
        validate_obj(f, "facts")


def test_interim_periods_are_doc_scoped():
    fs = statement_facts(page("(in millions) 2023 2022\nNet sales 8,000 7,500", "3m-2023q2-10q", 5), "3M", annual=False)
    assert {f["period"] for f in fs} == {"2023 (3m-2023q2-10q)", "2022 (3m-2023q2-10q)"}


def test_thousands_scale():
    fs = statement_facts(page("(In thousands, except per share data) 2023 2022\nTotal assets 1,500 1,400"), "X", annual=True)
    assert fs[0]["value_num"] == 1_500_000


def test_canonical_metric_aliases():
    assert canonical_metric("Purchases of property, plant and equipment (PP&E)") == "capital expenditure"
    assert canonical_metric("Net sales") == "revenue"
    assert canonical_metric("Total net revenue") == "revenue"
    assert canonical_metric("Cost of sales") == "cost of goods sold"
    assert canonical_metric("Net cash provided by operating activities") == "operating cash flow"
    assert canonical_metric("Property, plant and equipment — net") == "net ppe"
    assert canonical_metric("Property and equipment, net") == "net ppe"
    assert canonical_metric("Other — net") is None


def test_statement_type_only_from_page_header():
    note = "NOTE 5. Supplemental Information\n" + "\n".join(["filler"] * 10) + "\nAs shown in the Consolidated Statement of Cash Flows:\n(Millions) 2018 2017\nRevenue 10 9"
    fs = statement_facts(page(note), "3M", annual=True)
    assert fs and all(not f["metric"].endswith("statement") for f in fs)


def test_balance_sheet_tag():
    fs = statement_facts(page("3M Company\nConsolidated Balance Sheet\n(Millions) 2018 2017\nTotal assets 36,500 37,987"), "3M", annual=True)
    assert fs[0]["metric"] == "total assets | Total assets | balance sheet"


def test_repeated_year_columns_are_doc_scoped():
    q = "(In millions) 2018 2018 2017 2017\nNet sales 8,000 7,900 7,500 7,400"
    fs = statement_facts(page(q), "3M", annual=True)
    assert fs and all(not f["period"].startswith("FY") for f in fs)
