"""End-to-end question check on any workspace: ask each question through the real `veritas ask` and compare
with an expected answer.

    uv run python -m demo.check demo/india-finance.tsv --workspace data/workspaces/india-finance

The TSV has `question <TAB> expected <TAB> source`: `expected` is a regex matched against the answer with
digit-group commas removed (so 16,95,768 and 1695768 both match "1695768"); `source` is a substring of the
document id that should be cited. Prints a Markdown table and writes the rows as JSON lines next to the TSV
output path given by --out.
"""
import argparse
import json
import re
import subprocess
import sys
import time
from pathlib import Path


def run(question: str, workspace: str, deadline: str, veritas: str) -> tuple[dict, float]:
    t0 = time.perf_counter()
    p = subprocess.run([veritas, "ask", "--json", "--deadline", deadline, "--workspace", workspace, question],
                       capture_output=True, text=True)
    wall = time.perf_counter() - t0
    try:
        return json.loads(p.stdout), wall
    except json.JSONDecodeError:
        return {"claims": [], "status": "error", "error": p.stderr[-300:]}, wall


def grade(answer: dict, expected: str, source: str) -> dict:
    claims = answer.get("claims", [])
    text = " ".join(c["text"] for c in claims)
    flat = re.sub(r"(?<=\d),(?=\d)", "", text)
    cited = [p for c in claims for p in c.get("page_ids", [])]
    return {
        "correct": bool(re.search(expected, flat, re.I)),
        "cited_source": any(source in p for p in cited),
        "verified": sum(c.get("verdict") == "verified" for c in claims),
        "claims": len(claims),
        "answer": text,
        "cited": cited,
        "status": answer.get("status"),
        "elapsed_ms": answer.get("elapsed_ms"),
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("tsv", type=Path)
    ap.add_argument("--workspace", required=True)
    ap.add_argument("--deadline", default="20s")
    ap.add_argument("--veritas", default="target/release/veritas")
    ap.add_argument("--out", type=Path, help="JSON lines of every graded answer")
    a = ap.parse_args()
    rows = [l.rstrip("\n").split("\t") for l in a.tsv.open(encoding="utf-8") if l.strip() and not l.startswith("#")]
    out = []
    print("| # | Question | Expected | Correct | Cited source | ✓ claims | Time |\n|---|---|---|---|---|---|---|")
    for i, (q, expected, source) in enumerate(rows, 1):
        answer, wall = run(q, a.workspace, a.deadline, a.veritas)
        g = dict(grade(answer, expected, source), question=q, expected=expected, source=source, wall_s=round(wall, 1))
        out.append(g)
        print(f"| {i} | {q} | `{expected}` | {'✅' if g['correct'] else '❌'} | {'✅' if g['cited_source'] else '❌'} | "
              f"{g['verified']}/{g['claims']} | {(g['elapsed_ms'] or 0) / 1000:.1f} s |", flush=True)
    n = len(out)
    print(f"\n**{sum(g['correct'] for g in out)}/{n} correct**, {sum(g['cited_source'] for g in out)}/{n} cite the right document, "
          f"{sum(g['verified'] for g in out)}/{sum(g['claims'] for g in out)} claims verified.")
    if a.out:
        a.out.parent.mkdir(parents=True, exist_ok=True)
        a.out.write_text("".join(json.dumps(g, ensure_ascii=False) + "\n" for g in out), encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
