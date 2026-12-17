# HTTP API

`veritas serve` exposes a workspace over HTTP, so another program or UI can ask questions, stream answers and
fetch pages. It listens on `127.0.0.1:7070` (`--port` to change) and has no authentication: keep it local.

```bash
target/release/veritas serve --workspace data/workspaces/ipcc
```

The JSON shapes are fixed by the schemas in [`contracts/`](../contracts/).

## Endpoints

| Method | Path | Returns |
|---|---|---|
| `POST` | `/ask` | A streamed answer (server-sent events), below |
| `GET` | `/search?q=…&k=5&mode=dense` | `[{"page_id", "score"}]`. `mode`: `dense` (default), `bm25`, `hybrid`, `ledger` |
| `GET` | `/page/{page_id}` | The page record: `page_id`, `doc_id`, `page_no`, `route` (`digital`/`scanned`), `text`, `tables_md`, `source_path` |
| `GET` | `/pdf/{doc_id}` | The source PDF |
| `GET` | `/summary` | `summary.json` ([schema](../contracts/summary.schema.json)) |
| `GET` | `/contradictions` | `[{"a": fact, "b": fact}]`: every pair of ledger facts that disagree |
| `GET` | `/stats` | `{"pages", "docs", "scanned", "facts", "conflicts"}` |
| `GET` | `/health` | `{"ok": true, "pages": n}` |
| `GET` | `/eval` | Benchmark results for the Eval view |
| `GET` | `/` | A minimal browser page for trying the API |

## Asking a question

```bash
curl -N localhost:7070/ask -H 'content-type: application/json' \
  -d '{"question": "What is the remaining carbon budget for 1.5°C?", "deadline_ms": 20000}'
```

`deadline_ms` is optional (default: `deadline_ms` from `veritas.toml`). The response is `text/event-stream`;
events arrive in this order:

| Event | Data | When |
|---|---|---|
| `started` | `{}` | at once (within ~300 ms) |
| `tool` | `{"tool", "args", "elapsed_ms", "result_count"}` | after each lookup: `ledger`, `hybrid_search` |
| `hits` | `{"page_ids": [...]}` | pages found by that lookup |
| `claim` | `{"text", "page_ids"}` | each claim as soon as the model has written it |
| `verdict` | `{"index", "verdict", "score"}` | when claim `index` (0-based) has been checked: `verified` / `unverified` |
| `error` | `{"message"}` | if something failed; `done` still follows |
| `done` | the full answer, below | last, always before the deadline |

A UI can render `claim` events as they come and mark them when their `verdict` arrives.

### The answer object

The `done` event, `veritas ask --json`, and [answer.schema.json](../contracts/answer.schema.json):

```json
{
  "question": "How many attention heads does the base Transformer use?",
  "deadline_ms": 20000,
  "elapsed_ms": 2518,
  "status": "complete",
  "claims": [
    {"text": "The base Transformer uses 8 attention heads.", "page_ids": ["attention:p5"],
     "verdict": "verified", "score": 0.86}
  ],
  "conflicts": [],
  "timings_ms": {"engine": 47, "plan": 0, "sub_llm": 1, "synthesis": 1214, "verify": 1100},
  "trace": [
    {"tool": "ledger", "args": {"question": "…", "limit": 20}, "elapsed_ms": 2, "result_count": 0},
    {"tool": "hybrid_search", "args": {"query": "…", "top_k": 20, "per_doc_cap": 20}, "elapsed_ms": 51, "result_count": 9}
  ]
}
```

| Field | |
|---|---|
| `status` | `complete`; `deadline_cut` (time ran out: every claim written so far is kept, unchecked ones are `unverified`); `error` |
| `claims[].page_ids` | `"{doc_id}:p{n}"`, `n` = 1-based PDF page index |
| `claims[].score` | verifier support probability, 0-1 (`tau` in `veritas.toml` is the ✓ threshold) |
| `conflicts[]` | `{"claim_a", "page_a", "claim_b", "page_b", "conflict_type"}`, `conflict_type` one of `value_mismatch`, `date_mismatch`, `rule_conflict`, `exception_conflict` |
| `timings_ms` | where the time went: search and ledger (`engine`), planning, page reading (`sub_llm`), writing (`synthesis`), checking (`verify`) |
| `trace` | every lookup made, with its arguments and result count |

## Example clients

**Python**, streaming:

```python
import json, requests

with requests.post("http://127.0.0.1:7070/ask", json={"question": "Total expenditure 2026-27?"}, stream=True) as r:
    event = None
    for line in r.iter_lines(decode_unicode=True):
        if line.startswith("event:"):
            event = line[6:].strip()
        elif line.startswith("data:"):
            data = json.loads(line[5:])
            if event == "claim":
                print("…", data["text"], data["page_ids"])
            elif event == "done":
                print(data["status"], [c["verdict"] for c in data["claims"]])
```

`demo/eval.py` is a complete client: it asks every benchmark question through this API and grades the answers.
