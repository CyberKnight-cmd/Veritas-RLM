"""Compare eval passes on the questions they share.

uv run python -m demo.compare data/eval/passes/v1.results.jsonl data/eval/v2.jsonl
"""
import json
import statistics
import sys
from pathlib import Path

from demo.failures import ORDER, bucket


def load(p: str) -> dict:
    return {r["id"]: r for r in map(json.loads, Path(p).open())}


def main() -> None:
    runs = [(Path(p).stem, load(p)) for p in sys.argv[1:]]
    common = set.intersection(*(set(r) for _, r in runs))
    print(f"{len(common)} shared questions\n{'':28s}" + "".join(f"{n:>16s}" for n, _ in runs) + f"{'baseline':>16s}")
    rows = lambda r: [r[i] for i in sorted(common)]
    def line(label, f):
        base = f(rows(runs[0][1]), "baseline")
        print(f"{label:28s}" + "".join(f"{f(rows(r), 'veritas'):>16}" for _, r in runs) + f"{base:>16}")
    line("correct", lambda rs, s: sum(x[s]["correct"] for x in rs))
    line("cited gold page", lambda rs, s: sum(x[s]["cite_hit"] for x in rs))
    line("p50 s", lambda rs, s: f"{statistics.median(x[s]['wall_ms'] for x in rs) / 1000:.1f}")
    line("p95 s", lambda rs, s: f"{sorted(x[s]['wall_ms'] for x in rs)[int(.95 * (len(rs) - 1))] / 1000:.1f}")
    for b in ORDER[1:]:
        print(f"{b:28s}" + "".join(f"{sum(bucket(x) == b for x in rows(r)):>16}" for _, r in runs))


if __name__ == "__main__":
    main()
