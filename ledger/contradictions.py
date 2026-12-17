"""Cross-document contradictions: group ledger rows by (entity, metric, period, unit) and flag filings that disagree."""
import re
from itertools import combinations

from ledger.tables import STATEMENTS

REL_TOL = 0.005  # SRS: relative difference > 0.5 %
STATEMENT_TAGS = tuple(f" | {name}" for name, _ in STATEMENTS)
GENERIC = re.compile(r"^(other\b.*|total|basic|diluted|products|services)$", re.I)
MAX_RATIO = 1.25  # restatements adjust a figure; a bigger gap means two different rows share a label


def _comparable(f: dict) -> bool:
    # Annual periods only (interim and repeated-year columns are doc-scoped), primary statement rows only,
    # since segment and MD&A tables reuse statement labels for partial figures.
    m = f["metric"]
    label = m.split(" | ")[-2] if m.count(" | ") >= 1 else m
    return ((f.get("period") or "").startswith("FY") and f.get("value_num") is not None
            and m.endswith(STATEMENT_TAGS) and not GENERIC.match(label))


def find_contradictions(facts: list[dict]) -> list[dict]:
    groups: dict[tuple, list[dict]] = {}
    for f in filter(_comparable, facts):
        groups.setdefault((f["entity"], f["metric"].lower(), f["period"], f.get("unit")), []).append(f)
    out = []
    for (_, _, period, _), rows in groups.items():
        for a, b in combinations(rows, 2):
            if a["doc_id"] == b["doc_id"]:
                continue
            x, y = a["value_num"], b["value_num"]
            if abs(x - y) <= REL_TOL * max(abs(x), abs(y)):
                continue
            if x * y <= 0 or max(abs(x), abs(y)) > MAX_RATIO * min(abs(x), abs(y)):
                continue
            out.append({
                "contradiction_id": f"c{len(out) + 1}",
                "key": {"entity": a["entity"], "metric": a["metric"], "period": period},
                "conflict_type": "value_mismatch",
                "fact_ids": [a["fact_id"], b["fact_id"]],
                "note": f"{a['doc_id']} reports {a['value']}, {b['doc_id']} reports {b['value']}",
            })
    return out
