"""Narrative pages of the filings most cited by FinanceBench's domain/novel questions, up to --max-pages.

uv run python -m demo.demo_subset --out data/pages.demo.jsonl
"""
import argparse
import collections
import json
from pathlib import Path

from demo.eval import QUESTIONS, gold_pages
from ledger.extract import wants


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--pages", type=Path, default=Path("data/pages.jsonl"))
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--max-pages", type=int, default=1500)
    a = ap.parse_args()
    cites = collections.Counter(g.split(":")[0] for q in map(json.loads, QUESTIONS.open())
                                if q["question_type"] != "metrics-generated" for g in gold_pages(q))
    pages = [p for p in map(json.loads, a.pages.open()) if wants(p)]
    by_doc = collections.defaultdict(list)
    for p in pages:
        by_doc[p["doc_id"]].append(p)
    chosen = []
    for doc, _ in cites.most_common():
        if len(chosen) >= a.max_pages:
            break
        chosen += by_doc[doc]
    a.out.write_text("".join(json.dumps(p, ensure_ascii=False) + "\n" for p in chosen))
    print(f"{len(chosen)} narrative pages from {len({p['doc_id'] for p in chosen})} filings -> {a.out}")


if __name__ == "__main__":
    main()
