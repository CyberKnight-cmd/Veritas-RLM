# Veritas-RLM

Summarise and question 1,000+ page document sets without losing details. Every claim is traced to a document and page, contradictions between documents are flagged, and every answer is returned inside a hard deadline.

Built for **PS3: Summarize huge document sets without losing details**.

## How it works (one screen)

```mermaid
flowchart LR
    subgraph OFFLINE["Offline, once per corpus"]
        PDF[PDFs / scans / tables] --> ING[ingest/<br/>route + Docling]
        ING -->|pages.jsonl| LED[ledger/<br/>fact extraction]
        LED -->|facts.jsonl<br/>contradictions.jsonl<br/>summary.json| OUT[(data/)]
        ING -->|pages.jsonl| IDX[veritas index<br/>Tantivy + USearch]
        LED -->|facts.jsonl| IDX
    end
    subgraph ONLINE["Online, per question, hard deadline"]
        Q[Question + deadline] --> RT[runtime/<br/>RLM tool loop]
        RT <--> ENG[engine/<br/>hybrid search]
        RT <--> LLM[llama-server<br/>Qwen3.5-4B]
        RT --> VER[verifier<br/>MiniCheck ONNX]
        VER --> ANS[answer.json<br/>claims + page citations]
    end
    IDX --> ENG
    OUT --> DEMO[demo/]
    ANS --> DEMO
```

## Why this is not traditional RAG

Traditional RAG embeds chunks, retrieves the top-k for a question, and asks the LLM to summarise them. Anything outside those k chunks does not exist for the model.

```mermaid
flowchart LR
    subgraph RAG["Traditional RAG"]
        direction LR
        Q1[question] --> K[top-k chunks<br/>by embedding] --> S1[LLM summary]
        X1[pages not retrieved] -.never read.-> S1
    end
    subgraph VR["Veritas-RLM"]
        direction LR
        ALL[every page] -->|read once, offline| L[(fact ledger<br/>numbers, dates, exceptions<br/>+ quote + page)]
        Q2[question] --> P[planner picks tools:<br/>BM25 / dense / regex / ledger]
        L --> P
        P --> E[parallel extraction on<br/>exact pages] --> V[verify each claim<br/>against its page] --> A[cited answer<br/>within deadline]
    end
```

| | Traditional RAG | Veritas-RLM |
|---|---|---|
| **What gets read** | Only the top-k retrieved chunks | Every page, once, offline, into a typed fact ledger |
| **Summary completeness** | Limited to what retrieval happened to pick | Built from the ledger, so every number, date and exception is a row that can be counted and checked |
| **Search** | Usually dense-only; misses exact figures, clause IDs and rare terms | BM25 + dense fused with RRF, plus regex sweeps for numbers and "unless / except / notwithstanding" |
| **Ranking diversity** | One long document can fill the top-k | `per_doc_cap` forces hits from several documents |
| **Contradictions** | Never compared, since the chunks are summarised independently | Ledger group-by on (entity, metric, period) plus an explicit cross-document diff step |
| **Unit of citation** | Chunk (often unclear which page) | Fixed `doc:page` handles; the model can only cite pages it was shown |
| **Hallucination control** | Trusts the LLM's output | Every claim is checked against its cited page; unsupported claims are labelled `unverified` |
| **Time limit** | None; latency grows with retrieved context | Hard deadline guard; partial results are verified and returned on time |
| **Measured against it** | — | `demo/eval` reports fact recall vs a chunk-and-summarise baseline on the same LLM |

## Repository layout

| Path | Owner | What it is |
|---|---|---|
| `docs/` | both | [SRS](docs/SRS.md), [Architecture](docs/ARCHITECTURE.md) |
| `contracts/` | both (PR needs both reviews) | File/API schemas + fixture corpus. The **only** coupling between the two halves |
| `crates/engine/` | Member A | Rust lib: Tantivy BM25, USearch vectors, RRF, regex sweeps, page store |
| `crates/runtime/` | Member A | Rust lib: RLM tool loop, deadline guard, llama-server client, verifier |
| `crates/cli/` | Member A | Rust binary `veritas`: `index`, `ask`, `verify`, `serve`, `tui` (the demo) |
| `ingest/` | Member B | PDF → `pages.jsonl` (page router + Docling) |
| `ledger/` | Member B | `pages.jsonl` → `facts.jsonl`, `contradictions.jsonl`, `summary.json` |
| `demo/` | Member B | Demo UI + baseline comparison (chunk-and-summarise vs ours) |

Member A = engine and query runtime. Member B = ingestion, fact ledger, demo.

## Target hardware

The demo runs fully offline on one laptop: RTX 4050 Laptop (6 GB VRAM), Ryzen 7 7435HS (8C/16T), 23 GB RAM.
LLM: `Qwen3.5-4B-Q4_K_M.gguf` (unsloth), served by llama.cpp `llama-server` (CUDA build).

veritas starts it when nothing answers at `llm_url`; tell it where things are in `veritas.toml` (not committed):

```toml
llama_server = "/home/you/llama.cpp/build/bin/llama-server"
model = "/home/you/models/Qwen3.5-4B-Q4_K_M.gguf"
llm_slots = 2      # 32k context split into 16k slots
```

It runs `llama-server -ngl 99 -c 32768 -np 2 -ub 256 --jinja --reasoning-budget 0` and logs to `data/llama.log`. Each slot gets `c / np` tokens of context; an answer prompt needs about 5k. Keep two slots on a 6 GB card: more leaves no room for the verifier on the GPU, and it falls back to the CPU at about 20 s per answer.

## Demo

```bash
target/release/veritas tui
```

A terminal app over the whole library, offline:

| Screen | What it shows |
|---|---|
| **1 Ask** | Type a question (↑ for examples from `demo/questions.txt`). A gauge counts down to the deadline while claims stream in; each turns ✓ once checked against its page. Select a claim and the cited page opens on the right with the supporting lines lit; `h`/`l` steps through its citations. |
| **2 Summary** | The corpus overview, then a summary per filing, built offline from the ledger (`python -m ledger summarise`); every point is ✓/? checked and opens its page, and contradictions between filings show as ⚠. |
| **3 Ledger** | Live search over every extracted fact; each row opens its source page with the quote lit. ⚠ marks rows in a contradiction. |
| **4 Conflicts** | Every cross-document contradiction, with both pages side by side. |
| **5 Library** | All filings; flip through any page. `a` adds PDFs (see below). |
| **6 Eval** | Every tuning pass against the dense top-k baseline, and where the misses are. |

`o` opens the real PDF at the page on screen; `?` lists all keys. Library warnings go to `data/tui.log` so they cannot tear the screen.

### Your own PDFs

```bash
target/release/veritas open ~/Downloads/annual-reports/    # a folder, one file, or several; then the app opens on them
target/release/veritas add  report.pdf --workspace data/workspaces/annual-reports   # add more later, no app
```

Or press `a` inside the app and drag a PDF or folder onto the terminal window (or paste or type a path; Tab completes). Digital and scanned PDFs both work: each page is routed on its own, and pages without a text layer are read with OCR. The files are copied into the workspace (`data/workspaces/<name>/corpus/`), so the originals can move.

Everything after that is automatic, in two halves:

1. **Ready for questions:** pages read (OCR where needed), table facts, contradictions, search index; the app reloads on the new set without restarting. About 50 s per 1,000 digital pages, plus OCR time for scans.
2. **In the background:** narrative facts from prose and scanned pages (one model slot, so questions keep the other), contradictions again, the ledger index (reusing the embedded pages, so seconds), then the summary with every point checked. The app reloads again when it is done; the header shows the step.

Conversion is cached by file hash and narrative extraction remembers every page it has read, so re-adding or resuming only does new work.

Each workspace is its own document set (`corpus/`, `pages.jsonl`, `facts.jsonl`, `index/`, `summary.json`, and optional example questions in `questions.txt`, shown under ↑ in the Ask box); `--workspace DIR` points any command at one. The default workspace is `data/`.

## Headline latency targets

| What | Target |
|---|---|
| Hard question, end to end | **≤ 20 s p95**, hard cut at the deadline (configurable, shown live in the demo) |
| Corpus summary | precomputed offline; served in < 200 ms |
| Engine search call | ≤ 15 ms p95 (≤ 100 ms with query embedding) |

Full budget: [docs/SRS.md#5-latency-requirements](docs/SRS.md#5-latency-requirements).

## Working together

See [CONTRIBUTING.md](CONTRIBUTING.md).
