"""FinanceBench eval: Veritas-RLM (`veritas serve`) vs a chunk-and-summarise baseline on the same LLM.

uv run python -m demo.eval --n 150 --out data/eval/results.jsonl
Needs `veritas serve` on :7070 (indexed corpus) and llama-server on :8080.
"""
import argparse
import json
import re
import statistics
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

from ingest.convert import assign_doc_ids

QUESTIONS = Path("data/financebench/data/financebench_open_source.jsonl")
BASE_K = 5
BASE_PAGE_CHARS = 2000  # 5 pages fit one 4,096-token llama-server slot; table pages tokenize densely
BASE_MAX_TOKENS = 600


def gold_pages(q: dict) -> set[str]:
    # FinanceBench evidence_page_num is 0-based; our page_no is 1-based.
    return {f"{assign_doc_ids([Path(e['doc_name'])])[Path(e['doc_name'])]}:p{e['evidence_page_num'] + 1}" for e in q["evidence"]}


def _split(pid: str) -> tuple[str, int]:
    doc, p = pid.rsplit(":p", 1)
    return doc, int(p)


def page_hit(cited: list[str], gold: set[str], tol: int = 1) -> bool:
    g = [_split(x) for x in gold]
    return any(d == gd and abs(p - gp) <= tol for d, p in map(_split, cited) for gd, gp in g)


SCALE = {"thousand": 1e3, "million": 1e6, "billion": 1e9, "trillion": 1e12}
FIGURE = re.compile(r"([$₹€£]\s*)?(\d[\d,]*(?:\.\d+)?)\s*(thousand|million|billion|trillion)?", re.I)
YEAR = re.compile(r"(?:19|20)\d\d")


def numbers(s: str) -> list[float]:
    return [float(m.replace(",", "")) for m in re.findall(r"\d[\d,]*(?:\.\d+)?", s)]


def figures(s: str) -> list[tuple[float, str | None, int]]:
    """(value, scale word, decimals shown) for each number, years dropped unless there is nothing else.
    A year is a bare 4-digit token: "$2,000" or "2,000" is an amount."""
    found = [(cur, n, w) for cur, n, w in FIGURE.findall(s)]
    out = [(float(n.replace(",", "")), w.lower() if w else None, len(n.split(".")[1]) if "." in n else 0) for _, n, w in found]
    rest = [f for f, (cur, n, w) in zip(out, found) if cur or w or not YEAR.fullmatch(n)]
    return rest or out


def numeric_match(answer: str, gold: str) -> bool | None:
    """True only when the answer's figures and the gold's are the same set (each side's every figure matches one
    on the other), so "$100" never passes for "$100 million" and a gold figure quoted as context beside a
    different answer does not count. False sends the answer to the LLM judge; None: the gold has no number."""
    g = figures(gold)
    if not g:
        return None
    # A percentage on one side and a ratio on the other ("79.81%" vs gold "0.8") is the same answer.
    scales = [1.0] if ("%" in answer) == ("%" in gold) else [1.0, 0.01 if "%" in answer else 100.0]
    a = figures(answer)

    def same(af: tuple, gf: tuple) -> bool:
        gv, gw, gd = gf
        # 1 % tolerance, plus rounding of the gold's last shown decimal (0.8 covers 0.7981).
        tol = max(0.01 * abs(gv), 0.5 * 10 ** -gd if gd else 0) + 1e-9
        for k in scales:
            av = af[0] * k
            # A gold with a scale word needs the same magnitude; a bare gold ("$1577.00", in millions) takes any.
            if gw and af[1] != gw:
                if af[1] is None or abs(av * SCALE[af[1]] - gv * SCALE[gw]) > tol * SCALE[gw]:
                    continue
            if abs(av - gv) <= tol or (gw and af[1] and af[1] != gw):
                return True
        return False

    return bool(a) and all(any(same(x, y) for x in a) for y in g) and all(any(same(x, y) for y in g) for x in a)


def _post(url: str, body: dict, timeout: float = 120) -> dict:
    req = urllib.request.Request(url, json.dumps(body).encode(), {"content-type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.load(r)


def _get(url: str) -> dict | list:
    with urllib.request.urlopen(url, timeout=60) as r:
        return json.load(r)


def chat(llm: str, messages: list[dict], schema: dict | None = None, max_tokens: int = 300) -> str:
    body = {"messages": messages, "temperature": 0, "max_tokens": max_tokens}
    if schema:
        body["response_format"] = {"type": "json_schema", "json_schema": {"name": "out", "schema": schema}}
    return _post(f"{llm}/v1/chat/completions", body)["choices"][0]["message"]["content"]


def run_veritas(api: str, question: str, deadline_ms: int) -> dict:
    t0 = time.perf_counter()
    req = urllib.request.Request(f"{api}/ask", json.dumps({"question": question, "deadline_ms": deadline_ms}).encode(), {"content-type": "application/json"})
    hits, done, event = [], None, None
    with urllib.request.urlopen(req, timeout=deadline_ms / 1000 + 30) as r:
        for raw in r:
            line = raw.decode().rstrip("\n")
            if line.startswith("event:"):
                event = line[6:].strip()
            elif line.startswith("data:") and event in ("hits", "done"):
                data = json.loads(line[5:])
                if event == "hits":
                    hits += data["page_ids"]
                else:
                    done = data
    wall = (time.perf_counter() - t0) * 1000
    claims = done["claims"] if done else []
    return {
        "answer": " ".join(c["text"] for c in claims),
        "cited": sorted({p for c in claims for p in c["page_ids"]}),
        "retrieved": list(dict.fromkeys(hits)),
        "verdicts": [c.get("verdict") for c in claims],
        "conflicts": len(done["conflicts"]) if done else 0,
        "status": done["status"] if done else "error",
        "timings_ms": done["timings_ms"] if done else {},
        "wall_ms": round(wall),
    }


def run_baseline(api: str, llm: str, question: str, page_chars: int = BASE_PAGE_CHARS) -> dict:
    """Chunk-and-summarise: dense top-k pages, truncated to `page_chars`, one LLM call."""
    t0 = time.perf_counter()
    hits = _get(f"{api}/search?" + urllib.parse.urlencode({"q": question, "k": BASE_K}))
    ids = [h["page_id"] for h in hits]
    pages = [_get(f"{api}/page/{urllib.parse.quote(i, safe='')}") for i in ids]
    schema = {"type": "object", "required": ["answer", "page_ids"], "properties": {
        "answer": {"type": "string"}, "page_ids": {"type": "array", "items": {"enum": ids}}}}
    for chars in (page_chars, page_chars // 2):  # a 400 means the prompt overflowed the slot: retry shorter
        ctx = "\n\n".join(f"[{p['page_id']}] ({p.get('doc_title', '')})\n{p['text'][:chars]}" for p in pages)
        try:
            out = json.loads(chat(llm, [
                {"role": "system", "content": "Answer the question using only the excerpts. Keep numbers exact. Cite the page_ids you used."},
                {"role": "user", "content": f"{ctx}\n\nQuestion: {question}"},
            ], schema, max_tokens=BASE_MAX_TOKENS))
            break
        except urllib.error.HTTPError as e:
            if e.code != 400 or chars != page_chars:
                raise
    return {"answer": out["answer"], "cited": out["page_ids"], "retrieved": ids, "wall_ms": round((time.perf_counter() - t0) * 1000)}


JUDGE = {"type": "object", "required": ["correct"], "properties": {"correct": {"type": "boolean"}}}


def judge(llm: str, q: dict, answer: str) -> bool:
    if not answer.strip():
        return False
    m = numeric_match(answer, q["answer"])
    if m:
        return True
    msgs = [
        {"role": "system", "content": "You grade answers to financial questions. A candidate is correct if it states the same "
         "facts and numbers as the gold answer (units may differ, small rounding is fine). Extra correct detail is fine; "
         "a wrong number, wrong direction, or refusal is incorrect."},
        {"role": "user", "content": f"Question: {q['question']}\nGold answer: {q['answer']}\nCandidate: {answer}"},
    ]
    for max_tokens in (20, 60):  # the model occasionally returns nothing; one retry, then count it wrong
        try:
            return bool(json.loads(chat(llm, msgs, JUDGE, max_tokens=max_tokens))["correct"])
        except (json.JSONDecodeError, KeyError) as e:
            print(f"judge: unusable reply ({e}); retrying" if max_tokens == 20 else f"judge: gave up ({e}); counted wrong", flush=True)
    return False


def pct(xs: list[float], p: float) -> float:
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(round(p * (len(xs) - 1))))] if xs else 0.0


def summarise(rows: list[dict]) -> dict:
    out = {"n": len(rows)}
    for sys in ("veritas", "baseline"):
        r = [x[sys] for x in rows]
        wall = [x["wall_ms"] for x in r]
        out[sys] = {
            "correct": sum(x["correct"] for x in r),
            "cited_gold_page": sum(x["cite_hit"] for x in r),
            "retrieved_gold_page": sum(x["retr_hit"] for x in r),
            "p50_ms": statistics.median(wall) if wall else 0,
            "p95_ms": pct(wall, 0.95),
            "max_ms": max(wall, default=0),
        }
    v = [x["veritas"] for x in rows]
    out["veritas"]["deadline_cut"] = sum(x["status"] == "deadline_cut" for x in v)
    out["veritas"]["errors"] = sum(x["status"] == "error" for x in v)
    claims = [vd for x in v for vd in x["verdicts"]]
    out["veritas"]["claims"] = len(claims)
    out["veritas"]["claims_verified"] = sum(vd == "verified" for vd in claims)
    for stage in ("engine", "plan", "sub_llm", "synthesis", "verify"):
        xs = [x["timings_ms"].get(stage, 0) for x in v if x["timings_ms"]]
        out["veritas"][f"{stage}_p50_ms"] = statistics.median(xs) if xs else 0
        out["veritas"][f"{stage}_p95_ms"] = pct(xs, 0.95)
    return out


def rerun_baseline(a) -> None:
    qs = {q["financebench_id"]: q for q in map(json.loads, QUESTIONS.open())}
    rows = [json.loads(l) for l in a.out.open()]
    for row in rows:
        if not row["baseline"].get("error") and not a.baseline_all:
            continue
        q = qs[row["id"]]
        try:
            r = run_baseline(a.api, a.llm, q["question"], a.baseline_chars)
        except Exception as e:
            r = {"answer": "", "cited": [], "retrieved": [], "wall_ms": 0, "error": str(e)}
        gold = set(row["gold_pages"])
        r.update(correct=judge(a.llm, q, r["answer"]), cite_hit=page_hit(r["cited"], gold), retr_hit=page_hit(r["retrieved"], gold))
        row["baseline"] = r
        print(f"{row['id']}: baseline {'Y' if r['correct'] else 'n'} {r.get('error', '')[:60]}", flush=True)
    a.out.write_text("".join(json.dumps(r) + "\n" for r in rows))
    s = summarise(rows)
    a.out.with_suffix(".summary.json").write_text(json.dumps(s, indent=2))
    print(json.dumps(s, indent=2))


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--api", default="http://127.0.0.1:7070")
    ap.add_argument("--llm", default="http://127.0.0.1:8080")
    ap.add_argument("--n", type=int, default=150)
    ap.add_argument("--stride", type=int, default=1, help="every k-th question: a fixed, company-balanced sample for A/B passes")
    ap.add_argument("--deadline-ms", type=int, default=20000)
    ap.add_argument("--out", type=Path, default=Path("data/eval/results.jsonl"))
    ap.add_argument("--rerun-baseline", action="store_true", help="re-run only baseline rows that errored")
    ap.add_argument("--baseline-all", action="store_true", help="with --rerun-baseline: re-run every baseline row (e.g. with new --baseline-chars)")
    ap.add_argument("--baseline-chars", type=int, default=BASE_PAGE_CHARS, help="characters of each retrieved page the baseline reads")
    ap.add_argument("--rejudge", action="store_true", help="re-score stored answers (both systems) with the current judge")
    a = ap.parse_args()
    if a.rejudge:
        qs = {q["financebench_id"]: q for q in map(json.loads, QUESTIONS.open())}
        rows = [json.loads(l) for l in a.out.open()]
        for row in rows:
            for sys_ in ("veritas", "baseline"):
                row[sys_]["correct"] = judge(a.llm, qs[row["id"]], row[sys_]["answer"])
        a.out.write_text("".join(json.dumps(r) + "\n" for r in rows))
        s = summarise(rows)
        a.out.with_suffix(".summary.json").write_text(json.dumps(s, indent=2))
        print(f"rejudged {len(rows)}: veritas {s['veritas']['correct']}, baseline {s['baseline']['correct']}")
        return
    if a.rerun_baseline:
        rerun_baseline(a)
        return
    qs = [json.loads(l) for l in QUESTIONS.open()][:: a.stride][: a.n]
    a.out.parent.mkdir(parents=True, exist_ok=True)
    done = {json.loads(l)["id"] for l in a.out.open()} if a.out.exists() else set()
    with a.out.open("a") as f:
        for q in qs:
            if q["financebench_id"] in done:
                continue
            gold = gold_pages(q)
            row = {"id": q["financebench_id"], "type": q["question_type"], "question": q["question"], "gold": q["answer"], "gold_pages": sorted(gold)}
            for sys, fn in (("veritas", lambda: run_veritas(a.api, q["question"], a.deadline_ms)), ("baseline", lambda: run_baseline(a.api, a.llm, q["question"], a.baseline_chars))):
                try:
                    r = fn()
                except Exception as e:  # record and keep going; one failure must not end a 150-question run
                    r = {"answer": "", "cited": [], "retrieved": [], "verdicts": [], "status": "error", "timings_ms": {}, "wall_ms": 0, "error": str(e)}
                r["correct"] = judge(a.llm, q, r["answer"])
                r["cite_hit"] = page_hit(r["cited"], gold)
                r["retr_hit"] = page_hit(r["retrieved"], gold)
                row[sys] = r
            f.write(json.dumps(row) + "\n")
            f.flush()
            print(f"{row['id']}: veritas {'Y' if row['veritas']['correct'] else 'n'} {row['veritas']['wall_ms']}ms | "
                  f"baseline {'Y' if row['baseline']['correct'] else 'n'} {row['baseline']['wall_ms']}ms", flush=True)
    rows = [json.loads(l) for l in a.out.open()]
    s = summarise(rows)
    a.out.with_suffix(".summary.json").write_text(json.dumps(s, indent=2))
    print(json.dumps(s, indent=2))


if __name__ == "__main__":
    main()
