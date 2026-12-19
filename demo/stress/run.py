"""Stress run over the suite from `demo.stress.build`: `veritas add` per case into data/workspaces/stress-<case>, every
question through `veritas ask`, then concurrent questions against `veritas serve`. Resumable: a rerun skips finished
cases. Run from the repo root; `uv run python -m demo.stress.analyze` summarises the results.

    uv run python -u -m demo.stress.run [SUITE_DIR] [OUT_DIR]      (defaults: data/stress/suite data/stress/out)

Progress: OUT_DIR/progress.log (one line per step); results: OUT_DIR/results.jsonl; add logs: OUT_DIR/<ws>.add.log
"""
import json
import re
import subprocess
import sys
import time
import urllib.request
from datetime import datetime
from pathlib import Path

EXE = str(Path("target/release") / ("veritas.exe" if sys.platform == "win32" else "veritas"))
suite = Path(sys.argv[1] if len(sys.argv) > 1 else "data/stress/suite")
out = Path(sys.argv[2] if len(sys.argv) > 2 else "data/stress/out")
out.mkdir(parents=True, exist_ok=True)
RES, PROG = out / "results.jsonl", out / "progress.log"
QS = json.loads((suite / "questions.json").read_text(encoding="utf-8"))
ORDER = ["short", "scanned", "tables", "mixed", "charts", "slides", "contract", "french", "letters", "form-w9", "paper-bert",
         "earnings-ulta", "edge-rotated", "edge-blank", "edge-encrypted", "edge-corrupt", "non-pdf", "report-ipcc", "10k-amd",
         "scan-rbi-1958", "long"]
CONC_CASE, CONC_PORT = "10k-amd", 7071


def now():
    return datetime.now().strftime("%H:%M:%S")


def progress(msg):
    line = f"{now()} {msg}"
    print(line, flush=True)
    with PROG.open("a", encoding="utf-8") as f:
        f.write(line + "\n")


def record(rec):
    rec["t"] = now()
    with RES.open("a", encoding="utf-8") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")


def norm(s):
    return re.sub(r"(?<=\d),(?=\d)", "", s.lower())


def done_cases():
    if not RES.exists():
        return set()
    return {r["case"] for r in map(json.loads, RES.open(encoding="utf-8")) if r.get("kind") == "case_done"}


def ws_of(case):
    return Path("data/workspaces") / f"stress-{case}"


def run_case(case):
    ws = ws_of(case)
    progress(f"[{case}] adding {suite / case} -> {ws}")
    t = time.perf_counter()
    p = subprocess.run([EXE, "--workspace", str(ws), "add", str((suite / case).resolve())], capture_output=True, text=True,
                       encoding="utf-8", errors="replace")
    wall = time.perf_counter() - t
    (out / f"stress-{case}.add.log").write_text(p.stdout + "\n--- stderr ---\n" + p.stderr, encoding="utf-8")
    ready = re.search(r"ready for questions: (\d+) pages \((\d+) scanned\) from (\d+) files, (\d+) facts, in (\d+)s", p.stdout)
    enr = re.search(r"ledger and summary ready: (\d+) narrative facts, (\d+) in all, in (\d+)s", p.stdout)
    err = (p.stderr.strip().splitlines() or [""])[-1][:400] if p.returncode else ""
    rec = {"kind": "add", "case": case, "rc": p.returncode, "wall_s": round(wall, 1), "err": err,
           "pages": ready and int(ready[1]), "scanned": ready and int(ready[2]), "files": ready and int(ready[3]),
           "facts_when_searchable": ready and int(ready[4]), "searchable_s": ready and int(ready[5]),
           "narrative_facts": enr and int(enr[1]), "facts": enr and int(enr[2]), "enrich_s": enr and int(enr[3]),
           "enrich_skipped": "skipped narrative facts" in p.stdout, "unreadable": re.findall(r"could not read (.*)", p.stdout)}
    record(rec)
    progress(f"[{case}] add rc={p.returncode} in {wall:.0f}s: " + (
        f"{rec['pages']} pages ({rec['scanned']} OCR), searchable in {rec['searchable_s']}s, "
        f"{rec['facts_when_searchable']} facts then (tables), {rec['narrative_facts']} narrative after enrichment ({rec['enrich_s']}s)" if ready else err))
    if p.returncode == 0 and ready:
        summ = ws / "summary.json"
        if summ.exists():
            s = json.loads(summ.read_text(encoding="utf-8"))
            bullets = [b for d in s.get("documents", []) for b in d.get("bullets", [])]
            record({"kind": "summary", "case": case, "docs": len(s.get("documents", [])), "bullets": len(bullets),
                    "verified": sum(b.get("verdict") == "verified" for b in bullets)})
        for q in QS.get(case, []):
            ask(case, ws, q)
    record({"kind": "case_done", "case": case})


def ask(case, ws, q):
    t = time.perf_counter()
    a = subprocess.run([EXE, "--workspace", str(ws), "ask", q["q"], "--json"], capture_output=True, text=True,
                       encoding="utf-8", errors="replace")
    wall = time.perf_counter() - t
    try:
        ans = json.loads(a.stdout[a.stdout.index("{"):])
    except ValueError:
        record({"kind": "ask", "case": case, "q": q["q"], "rc": a.returncode, "error": a.stderr[-400:]})
        progress(f"[{case}] ASK FAILED rc={a.returncode}: {q['q'][:60]}")
        return
    text = " ".join(c["text"] for c in ans["claims"])
    cited = sorted({pid for c in ans["claims"] for pid in c["page_ids"]})
    correct = any(norm(e) in norm(text) for e in q["expect"]) if q["expect"] else None
    want = f"{q['doc']}:p{q['page']}" if q.get("doc") else (f":p{q['page']}" if q.get("page") else None)
    page_ok = None if want is None else any(pid == want if q.get("doc") else pid.endswith(want) for pid in cited)
    verdicts = [c.get("verdict") for c in ans["claims"]]
    record({"kind": "ask", "case": case, "q": q["q"], "correct": correct, "page_ok": page_ok, "status": ans["status"],
            "elapsed_ms": ans["elapsed_ms"], "wall_s": round(wall, 1), "n_claims": len(ans["claims"]),
            "verified": verdicts.count("verified"), "cited": cited, "answer": text[:400], "expect": q["expect"],
            "note": q.get("note", "")})
    mark = "N/A " if correct is None else "OK  " if correct else "EMPTY" if not ans["claims"] else "MISS"
    progress(f"[{case}] {mark} {ans['elapsed_ms'] / 1000:.1f}s {verdicts.count('verified')}/{len(verdicts)} verified "
             f"page_ok={page_ok} | {q['q'][:60]} -> {text[:90]}")


def concurrency():
    ws = ws_of(CONC_CASE)
    if CONC_CASE not in QS or not (ws / "index").exists():
        progress(f"[concurrency] skipped: no {CONC_CASE} workspace")
        return
    progress(f"[concurrency] serve on {ws}, port {CONC_PORT}")
    log = (out / "serve.log").open("w", encoding="utf-8")
    srv = subprocess.Popen([EXE, "--workspace", str(ws), "serve", "--port", str(CONC_PORT)], stdout=log, stderr=log)
    try:
        for _ in range(180):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{CONC_PORT}/health", timeout=2)
                break
            except OSError:
                time.sleep(1)
        qs = [q["q"] for q in QS[CONC_CASE][:4]]
        p = subprocess.run([sys.executable, str(Path(__file__).with_name("concurrency.py")), str(CONC_PORT), "20000",
                            "1", "2", "4", "8", "--", *qs], capture_output=True, text=True, encoding="utf-8", errors="replace")
        for line in p.stdout.splitlines():
            r = json.loads(line)
            record({"kind": "concurrency", "case": CONC_CASE, **r})
            progress(f"[concurrency] n={r['concurrency']}: max {r['max_wall_s']}s, median {r['median_wall_s']}s, "
                     f"over deadline {r['over_deadline']}, statuses {r['statuses']}")
        if p.returncode:
            progress(f"[concurrency] FAILED: {p.stderr[-300:]}")
    finally:
        srv.terminate()
        srv.wait(30)
        log.close()


if __name__ == "__main__":
    progress(f"=== stress run start ({len(ORDER)} cases) ===")
    finished = done_cases()
    for case in [c for c in ORDER if (suite / c).is_dir()]:
        if case in finished:
            progress(f"[{case}] already done, skipping")
            continue
        try:
            run_case(case)
        except Exception as e:  # one broken case must not end the run
            progress(f"[{case}] RUNNER ERROR {type(e).__name__}: {e}")
            record({"kind": "runner_error", "case": case, "error": repr(e)})
    if "concurrency" not in finished:
        concurrency()
        record({"kind": "case_done", "case": "concurrency"})
    progress("=== stress run finished ===")
