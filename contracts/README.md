# Contracts

This folder is the only coupling between Member A (Rust engine/runtime) and Member B (ingest/ledger/demo). Changes go through a `contracts/<topic>` PR, approved by both members, which bumps `schema_version` and updates the fixtures.

```mermaid
flowchart LR
    ING[ingest] -->|pages.jsonl| LED[ledger]
    ING -->|pages.jsonl| IDX[veritas index]
    LED -->|facts.jsonl| IDX
    LED -->|contradictions.jsonl| DEMO[demo]
    LED -->|summary.json| DEMO
    LED -->|claims.jsonl| VER[veritas verify] -->|verdicts.jsonl| LED
    RT[veritas serve] -->|answer.json + SSE| DEMO
```

| File | Schema | Producer → Consumer |
|---|---|---|
| `pages.jsonl` | [pages.schema.json](pages.schema.json) | ingest → ledger, engine |
| `facts.jsonl` | [facts.schema.json](facts.schema.json) | ledger → engine |
| `contradictions.jsonl` | [contradictions.schema.json](contradictions.schema.json) | ledger → demo |
| `summary.json` | [summary.schema.json](summary.schema.json) | ledger → demo |
| `answer.json`, SSE `done` event | [answer.schema.json](answer.schema.json) | runtime → demo |

## IDs

- `doc_id`: lowercase slug of the file name, `[a-z0-9-]+`, unique within the corpus (ingest appends `-2`, `-3` on collision).
- `page_id`: `"{doc_id}:p{page_no}"`, where `page_no` is 1-based and matches the PDF page index (not the printed page label).
- `fact_id`: `"{page_id}:f{n}"`, with `n` 1-based within the page.

## HTTP API (`veritas serve`, default port 7070)

| Method | Path | Body / result |
|---|---|---|
| `POST` | `/ask` | `{"question": str, "deadline_ms": int}` → `text/event-stream` |
| `GET` | `/page/{page_id}` | page record from `pages.jsonl` |
| `GET` | `/health` | `{"ok": true, "pages": int}` |

SSE event types, in order: `started`, `tool` (name, args, elapsed_ms), `hits` (page_ids), `claim` (claim object without verdict), `verdict` (claim index, verdict, score), `done` (full `answer.json`). `error` may appear at any point and is followed by `done`.

## Fixtures (`fixtures/`)

The first task for Member B is to add `fixtures/pages.jsonl` (20 pages from 3 documents) and the matching `fixtures/facts.jsonl`. Member A writes all engine and runtime tests against these files.

### Fixture canon

Tests in both halves assert on these exact strings. Do not change them without a `contracts/` PR.

| page_id | route | Must contain (verbatim) |
|---|---|---|
| `acme-ar-2023:p3` | digital | `Revenue from operations for FY2023 was ₹1,250 crore.` |
| `acme-ar-2023:p5` | digital | a table in `tables_md` containing the row `\| Net profit \| 210 \|` |
| `acme-ar-2023:p7` | digital | `The penalty shall apply unless the delay is caused by force majeure as defined in clause 4.2(b).` |
| `acme-ar-2024:p2` | digital | `Revenue from operations for FY2023 (restated) was ₹1,205 crore.` |
| `acme-ar-2024:p4` | digital | `Revenue from operations for FY2024 was ₹1,410 crore.` |
| `state-policy-2022:p2` | scanned | `Notwithstanding section 3, small enterprises with fewer than 50 employees are exempt.` |
| `state-policy-2022:p3` | digital | `Employers must pay the levy within 30 days of notice.` |

- Pages: `acme-ar-2023` p1–p8, `acme-ar-2024` p1–p8, `state-policy-2022` p1–p4. Pages not listed above contain plausible filler text of 150–400 words, and none of them mention revenue, penalties or levies.
- `fixtures/facts.jsonl` includes at least one fact for each row above. The two FY2023 revenue facts (`value_num` 12500000000 and 12050000000, `unit` INR, `period` FY2023, entity `Acme Ltd`, metric `revenue from operations`) form the planted contradiction.
- `fixtures/contradictions.jsonl` contains exactly that one contradiction (`value_mismatch`).
