"""uv run python -m ledger tables --pages data/pages.jsonl --out data/facts.tables.jsonl"""
import argparse
import json
import sys
import time
from pathlib import Path

from contracts.validate import validate_obj
from ledger.tables import doc_meta, statement_facts


def tables(pages: Path, out: Path) -> None:
    t0 = time.perf_counter()
    n_pages = n_facts = 0
    with pages.open(encoding="utf-8") as src, out.open("w", encoding="utf-8") as dst:
        for line in src:
            p = json.loads(line)
            n_pages += 1
            entity, annual = doc_meta(p.get("doc_title") or p["doc_id"])
            for f in statement_facts(p, entity, annual):
                validate_obj(f, "facts")
                dst.write(json.dumps(f, ensure_ascii=False) + "\n")
                n_facts += 1
    print(f"{n_facts} facts from {n_pages} pages in {time.perf_counter() - t0:.1f}s", file=sys.stderr)


def main() -> int:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("tables")
    t.add_argument("--pages", type=Path, required=True)
    t.add_argument("--out", type=Path, required=True)
    a = ap.parse_args()
    if a.cmd == "tables":
        tables(a.pages, a.out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
