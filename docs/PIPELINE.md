# Adding documents: the pipeline in detail

What happens between "here are some PDFs" and "ask anything", step by step, with the files each step reads and
writes. The question side is in [QUERY.md](QUERY.md); the overview is in [ARCHITECTURE.md](ARCHITECTURE.md).

```mermaid
flowchart TB
    subgraph CORE["Core: until questions work (minutes)"]
        A[1. Copy PDFs into the workspace] --> B[2. Read every page<br/>text layer, or OCR for scans]
        B --> C[3. Table facts<br/>rule-based, every page]
        C --> D[4. Contradictions]
        D --> E[5. Search index<br/>BM25 + vectors + ledger]
    end
    E --> READY((questions work))
    subgraph BG["Background: while you use it (minutes to hours)"]
        F[6. First summary<br/>from table facts] --> G[7. Narrative facts<br/>LLM reads every page]
        G --> H[8. Ledger re-index<br/>vectors reused]
        H --> I[9. Full summary, verified]
    end
    E --> F
```

The same code runs from `veritas open`, `veritas add`, and the app's `a` key (`crates/cli/src/add.rs`). The core
half runs in the foreground with a progress line per stage; the background half runs in a thread of the app (or
continues in `veritas add`) while questions are answered.

## Design rules

- **Questions first.** Nothing slow sits between the PDFs and the first question. Everything that needs the LLM
  over every page is background work.
- **Never in the way.** Every pipeline process runs at low CPU priority (`nice 10`); background LLM work takes
  all model slots but two, so questions always get a free slot; background verification runs on the CPU so the
  GPU stays free for questions.
- **Never redo work.** Conversions are cached by file hash, narrative extraction logs every page it has read,
  and an unchanged set keeps its index. Re-running any step after a crash resumes it.
- **Never break a working workspace.** A new index is built beside the old one (`index.new/`) and swapped in by
  renaming; questions in flight finish on the old one. Windows will not rename a folder another program has open,
  so there `index` is a directory junction to the current build (`index.1`, `index.2`, …): the swap replaces the
  junction, and an older build is deleted once nothing has it open.

## 1. Copy

Sources may be files or folders (searched recursively), with quotes, escaped spaces, `~` or `file://` URLs.
Each PDF is copied into `<workspace>/corpus/`; a file already there with the same content is skipped, non-PDFs
are counted and ignored. Your originals are never modified.

## 2. Read every page: `python -m ingest`

`ingest/` turns each PDF into one record per page in `pages.jsonl` ([schema](../contracts/pages.schema.json)).

1. **Route each page** (`ingest/router.py`). pypdfium2 extracts the page's text layer. A page with at least
   50 non-space characters is **digital**: its text is used as is, which is fast (thousands of pages a minute)
   and exactly what the PDF says. A page with less is **scanned**.
2. **OCR the scanned pages** (`ingest/convert.py`): Docling with OCR, on the GPU when free, otherwise the CPU.
   A long scan is split into jobs of 16 pages (`--ocr-chunk`) spread over all cores, so one 300-page scan uses
   every worker instead of one. About 14 scanned pages a minute on an 8-core laptop CPU. If the GPU runs out of
   memory mid-run, conversion switches to the CPU for the rest of the run instead of failing.
3. **IDs.** `doc_id` is a slug of the file name (`Budget at a Glance.pdf` → `budget-at-a-glance`), made unique
   with `-2`, `-3`. `page_id` is `{doc_id}:p{n}` with `n` the 1-based PDF page index. Every citation uses these.
4. **Cache.** Each file's pages are stored under `data/cache-ocr/` by SHA-256 of the file, so re-adding a file,
   or the same file in another workspace, costs nothing.

A file that pdfium cannot open (not a PDF, truncated, encrypted) is reported and skipped.

Progress lines: `[k/n] name: N pages (S scanned)` and, during OCR, `ocr name: a/b scanned pages`.

## 3. Table facts: `python -m ledger tables`

`ledger/tables.py` reads every page in seconds, with no model. It finds tables of figures by their year
headers: a line with years (`2024 2023`, `2025-26 2026-27`) starts a table, and every following line that ends in
exactly as many numbers becomes one fact per (row, year column):

```json
{"fact_id": "3m-2018-10k:p60:f40", "page_id": "3m-2018-10k:p60", "kind": "number", "entity": "3M",
 "metric": "capital expenditure | Purchases of property, plant and equipment (PP&E) | cash flow statement",
 "value": "(1,577)", "value_num": -1577000000.0, "unit": "USD", "period": "FY2018",
 "quote": "Purchases of property, plant and equipment (PP&E) (1,577) (1,373) (1,420)"}
```

- The scale comes from the page ("in millions", "(thousands)"), parentheses mean negative, `—` means zero.
- Statement type (income, balance sheet, cash flow) is detected from the page heading; common line items get a
  canonical name ("net sales" and "total revenues" both become `revenue`) so they can be compared across
  companies and years.
- A label on one line with its numbers on the next is joined.

This covers financial statements exhaustively. Other layouts (bilingual budget tables, scientific tables without
year headers) give few or rough table facts; the narrative pass and page search cover them.

## 4. Contradictions: `python -m ledger contradictions`

Facts are grouped by (entity, canonical metric, period). Inside a group, two facts from **different documents**
whose values differ by more than 0.5 % are a contradiction. Guards against false alarms: generic labels
("other", "total") are skipped, and a gap above 25 % means two different rows that share a label, not a
disagreement. On FinanceBench the hits are mostly restatements (a later filing revising an earlier year).
Output: `contradictions.jsonl`, shown in the Conflicts screen and mentioned in summaries.

## 5. Search index: `veritas index`

`crates/engine` builds three structures in `index/`:

| Part | What | Used for |
|---|---|---|
| `tantivy/` | BM25 over every page | exact figures, names, rare terms |
| `vectors.usearch` | BGE-M3 embeddings (1024-d, f16, HNSW) of every page | paraphrase: "money spent on equipment" finds "capital expenditure" |
| `facts/` | the ledger: every fact indexed by entity, metric, period | ledger lookups, the Ledger screen, conflicts |
| `pages.bin` | page text store, memory-mapped | reading pages at question time without loading the corpus |

Embedding runs on the CPU while the LLM holds the GPU: about 1.3 pages a second, the longest core step for a
large set (13 minutes per 1,000 pages). The index records which embedder built it (`vectors.meta.json`) and a
digest of the pages (`pages.digest`); when only the ledger changed, the old vectors and page index are
hard-linked into the new index instead of re-embedded.

**Questions work from here.**

## 6. First summary

If the workspace has no summary yet, one is written from the table facts alone, so the Summary screen has
something within a minute or two. Step 9 replaces it.

## 7. Narrative facts: `python -m ledger extract`

The LLM reads every page that is not a financial statement or boilerplate (signatures, exhibit indexes,
certifications, near-empty pages) and extracts up to 4 facts: figures with their period, dates and deadlines,
obligations, guidance, and especially exceptions and conditions ("unless", "except", "notwithstanding",
"subject to"). Output is constrained by a JSON schema, and every fact must carry a verbatim quote:

- A fact whose quote is not found on its page is dropped (no invented facts in the ledger).
- A fact whose period was guessed from a table column the quote does not show is dropped.

Pages read are logged in `facts.llm.jsonl.seen`, so a restart continues where it stopped. Throughput is about 8
pages a minute on one slot while the app is in use (16 with two): a 1,000-page set takes one to two hours, in
the background.

## 8. Ledger re-index

Table and narrative facts are merged into `facts.jsonl` and contradictions are recomputed; only the ledger part
of the index is rebuilt (seconds), the page index and vectors are reused, and the new index is swapped in. The
app picks it up without restarting.

## 9. Full summary: `python -m ledger summarise`

1. **Per document**: the document's headline statement rows (own year) plus its narrative facts, conditions
   first, go to the LLM, which writes at most 6 bullets, each citing the fact IDs it used.
2. **Across documents**: the per-document bullets plus the contradictions go to the LLM for an overview of at
   most 8 bullets, each citing the bullets it used.
3. **Contradiction bullets** are marked as conflicts (⚠) and never marked verified.
4. **Every other bullet is checked** by `veritas verify` against the pages behind its facts: the same verifier as
   for answers (on the CPU, so it never slows a question). Bullets get `verified`/`unverified` and a score.

Output: `summary.json` ([schema](../contracts/summary.schema.json)). On the 1,816-page sample, 61 of 68 bullets
were verified.

## Files written

| File | Step | |
|---|---|---|
| `corpus/*.pdf` | 1 | copies of the sources |
| `pages.jsonl` | 2 | one record per page |
| `facts.tables.jsonl` | 3 | table facts |
| `contradictions.jsonl` | 4, 8 | |
| `index/` | 5, 8 | |
| `facts.llm.jsonl`, `.seen`, `.failed` | 7 | narrative facts, pages read, pages that failed |
| `facts.jsonl` | 3, 8 | the merged ledger |
| `summary.json` | 6, 9 | |

## Timings (RTX 4050 laptop, 6 GB; 8-core Ryzen)

| Set | Searchable | Ledger and summary done |
|---|---|---|
| 15-page paper (digital) | about 1 minute | 2 minutes |
| 81-page report (7 figure pages OCR'd) | 78 s | about 15 minutes |
| 1,816 pages, 336 scanned | 45 minutes (22 of them OCR, 23 embedding) | 2 h 11 min more |

## Running the steps by hand

The pipeline is the composition of these commands; each is idempotent:

```bash
uv run python -m ingest --corpus W/corpus --out W/pages.jsonl --cache data/cache-ocr
uv run python -m ledger tables --pages W/pages.jsonl --out W/facts.tables.jsonl
uv run python -m ledger contradictions --facts W/facts.jsonl --out W/contradictions.jsonl
target/release/veritas index --pages W/pages.jsonl --facts W/facts.jsonl --out W/index
uv run python -m ledger extract --pages W/pages.jsonl --out W/facts.llm.jsonl --workers 1
uv run python -m ledger summarise --facts W/facts.jsonl --contradictions W/contradictions.jsonl \
    --pages W/pages.jsonl --out W/summary.json --index W/index
```
