"""Rule-based ledger pass: financial-statement rows -> facts, one per (row, year column).

Reads every page in seconds, so numbers in statements are covered exhaustively without an LLM.
A row is a line ending in exactly as many numbers as the nearest year header above it has years.
"""
import re

YEAR = re.compile(r"\b(?:19|20)\d{2}\b")
NUM = r"(?:\$\s*)?(?:\(\s*\$?\s*[\d,]*\d(?:\.\d+)?\s*\)|-?[\d,]*\d(?:\.\d+)?|—|–)"
SCALES = [(re.compile(r"\bin\s+billions|\(billions\)", re.I), 1e9),
          (re.compile(r"\bin\s+millions|\(millions\)|\$\s*millions|millions of", re.I), 1e6),
          (re.compile(r"\bin\s+thousands|\(thousands\)|thousands of", re.I), 1e3)]

# Canonical names for the metrics analysts ask about; the raw label is kept after " | ".
ALIASES = [
    ("capital expenditure", r"purchases? of property|capital expenditures?|additions to property|payments for (property|capital)|acquisitions? of property"),
    ("operating cash flow", r"net cash (provided by|from|generated)[^,]*operating activities"),
    ("cost of goods sold", r"^(total )?cost of (sales|goods sold|revenues?|products sold)"),
    ("gross profit", r"^gross (profit|margin)$"),
    ("operating income", r"^(total )?operating (income|profit)|^income from operations"),
    ("net income", r"^net (income|earnings)( attributable to [a-z0-9&.,' ]+)?$"),
    ("revenue", r"^(total )?(net )?(revenues?|sales)( and other income)?$|^total net (revenues?|sales)$"),
    ("depreciation and amortization", r"^depreciation(,)? (and|&) amortization"),
    ("net ppe", r"^(total )?(net )?property,? (plant,? )?(and|&) equipment(,)?\s*(—|–|-|,)?\s*net|^net property,? (plant,? )?(and|&) equipment"),
    ("total assets", r"^total assets$"),
    ("total liabilities", r"^total liabilities$"),
    ("total current assets", r"^total current assets$"),
    ("total current liabilities", r"^total current liabilities$"),
    ("inventory", r"^(merchandise )?inventor(y|ies)(, net)?$"),
    ("accounts receivable", r"^(trade )?(accounts )?receivables?(, net| — net|, less allowance.*)?$"),
    ("accounts payable", r"^(trade )?accounts payable$"),
    ("cash and cash equivalents", r"^cash and cash equivalents(, end of| at end of)?"),
    ("dividends paid", r"^(cash )?dividends paid"),
    ("long-term debt", r"^long-term debt(, net| excluding current)?"),
    ("shareholders equity", r"^total (share|stock)holders'? equity"),
    ("interest expense", r"^interest expense"),
    ("income tax", r"^(provision for |\(benefit\) provision for )?income tax(es)?( expense| provision)?$"),
    ("diluted eps", r"diluted.*per share|per share.*diluted|^diluted$"),
]
ALIASES = [(name, re.compile(rx, re.I)) for name, rx in ALIASES]


# Primary statements, recognised only in a page's first lines (notes merely mention them).
STATEMENTS = [
    ("cash flow statement", re.compile(r"statements? of cash flows?", re.I)),
    ("balance sheet", re.compile(r"balance sheets?|statements? of financial (position|condition)", re.I)),
    ("comprehensive income statement", re.compile(r"statements? of comprehensive (income|loss)", re.I)),
    ("income statement", re.compile(r"statements? of (consolidated )?(income|operations|earnings)|income statements?", re.I)),
    ("equity statement", re.compile(r"statements? of (changes in )?(share|stock)holders'? equity", re.I)),
]
HEADER_LINES = 8


def statement_type(text: str) -> str | None:
    head = "\n".join(text.split("\n")[:HEADER_LINES])
    return next((name for name, rx in STATEMENTS if rx.search(head)), None)


def canonical_metric(label: str) -> str | None:
    label = re.sub(r"\s+", " ", label).strip(" :$")
    return next((name for name, rx in ALIASES if rx.search(label)), None)


def doc_meta(title: str) -> tuple[str, bool]:
    """('3M', True) from '3M 2018 10K': entity is the title before the year; True for annual reports."""
    m = re.search(r"\s(?:19|20)\d{2}", title)
    raw = title[: m.start()] if m else title
    entity = raw if any(c.isdigit() for c in raw) else raw.title()
    return entity.strip(), bool(re.search(r"\b10-?K\b", title, re.I))


def _num(tok: str) -> float | None:
    t = tok.replace("$", "").replace(" ", "")
    if t in ("—", "–"):
        return 0.0
    neg = t.startswith("(") or t.startswith("-")
    t = t.strip("()-").replace(",", "")
    try:
        v = float(t)
    except ValueError:
        return None
    return -v if neg else v


def _header_years(line: str) -> list[str] | None:
    years = YEAR.findall(line)
    if len(years) < 2:
        return None
    rest = [float(n.replace(",", "")) for n in re.findall(r"\d[\d,]*(?:\.\d+)?", YEAR.sub("", line))]
    return years if all(n <= 31 for n in rest) else None  # only years and day numbers ("December 31, 2018")


def _scale(text: str) -> float | None:
    return next((s for rx, s in SCALES if rx.search(text)), None)


def statement_facts(page: dict, entity: str, annual: bool) -> list[dict]:
    text = page["text"]
    scale = _scale(text)
    stmt = statement_type(text)
    lines = text.split("\n")
    years: list[str] | None = None
    row_re = num_re = None
    pending: str | None = None  # label line waiting for its numbers on the next line
    facts = []
    for i, line in enumerate(lines):
        s = line.strip()
        h = _header_years(s)
        if h:
            years, pending = h, None
            n = len(years)
            nums = rf"({NUM}(?:\s+{NUM}){{{n - 1}}})"
            row_re = re.compile(rf"^(.*?[A-Za-z].*?)\s+{nums}\s*%?$")
            num_re = re.compile(rf"^{nums}\s*%?$")
            continue
        if not years:
            continue
        label = quote = None
        m = row_re.match(s)
        if m and not YEAR.search(m.group(2)):
            label, vals, quote = m.group(1), m.group(2), line
        elif pending and (m2 := num_re.match(s)):
            label, vals, quote = pending, m2.group(1), lines[i - 1] + "\n" + line
        if label is None:
            pending = s if re.search(r"[A-Za-z]", s) and len(s) < 120 and not re.search(r"\d", s[-6:]) else None
            continue
        pending = None
        toks = re.findall(NUM, vals)
        if len(toks) != len(years):
            continue
        label = re.sub(r"\s+", " ", label).strip(" :$")
        if len(label) < 3 or len(label) > 150:
            continue
        per_share = bool(re.search(r"per share|per diluted|per basic", label, re.I))
        pct = s.endswith("%") or "%" in label
        canon = canonical_metric(label)
        for year, tok in zip(years, toks):
            v = _num(tok)
            if v is None:
                continue
            if pct:
                unit, vn = "%", v
            elif per_share:
                unit, vn = "USD/share", v
            else:
                unit, vn = ("USD", v * scale) if scale else (None, v)
            facts.append({
                "fact_id": f"{page['page_id']}:f{len(facts) + 1}",
                "page_id": page["page_id"],
                "doc_id": page["doc_id"],
                "kind": "number",
                "entity": entity,
                "metric": " | ".join(x for x in (canon, label, stmt) if x),
                "value": tok.replace("$", "").strip(),
                "value_num": vn,
                "unit": unit,
                # Repeated years (quarterly breakdowns) are not one annual figure; scope them to the filing.
                "period": f"FY{year}" if annual and len(set(years)) == len(years) else f"{year} ({page['doc_id']})",
                "qualifier": "none",
                "qualifier_text": None,
                "quote": quote,
            })
    return facts
