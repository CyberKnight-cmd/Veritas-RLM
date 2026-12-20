"""Summarises a stress run: per case and overall, then every miss with its answer.

    uv run python -m demo.stress.analyze [data/stress/out/results.jsonl]
"""
import json
import sys
from collections import defaultdict
from pathlib import Path

res = Path(sys.argv[1] if len(sys.argv) > 1 else "data/stress/out/results.jsonl")
rows = [json.loads(l) for l in res.open(encoding="utf-8")]
add = {r["case"]: r for r in rows if r["kind"] == "add"}  # last add per case wins
summ = {r["case"]: r for r in rows if r["kind"] == "summary"}
asks = defaultdict(dict)
for r in rows:
    if r["kind"] == "ask":
        asks[r["case"]][r["q"]] = r  # last answer per question wins (a resumed case re-asks)

print(f"{'case':16} {'pages':>5} {'ocr':>4} {'srch s':>6} {'enr s':>6} {'facts':>6} {'summ':>7} {'correct':>8} {'page ok':>8} {'verif':>6} {'med s':>6}")
tot = defaultdict(int)
for case, a in add.items():
    qs = list(asks[case].values())
    graded = [q for q in qs if q.get("correct") is not None]
    ok = sum(bool(q["correct"]) for q in graded)
    pg = [q for q in qs if q.get("page_ok") is not None]
    claims = sum(q.get("n_claims", 0) for q in qs)
    ver = sum(q.get("verified", 0) for q in qs)
    lat = sorted(q["elapsed_ms"] / 1000 for q in qs if "elapsed_ms" in q)
    s = summ.get(case)
    summary = f"{s['verified']}/{s['bullets']}" if s else "-"
    page_ok = f"{sum(bool(q['page_ok']) for q in pg)}/{len(pg)}"
    median = lat[len(lat) // 2] if lat else 0
    tail = "" if a["rc"] == 0 else f"  rc={a['rc']}: {a['err'][:70]}"
    print(f"{case:16} {a.get('pages') or 0:>5} {a.get('scanned') or 0:>4} {a.get('searchable_s') or '-':>6} "
          f"{a.get('enrich_s') or '-':>6} {a.get('facts') or 0:>6} {summary:>7} {f'{ok}/{len(graded)}':>8} {page_ok:>8} "
          f"{f'{ver}/{claims}':>6} {median:>6.1f}{tail}")
    tot["ok"] += ok
    tot["graded"] += len(graded)
    tot["claims"] += claims
    tot["ver"] += ver
    tot["empty"] += sum(q.get("n_claims", 0) == 0 for q in qs)
all_lat = sorted(q["elapsed_ms"] / 1000 for c in asks.values() for q in c.values() if "elapsed_ms" in q)
print(f"\nTOTAL correct {tot['ok']}/{tot['graded']}, empty answers {tot['empty']}, claims verified {tot['ver']}/{tot['claims']}, "
      f"answer time median {all_lat[len(all_lat) // 2]:.1f}s, p95 {all_lat[int(len(all_lat) * .95)]:.1f}s, max {all_lat[-1]:.1f}s, "
      f"over 20s: {sum(l > 20.5 for l in all_lat)}")
for r in rows:
    if r["kind"] == "concurrency":
        print("concurrency", {k: r[k] for k in ("concurrency", "max_wall_s", "median_wall_s", "over_deadline", "statuses")})
print("\nMISSES / EMPTY:")
for case, qs in asks.items():
    for q in qs.values():
        if q.get("correct") is False or q.get("n_claims") == 0:
            print(f"- [{case}] {q['q']}\n    expect {q.get('expect')} | cited {q.get('cited')} | {q.get('answer', q.get('error', ''))[:300]}")
