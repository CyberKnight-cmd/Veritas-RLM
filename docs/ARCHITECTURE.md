# Architecture: Veritas-RLM

Requirements are in [SRS.md](SRS.md). This document covers how the pieces fit together and why.

## 1. Two pipelines

```mermaid
flowchart LR
    subgraph OFFLINE["Offline (Member B; index step by Member A)"]
        direction TB
        A[corpus/*.pdf] --> R{page router<br/>text layer ≥ 50 chars?}
        R -->|digital| D1[Docling, OCR off]
        R -->|scanned| D2[Docling, OCR on]
        D1 & D2 --> P[(pages.jsonl)]
        P --> X[ledger extract<br/>4+ parallel, JSON schema]
        X --> F[(facts.jsonl)]
        F --> C[group by entity, metric, period] --> CT[(contradictions.jsonl)]
        F --> S[map-reduce summary] --> V1[veritas verify] --> SJ[(summary.json)]
        P & F --> I[veritas index] --> IX[(data/index)]
    end
    subgraph ONLINE["Online (Member A)"]
        direction TB
        Q[/ask + deadline/] --> L[root loop]
        L -->|tools| E[engine]
        L -->|page_ids only| B[sub_llm_batch]
        B --> Y[synthesis]
        Y --> V2[verifier]
        V2 --> AN[(answer.json / SSE)]
    end
    IX --> E
```

## 2. Rust crates (Member A)

```mermaid
flowchart TB
    CLI["cli (bin: veritas)<br/>open | add | tui | ask | index | verify | serve"] --> RT
    CLI --> ENG
    RT["runtime (lib)<br/>root loop, deadline, llm client,<br/>sub_llm_batch, verifier"] --> ENG
    ENG["engine (lib)<br/>lexical, vector, rrf, store, facts"]
    RT -.HTTP.-> LS[(llama-server)]
    RT -.ort.-> ONNX[(minicheck.onnx)]
    ENG -.mmap.-> IDX[(data/index)]
```

- `engine` has no network or LLM code. It is a pure library and is tested against `contracts/fixtures/`.
- `runtime` owns everything with a clock: LLM calls, cancellation and the deadline.
- `cli` holds the terminal app (`tui/`), the add pipeline (`add.rs`) and wiring; it starts llama-server when none is running.

## 3. Query sequence

```mermaid
sequenceDiagram
    autonumber
    participant UI as Demo UI
    participant S as veritas serve
    participant R as runtime
    participant E as engine
    participant L as llama-server
    participant V as verifier
    UI->>S: POST /ask {question, deadline_ms}
    S-->>UI: SSE started (≤300 ms)
    S->>R: ask(question, deadline)
    R->>L: root turn 1 (system + tools, cached prefix)
    L-->>R: tool_calls [hybrid_search, lexical_scan]
    R->>E: hybrid_search / lexical_scan
    E-->>R: hits (page_id, snippet, score)
    R-->>UI: SSE tool + hits
    R->>L: root turn 2 (hits) → sub_llm_batch plan
    par up to 4 parallel
        R->>L: task 1 (page_ids → page text)
        R->>L: task 2
        R->>L: contradiction diff (pages from ≥2 docs)
    end
    L-->>R: extracted facts per task
    R->>L: synthesis (stream claims with page_ids)
    loop each claim as it arrives
        R->>V: score(cited chunks, claim)
        V-->>R: score → verified / unverified
        R-->>UI: SSE claim + verdict
    end
    R-->>UI: SSE done {answer.json, timings, status}
```

## 4. Root model tools

These are exposed to Qwen3.5-4B as OpenAI-style tools. The model never sees raw corpus text unless a tool returns it.

| Tool | Returns into the prompt | Cap |
|---|---|---|
| `hybrid_search(query, top_k=20, per_doc_cap=4)` | `page_id`, 200-char snippet, score | 20 hits |
| `lexical_scan(terms[], regex?, doc_filter?)` | `page_id`, matched span ± 80 chars | 30 hits |
| `facts_lookup(entity?, metric?, doc_filter?)` | ledger rows | 30 rows |
| `sub_llm_batch(tasks: [{instruction, page_ids[≤3]}])` | per task: extracted JSON facts with `page_id` | 4 tasks |
| `answer()` | ends planning, starts synthesis | — |

If the model emits an invalid tool call, or none at all, the runtime runs the **default plan**: `hybrid_search(question)` → the top 8 pages as 4 tasks of 2 pages each → synthesis.

**What ships by default.** On FinanceBench the planner turns and per-task extraction cost more time than they bought with a 4B model, so the default (`planner_turns = 0`, `direct_pages = 8`) skips them: the ledger rows for the question plus the 8 best pages go straight to synthesis, which streams claims that are verified as they arrive. The tool loop is still there for a larger model (`planner_turns > 0`). See [EVAL.md](EVAL.md) for the passes behind this.

## 5. Key decisions

| # | Decision | Why | Revisit if |
|---|---|---|---|
| D1 | Fact ledger built offline, and summaries built from it | Completeness does not depend on retrieval; contradictions become a group-by | Ledger extraction quality is poor on the fixtures |
| D2 | Tool calling in Rust instead of the Python RLM REPL | No interpreter on the hot path; deterministic deadline control | The 4B model cannot plan with tools at all |
| D3 | `sub_llm_batch` takes `page_id`s only | Fixed page text means llama-server prompt-cache hits on repeat pages, and citations stay exact | — |
| D4 | One LLM (Qwen3.5-4B Q4_K_M) for every role | 6 GB VRAM; swapping models costs more time than it saves | We get more VRAM; every model is a config value ([MODELS.md](MODELS.md)) |
| D8 | Adding documents is split in two: searchable first, ledger and summary in the background | Nobody should wait an hour of LLM extraction to ask the first question | — |
| D9 | One workspace per document set; its search index is rebuilt whole when pages change, reused (hard links) when only the ledger does | Correct by construction; re-adding an unchanged set or finishing the ledger costs seconds | Embedding (~13 min per 1,000 pages on CPU) becomes the wait users notice → cache vectors by page hash, or embed on the GPU between questions |
| D5 | No CacheBlend/LMCache | KV store for 1,000 pages ≫ VRAM; fragile; llama-server prompt cache covers repeated prefixes | We move to a large GPU |
| D6 | Python only offline (ingest/ledger), behind file contracts | Docling has no Rust equivalent; offline time is not measured per query | Ingest time becomes the bottleneck → port the router and text path to `pdfium-render` first |
| D7 | Verifier inside the Rust runtime via `ort` | On the query path; one binary | ONNX export blocks (see SRS §9) |

## 6. Adding documents

`veritas open <PDFs or folders>` (or `a` in the app) runs the same pipeline as the offline build, per workspace:

```mermaid
flowchart LR
    IN[PDFs: drag, paste, path] --> CP[copy into workspace/corpus]
    CP --> RD[ingest: route each page,<br/>OCR scans in chunks over all cores]
    RD --> TB[table facts + contradictions]
    TB --> IX[index: BM25 + vectors + ledger]
    IX --> READY((questions work))
    IX --> S1[first summary from table facts]
    S1 --> NF[narrative facts, 1 LLM slot]
    NF --> IX2[ledger index only,<br/>vectors hard-linked]
    IX2 --> S2[full verified summary]
```

- Conversion is cached by file hash; narrative extraction logs every page it has read; re-adding or resuming only does new work.
- Every step runs at low CPU priority (`nice 10`), and background LLM work takes one slot, so the app and its questions stay responsive.
- Each new index is built beside the old one and swapped in by rename; the app reloads it without restarting, and questions in flight keep the old one.

## 7. Data layout on disk

```
data/                         # the default workspace (FinanceBench); others live in data/workspaces/<name>/
├── corpus/                   # source PDFs (copied in; not committed)
├── pages.jsonl               # ingest output
├── facts.tables.jsonl        # table pass
├── facts.llm.jsonl (.seen)   # narrative pass (+ the pages it has read)
├── facts.jsonl               # both, merged
├── contradictions.jsonl
├── summary.json              # verified
├── questions.txt             # optional examples for the Ask box
└── index/
    ├── tantivy/              # pages
    ├── facts/                # ledger index + conflicts
    ├── vectors.usearch       # f16 HNSW, opened with view()
    ├── vectors.meta.json     # which embedder built it
    └── pages.bin             # page store (offsets + text), mmapped
```
