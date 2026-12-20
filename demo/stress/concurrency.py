"""Fire N simultaneous /ask requests at a running `veritas serve`; report client-side times vs the deadline.

python -m demo.stress.concurrency PORT DEADLINE_MS N [N ...] -- question [question ...]
"""
import json
import sys
import threading
import time
import urllib.request

port, deadline = int(sys.argv[1]), int(sys.argv[2])
sep = sys.argv.index("--")
levels, questions = [int(x) for x in sys.argv[3:sep]], sys.argv[sep + 1:]


def ask(q, res, i):
    t = time.perf_counter()
    first_claim = None
    req = urllib.request.Request(f"http://127.0.0.1:{port}/ask", json.dumps({"question": q, "deadline_ms": deadline}).encode(),
                                 {"content-type": "application/json"})
    done, ev = None, None
    try:
        with urllib.request.urlopen(req, timeout=deadline / 1000 + 60) as r:
            for raw in r:
                line = raw.decode("utf-8", "replace").rstrip("\r\n")
                if line.startswith("event:"):
                    ev = line[6:].strip()
                elif line.startswith("data:"):
                    if ev == "claim" and first_claim is None:
                        first_claim = time.perf_counter() - t
                    if ev == "done":
                        done = json.loads(line[5:])
                        break
    except Exception as e:  # noqa: BLE001
        res[i] = {"err": str(e), "wall": time.perf_counter() - t}
        return
    res[i] = {"wall": time.perf_counter() - t, "first_claim": first_claim, "status": done and done["status"],
              "claims": done and len(done["claims"]),
              "verified": done and sum(c.get("verdict") == "verified" for c in done["claims"])}


for n in levels:
    res = [None] * n
    th = [threading.Thread(target=ask, args=(questions[i % len(questions)], res, i)) for i in range(n)]
    t = time.perf_counter()
    for x in th:
        x.start()
    for x in th:
        x.join()
    walls = sorted(r["wall"] for r in res)
    print(json.dumps({"concurrency": n, "batch_s": round(time.perf_counter() - t, 2),
                      "max_wall_s": round(walls[-1], 2), "median_wall_s": round(walls[len(walls) // 2], 2),
                      "over_deadline": sum(w > deadline / 1000 + 1 for w in walls),
                      "statuses": [r.get("status") or r.get("err") for r in res],
                      "first_claim_s": [round(r["first_claim"], 1) if r.get("first_claim") else None for r in res],
                      "verified/claims": [f'{r.get("verified")}/{r.get("claims")}' for r in res]}), flush=True)
