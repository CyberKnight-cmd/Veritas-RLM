# crates/runtime (Member A)

The query path: the root tool loop, `sub_llm_batch`, synthesis, the verifier and the deadline guard. It owns every LLM call and every timer.
SRS: FR-RT-1…7, FR-VER-1…4, latency §5.1 rows 2–5, deadline §5.3.

```mermaid
flowchart TB
    IN[ask question, deadline] --> ROOT[root turn<br/>tools: hybrid_search, lexical_scan,<br/>facts_lookup, sub_llm_batch, answer]
    ROOT -->|invalid / no tool call| DEF[default plan]
    ROOT -->|tool calls| ENG[engine]
    ENG --> ROOT
    ROOT -->|sub_llm_batch| SUB[≤4 concurrent tasks<br/>page_ids → page text]
    DEF --> SUB
    SUB --> SYN[synthesis, streamed claims]
    SYN --> VER[verifier, batched, pipelined]
    VER --> OUT[answer.json + SSE events]
    DL{{deadline guard}} -.T_stop_plan.-> ROOT
    DL -.cancel.-> SUB
    DL -.T_cut.-> SYN
    DL -.T_deadline.-> VER
```

## Modules (draft)

| Module | Responsibility |
|---|---|
| `llm.rs` | `reqwest` client for llama-server `/v1/chat/completions`: tools, `json_schema` response format, streaming, cancellation by dropping the request |
| `tools.rs` | Tool JSON schemas and dispatch to `engine` |
| `loop.rs` | Root loop (≤ 2 turns), default plan, contradiction-diff tasks |
| `deadline.rs` | `Budget { deadline, t_stop_plan, t_cut }`, `tokio::time::timeout_at` wrappers |
| `verify.rs` | MiniCheck ONNX via `ort` (CUDA EP) + `tokenizers`; chunk pages to ≤ 400 tokens; max score per claim |
| `events.rs` | SSE event enum matching `contracts/README.md` |

## Requirements

| ID | Requirement |
|---|---|
| RT-R1 | Prompt layout: `[system + tool schemas]` is byte-identical on every call so llama-server reuses its cached prefix. Variable content goes last |
| RT-R2 | Page text sent to sub-tasks is the canonical page from `engine.read_pages`, rendered by one formatter (`<page id="…">…</page>`) |
| RT-R3 | Sub-task concurrency ≤ the llama-server slot count (`-np`, default 4) |
| RT-R4 | Synthesis output format: one JSON claim per line, `{"text", "page_ids"}`. A claim whose `page_ids` were not shown to the model is rejected |
| RT-R5 | Synthesis `max_tokens = min(400, (t_cut − now) × measured_decode_tok_s)` |
| RT-R6 | The verifier threshold τ is a config value, calibrated on the fixtures (default 0.5) |
| RT-R7 | Temperature 0 for all calls; thinking off (`--reasoning-budget 0`) |
| RT-R8 | Measure decode tok/s on startup with one short warm-up call, and use it for RT-R5 |

## Latency budget (p95, deadline 20 s)

| Stage | Budget |
|---|---|
| Root turn(s), ≤ 2 | ≤ 3.5 s |
| `sub_llm_batch` (4 × ≤ 3 pages, ≤ 150 output tokens) | ≤ 7 s |
| Synthesis | ≤ 6 s (first claim ≤ 1.5 s) |
| Verification (≤ 40 claims, pipelined) | ≤ 1.5 s |
| First SSE event | ≤ 300 ms |
| Overrun past the deadline | 0 ms. The answer is always returned by the deadline |

## Tests

- A mock llama-server (an `axum` test server with canned responses) for loop and deadline tests. Includes a deadline test in which the mock stalls and the answer must still arrive on time with `status = deadline_cut`.
- Verifier: on the fixture claims, supported claims score ≥ τ and planted false claims score < τ.
