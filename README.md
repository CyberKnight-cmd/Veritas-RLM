<div align="center">

# Veritas

### Ask a thousand pages anything. Get the answer in seconds, every claim cited to its page and checked against it.

**Ledger-first question answering over large document sets · offline on a 6 GB laptop · digital and scanned PDFs · a hard deadline**

[Demo](#demo) · [Results](#results) · [Method](#method) · [Quick start](#quick-start) · [Reproduce](#reproducing-the-results) · [Docs](docs/README.md)

</div>

> **Abstract.** Retrieval-augmented generation answers questions over large document sets by retrieving a few
> chunks at question time, so any fact the retriever misses is lost, and the answer's citations are not checked.
> Veritas inverts this: when documents are added, every page is read once into a **fact ledger** of figures,
> periods, conditions and exceptions, each with a verbatim quote and its page. A question starts from the ledger
> rows it names, re-reads the best pages under fixed `doc:page` handles, writes atomic claims whose arithmetic is
> computed by the program rather than the model, and has every claim checked against its cited pages by an
> independent verifier, all under a hard deadline. On **FinanceBench** (150 questions over 84 SEC filings,
> 12,013 pages), with the same 4B model on the same laptop, Veritas answers **63 / 150** against **48 / 150**
> for a standard RAG pipeline (65 / 150 in an earlier run on a 6 GB GPU), and **27 / 50** against **12 / 50** on
> questions that need statement figures and arithmetic. It reaches the page holding the answer for **113**
> questions against 69. It also answers 11 / 14 hand-checked questions on an unseen 1,816-page set, a third of
> it 1950s photocopies, 8 / 10 on PDFs taken from the internet with nothing tuned, and 60 / 73 on a stress suite
> of scans, slides, charts, contracts, French text, folders of short documents, broken files and a 600-page
> document.

---

## The problem

The documents that decide things come in thousands of pages: annual reports, national budgets, regulatory
filings, contracts, decades of scanned archives. People need answers from all of it, quickly, and need to trust
them. The tools on offer are not built for that:

| Approach | What goes wrong at 1,000+ pages |
|---|---|
| **"Chat with your PDF" (RAG)** | Reads only the few chunks a search returns. When search misses the page, the answer is wrong or invented, and just as confident. On FinanceBench, GPT-4-Turbo with a shared vector store answered **19 %** correctly ([Islam et al., 2023](https://arxiv.org/abs/2311.11944)). |
| **Long-context models** | A thousand pages is about a million tokens: one document at a time, at a cost per question nobody pays for routine work, and never on a laptop. Long-context accuracy also falls as evidence spreads across documents ([Loong](https://arxiv.org/abs/2406.17419)). |
| **Both** | Citations are decoration: a page number next to a sentence says nothing about whether the page supports it. Arithmetic is done by the model, and wrong. Scanned pages are often invisible. No answer time is guaranteed. |

## Demo

```
 ◆ VERITAS   1 Ask  2 Summary  3 Ledger  4 Conflicts  5 Library  6 Eval     81 pages · 156 facts · ⚠ 0 · LLM 49 tok/s
╭ Ask ─────────────────────────────── ⏱ deadline 20s  +/- ╮╭ Evidence · ipcc syr · p.48 ─────────── cite 1/1 · o PDF ╮
│ › What is the remaining carbon budget from 2020 for a 5 ││   17 order to limit warming to any given level. {WGI  ║ │
╰─────────────────────────────────────────────────────────╯│ SPM D.1, WGI SPM D.1.1;                               ║ │
╭ Run ────────────────────────────────────────────────────╮│   18 SR1.5 SPM C.1.3} (Figure 3.5)                    ║ │
│ 6.6s / 20.0s ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ ││   19 The best estimates of the remaining carbon budget║ │
│ ✓ complete in 6.6s  ■ ledger 47ms ■ read 2ms ■■■ write  ││ (RCB) from                                            ║ │
╰─────────────────────────────────────────────────────────╯│   20 the beginning of 2020 for limiting warming to    █ │
╭ Answer ───────────────────────────────── ✓ 1/1 verified ╮│ 1.5°C with a 50%                                      █ │
│  Q What is the remaining carbon budget from 2020 for a  ││   21 likelihood127 is estimated to be 500 GtCO2; for  █ │
│ ▌✓ The remaining carbon budget from 2020 for a 50%      ││ 2°C (67% likelihood)                                  █ │
│    chance of limiting warming to 1.5°C is estimated to  ││   22 this is 1150 GtCO2.                              █ │
│    be 500 GtCO2.                                        ││   23 128 Remaining carbon budgets have been quantified║ │
│    ↳  ipcc-syr:p48   support 0.97                       ││   24 based on the assessed value of TCRE and its      ║ │
╰─────────────────────────────────────────────────────────╯╰─────────────────────────────────────────────────────────╯
 NORMAL   j/k claim  h/l citation  o open PDF  ⏎ new question  +/- deadline  ? help  q quit
```

<sub>Captured from the real app: the IPCC AR6 Synthesis Report, downloaded from ipcc.ch and added with one command (searchable in 78 s, 7 of its pages OCR'd). The answer took 6.6 s, its claim was verified at 0.97, and the cited page is open with the supporting lines.</sub>

**What you can do in it:** ask with a live countdown and watch claims stream in and turn ✓; read the whole set's
**summary**, each point checked against its pages; search the **ledger** of every extracted fact; see every **contradiction**
between documents side by side; drag more PDFs into the **library**. Two commands from a fresh clone:

```bash
scripts/setup.sh                                    # installs everything, builds, fetches the models
target/release/veritas open ~/Downloads/report.pdf  # any PDF or folder, digital or scanned
```

## Contributions

1. **Ledger-first answering.** Documents are read once, ahead of time, into typed rows (entity, metric, period,
   value, verbatim quote, page): statement tables by rule over every page in seconds, prose by an LLM whose every
   fact must quote its page verbatim. Questions start from the rows, so finding a fact no longer depends on one
   search being lucky, and contradictions across documents are a group-by.
2. **Verified, computed claims.** Answers are atomic claims citing fixed page handles. Arithmetic is emitted as
   expressions and computed exactly. Each claim is scored against its pages by an independent NLI verifier
   (MiniCheck), backed by a figure check that requires each number to sit on the cited page in the claimed
   year's column.
3. **A hard deadline.** The runtime sizes its work to the time left and the model's measured speed, streams
   claims as they are written, verifies them concurrently, and returns by the deadline (slowest of 150: 20.03 s, measured at the client).
4. **Laptop-scale and open.** One 4B model on a 6 GB GPU, fully offline, scanned PDFs included, with automatic
   fallbacks (GPU→CPU, prompt trimming, unreadable files skipped) and an evaluation harness that compares against
   a same-model RAG baseline under a strict grader.

## Results

![FinanceBench results](docs/assets/results.svg)

### FinanceBench (150 questions, 84 filings, 12,013 pages)

Every system uses the same model (Qwen3.5-4B, 4-bit) on the same laptop. The latest run is on an RTX 4060 Laptop
(8 GB, 2026-12-20); the last column is the earlier published run on an RTX 4050 (6 GB). The two agree within the
±2 run-to-run noise. The 4060 writes faster (about 70 tokens/s against 49), so no answer reached the 20 s deadline
and more claims were verified in time (226 / 401 against 153 / 389). Answers are graded against FinanceBench's
gold answers: a numeric shortcut that accepts only when the answer's figures and the gold's are the same set,
otherwise an LLM judge with a strict rubric.

| | **Veritas** | RAG baseline | Earlier run, RTX 4050: Veritas / RAG |
|---|---:|---:|---:|
| **Correct, all 150** | **63 (42%)** | 48 (32%) | 65 / 48 |
| Statement figures and arithmetic (50) | **27** | 12 | 28 / 12 |
| Open-ended (50) | **20** | 15 | 20 / 16 |
| Analyst judgement (50) | 16 | 21 | 17 / 20 |
| Read the page holding the answer | **113** | 69 | 113 / 71 |
| Cited the page holding the answer | **67** | 60 | 69 / 62 |
| Median / 95th-percentile answer time | 5.1 s / 8.3 s | 2.7 s / 5.2 s | 8.9 s / 20.0 s, 3.8 s / 7.8 s |
| Slowest answer (20 s deadline) | **8.7 s** | 8.7 s, no deadline | 20.03 s (deadline + HTTP), 11.9 s |

The baseline is the usual "chat with your documents" design on the same model and embeddings: dense top-5 pages
(BGE-M3), one call that answers from them with citations. Reference points from the FinanceBench paper,
GPT-4-Turbo: shared vector store 19 %, whole filing in context 79 % (a far larger model, told which filing).

### Unseen documents, nothing tuned

| Set | Pages | Result |
|---|---:|---|
| Indian Union Budget 2026-27, Economic Survey 2025-26, RBI and parliamentary reports 1958-1987 | 1,816 (336 scanned) | **11 / 14** hand-checked questions, 4 / 5 on 1958 photocopies; median 7.4 s; summary of 10 documents, 61 / 68 points verified |
| IPCC AR6 Synthesis Report (from ipcc.ch) | 81 (7 OCR'd) | **4 / 6**, plus a correct refusal for an off-topic question; 2-8 s each |
| "Attention Is All You Need" (from arXiv) | 15 | **4 / 4**; 3-11 s each |

### Stress suite: every kind of PDF, broken files and load

27 PDFs in 21 cases (1,163 pages, 318 of them OCR'd), each question with a known answer: generated documents
that isolate one difficulty, plus real ones (the BERT paper, Form W-9, the IPCC report, two FinanceBench filings,
the 1958 RBI scan). Same 4B model, RTX 4060 8 GB, 20 s deadline. **60 / 73 correct, no answer over the deadline**
(median 1.2 s, 95th percentile 7.7 s, slowest 8.2 s); 93 / 108 claims verified.

| Kind of document | Correct |
|---|---:|
| Plain text: memo, contract (conditions and exceptions), French, a folder of 5 one-page letters | **20 / 20** |
| Tables, with changes and margins computed by the program | **4 / 4** |
| Scans: noisy and skewed pages, rotated and upside-down pages, a 298-page 1958 photocopy | **10 / 11** |
| Real documents: BERT 5 / 5, IPCC 4 / 4, AMD 10-K 6 / 7, Ulta earnings 2 / 4, Form W-9 0 / 2 | **17 / 22** |
| Visual: slides 3 / 4, a report mixing text, a table and a chart 3 / 4, values only inside charts 0 / 2 | 6 / 10 |
| 600 pages of near-identical minutes, five facts hidden at pages 7 to 598 | 3 / 5 |
| A fact that exists only in a non-PDF file in the folder (not supported, by design) | 0 / 1 |
| Encrypted and corrupt files; a blank page; non-PDF files | `add` stops naming the unreadable files; the blank page and the non-PDF files are added without error |
| 1 / 2 / 4 / 8 questions at once through `veritas serve` (2 model slots) | slowest 2.0 / 8.2 / 17.8 / 18.6 s, none over the deadline |

The data is in [`demo/stress/results/`](demo/stress/results/): every question with its answer, citations,
verdicts and timing (`results.jsonl`), and the per-case table with every miss (`analysis.txt`). The cases, how to
re-run them, and what the misses taught are in [demo/stress/README.md](demo/stress/README.md).

### Ablations: what each design choice bought

Each change was judged on FinanceBench's fixed 50-question sample (every third question) when it was made;
the numbers below are all re-graded with the strict grader. Run-to-run noise is about ±2, so only v5 stands
clearly apart; the later passes are kept for what they fix on other documents, not for this sample.

| Pass | Change | Veritas | RAG |
|---|---|---:|---:|
| v1 | table ledger + tool-calling planner (2 turns) + 8 pages | 16 | 16 |
| v2 | planner off; 12 pages through 4 parallel extraction calls | 14 | 16 |
| v3 | the model reads 8 page windows directly, no extraction calls | 15 | 16 |
| v4 | up to 3 ledger pages interleaved with search hits | 13 | 16 |
| **v5** | **arithmetic written as `{= expr}` and computed by the program** | **19** | 16 |
| v6 | answer first, at most 3 claims (reverted) | 15 | 16 |
| v7 | narrative facts from prose (LLM over every page) | 16 | 16 |
| v9 | v5 + column-aware figure check, verifier fallbacks, citation repair | 17 | 16 |
| **v10** | **v9 + prompt trimming, GPU recovery** (all 150: 65 vs 48) | **16** | 16 |

Two findings: **finding is mostly solved, reading is the ceiling** (most misses read the right page and
misread it: a bigger model, not a better retriever, closes the gap), and **computed arithmetic is the single
largest gain**. Full method, failure analysis and every run: [docs/EVAL.md](docs/EVAL.md).

## Method

```mermaid
flowchart LR
    subgraph ADD["Once per document set"]
        PDF[PDFs, digital or scanned] --> R[read every page<br/>text layer, or OCR]
        R --> L[(fact ledger<br/>entity · metric · period · value · quote · page)]
        R --> I[(index<br/>BM25 + BGE-M3 vectors)]
        L --> C[contradictions] & S[verified summary]
    end
    subgraph ASK["Each question, under a deadline"]
        Q[question] --> LR[ledger rows] & H[hybrid search]
        LR & H --> P[8 page windows<br/>under doc:page handles]
        P --> W[atomic claims<br/>arithmetic computed]
        W --> V[MiniCheck + figure check<br/>per claim, concurrently]
        V --> A[cited answer ✓ / ?]
    end
    L --> LR
    I --> H
```

**Adding documents** ([details](docs/PIPELINE.md)). Each page is routed by its text layer: digital pages are
used as is, scans go through Docling OCR in parallel chunks. A rule-based pass turns every statement table into
rows (one per row and year column, with scale and sign). The set is then searchable; in the background the LLM
reads every remaining page for narrative facts (figures, dates, obligations, exceptions), dropping any whose
quote is not on the page, and a per-document and cross-document summary is written from the ledger and verified
claim by claim.

**Answering** ([details](docs/QUERY.md)). The deadline is split into checkpoints first. Ledger rows matching the
question's entities, metric words and years go into the prompt as exact lines; their pages join the top hits of
BM25 + dense search fused by weighted reciprocal rank. The model reads a 2,000-character window of each of 8
pages and writes one claim per line, citing only handles it was given. The program computes `{= …}`
expressions, repairs or drops bad citations, and streams each claim to the verifier while the model writes.
At the deadline, whatever is written is returned.

**Why it beats RAG on the same model.** RAG's accuracy is capped by retrieval; Veritas reached the page with the
answer for 113 of 150 questions against 71, because ledger rows point at pages that search would not rank.
And it removes the small model's weakest skill, arithmetic, from its job.

## Related work

| Work | Relation |
|---|---|
| [RLM](https://arxiv.org/abs/2512.24601) (recursive language models) | The model works on handles to a corpus it never holds whole. Veritas keeps the idea and removes its weakness, latency from sequential calls, by doing the reading once, offline |
| [GraphRAG](https://arxiv.org/abs/2404.16130), [Chain-of-Agents](https://arxiv.org/abs/2406.02818) | Read everything to answer global questions, at high indexing or per-question cost. Veritas reads once into a flat, quotable ledger and answers within seconds |
| [MiniCheck](https://arxiv.org/abs/2404.10774) | The claim verifier: GPT-4-level fact-checking at 1/400 of the cost, used here per claim, on the GPU, within the deadline |
| [FinanceBench](https://arxiv.org/abs/2311.11944), [Loong](https://arxiv.org/abs/2406.17419), [SummHay](https://arxiv.org/abs/2407.01370) | Show that retrieval misses are the main failure at this scale and that citation quality needs its own check |

More in [docs/RESEARCH.md](docs/RESEARCH.md).

## Quick start

### What you need

| | Minimum | Recommended |
|---|---|---|
| OS | Linux (x86_64, arm64), macOS (Apple silicon) or Windows 10/11 (x64) | Linux or Windows with an NVIDIA GPU |
| RAM | 16 GB | 16 GB or more |
| GPU | none: everything runs on the CPU, answers take tens of seconds (deadline 90 s) | NVIDIA, 6 GB VRAM or more: answers in seconds (median 12 s on FinanceBench, 20 s deadline). 12 GB+ runs 4 model slots instead of 2. AMD/Intel work through Vulkan |
| Disk | about 25 GB: models ~7 GB, Python packages 4-10 GB (more with CUDA PyTorch), the Rust build ~3.5 GB, download caches the rest | SSD |
| Network | only during setup | |

**Models: not in this repository.** `models/` is in `.gitignore`, so no weights are ever committed; the setup
script downloads them on each machine (about 7 GB in all):

| Role | Default | Can be replaced by |
|---|---|---|
| LLM (answers, ledger, summaries) | Qwen3.5-4B, Q4_K_M GGUF, 2.7 GB (Apache-2.0) | any instruction-tuned GGUF model run by llama.cpp, **4B parameters or more**: below 4B the model cannot read dense tables or follow the claim format reliably. Bigger is better if your GPU holds it |
| Embedder (search) | BGE-M3, 2.3 GB (MIT) | any fastembed model (`embed_model`) |
| Verifier (✓ / ?) | MiniCheck-DeBERTa-v3-Large, ONNX (MIT) | any ONNX claim/evidence classifier |

To use your own LLM, point `model` (and if needed `llama_args`) in `veritas.toml` at the `.gguf` file; see
[docs/MODELS.md](docs/MODELS.md).

### Linux and macOS

```bash
git clone https://github.com/CyberKnight-cmd/Veritas-RLM.git && cd Veritas-RLM
scripts/setup.sh                                    # installs what is missing, builds, fetches the models (~25 GB)
target/release/veritas open ~/Downloads/report.pdf  # or a folder; digital or scanned
scripts/get-sample.sh && target/release/veritas open data/testset/india-finance   # the 1,816-page set
```

`setup.sh` is idempotent and picks the right llama.cpp build (CUDA, Vulkan, Metal or CPU) and settings for the
machine. Tested from a fresh clone on Linux with an NVIDIA GPU; macOS, AMD/Intel GPUs and CPU-only are handled
but untested.

### Windows (native, no WSL)

In PowerShell, from the folder you cloned into:

```powershell
git clone https://github.com/CyberKnight-cmd/Veritas-RLM.git; cd Veritas-RLM
powershell -ExecutionPolicy Bypass -File scripts\setup.ps1         # the same 8 steps as setup.sh
target\release\veritas.exe open "$HOME\Downloads\report.pdf"      # or a folder; digital or scanned
powershell -ExecutionPolicy Bypass -File scripts\get-sample.ps1    # the 1,816-page set, then:
target\release\veritas.exe open data\testset\india-finance
```

`setup.ps1` installs what is missing through `winget` (Visual Studio C++ Build Tools, Git, CMake), then Rust,
`uv`, the Windows llama.cpp build for your GPU (CUDA 13 or 12, Vulkan or CPU) and the models, and writes
`veritas.toml`. It is idempotent like `setup.sh`. Use Windows Terminal: files dragged onto it become paths
in the app's add prompt. If you already have llama.cpp, set `$env:LLAMA_SERVER` to your `llama-server.exe`
before running setup.

`open` makes a workspace under `data/workspaces/<name>` (named after the file or folder) on your machine; to come
back to it later without reprocessing, run `veritas tui --workspace data/workspaces/<name>` (`veritas.exe` and
backslashes on Windows).

Everything after setup is offline. [User guide](docs/USER-GUIDE.md) ·
[troubleshooting](docs/TROUBLESHOOTING.md) · [HTTP API](docs/API.md).

## Reproducing the results

```bash
demo/fetch_corpus.sh                                         # FinanceBench: 84 filings, 12,013 pages
target/release/veritas add data/corpus --workspace data      # ledger and index (hours, unattended)
target/release/veritas serve &
uv run python -m demo.eval --out data/eval/mine.jsonl        # 150 questions, Veritas and the baseline, ~70 min
uv run python -m demo.chart data/eval/mine.jsonl             # the chart above

scripts/get-sample.sh && target/release/veritas add data/testset/india-finance --workspace data/workspaces/india-finance
uv run python -m demo.check demo/india-finance.tsv --workspace data/workspaces/india-finance

uv run python -m demo.stress.build && uv run python -u -m demo.stress.run   # stress suite, ~2-3 h
uv run python -m demo.stress.analyze                                        # per-case table and misses
```

Every answer, citation and timing of the published runs is kept in `data/eval/` by these scripts; the stress
suite's run is committed in `demo/stress/results/`.

## Limitations and threats to validity

- **The 4B model is the ceiling.** Most misses read the right page and misread a dense table or reason wrongly.
  Judgement questions over a whole filing are a draw with RAG.
- **Grading uses a 4B judge.** The numeric shortcut is strict (an earlier, looser version over-counted both
  systems; every number here is re-graded), but the judge occasionally rejects a correct answer or accepts a
  near miss: a few questions either way.
- **Design choices were made on FinanceBench.** The unseen sets guard against overfitting, but they are small
  (14 + 10 questions graded by hand, 73 in the stress suite graded by expected figures).
- **One run per configuration** on one laptop; timings vary with what else holds the GPU.
- **`✓` is evidence, not proof.** The verifier is strict, so some correct claims stay `?`, and it has passed wrong
  ones (one of the IPCC misses was marked ✓; on the 1958 scan, India's 1.5 % industrial growth given as the US
  figure was marked ✓ because the cited page does say "industrial production ... 1.5 per cent").
- **Figures are not read.** A chart's values on a page that also has text are never seen, and OCR of an image-only
  chart keeps little more than its title. Pages under 200 characters (slides, short scans) get no ledger facts, so
  their documents get no summary; questions still reach them through search.
- **Search can bury an exact match.** Hybrid search weights dense 3:1 over BM25 (tuned on 10-Ks). In a 600-page
  document of near-identical pages, BM25 ranked the answer page first for two questions and the fused ranking left
  it out of the pages read, so the app answered "No supported answer found". The ledger held both answers, but
  its lookup only runs when the question names a known entity (a company, in FinanceBench); outside filings that is
  the document's file name, so most questions there rely on page search alone.
- **The table pass was built on financial statements**; other layouts get fewer table rows and rely on the
  narrative pass and page search.
- **A new set takes time before its first question**: about 13 minutes per 1,000 digital pages for embedding on
  the CPU, plus about 14 scanned pages a minute for OCR (about 5 a minute while the model server holds the GPU,
  as it does during `veritas add`).

## Documentation

[User guide](docs/USER-GUIDE.md) · [Troubleshooting](docs/TROUBLESHOOTING.md) · [Configuration](docs/CONFIG.md) ·
[Models and hardware](docs/MODELS.md) · [HTTP API](docs/API.md) · [Architecture](docs/ARCHITECTURE.md) ·
[Pipeline](docs/PIPELINE.md) · [Query runtime](docs/QUERY.md) · [Evaluation](docs/EVAL.md) ·
[Development](docs/DEVELOPMENT.md) · [Requirements](docs/SRS.md) · [Prior work](docs/RESEARCH.md) ·
[Contributing](CONTRIBUTING.md)

## Citation

```bibtex
@software{veritas2026,
  title  = {Veritas: Ledger-First Question Answering over Large Document Sets under a Deadline},
  author = {{Veritas-RLM contributors}},
  year   = {2026},
  url    = {https://github.com/CyberKnight-cmd/Veritas-RLM}
}
```

<sub>Built for PS3, *Summarize huge document sets without losing details*. Models: Qwen3.5-4B (Apache-2.0), MiniCheck-DeBERTa-v3-Large (MIT), BGE-M3 (MIT), downloaded by setup.sh. Built on llama.cpp, Tantivy, USearch, fastembed, ONNX Runtime, Docling and ratatui.</sub>
