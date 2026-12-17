# User guide

Everything a user needs: installing, adding documents, every screen of the app, the command line, and what the
marks on an answer mean. For what happens under the hood see [PIPELINE.md](PIPELINE.md) (adding documents) and
[QUERY.md](QUERY.md) (answering a question).

- [1. Install](#1-install)
- [2. Your first document set](#2-your-first-document-set)
- [3. The app, screen by screen](#3-the-app-screen-by-screen)
- [4. Reading an answer](#4-reading-an-answer)
- [5. Workspaces](#5-workspaces)
- [6. Command line](#6-command-line)
- [7. Good questions, and what it will not do](#7-good-questions-and-what-it-will-not-do)

## 1. Install

```bash
git clone https://github.com/CyberKnight-cmd/Veritas-RLM.git && cd Veritas-RLM
scripts/setup.sh
```

`setup.sh` is safe to re-run: every step checks first and skips what is already there.

| Step | What it does |
|---|---|
| 1 | Installs build tools if missing (apt, dnf, pacman, zypper or Homebrew; asks for sudo once) |
| 2 | Installs Rust through rustup if `cargo` is missing |
| 3 | Installs `uv` and the Python packages (`uv sync --frozen`: Docling, PyTorch, pypdfium2) |
| 4 | Builds `target/release/veritas` |
| 5 | Finds llama.cpp's `llama-server` (env `LLAMA_SERVER`, your `PATH`, `models/llama.cpp`), or downloads the prebuilt release for your machine: CUDA, Vulkan, Metal or CPU |
| 6 | Downloads the LLM, Qwen3.5-4B Q4_K_M (2.7 GB) |
| 7 | Exports the verifier, MiniCheck, to ONNX (fp16 for the GPU, plus fp32 for the CPU fallback) |
| 8 | Writes `veritas.toml` for your hardware and warms up the embedder |

On Windows, run `powershell -ExecutionPolicy Bypass -File scripts\setup.ps1` instead: the same steps, with
`winget` for the build tools. The commands below are the same with `target\release\veritas.exe`.

Needs: Linux, macOS or Windows 10/11, about 25 GB of disk, 16 GB of RAM. An NVIDIA GPU with 6 GB makes
answers take seconds; without a GPU everything works, slower (the deadline is set to 90 s). Internet is needed
only during setup.

## 2. Your first document set

```bash
target/release/veritas open ~/Downloads/report.pdf            # one PDF
target/release/veritas open ~/papers/ --name papers           # a folder, searched recursively
target/release/veritas open a.pdf b.pdf scans/                # any mix
```

`open` creates a workspace (`data/workspaces/<name>/`), copies the PDFs into it, makes them searchable, and opens
the app. It prints each stage as it goes:

```
workspace data/workspaces/ipcc
  Copy PDFs                      1 new PDF(s), 0 already here, 0 non-PDF file(s) ignored
  Read pages (OCR for scans)     ipcc_syr.pdf: 81 pages (7 scanned)
  Table facts + contradictions   12 facts; checking for contradictions
  Build search index             embedding pages 81/81
ready for questions: 81 pages (7 scanned) from 1 files, 12 facts, in 78s
```

You can ask questions from that point on. The app then keeps working in the background: it reads every page with
the model to extract narrative facts, rebuilds the ledger, and writes a verified summary. The header shows how
far it has got, and the Summary screen fills in by itself.

To try it on something bigger, `scripts/get-sample.sh` downloads a 1,816-page set (Indian Union Budget 2026-27,
Economic Survey 2025-26, and RBI and parliamentary reports from 1958-1987, 336 pages of them scanned):

```bash
scripts/get-sample.sh && target/release/veritas open data/testset/india-finance
```

**Scanned PDFs need nothing special.** Every page is checked for a text layer; pages without one go through OCR
(Docling), spread over all CPU cores in chunks of 16 pages. A 300-page scan takes about 20 minutes on a laptop CPU.
Already-converted files are cached by content hash, so re-adding them is instant.

**Files that cannot be read** (not really a PDF, truncated, password-protected) are skipped with a message;
the rest of the set carries on.

## 3. The app, screen by screen

```
 ◆ VERITAS   1 Ask  2 Summary  3 Ledger  4 Conflicts  5 Library  6 Eval      15,296 facts · ⚠ 33 · LLM 41 tok/s
```

Switch screens with `1`-`6` or `Tab`. The header shows the fact count, the number of contradictions (⚠) and the
model's speed; while documents are being added it shows their progress instead. `?` shows every key.

The app is modal, like vim: in **INSERT** mode (green badge) you type into the box; `esc` switches to **NORMAL**
mode (blue badge), where letters are commands. `i` or `/` goes back to typing.

### 1 Ask

Type a question and press `⏎`. `↑`/`↓` in an empty box cycles through example questions (from the workspace's
`questions.txt`) and your history.

- The **Run** panel counts down to the deadline (20 s by default; `+`/`-` changes it by 5 s) and shows where the
  time went: ledger lookup, page reading, writing, verification.
- **Claims** stream in one by one. Each starts as `…` and turns `✓` (verified) or `?` (not verified) once the
  verifier has checked it against its pages.
- The **Evidence** panel on the right shows the cited page with the lines that support the selected claim
  highlighted.

| Key (NORMAL) | |
|---|---|
| `j` / `k` | select the next / previous claim |
| `h` / `l` | step through the selected claim's citations |
| `J` / `K`, PgUp/PgDn, mouse wheel | scroll the page |
| `o` | open the real PDF at that page in your PDF viewer |
| `⏎` | ask a new question |

### 2 Summary

An overview across all documents, then one section per document. Every point cites its pages and carries a mark:
`✓` verified against those pages, `?` not verified, `⚠` a contradiction between documents (shown, never
"verified"). Select a point with `j`/`k` and `h`/`l` to see its page; `o` opens the PDF.

The summary appears in two steps: a first version from the table facts a minute after the documents become
searchable, and the full version once the background ledger pass is done.

### 3 Ledger

Every fact extracted from every page: figure or statement, its period, the exact quote, and the page. Type to
search (`fiscal deficit`, `foodgrains`, `revenue 2022`); select a row to see the quote highlighted on its page.

Use it to check a number across years and documents in one look, to find every mention of a term in the whole
set, or to see why an answer said what it did (the Ask screen's answers start from these rows).

### 4 Conflicts

Every pair of facts where two documents give different values for the same figure, entity and period (more than
0.5 % apart), both pages side by side. On FinanceBench these are mostly restatements: a later filing revising an
earlier year's figure.

### 5 Library

Every document and page. Scanned pages are marked `OCR`. `/` filters by name; `[`/`]` jumps 10 pages.

**`a` adds PDFs to the open workspace**: drag files or folders from your file manager onto the terminal, paste
a path, or type one (`Tab` completes it). Paths may be quoted, contain escaped spaces, start with `~` or be
`file://` URLs. A checklist shows each stage; questions keep working on the old index until the new one is
swapped in.

### 6 Eval

The FinanceBench passes behind the shipped defaults: score against the RAG baseline, latency, and where each pass's
misses were (never found the page, found it but misread it, no answer). Only meaningful on the FinanceBench
workspace.

## 4. Reading an answer

```
Complete in 5468 ms (deadline 20000 ms)
- The remaining carbon budget from 2020 for a 50% chance of limiting warming to 1.5°C is estimated to be
  500 GtCO2. [ipcc-syr:p48] (Verified 0.97)
```

- **`[ipcc-syr:p48]`** is the document and the PDF page number (not the printed page label). Every claim has at
  least one; the model is only shown pages under these handles and cannot cite anything it was not given.
- **✓ Verified** means a separate model (MiniCheck), or a check that every figure in the claim appears on the
  cited page in the right row and year column, found the claim supported by its pages. It is strong evidence,
  not proof.
- **? Unverified** means the verifier did not find support. The claim may still be right (the verifier is
  strict, especially with tables), but treat it as a lead and open the page.
- **Status**: `Complete`, or `DeadlineCut` when time ran out. A cut answer keeps every claim written so far;
  claims not yet checked are shown as unverified.
- **Calculations** (growth rates, ratios, differences) are computed by the program from the figures the model
  quotes, never by the model's own arithmetic.
- **"The documents do not mention …"** is a real answer: on a question the set cannot answer, Veritas says so
  instead of guessing.

## 5. Workspaces

A workspace is a folder holding one document set and everything derived from it:

```
data/workspaces/<name>/
├── corpus/            the PDFs (copies; your originals are never touched)
├── pages.jsonl        the text of every page
├── facts.jsonl        the ledger
├── contradictions.jsonl
├── summary.json
├── questions.txt      optional: example questions for the Ask box, one per line
└── index/             search index
```

| To | Run |
|---|---|
| Reopen a set | `veritas tui --workspace data/workspaces/<name>` |
| Add documents to it | `a` in the Library screen, or `veritas add <paths> --workspace data/workspaces/<name>` |
| Remove a set | delete its folder |
| Remove one document | open a new workspace with the documents you want to keep (conversions are cached, so only the index is rebuilt) |

Re-adding is incremental: unchanged PDFs are not converted again, pages already read by the narrative pass are not
read again, and an unchanged set reuses its search index.

`data/` itself is the FinanceBench workspace used for the benchmark (`demo/fetch_corpus.sh`).

## 6. Command line

| Command | |
|---|---|
| `veritas open <paths…> [--name N]` | New workspace from PDFs/folders, process, open the app |
| `veritas add <paths…> --workspace DIR` | Add to a workspace without the app, printing progress; runs the background half too and returns when the summary is written |
| `veritas tui [--workspace DIR]` | Open the app on an existing workspace |
| `veritas ask "question" [--workspace DIR] [--deadline 30s] [--json]` | One answer on the terminal; `--json` prints the full answer object ([API.md](API.md)) |
| `veritas serve [--port 7070] [--workspace DIR]` | HTTP API with streaming answers ([API.md](API.md)) |
| `veritas index`, `veritas verify` | Low-level steps the pipeline calls |

Global flags: `--workspace DIR`, `--config FILE` (default `veritas.toml`), `--llm URL` (model server).
Settings are in [CONFIG.md](CONFIG.md).

## 7. Good questions, and what it will not do

**Works well**

- Specific figures: "What was the fiscal deficit in 2026-27 as a share of GDP?"
- Figures that need a calculation: "What was the revenue growth rate from FY2019 to FY2020?"
- Facts stated in prose: "How long did the big model train, and on what hardware?"
- Questions about scanned pages, exactly like digital ones.
- Questions the documents cannot answer: you get "not mentioned" instead of an invention.

**Works less well**

- Judgement over a whole document ("Is this company's liquidity healthy?"): the model reads the 8 most
  relevant passages, not the whole document, and a 4B model's judgement is limited.
- Dense tables with many similar rows: the commonest error is the right page read from the wrong row or column.
  The verifier catches many of these, which is why `?` deserves a look.
- Naming the document helps on large sets: "in the Budget at a Glance" or "in 3M's 2018 10-K".

**Will not do**: answer from outside the documents, browse the web, or edit your PDFs.
