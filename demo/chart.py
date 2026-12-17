"""Draws docs/assets/results.svg (the README's results chart) from a stored FinanceBench run.

uv run python -m demo.chart data/eval/v9.jsonl
"""
import json
import sys
from pathlib import Path

TYPES = [("All 150 questions", None), ("Statement figures + arithmetic (50)", "metrics-generated"),
         ("Open-ended (50)", "novel-generated"), ("Analyst judgement (50)", "domain-relevant")]


def rows_of(results: list[dict]) -> list[tuple[str, float, float, str]]:
    out = []
    for label, t in TYPES:
        r = [x for x in results if t is None or x["type"] == t]
        v, b = (sum(x[s]["correct"] for x in r) for s in ("veritas", "baseline"))
        out.append((label, v / len(r), b / len(r), f"{v} vs {b}"))
    r = results
    v, b = (sum(x[s]["retr_hit"] for x in r) for s in ("veritas", "baseline"))
    out.append(("Read the page with the answer", v / len(r), b / len(r), f"{v} vs {b}"))
    return out


def svg(rows: list[tuple[str, float, float, str]]) -> str:
    w, left, bar, gap, top = 760, 250, 16, 22, 56
    span = w - left - 70
    h = top + len(rows) * (2 * bar + gap) + 10
    parts = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" font-family="-apple-system,Segoe UI,Helvetica,Arial,sans-serif">',
             "<style>text{fill:#57606a}.t{fill:#24292f;font-weight:600}.v{fill:#2f81f7}.b{fill:#8c959f}"
             "@media (prefers-color-scheme:dark){text{fill:#8b949e}.t{fill:#e6edf3}}</style>",
             f'<text class="t" x="0" y="20" font-size="15">FinanceBench, 150 questions over 12,013 pages, same 4B model</text>',
             f'<rect class="v" x="0" y="34" width="12" height="12" rx="2"/><text x="18" y="44" font-size="12">Veritas</text>',
             f'<rect class="b" x="80" y="34" width="12" height="12" rx="2"/><text x="98" y="44" font-size="12">RAG baseline (dense top-5)</text>']
    y = top
    for label, v, b, note in rows:
        parts.append(f'<text x="{left - 10}" y="{y + bar + 4}" font-size="12" text-anchor="end">{label}</text>')
        for cls, frac, dy in (("v", v, 0), ("b", b, bar + 2)):
            parts.append(f'<rect class="{cls}" x="{left}" y="{y + dy}" width="{max(frac * span, 1):.1f}" height="{bar}" rx="2"/>')
            parts.append(f'<text x="{left + frac * span + 6:.1f}" y="{y + dy + 12}" font-size="11">{frac:.0%}</text>')
        parts.append(f'<text x="{left - 10}" y="{y + bar + 18}" font-size="10" text-anchor="end">{note}</text>')
        y += 2 * bar + gap
    parts.append("</svg>")
    return "\n".join(parts)


def main() -> None:
    results = [json.loads(line) for line in Path(sys.argv[1]).open()]
    out = Path("docs/assets/results.svg")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(svg(rows_of(results)) + "\n")
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
