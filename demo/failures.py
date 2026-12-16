"""Failure buckets for one eval pass, and the pass-over-pass history that drives the next fix.

uv run python -m demo.failures --pass v1 [--results data/eval/results.jsonl]
"""
import argparse
import collections
import json
import shutil
from pathlib import Path

ORDER = ["correct", "error", "no answer", "retrieval miss", "read miss", "wrong despite gold page"]


def bucket(row: dict) -> str:
    v = row["veritas"]
    if v["correct"]:
        return "correct"
    if v.get("status") == "error":
        return "error"
    if not v.get("answer", "").strip():
        return "no answer"
    if v.get("cite_hit"):
        return "wrong despite gold page"
    return "read miss" if v.get("retr_hit") else "retrieval miss"


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--pass", dest="name", required=True, help="label for this pass, e.g. v1")
    ap.add_argument("--results", type=Path, default=Path("data/eval/results.jsonl"))
    a = ap.parse_args()
    rows = [json.loads(l) for l in a.results.open()]
    by_type = collections.defaultdict(collections.Counter)
    for r in rows:
        by_type[r.get("type", "all")][bucket(r)] += 1
        by_type["all"][bucket(r)] += 1
    types = ["all"] + sorted(t for t in by_type if t != "all")
    print(f"{'bucket':26s}" + "".join(f"{t[:18]:>20s}" for t in types))
    for b in ORDER:
        print(f"{b:26s}" + "".join(f"{by_type[t][b]:>20d}" for t in types))
    passes = Path("data/eval/passes")
    passes.mkdir(parents=True, exist_ok=True)
    shutil.copy(a.results, passes / f"{a.name}.results.jsonl")
    summary = a.results.with_suffix(".summary.json")
    record = {"pass": a.name, "buckets": {t: dict(by_type[t]) for t in types},
              "summary": json.loads(summary.read_text()) if summary.exists() else None}
    (passes / f"{a.name}.json").write_text(json.dumps(record, indent=2))
    print(f"\nsaved -> {passes / (a.name + '.json')}")


if __name__ == "__main__":
    main()
