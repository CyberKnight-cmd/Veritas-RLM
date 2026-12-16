# crates/cli (Member A)

The `veritas` binary. It only wires `engine` and `runtime` together and holds no logic of its own.

```mermaid
flowchart LR
    V[veritas] --> I[index] --> ENG[engine::build]
    V --> A[ask] --> RT[runtime::ask] --> J[answer.json to stdout]
    V --> VF[verify] --> RTV[runtime::verify] --> VJ[verdicts.jsonl]
    V --> S[serve] --> AX[axum :7070<br/>/ask SSE, /page, /health]
```

| Command | Purpose | Consumer |
|---|---|---|
| `veritas index --pages data/pages.jsonl --facts data/facts.jsonl --out data/index` | Build indexes | — |
| `veritas ask "<question>" --deadline 20s [--json]` | One question from the terminal | testing, benchmark script |
| `veritas verify --in claims.jsonl --out verdicts.jsonl` | Batch claim verification | ledger summary (FR-LED-7) |
| `veritas serve --index data/index --port 7070 --llm http://127.0.0.1:8080` | HTTP/SSE API | demo |

Config precedence: flags > `veritas.toml` > defaults. Settings: llama-server URL, slots, deadline, τ, model paths.

Latency: `serve` cold start ≤ 3 s (SRS §5.2).
