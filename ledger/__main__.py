"""uv run python -m ledger tables --pages data/pages.jsonl --out data/facts.tables.jsonl
uv run python -m ledger contradictions --facts data/facts.tables.jsonl --out data/contradictions.jsonl
uv run python -m ledger extract --pages data/pages.demo.jsonl --out data/facts.llm.jsonl [--workers 4]
uv run python -m ledger summarise --facts data/facts.jsonl --contradictions data/contradictions.jsonl --out data/summary.json"""
import argparse
import json
import sys
import time
from pathlib import Path

from contracts.validate import validate_obj
from ledger import extract, summary
from ledger.contradictions import find_contradictions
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


def contradictions(facts: Path, out: Path) -> None:
    t0 = time.perf_counter()
    rows = [json.loads(l) for l in facts.open(encoding="utf-8")]
    found = find_contradictions(rows)
    with out.open("w", encoding="utf-8") as dst:
        for c in found:
            validate_obj(c, "contradictions")
            dst.write(json.dumps(c, ensure_ascii=False) + "\n")
    print(f"{len(found)} contradictions from {len(rows)} facts in {time.perf_counter() - t0:.1f}s", file=sys.stderr)


def main() -> int:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("tables")
    t.add_argument("--pages", type=Path, required=True)
    t.add_argument("--out", type=Path, required=True)
    c = sub.add_parser("contradictions")
    c.add_argument("--facts", type=Path, required=True)
    c.add_argument("--out", type=Path, required=True)
    e = sub.add_parser("extract")
    e.add_argument("--pages", type=Path, required=True)
    e.add_argument("--out", type=Path, required=True)
    e.add_argument("--failed", type=Path, help="default: <out>.failed")
    e.add_argument("--workers", type=int, default=4)
    e.add_argument("--llm", default="http://127.0.0.1:8080")
    m = sub.add_parser("summarise")
    m.add_argument("--facts", type=Path, required=True)
    m.add_argument("--contradictions", type=Path)
    m.add_argument("--pages", type=Path, default=Path("data/pages.jsonl"))
    m.add_argument("--out", type=Path, required=True)
    m.add_argument("--workers", type=int, default=4)
    m.add_argument("--llm", default="http://127.0.0.1:8080")
    m.add_argument("--veritas", default="target/release/veritas")
    m.add_argument("--index", default="data/index", help="the workspace index the bullets are checked against")
    a = ap.parse_args()
    if a.cmd == "summarise":
        t0 = time.perf_counter()
        s = summary.run(a.facts, a.contradictions, a.pages, a.out, summary.llama_json(a.llm), a.workers, a.veritas, str(a.index))
        bullets = s["corpus"]["bullets"] + [b for d in s["documents"] for b in d["bullets"]]
        ok = sum(b["verdict"] == "verified" for b in bullets)
        print(f"{len(bullets)} bullets ({ok} verified) over {len(s['documents'])} filings in {time.perf_counter() - t0:.0f}s", file=sys.stderr)
        return 0
    if a.cmd == "tables":
        tables(a.pages, a.out)
    elif a.cmd == "contradictions":
        contradictions(a.facts, a.out)
    else:
        extract.run(a.pages, a.out, a.failed or a.out.with_suffix(".failed"), extract.llama_chat(a.llm), a.workers)
    return 0


if __name__ == "__main__":
    sys.exit(main())
