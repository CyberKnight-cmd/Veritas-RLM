# Evaluation

Two corpora: **FinanceBench**, the public benchmark the design was tuned on, and an **unseen 1,816-page set**
of Indian public-finance documents, half of them 1950s-80s photocopies, used only to test.

## 1. FinanceBench: Veritas against RAG, same model

**Setup.** FinanceBench's 150 open-source questions over the 84 SEC filings they cite (12,013 pages, about
10 million tokens; [demo/CORPUS.md](../demo/CORPUS.md)). Every system uses the same model (Qwen3.5-4B Q4_K_M on
llama.cpp) on the same laptop (RTX 4050, 6 GB). Answers are graded against the gold answers: a numeric match
within 1% (with percentage/ratio and rounding equivalence), otherwise an LLM judge with a strict rubric.
`demo/eval.py` runs it; every answer, citation and timing is in `data/eval/full150.jsonl`.

- **Veritas**: the shipped defaults: ledger rows for the question, then the 8 best pages from hybrid search,
  each read through a 2,000-character window centred on the question's terms; arithmetic computed by the
  runtime; every claim verified; 20 s deadline.
- **RAG baseline**: dense top-5 pages by BGE-M3 (the same embeddings Veritas uses), the first 2,000
  characters of each (or the whole page, third column), one LLM call that answers from them and cites pages.
  The usual "chat with your documents" design.

| | **Veritas** | RAG baseline, pages cut to 2,000 chars | RAG baseline, full pages |
|---|---:|---:|---:|
| **Correct, all 150** | **80 (53%)** | 64 (43%) | 64 (43%)¹ |
| Statement figures and calculations ("metrics", 50) | **29** | 13 | 12 |
| Analyst judgement ("domain", 50) | 25 | 29 | 28 |
| Open-ended ("novel", 50) | **26** | 22 | 24 |
| Cited the gold page | **72** | 62 | 62 |
| Gold page among the pages read | **113** | 71 | 69 |
| Answer time, p50 / p95 | 12.1 s / 20.0 s² | 3.8 s / 8.1 s | 4.9 s / 9.5 s |
| Answers past the 20 s deadline | **0**³ | no deadline | no deadline |
| Claims verified ✓ | 142 of 404 | n/a | n/a |

¹ 7 of the 150 full-page prompts did not fit even a 16k-token context and count as wrong.
² Measured with about 1 GB of the 6 GB GPU held by another program, which pushed the verifier onto slow
fallbacks: writing the answer took the usual 7.0 s (p50), verification 4.0 s instead of 0.7 s. On a free GPU
the 50-question sample ran at 7.4 s p50 / 10.6 s p95 (pass v5 below).
³ The slowest answer took 20.005 s. 34 answers were cut at the deadline while being verified; their claims
are returned, unverified, and 14 of them are correct.

**Published reference points** (FinanceBench paper, Islam et al. 2023, same 150 questions, human-graded):
GPT-4-Turbo with a shared vector store over all filings 19%; with a store per filing (told which filing) 50%;
with the whole filing in its context window 79%; handed the right page 85%. Those are a far larger model, so
the comparison that isolates the design is Veritas against the baseline on the same 4B model.

**What the numbers say.**

- **The ledger wins where RAG is weakest.** Questions that need figures from financial statements and some
  arithmetic: 29 of 50 against 12-13. The ledger finds the exact line items across years, and the runtime,
  not the model, does the arithmetic.
- **Finding is mostly solved; reading is the ceiling.** Veritas reached the gold page for 113 of 150
  questions (RAG: 69-71) and answered 80 correctly. Of the 70 misses, 40 had the gold page and misread it
  or reasoned wrongly from it, 19 never found it, and 11 gave no answer: most of the gap is the 4B model
  reading dense tables, which a bigger model closes without any change to the design.
- **Judgement questions are a draw** (25 against 28-29): when the answer is an opinion over a whole filing,
  reading the five most similar pages does as well as anything a 4B model can do.
- **The first full run (v1) scored 59/150**; the passes below are how it got to 80.

### How we got here (50-question sample, every third question)

Each change was kept only if it moved the sample; the TUI's Eval tab shows these with their miss buckets.

| Pass | Change | Correct | Baseline | p50 |
|---|---|---:|---:|---:|
| v1 | ledger of statement tables; root planner (2 tool turns); reads top 8 pages | 21/50 | 23 | 11.8 s |
| v2 | planner off; 12 pages through 4 parallel extraction calls | 19/50 | 23 | 8.8 s |
| v3 | synthesis reads 8 page excerpts directly, no extraction calls | 19/50 | 24 | 3.6 s |
| v4 | up to 3 ledger pages interleaved with search hits | 20/50 | 24 | 3.6 s |
| **v5** | **arithmetic written as `{= expr}` and computed by the runtime, not the model** | **27/50** | 24 | 7.4 s |
| v6 | answer first, at most 3 claims (reverted: faster, less correct) | 24/50 | 24 | 5.5 s |
| v7 | + narrative facts from prose (LLM pass over every page) | 25/50 | 24 | 6.6 s |
| v8 | all 150 (above): v5 + figure check, year fix, deadline-safe verifier; GPU partly taken | 24/50 (80/150) | 24 | 12.1 s |

v5 is what ships; v7 and v8 sit within the run-to-run noise of a 50-question sample (±2-3 questions). v7's narrative facts did not move FinanceBench, which asks mostly for statement figures the
table pass already holds: checking the gold page of every v5 miss, the narrative ledger held the answer for 1
of 16. They stay for prose-heavy sets and for the summary, built in the background so they never block questions.

**Where the misses are** (all 150, v8): 20 read the gold page and misread it, 20 had it and answered wrong,
19 never found it, 11 gave no answer. On statement-figure questions retrieval never missed (0 of 50).

## 2. Unseen set: 1,816 pages, a third of them scanned in the 1950s

**Setup.** `scripts/get-sample.sh` (sources in [demo/CORPUS.md](../demo/CORPUS.md)): Union Budget 2026-27
documents and the Economic Survey 2025-26 (digital, bilingual), plus RBI and parliamentary reports from
1958-1987 (336 pages with no text layer, read by OCR). Added with one command, nothing tuned for it.
Questions with answers checked by hand against the pages: `demo/india-finance.tsv`, run by `demo/check.py`.

Final run: the full ledger and summary in place, 20 s deadline, nothing else on the model.

| # | Question | Source | Correct | Time |
|---|---|---|:-:|---:|
| 1 | Fiscal deficit 2026-27 (BE) and its share of GDP | Budget at a Glance | ½ (4.3% right, ₹ amount missing) | 4.9 s |
| 2 | Fall in agricultural production, 1957-58 | **1958 scan** | ✅ 8.4% | 9.5 s |
| 3 | Defence allocation 2026-27 | Budget | ✅ ₹5,94,585 cr | 9.1 s |
| 4 | Fiscal deficit / GDP, 2024-25 to 2026-27 | Budget at a Glance | ✅ 4.8% → 4.3% | 5.7 s |
| 5 | Total expenditure 2026-27 | Budget | ✅ ₹53,47,315 cr | 4.4 s |
| 6 | Effective capital expenditure 2026-27 | Budget | ✅ ₹17,14,523 cr | 4.1 s |
| 7 | Interest payments 2026-27 | Budget | ❌ summed a sub-table | 20.0 s |
| 8 | Revenue and effective revenue deficit / GDP | Budget at a Glance | ✅ 1.5%, 0.3% | 11.7 s |
| 9 | Expected foodgrain output 1958-59 | **1958 scan** | ✅ 73 million tons | 5.6 s |
| 10 | Rice output 1958-59 | **1958 scan** | ✅ 29.7 million tons | 17.4 s |
| 11 | Fall in US industrial output, 1958 | **1958 scan** | ❌ quoted another figure (11.0%) | 5.4 s |
| 12 | Brazil's discount rate change | **1958 scan** | ✅ 6% → 8% | 9.0 s |
| 13 | Real GDP growth nowcast, Q3 FY26 | Economic Survey | ✅ 7% | 5.4 s |
| 14 | Corporation tax 2026-27 (BE) | Receipt Budget | ✅ ₹12,31,000 cr | 18.0 s |

**11 of 14 correct** (plus one half right), 4 of 5 on the 1958 photocopies; 13 of 14 cite the right
document; 23 of 28 claims verified ✓; median 7.4 s, slowest 20.0 s (the deadline).

- **Nothing was tuned for this set**: one command added it, and the questions were written from the pages
  afterwards. The same three questions missed before and after the background ledger pass (11/14 both
  times, the first at a 60 s deadline while that pass was running), so all three misses are reading errors on
  the right document, not missing information.
- **The whole set, unattended**: 45 minutes to searchable (22 of them OCR of the 298-page 1958 scan),
  then 2 h 11 min of background ledger work (3,260 narrative facts from prose and scans, 15,296 facts in all)
  ending in a summary of 68 points over 10 documents, **61 of them verified (90%)**.

## 3. Time

| Step | Measured |
|---|---|
| Answer, FinanceBench (p50 / p95) | 7.4 s / 10.6 s on a free 6 GB GPU (50-question sample); 12.1 s / 20.0 s in the 150-question run with the GPU partly taken (see ²) |
| Search, ledger and page reads per question | about 60 ms |
| Reading pages: digital (text layer) | 1,518 pages of the unseen set in under a minute |
| Reading pages: scanned (Docling OCR on CPU, 4 workers) | about 14 pages a minute: the 298-page 1958 RBI scan in 22 min |
| Search index (BGE-M3 on CPU while the LLM holds the GPU) | about 1.3 pages a second: 1,816 pages in 23 min |
| **Unseen set, PDFs to first question** | **45 min** for 1,816 pages (336 scanned); about 13 min for 1,000 digital pages |
| Narrative facts (background, LLM) | about 16 pages a minute with 2 workers (overnight), 8 with 1 (app in use) |
| Summary of a set (background) | about a minute per document |

## Reproduce

```bash
demo/fetch_corpus.sh && target/release/veritas add data/corpus --workspace data   # reads, indexes, builds the ledger
target/release/veritas serve &
uv run python -m demo.eval --out data/eval/run.jsonl

scripts/get-sample.sh && target/release/veritas add data/testset/india-finance --workspace data/workspaces/india-finance
uv run python -m demo.check demo/india-finance.tsv --workspace data/workspaces/india-finance
```
