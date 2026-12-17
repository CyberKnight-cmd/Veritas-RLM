"""Failure buckets for one eval pass, and the pass-over-pass history that drives the next fix.

uv run python -m demo.failures --pass v1 [--results data/eval/results.jsonl]
"""
import argparse
import collections
import json
import shutil
import statistics
from pathlib import Path

from demo.eval import QUESTIONS

SAMPLE_STRIDE = 3  # the fixed 50-question sample every pass is compared on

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


def metrics(rows: list[dict]) -> dict:
    wall = sorted(r["veritas"]["wall_ms"] for r in rows)
    bwall = sorted(r["baseline"]["wall_ms"] for r in rows)
    return {
        "n": len(rows),
        "correct": sum(r["veritas"]["correct"] for r in rows),
        "cited_gold_page": sum(r["veritas"]["cite_hit"] for r in rows),
        "p50_ms": statistics.median(wall) if wall else 0,
        "p95_ms": wall[int(.95 * (len(wall) - 1))] if wall else 0,
        "buckets": {b: sum(bucket(r) == b for r in rows) for b in ORDER},
        "baseline_correct": sum(r["baseline"]["correct"] for r in rows),
        "baseline_p50_ms": statistics.median(bwall) if bwall else 0,
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--pass", dest="name", required=True, help="label for this pass, e.g. v1")
    ap.add_argument("--results", type=Path, default=Path("data/eval/results.jsonl"))
    ap.add_argument("--note", default="", help="what changed in this pass")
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
    keep = passes / f"{a.name}.results.jsonl"
    if a.results.resolve() != keep.resolve():
        shutil.copy(a.results, keep)
    summary = a.results.with_suffix(".summary.json")
    sample_ids = {json.loads(l)["financebench_id"] for l in list(QUESTIONS.open())[::SAMPLE_STRIDE]}
    sample = [r for r in rows if r["id"] in sample_ids]
    record = {"pass": a.name, "note": a.note, "sample": metrics(sample) if len(sample) == len(sample_ids) else None,
              "all": metrics(rows) if len(rows) >= 150 else None, "buckets": {t: dict(by_type[t]) for t in types},
              "summary": json.loads(summary.read_text()) if summary.exists() else None}
    (passes / f"{a.name}.json").write_text(json.dumps(record, indent=2))
    print(f"\nsaved -> {passes / (a.name + '.json')}")


if __name__ == "__main__":
    main()
