# Architecture

The shape of the system and the decisions behind it. Each half has its own detailed document:
[PIPELINE.md](PIPELINE.md) (adding documents) and [QUERY.md](QUERY.md) (answering a question). Requirements are
in [SRS.md](SRS.md).

## 1. The idea in one picture

```mermaid
flowchart LR
    subgraph ONCE["Once per document set"]
        direction TB
        A[PDFs, digital or scanned] --> B[every page read<br/>text layer or OCR]
        B --> C[(fact ledger<br/>figure · period · quote · page)]
        B --> D[(index<br/>BM25 + vectors)]
        C --> E[contradictions]
        C --> F[verified summary]
    end
    subgraph EACH["Each question, under a deadline"]
        direction TB
        Q[question] --> G[ledger rows] & H[hybrid search]
        G & H --> I[8 page windows]
        I --> J[claims, arithmetic computed]
        J --> K[each claim checked<br/>against its pages]
    end
    C --> G
    D --> H
```

Retrieval-augmented generation (RAG) decides at question time which few chunks exist: if search misses the page,
the answer is lost or invented. Veritas moves the reading to before the question. Every page is read once, and
every figure, date and condition goes into a ledger with its quote and page. A question then starts from rows
that are already known to exist, and search only chooses which pages to re-read and cite. Completeness no longer
depends on one search being lucky; comparing documents becomes a lookup; and the summary is built from the
ledger's rows, not from whatever chunks a search returned.

This is the recursive-language-model idea (the model works on handles to a corpus it never holds whole: RLM,
arXiv 2512.24601) with its weakness, latency, removed: the expensive reading happens once, offline, and each
question runs a short fixed plan under a hard deadline. See [RESEARCH.md](RESEARCH.md) for the prior work.

## 2. Components

```mermaid
flowchart TB
    subgraph RUST["Rust: everything a user waits on"]
        CLI["cli · bin veritas<br/>open · add · tui · ask · serve"] --> RT
        CLI --> ENG
        RT["runtime<br/>deadline · synthesis · verifier"] --> ENG
        ENG["engine<br/>page store · BM25 · vectors · ledger"]
    end
    subgraph PY["Python: offline steps"]
        ING[ingest<br/>router · Docling OCR] --> LED[ledger<br/>tables · narrative · contradictions · summary]
    end
    CLI -- runs, at low priority --> ING & LED
    LED -- veritas verify --> CLI
    RT -. HTTP .-> LS[(llama-server<br/>Qwen3.5-4B)]
    LED -. HTTP .-> LS
    RT -. ONNX Runtime .-> MC[(MiniCheck)]
    ENG -. fastembed .-> BGE[(BGE-M3)]
```

| Component | Language | Role |
|---|---|---|
| `engine` | Rust | Page store (memory-mapped), BM25 (Tantivy), dense vectors (USearch, BGE-M3 via fastembed), weighted RRF fusion, the ledger index. A pure library: no network, no LLM |
| `runtime` | Rust | One question end to end: deadline budget, ledger rows, search, page windows, streamed synthesis with computed arithmetic, verification. Owns every clock |
| `cli` | Rust | The `veritas` binary: terminal app, add pipeline, HTTP API, config; starts llama-server when needed |
| `ingest` | Python | PDF to pages: per-page routing, OCR for scans in parallel chunks, cache by file hash |
| `ledger` | Python | Table facts (rules), narrative facts (LLM), contradictions, summaries |
| `contracts` | JSON Schema | The only coupling between the halves: `pages.jsonl`, `facts.jsonl`, `contradictions.jsonl`, `summary.json`, `answer.json` |

Three models, each behind a narrow interface ([MODELS.md](MODELS.md)): the LLM via llama-server's
OpenAI-compatible API, the verifier via ONNX Runtime, the embedder via fastembed.

## 3. Key decisions

| # | Decision | Why | Revisit if |
|---|---|---|---|
| D1 | Fact ledger built when documents are added; summaries built from it | Completeness does not depend on retrieval; contradictions become a group-by; summaries start from every document's rows, not retrieved chunks | — |
| D2 | A fixed question plan in Rust (ledger rows, hybrid search, 8 page windows, one streamed synthesis), with the tool-calling planner available but off | On FinanceBench the planner's turns cost more time than they bought with a 4B model (pass v1 → v3) | A larger model: `planner_turns = 1-2` |
| D3 | The model sees pages only under `doc:page` handles and may cite only pages it was given | Citations are exact by construction; fixed page text gives llama-server prompt-cache hits | — |
| D4 | Arithmetic written as `{= expr}` and computed by the runtime | Small models get arithmetic wrong; the largest single gain on the sample, 13 to 19 of 50 (pass v4 to v5) | — |
| D5 | A separate verifier (MiniCheck) plus a figure-in-the-right-column check decides ✓, not the model that wrote the claim | A model grading itself is not evidence; MiniCheck is close to GPT-4 at this task at 1/400 the cost | — |
| D6 | One LLM (Qwen3.5-4B Q4_K_M) for every role, on a 6 GB GPU | Swapping models costs more than it saves; it fits beside the verifier with a 16k context | More VRAM: any GGUF is a config line |
| D7 | Adding documents in two halves: searchable first, ledger and summary in the background | Nobody should wait an hour of LLM extraction to ask the first question | — |
| D8 | Background work at low CPU priority, on all model slots but two, verifying on the CPU | Processing must never slow the app the user is in | — |
| D9 | One workspace per document set; the index rebuilt whole when pages change, reused (hard links) when only the ledger does; swapped in by rename | Correct by construction; an unchanged set or a finished ledger costs seconds | Embedding (~13 min per 1,000 pages on CPU) becomes the wait users notice: cache vectors by page hash |
| D10 | Python only offline, behind file contracts | Docling and PyTorch have no Rust equivalent; offline time is not on the question path | Ingest becomes the bottleneck: port the router and text path to `pdfium-render` |
| D11 | No KV-cache reuse (CacheBlend/LMCache) | A KV store for 1,000 pages is far larger than the VRAM; llama-server's prompt cache covers repeated prefixes | A large GPU and vLLM |

## 4. Failure handling

Every failure that real documents and real machines produced while testing has a fallback; the list is in
[TROUBLESHOOTING.md](TROUBLESHOOTING.md#what-veritas-handles-by-itself). The principles:

- The deadline is enforced by dropping work, never by waiting: every stage runs under a timeout, and what was
  written before the cut is returned.
- The GPU is an optimisation, never a requirement: the verifier and OCR fall back to the CPU, and the whole
  system runs CPU-only.
- One bad input never stops the rest: unreadable files are skipped, failed pages are logged and retried on the
  next run.

## 5. Data layout

```
data/                         # the FinanceBench workspace; others live in data/workspaces/<name>/
├── corpus/                   # source PDFs (copies)
├── pages.jsonl               # ingest output, one record per page
├── facts.tables.jsonl        # table pass
├── facts.llm.jsonl (.seen)   # narrative pass (+ the pages it has read)
├── facts.jsonl               # both, merged: the ledger
├── contradictions.jsonl
├── summary.json              # verified
├── questions.txt             # optional examples for the Ask box
└── index/
    ├── tantivy/              # BM25 over pages
    ├── facts/                # ledger index + conflicts
    ├── vectors.usearch       # f16 HNSW, memory-mapped
    ├── vectors.meta.json     # which embedder built it
    ├── pages.digest          # detects an unchanged page set
    └── pages.bin, pages.idx  # page store, memory-mapped
data/cache-ocr/               # converted PDFs by SHA-256, shared by all workspaces
```
