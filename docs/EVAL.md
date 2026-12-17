# Evaluation

Three kinds of evidence: **FinanceBench**, the public benchmark the design was developed on, against a RAG
baseline on the same model; an **unseen 1,816-page set** of Indian public-finance documents, a third of them
1950s photocopies; and **PDFs taken from the internet** with nothing tuned. Every run's answers, citations and
timings are stored in `data/eval/`.

## 1. FinanceBench: Veritas against RAG on the same model

### Setup

- **Questions**: FinanceBench's 150 open-source questions ([Islam et al., 2023](https://arxiv.org/abs/2311.11944)),
  in three types of 50: *metrics-generated* (figures from the statements, often with arithmetic),
  *domain-relevant* (analyst judgement), *novel-generated* (open-ended).
- **Corpus**: the 84 SEC filings they cite, 12,013 pages (about 10 million tokens), **all in one index** (the
  paper's hard "shared vector store" setting, not one store per filing). [demo/CORPUS.md](../demo/CORPUS.md)
- **Hardware and model**: one laptop (RTX 4050 6 GB, Ryzen 7 7435HS, 23 GB RAM); Qwen3.5-4B Q4_K_M on
  llama.cpp for every system and for the judge.
- **Veritas**: the shipped defaults: ledger rows for the question, the 8 best pages from hybrid search, each read
  through a 2,000-character window; computed arithmetic; every claim verified; 20 s deadline.
- **RAG baseline**: dense top-5 pages by BGE-M3 (the same embeddings), the first 2,000 characters of each (or the
  whole page, in a second variant), one LLM call that answers from them and cites pages. The usual
  "chat with your documents" design.
- **Grading** (`demo/eval.py`): a numeric shortcut accepts an answer only when the set of figures it states equals
  the gold answer's (1 % tolerance, rounding of the gold's last decimal, % ⇄ ratio, scale words such as
  "million" must agree; years are ignored); everything else goes to an LLM judge with a strict rubric ("a wrong
  number, wrong direction, or refusal is incorrect"). Page metrics compare cited and read pages to the gold
  evidence page.

### Result (run v10)

| | **Veritas** | RAG baseline |
|---|---:|---:|
| **Correct, all 150** | **65 (43%)** | 48 (32%) |
| Metrics-generated (50) | **28** | 12 |
| Novel-generated (50) | **20** | 16 |
| Domain-relevant (50) | 17 | 20 |
| Read the gold page | **113** | 71 |
| Cited the gold page | **69** | 62 |
| Answer time p50 / p95 / slowest | 8.9 s / 20.0 s / 20.026 s | 3.8 s / 7.8 s / 11.9 s |
| Cut at the 20 s deadline | 19 (claims kept, unchecked ones marked `?`) | no deadline |
| Prompts trimmed to fit a slot / verifier GPU fallbacks (recovered) | 3 / 10 | |
| Claims verified ✓ | 194 of 405 | n/a |

On this 6 GB card the verifier still runs out of GPU memory now and then beside the model server (10 times in
this run); each time it finished on the CPU and was back on the GPU within a minute. In all 19 deadline cuts the
answer was fully written by 3.6-13.3 s and verification ran out the clock, which points at verification, slowed
in those minutes, rather than writing. On a free GPU, answers on unseen PDFs took 2-11 s.

The full-page baseline variant (whole pages instead of 2,000 characters) scored 50 / 150 when re-graded on the
v8 run: reading more of the same five pages does not fix what retrieval missed.

**Published reference points** (FinanceBench paper, same 150 questions, human-graded, GPT-4-Turbo): shared
vector store 19 %; one store per filing (told which filing) 50 %; the whole filing in the context window 79 %;
handed the gold page 85 %. Those use a far larger model; the comparison that isolates the design is Veritas
against the baseline on the same 4B model.

### What the numbers say

- **The ledger wins where RAG is weakest.** On statement figures with arithmetic, 28 against 12: the ledger
  holds the exact line items across years, and the program, not the model, does the arithmetic.
- **Finding is mostly solved; reading is the ceiling.** Veritas read the gold page for 113 questions (RAG:
  71). Of its 85 misses, 50 had the gold page among the pages read and got it wrong, 27 never
  found it, and 8 gave no answer. A bigger model closes most of the remaining gap without any change to
  the design.
- **Judgement questions are a draw.** When the answer is an opinion over a whole filing, reading the most
  similar pages does about as well as anything a 4B model can do.

### The grader, and why every number was re-graded

An outside review found that the original numeric shortcut accepted an answer whenever the gold answer's
**first** number appeared **anywhere** in it: `$100` passed for `$100 million`, "the prior year was 100, but the
answer is 300" passed for gold `100`, and `200` passed for `200 and 500`. It inflated both systems (Veritas's
answers carry more context figures, so it could favour Veritas more). The shortcut now requires the two sets of
figures to match exactly, with scale words (`tests/test_eval_grader.py`), and every stored run was re-judged:

| Run | Veritas, old grader → strict | RAG, old → strict |
|---|---:|---:|
| v1 (all 150) | 59 → 50 | 62 → 47 |
| v8 (all 150) | 80 → 66 | 64 → 48 |
| v8 full-page baseline | | 64 → 50 |

A second review (Codex, on PR #5) found the strict version still treated `$2,000` as the year 2000 and dropped
it, so `$500` passed for "$2,000 revenue and $500 profit". Only bare four-digit tokens count as years now. This
moved three v10 answers from the shortcut to the judge: one Veritas answer was wrong ("20.1 % vs 20.1 %, no
increase" for a rise from 20 % to 20.1 %), so Veritas went from 66 to 65; RAG's two were right and it stays at 48.

Of the 14 Veritas answers that flipped to wrong in v8, 11 were genuinely wrong (for example Amcor's adjusted
EBITDA given as 540 instead of 2,018) and 3 were correct or partly correct answers the judge now rejects (for
example Block's revenue growth of 101.5 %). So the strict numbers are, if anything, slightly low for both systems.

## 2. How the design got here (ablations)

Each change was judged on a fixed 50-question sample (every third question, company-balanced) when it was made,
with the old grader. All numbers below are re-graded with the strict one. Run-to-run noise on 50 questions is
about ±2, so only v5 stands clearly apart; v7 onwards are kept for what they fix on other documents (prose-heavy
sets, single documents, robustness), not for this sample.

| Pass | Change | Veritas | RAG | p50 |
|---|---|---:|---:|---:|
| v1 | ledger of statement tables; root planner (2 tool turns); reads top 8 pages | 16 | 16 | 11.8 s |
| v2 | planner off; 12 pages through 4 parallel extraction calls | 14 | 16 | 8.8 s |
| v3 | synthesis reads 8 page excerpts directly, no extraction calls | 15 | 16 | 3.6 s |
| v4 | up to 3 ledger pages interleaved with search hits | 13 | 16 | 3.6 s |
| **v5** | **arithmetic written as `{= expr}` and computed by the runtime** | **19** | 16 | 7.4 s |
| v6 | answer first, at most 3 claims (reverted: faster, less correct) | 15 | 16 | 5.5 s |
| v7 | + narrative facts from prose (LLM pass over every page) | 16 | 16 | 6.6 s |
| v8 | v5 + figure check; GPU shared with another program; reading list cut to 6 pages by a bug | 16 | 16 | 12.1 s |
| v9 | bugs from the internet-PDF test fixed (below); 8 pages again | 17 | 16 | 11.1 s |
| v10 | + prompts trimmed to fit, verifier returns to the GPU | 16 | 16 | 8.9 s |

- **Computed arithmetic (v5) is the largest single gain**, on the questions where small models fail most.
- **The planner and per-page extraction calls (v1, v2) cost time without buying accuracy** with a 4B model, so
  the default is a fixed plan. They remain available (`planner_turns`, `direct_pages = 0`) for larger models.
- **Narrative facts (v7) did not move FinanceBench**, which asks mostly for statement figures the table pass
  already holds (for 1 of 16 v5 misses did the narrative ledger hold the answer). They stay for prose-heavy sets
  and the summary, and are built in the background so they never block questions.

## 3. Unseen set: 1,816 pages, a third of them photocopies from the 1950s

**Setup.** `scripts/get-sample.sh` ([sources](../demo/CORPUS.md)): Union Budget 2026-27 documents and the
Economic Survey 2025-26 (digital, bilingual), plus RBI and parliamentary reports from 1958-1987 (336 pages with no
text layer, read by OCR). Added with one command, nothing tuned. Questions with answers checked by hand against
the pages: `demo/india-finance.tsv`, run by `demo/check.py`.

| # | Question | Source | Correct | Time |
|---|---|---|:-:|---:|
| 1 | Fiscal deficit 2026-27 (BE) and its share of GDP | Budget at a Glance | ½ (4.3 % right, ₹ amount missing) | 4.9 s |
| 2 | Fall in agricultural production, 1957-58 | **1958 scan** | ✅ 8.4 % | 9.5 s |
| 3 | Defence allocation 2026-27 | Budget | ✅ ₹5,94,585 cr | 9.1 s |
| 4 | Fiscal deficit / GDP, 2024-25 to 2026-27 | Budget at a Glance | ✅ 4.8 % → 4.3 % | 5.7 s |
| 5 | Total expenditure 2026-27 | Budget | ✅ ₹53,47,315 cr | 4.4 s |
| 6 | Effective capital expenditure 2026-27 | Budget | ✅ ₹17,14,523 cr | 4.1 s |
| 7 | Interest payments 2026-27 | Budget | ❌ summed a sub-table | 20.0 s |
| 8 | Revenue and effective revenue deficit / GDP | Budget at a Glance | ✅ 1.5 %, 0.3 % | 11.7 s |
| 9 | Expected foodgrain output 1958-59 | **1958 scan** | ✅ 73 million tons | 5.6 s |
| 10 | Rice output 1958-59 | **1958 scan** | ✅ 29.7 million tons | 17.4 s |
| 11 | Fall in US industrial output, 1958 | **1958 scan** | ❌ quoted another figure (11.0 %) | 5.4 s |
| 12 | Brazil's discount rate change | **1958 scan** | ✅ 6 % → 8 % | 9.0 s |
| 13 | Real GDP growth nowcast, Q3 FY26 | Economic Survey | ✅ 7 % | 5.4 s |
| 14 | Corporation tax 2026-27 (BE) | Receipt Budget | ✅ ₹12,31,000 cr | 18.0 s |

**11 of 14 correct** (plus one half right), 4 of 5 on the 1958 photocopies; 13 of 14 cite the right document;
23 of 28 claims verified; median 7.4 s. The same three questions missed before and after the background ledger
pass, so all three are reading errors on the right document. The whole set took 45 minutes to become searchable
(22 of them OCR of a 298-page scan) and 2 h 11 min more for the ledger (3,260 narrative facts, 15,296 in all) and
a summary of 68 points over 10 documents, **61 of them verified**.

## 4. PDFs from the internet, nothing tuned

The test of whether the software, not the benchmark, works: take PDFs nobody prepared, add them the way a user
would, ask questions written from the documents afterwards, and fix the software wherever it failed rather than
tuning anything.

| Document | Pages | Searchable in | Questions | Time per answer |
|---|---:|---:|---|---:|
| IPCC AR6 Synthesis Report, Longer Report (ipcc.ch) | 81, 7 OCR'd (figure pages) | 78 s | **4 / 6**, plus a correct refusal of an off-topic question | 2.0-7.7 s |
| "Attention Is All You Need" (arXiv 1706.03762) | 15 | about 1 min | **4 / 4** | 2.7-11.1 s |
| A file that is not a PDF, and a truncated PDF | n/a | skipped with a message | n/a | |

The two IPCC misses: the 2030 emissions cut was answered with "more than 50 %" (the report says 43 %, page 58,
which was not read), and the sea-level rise since 1901 was assembled from the wrong period's figures (the answer
is on page 12, not read). The first was nevertheless marked ✓ (score 0.20, just over the threshold): a verifier
false positive.

**What the test found and fixed** (all in the code now, each with a regression test):

| Found | Effect | Fix |
|---|---|---|
| The model cited `p5` instead of `attention:p5` for a document whose name reads as a word | every claim dropped: empty answers | a bare page maps to the one page read with that number |
| The per-document cap of 4 hits applied to a one-document set | 4 pages read instead of 8 | the cap scales with the number of documents |
| Background summary verification took the GPU | the question's verifier fell to the CPU; answers cut at the deadline | background verification always on the CPU |
| A 32k model context on a 6 GB GPU | no room for the verifier: every answer verified on the CPU (9 s) | 16k context on 6-8 GB cards (8k per slot) |
| Changing the default `slots` from 4 to 2 | reading list silently cut from 8 pages to 6 | direct reading no longer depends on slots |
| Dense table pages over 8k tokens (found by the FinanceBench run) | 3 of 150 questions got no answer | over-long prompts drop their lowest-ranked pages and retry |
| One transient GPU shortage | the verifier stayed on the CPU for the whole session | it tries the GPU again every minute |
| Asking a workspace with no index | "No such file or directory" | says how to add documents |

## 5. Time

| Step | Measured |
|---|---|
| Answer (FinanceBench, v10) | p50 8.9 s, p95 20.0 s |
| Answer (internet PDFs, free GPU) | 2-11 s |
| Ledger, search and page reads per question | about 60 ms |
| Reading digital pages | thousands a minute (1,518 pages in under a minute) |
| Reading scanned pages (Docling OCR on CPU, 4 workers) | about 14 a minute |
| Search index (BGE-M3 on CPU while the LLM holds the GPU) | about 1.3 pages a second |
| PDFs to first question | 78 s for 81 pages; 45 min for 1,816 pages with 336 scanned |
| Narrative facts (background) | about 8 pages a minute on one slot while the app is in use |
| Summary (background) | about a minute per document |

## Reproduce

```bash
demo/fetch_corpus.sh && target/release/veritas add data/corpus --workspace data
target/release/veritas serve &
uv run python -m demo.eval --out data/eval/run.jsonl
uv run python -m demo.eval --rejudge --out data/eval/run.jsonl      # re-grade stored answers after a grader change

scripts/get-sample.sh && target/release/veritas add data/testset/india-finance --workspace data/workspaces/india-finance
uv run python -m demo.check demo/india-finance.tsv --workspace data/workspaces/india-finance
```
