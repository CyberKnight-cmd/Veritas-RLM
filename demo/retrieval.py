"""Recall@k of the gold evidence page per retriever mode, over the FinanceBench questions (no LLM).

uv run python -m demo.retrieval
"""
import json
import time
import urllib.parse
import urllib.request

from demo.eval import QUESTIONS, gold_pages, page_hit

KS = (1, 5, 10, 20, 50)


def main() -> None:
    qs = [json.loads(l) for l in QUESTIONS.open()]
    for mode in ("bm25", "dense", "hybrid", "ledger"):
        hit = {k: 0 for k in KS}
        ms = []
        for q in qs:
            t = time.perf_counter()
            url = "http://127.0.0.1:7070/search?" + urllib.parse.urlencode({"q": q["question"], "k": max(KS), "mode": mode})
            ids = [h["page_id"] for h in json.load(urllib.request.urlopen(url))]
            ms.append((time.perf_counter() - t) * 1000)
            for k in KS:
                hit[k] += page_hit(ids[:k], gold_pages(q))
        ms.sort()
        print(f"{mode:7s} " + "  ".join(f"R@{k}={hit[k] / len(qs):.0%}" for k in KS) + f"  p50={ms[len(ms) // 2]:.0f}ms")


if __name__ == "__main__":
    main()
