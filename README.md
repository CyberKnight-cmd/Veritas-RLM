# Veritas

**Ask a 1,000-page document set anything. Get an answer in seconds, every claim cited to its page and checked against it. On a laptop, offline.**

Annual reports, budgets, regulatory filings, archives of scanned reports: the documents that matter come in sets of thousands of pages. Chatbots cannot read them whole, and "chat with your PDF" tools quietly read only the few chunks a search returns, then make up the rest. Veritas reads every page once, keeps every figure it finds in a ledger with the exact quote and page, and answers from that, inside a deadline you set, with every claim checked against its source.

Built for **PS3: Summarize huge document sets without losing details** (page citations, contradiction flags, a visible time limit).

```
 ◆ VERITAS   1 Ask  2 Summary  3 Ledger  4 Conflicts  5 Library  6 Eval           109,855 facts · ⚠ 33 · LLM 39 tok/s
╭ Ask ─────────────────────────────── ⏱ deadline 20s  +/- ╮╭ Evidence · 3M 2018 10K · p.46 ──────── cite 1/1 · o PDF ╮
│ › What is the FY2018 capital expenditure amount (in USD ││ year-on-year increases in income tax payments.        ║ │
╰─────────────────────────────────────────────────────────╯│ Additional factors that decreased operating cash flows║ │
╭ Run ────────────────────────────────────────────────────╮│ were                                                  ║ │
│ 8.9s / 20.0s ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ ││   27 increases in inventory and accounts receivable.  ║ │
│ ✓ complete in 8.9s  ■ ledger 287ms ■ read 2ms ■■■■■■■■  ││ The combination of accounts receivable, inventories   ║ │
╰─────────────────────────────────────────────────────────╯│ and accounts payable increased working capital by     ║ │
╭ Answer ───────────────────────────────── ✓ 1/1 verified ╮│   28 $406 million in 2018, compared to the working    ║ │
│  Q What is the FY2018 capital expenditure amount (in US ││ capital increases of $608 million in 2017. Additional ║ │
│ ▌✓ The FY2018 capital expenditure amount for 3M is      ││ discussion on working capital changes is provided     ║ │
│    1,577 million USD.                                   ││   29 earlier in the “Financial Condition and          ║ │
│    ↳  3m-2018-10k:p46   support 0.43                    ││ Liquidity” section.                                   ║ │
│                                                         ││   30 In 2017, cash flows provided by operating        █ │
│                                                         ││ activities decreased $422 million compared to the same█ │
│                                                         ││ period last year. Factors that decreased operating    █ │
│                                                         ││ cash                                                  █ │
│                                                         ││   31 flows were increases in pension contributions,   █ │
│                                                         ││ plus year-on-year increases in working capital. In    ║ │
│                                                         ││ December 2017, 3M contributed $600 million to its U.S.║ │
│                                                         ││   32 defined benefit pension plan, contributing to a  ║ │
│                                                         ││ year-on-year increase in pension and postretirement   ║ │
╰─────────────────────────────────────────────────────────╯╰─────────────────────────────────────────────────────────╯
 NORMAL   j/k claim  h/l citation  o open PDF  ⏎ new question  +/- deadline  ? help  q quit
```

<sub>The real app, captured from a terminal: a FinanceBench question over 12,013 pages, answered in 8.9 s; the cited page is open on the right.</sub>

## What it does

- **Answers with proof.** Ask in plain language. Claims stream in under a hard deadline (20 s by default, shown as a countdown); each cites the pages it came from and turns ✓ once a verifier model has checked it against those pages. Select one and the page opens beside it with the supporting lines lit.
- **Reads everything, not the top 5 chunks.** Every page goes into a **fact ledger**: each figure, date and exception, with its quote and page. Questions start from the ledger, then read the most relevant passage of each of the best pages.
- **Summarises the whole set.** A summary per document and across all of them, built from the ledger, every point checked against its page.
- **Flags contradictions.** When two documents report different values for the same figure, both pages are shown side by side.
- **Takes any PDF.** Drag a file or folder onto the window. Digital and scanned pages are both handled (each page is checked for a text layer; scans go through OCR), and you can ask questions as soon as the pages are indexed while the ledger and summary fill in behind.
- **Runs on a laptop.** A 4B-parameter model on a 6 GB GPU, no API key, no network after setup. Every model is a config line ([docs/MODELS.md](docs/MODELS.md)).

## Results

On **FinanceBench** (150 questions over 84 SEC filings, 12,013 pages, about 10 million tokens), same 4B model, same pages, automatic grading against the gold answers. On questions that need figures from the statements and some arithmetic, Veritas gets 29 of 50 to RAG's 12.

| System | Correct | Notes |
|---|---|---|
| **Veritas** | **80 / 150 (53%)** | cites the gold page in 72; every answer inside its 20 s deadline |
| RAG baseline (dense top-5, same model) | 64 / 150 (43%) | the same with whole pages: 64 / 150 |
| GPT-4-Turbo + shared vector store (FinanceBench paper) | 19% | the published RAG setup, a far larger model |
| GPT-4-Turbo, whole filing in context (FinanceBench paper) | 79% | needs the right filing chosen for it |

On a **fresh 1,816-page set** it had never seen (Union Budget 2026-27 documents, Economic Survey 2025-26, and 1950s RBI and parliamentary reports, 336 pages of them scanned), the same build answered 11 of 14 hand-checked questions correctly in a median 7.4 s (4 of the 5 asked of 1958 photocopies), and summarised all 10 documents with 61 of 68 points verified. Full numbers, method and failure analysis: [docs/EVAL.md](docs/EVAL.md).

## Quick start

```bash
git clone https://github.com/CyberKnight-cmd/Veritas-RLM.git && cd Veritas-RLM
scripts/setup.sh                                          # installs what is missing, builds, fetches the models
scripts/get-sample.sh                                     # optional: the 1,816-page test set above
target/release/veritas open data/testset/india-finance    # or any PDF / folder of your own
```

Tested on Linux x86_64 with an NVIDIA GPU (a fresh clone through `setup.sh` to a working install); the script also handles Linux arm64, macOS on Apple silicon, AMD/Intel GPUs (Vulkan) and CPU-only machines, which are not yet tested. On Windows, use WSL2. Plan for about 25 GB of disk (models, Python packages, build) and 16 GB of RAM. An NVIDIA GPU with 6 GB or more makes answers fast (about 7 s); without one everything still works, slower. `setup.sh` picks the llama.cpp build for your machine and writes `veritas.toml`; veritas starts the model server itself.

## The app

`veritas open <PDFs or folders>` makes a workspace, processes the files and opens the terminal app on it; `veritas tui --workspace <dir>` reopens one.

| Screen | |
|---|---|
| **1 Ask** | Type a question (↑ cycles example questions). The bar counts down to the deadline while claims stream in and turn ✓. `j`/`k` picks a claim, `h`/`l` steps through its citations, `o` opens the real PDF at that page. |
| **2 Summary** | The overview across documents, then each document; every point ✓/?, contradictions ⚠; each opens its page. |
| **3 Ledger** | Search every extracted fact by any words ("fiscal deficit", "foodgrains"); each row opens its quote on the page. |
| **4 Conflicts** | Every cross-document contradiction, both pages side by side. |
| **5 Library** | Every document and page, scans marked OCR. `a` adds PDFs: drag them in, paste or type a path (Tab completes). |
| **6 Eval** | The benchmark passes and where the misses are. |

`?` lists every key. Adding documents is automatic from start to finish: copy, read (OCR for scans, spread over all cores), table facts, contradictions, search index, then, in the background on one model slot so your questions keep the other, narrative facts and a verified summary. All of it runs at low CPU priority, so the app stays responsive.

## How it works

```mermaid
flowchart LR
    subgraph ADD["Adding documents (once per set)"]
        PDF[PDFs, digital or scanned] --> R[read each page<br/>OCR where there is no text]
        R --> L[(fact ledger<br/>figure · quote · page)]
        R --> I[(index: BM25 + vectors)]
        L --> C[contradictions] & S[verified summary]
    end
    subgraph ASK["Each question, under a deadline"]
        Q[question] --> LR[ledger rows for it] & H[hybrid search]
        LR & H --> P[read the best 8 pages]
        P --> W[write claims, arithmetic<br/>computed, not guessed]
        W --> V[check each claim<br/>against its pages]
        V --> A[cited answer ✓/?]
    end
    L --> LR
    I --> H
```

The difference from RAG is where completeness comes from. RAG decides at question time which few chunks exist; Veritas reads every page once, ahead of time, into rows that can be searched, counted and compared, so a figure on page 873 is as reachable as one on page 3, and two documents disagreeing is a lookup, not luck. Search is hybrid (BM25 for exact figures and names, dense vectors for paraphrase), the model only ever sees page passages under fixed `doc:page` handles so citations are exact, and a separate verifier (MiniCheck), plus a check that every figure appears on the cited page, decides ✓ or ?, not the model that wrote the claim. Details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Command line

| Command | |
|---|---|
| `veritas open <paths…> [--name N]` | New workspace from PDFs/folders, process, open the app |
| `veritas add <paths…> --workspace DIR` | Add to a workspace without the app (prints progress) |
| `veritas tui [--workspace DIR]` | The app on an existing workspace (default `data/`, FinanceBench) |
| `veritas ask "question" [--json] [--deadline 20s]` | One answer, as text or the full JSON contract |
| `veritas serve [--port 7070]` | HTTP API: `POST /ask` (server-sent events), `/search`, `/page/{id}`, `/pdf/{doc}`, `/summary`, `/contradictions`, `/stats` |
| `veritas index`, `veritas verify` | Lower-level steps the pipeline uses |

Settings live in `veritas.toml` (written by setup; every key has a default): deadline, model paths and flags, slots, verifier threshold. See [docs/MODELS.md](docs/MODELS.md).

## Repository

| Path | |
|---|---|
| `crates/engine` | Rust: page store, BM25 (Tantivy), vectors (USearch + fastembed), hybrid ranking, ledger index |
| `crates/runtime` | Rust: the question pipeline, deadline guard, llama-server client, verifier (ONNX Runtime) |
| `crates/cli` | Rust: the `veritas` binary, terminal app, add pipeline |
| `ingest/` | Python: PDF → pages (per-page routing, Docling OCR in parallel chunks) |
| `ledger/` | Python: table facts, narrative facts, contradictions, summaries |
| `contracts/` | JSON schemas between the two halves + fixture corpus |
| `demo/` | Benchmark corpus, evaluation against the RAG baseline, question sets |
| `scripts/` | `setup.sh`, `get-sample.sh` |
| `docs/` | [Architecture](docs/ARCHITECTURE.md) · [Models & hardware](docs/MODELS.md) · [Evaluation](docs/EVAL.md) · [Requirements](docs/SRS.md) · [Research](docs/RESEARCH.md) |

## Limits, honestly

- The 4B model is the ceiling: most wrong answers come from misreading a dense table or doing the wrong arithmetic on the right page, not from missing the page. A bigger model is one config line away and needs a bigger GPU.
- The table pass was built on US financial statements; on other layouts (bilingual Indian budget tables, for example) its fact labels are rough, though answers are still read from the page.
- A new set takes time before its first question: about 13 minutes per 1,000 digital pages (the embedder runs on the CPU while the model holds the GPU) plus about 14 scanned pages a minute for OCR; 1,816 pages with 336 scans took 45 minutes. The ledger and summary then fill in over the next hours, in the background. On a CPU-only machine answers take tens of seconds.
- ✓ means a verifier model, or the figure check, found the claim on its pages; it is evidence, not proof. The verifier is strict, so some correct claims stay `?`, and a ✓ can occasionally be wrong (a figure that sits on the right row for the wrong reason).

Contributing: [CONTRIBUTING.md](CONTRIBUTING.md). Models: Qwen3.5-4B (Apache-2.0), MiniCheck-DeBERTa-v3-Large (MIT), BGE-M3 (MIT).
