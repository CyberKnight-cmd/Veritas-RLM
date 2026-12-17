# ledger/ (Member B)

`pages.jsonl` → `facts.jsonl`, `contradictions.jsonl`, `summary.json`. This is what makes the summary **complete**: every page is read once, and nothing depends on retrieval.
SRS: FR-LED-1…8, latency §5.2.

Two passes write the same `facts` schema:

| Pass | Pages | How | Measured |
|---|---|---|---|
| **Statement ledger** (`python -m ledger tables`) | every page | rule-based: each statement row × each year column becomes a fact; canonical metric names (capex = "Purchases of PP&E"); the primary statement it came from (cash flow / balance sheet / income …) from the page header | 95,152 facts from 12,013 pages in ~27 s |
| **Narrative ledger** (`python -m ledger extract`) | pages that are not primary statements | LLM per page, JSON schema, verbatim-quote check; fact_ids `f1001+` | see `docs/EVAL.md` |
| **Contradictions** (`python -m ledger contradictions`) | all facts | group by (entity, metric, period, unit) across filings; primary statements only; > 0.5 % apart, same sign, ≤ 25 % apart (bigger gaps are different rows sharing a label) | 33 on the FinanceBench corpus in 0.5 s, mostly restatements |

`veritas index --facts data/facts.jsonl --out data/index --facts-only` loads the facts (and a `contradictions.jsonl` next to them) without re-embedding.

```mermaid
flowchart TB
    P[(pages.jsonl)] --> TB[statement rows<br/>rule-based, every page] --> F
    P --> EX[extract per narrative page<br/>llama-server, json_schema,<br/>≥ 4 concurrent, temp 0]
    EX --> QC{quote is an exact<br/>substring of the page?}
    QC -->|no| DROP[drop + count]
    QC -->|yes| N[normalise<br/>value_num, unit, period]
    N --> F[(facts.jsonl)]
    F --> CL[cluster metric names] --> G[group by entity, metric, period] --> CT[(contradictions.jsonl)]
    F --> MAP[per-document summary<br/>from that doc's facts] --> RED[corpus summary<br/>from doc summaries + contradictions]
    RED --> VER[veritas verify] --> SJ[(summary.json)]
```

## Requirements

| ID | Requirement |
|---|---|
| LED-R1 | One extraction call per page. The prompt includes the page text and its tables. Output is constrained by the `facts` JSON schema (llama-server `response_format: json_schema`) |
| LED-R2 | Extraction must capture every number, date, obligation, exception (unless / except / notwithstanding / subject to) and definition on the page |
| LED-R3 | Quote check: drop any fact whose `quote` is not an exact substring of `text` or of one `tables_md` entry (after whitespace normalisation) |
| LED-R4 | `value_num` normalisation handles lakh/crore/million/billion, %, parentheses as negatives, and currency symbols |
| LED-R5 | Contradiction: same normalised key, with relative numeric difference > 0.5 % (same unit) or a differing non-numeric value |
| LED-R6 | Summary bullets keep exact numbers, dates and qualifiers from the facts and cite `fact_ids`; `page_ids` are derived from them |
| LED-R7 | Resumable: a checkpoint per page, so a crash does not restart the full run |
| LED-R8 | Report the number of facts per page, the quote-check drop rate, and wall-clock time |

## Latency budget (offline, laptop, Qwen3.5-4B Q4_K_M, 4 slots)

| Stage | Budget |
|---|---|
| Extraction, 1,000 pages | ≤ 30 min (estimate: ~600 tokens in / ~200 out per page) |
| Contradiction grouping | ≤ 5 s |
| Summary + verify | ≤ 5 min |

## Language

Python or Rust, your choice. The interface is files plus llama-server HTTP. Use the same llama-server instance as the runtime (`--port 8080`).
