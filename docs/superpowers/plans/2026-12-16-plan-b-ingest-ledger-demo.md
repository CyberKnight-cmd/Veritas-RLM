# Plan B: Ingest + Ledger + Demo (Member B) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn a 1,000+ page real corpus into `pages.jsonl`, a verified fact ledger, contradictions and summaries, then demo it against a chunk-and-summarise baseline.

**Architecture:** Offline Python pipeline: page router → Docling (OCR only on scanned pages) → `pages.jsonl` → per-page LLM fact extraction (llama-server, JSON schema) → quote check and normalisation → `facts.jsonl` → group-by contradictions → map-reduce summary verified by `veritas verify`. Streamlit demo over `veritas serve` and the ledger outputs.

**Tech Stack:** Python 3.12 (via `uv`; Docling may not support the system's 3.14 yet), docling, pypdfium2, openpyxl, httpx, jsonschema, rapidfuzz, fastembed (baseline only), streamlit, pytest, pytest-asyncio, respx, reportlab + Pillow (test PDFs).

**Spec:** `docs/SRS.md`, `docs/ARCHITECTURE.md`, `ingest/README.md`, `ledger/README.md`, `demo/README.md`, `contracts/README.md` (fixture canon, IDs, HTTP API), `contracts/*.schema.json`.

## Global Constraints

- Every output line validates against its `contracts/*.schema.json` before it is written.
- `doc_id` = lowercase slug of the file stem matching `[a-z0-9-]+`; on collision, append `-2`, `-3` and so on. `page_id = f"{doc_id}:p{page_no}"`, `page_no` 1-based (PDF index). `fact_id = f"{page_id}:f{n}"`.
- Router threshold: a page is `digital` if its text layer has ≥ 50 non-whitespace chars, otherwise `scanned`. Configurable.
- Docling: CUDA accelerator, `TableFormerMode.FAST`, `do_ocr=False` for digital pages and `True` for scanned pages. Group items by `item.prov[0].page_no`.
- llama-server at `http://127.0.0.1:8080/v1/chat/completions`, temperature 0, ≥ 4 concurrent requests, `response_format = {"type": "json_schema", ...}`. Stop llama-server while Docling runs (VRAM).
- Contradiction rule: same normalised `(entity, metric, period)`, same unit, with relative numeric difference > 0.5 %; or a differing normalised non-numeric `value`.
- Offline budgets: ingest ≤ 15 min, extraction ≤ 30 min, summary + verify ≤ 5 min for 1,000 pages.
- `veritas serve` on `http://127.0.0.1:7070`, SSE events `started, tool, hits, claim, verdict, done, error`.
- Never commit `data/`.

## Review Focus

1. **Encrypted, corrupt or zero-page PDFs.** The run logs the file and continues, and the other files are still written. Test: Task 3 `corrupt_pdf_is_skipped`.
2. **A PDF that mixes digital and scanned pages.** Each page is routed individually, so only the scanned pages are OCR'd. Test: Task 2 `mixed_pdf_routes_per_page`.
3. **An LLM quote with different whitespace or line breaks from the page.** It still passes the quote check after whitespace normalisation, while a genuinely invented quote is dropped. Test: Task 5 `quote_check_normalises_whitespace`.
4. **Indian and accounting number formats** (`1,25,000`, `(1,200)`, `₹1,250 crore`, `12.5%`). These normalise correctly to `value_num`. Test: Task 6 `normalises_indian_and_accounting_formats`.
5. **llama-server returns invalid JSON or times out on one page.** The page is retried once and then recorded as failed, the run continues, and `--resume` retries only the failed pages. Test: Task 5 `failed_page_is_retried_then_recorded`.

---

### Task 1: Python project + fixture canon

**Files:**
- Create: `pyproject.toml` (packages `ingest`, `ledger`, `demo`; Python `>=3.12,<3.13`), `ingest/__init__.py`, `ledger/__init__.py`, `demo/__init__.py`, `contracts/fixtures/pages.jsonl`, `contracts/fixtures/facts.jsonl`, `contracts/fixtures/contradictions.jsonl`, `contracts/validate.py`
- Test: `tests/test_fixtures.py`

**Interfaces:**
- Produces: `contracts/validate.py: validate_jsonl(path: Path, schema_name: str) -> int` (returns the line count; raises `ValueError` naming the line number), and `validate_obj(obj: dict, schema_name: str) -> None`. Every later task uses these. The fixture files follow the canon in `contracts/README.md` exactly.

**This blocks Member A. Merge it first, via a `contracts/fixtures` PR.**

- [ ] **Step 1: Run `uv init` / `uv add` for the stack above** (with `--dev` for the test tools). Run `uv run python -c "import docling"`. Expected: no error.
- [ ] **Step 2: Write failing tests:**
  - `fixtures_validate`: all three files validate.
  - `canon_rows_present`: each `page_id` in the canon table contains its verbatim string (tables in `tables_md`).
  - `page_counts`: 8 + 8 + 4 pages.
  - `one_planted_contradiction`: `contradictions.jsonl` has 1 line, `value_mismatch`.
- [ ] **Step 3: Run** `uv run pytest tests/test_fixtures.py`. Expected: FAIL.
- [ ] **Step 4: Write the fixtures by hand and implement `validate.py`.**
- [ ] **Step 5: Run.** Expected: PASS.
- [ ] **Step 6: Commit** `feat(contracts): fixture canon and validator`. Open the PR.

### Task 2: Corpus + page router

**Files:**
- Create: `demo/CORPUS.md`, `demo/fetch_corpus.sh`, `ingest/router.py`, `tests/conftest.py` (makes test PDFs: `make_digital_pdf(path, texts: list[str])` with reportlab, `make_scanned_pdf(path, n)` from Pillow images, `make_mixed_pdf(path)` = digital, scanned, digital)
- Test: `tests/test_router.py`

**Interfaces:**
- Produces: `ingest/router.py: route_pages(pdf: Path, min_chars: int = 50) -> list[Literal["digital","scanned"]]`, indexed by page_no − 1.

- [ ] **Step 1: Choose the corpus** per SRS §7 (≥ 1,000 pages, ≥ 50 genuinely scanned pages, table-heavy, ≥ 2 overlapping documents). Write the download URLs into `fetch_corpus.sh` (`wget -c` into `data/corpus/`) and the source, page count and scanned count into `CORPUS.md`. Start the download.
- [ ] **Step 2: Write failing tests:** `digital_pdf_routes_digital`, `scanned_pdf_routes_scanned`, `mixed_pdf_routes_per_page` (`== ["digital","scanned","digital"]`).
- [ ] **Step 3: Run** `uv run pytest tests/test_router.py`. Expected: FAIL.
- [ ] **Step 4: Implement** with `pypdfium2`: `page.get_textpage().get_text_range()`, stripped of whitespace, length compared against `min_chars`.
- [ ] **Step 5: Run.** Expected: PASS.
- [ ] **Step 6: Commit** `feat(ingest): corpus list and page router`.

### Task 3: Docling conversion → `pages.jsonl`

**Files:**
- Create: `ingest/convert.py`, `ingest/__main__.py`
- Test: `tests/test_convert.py`

**Interfaces:**
- Consumes: `route_pages` (Task 2), `validate_obj` (Task 1).
- Produces:
  - `convert_pdf(pdf: Path, doc_id: str, corpus_root: Path) -> list[dict]`: page records ordered by page_no. Digital and scanned page ranges go through two cached `DocumentConverter`s; items are grouped by `prov[0].page_no`; `TableItem`s go to `tables_md` via `export_to_markdown()` and everything else to `text`. `parse_ms` = wall time per page, the range time divided evenly
  - `assign_doc_ids(paths: list[Path]) -> dict[Path, str]`
  - CLI: `uv run python -m ingest --corpus data/corpus --out data/pages.jsonl [--workers 4] [--cache data/cache]`. Files run in a `ProcessPoolExecutor`. The cache is `data/cache/{sha256}.jsonl`, so a hit skips conversion. A file that raises is logged and skipped. Output is sorted by `(doc_id, page_no)` and every record is validated

- [ ] **Step 1: Write failing tests:**
  - `digital_pdf_text_extracted`: a 2-page PDF gives 2 records with the expected text.
  - `scanned_page_gets_ocr_text`: a scanned page rendered from the text "Levy due in 30 days" produces text containing "30 days".
  - `records_validate_and_ids_match`.
  - `doc_id_collision_suffix`: `a/Report.pdf` and `b/report.pdf` give `report` and `report-2`.
  - `cache_hit_skips_conversion`: on the second run, `convert_pdf` is not called (monkeypatch counter).
  - `corrupt_pdf_is_skipped`: a garbage-bytes `.pdf` alongside a good one gives the good one's pages and an exit code of 0.
- [ ] **Step 2: Run** `uv run pytest tests/test_convert.py`. Expected: FAIL.
- [ ] **Step 3: Implement `convert.py` and `__main__.py`.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Run on the real corpus** (llama-server stopped): `uv run python -m ingest --corpus data/corpus --out data/pages.jsonl`. Expected: ≥ 1,000 lines and ≤ 15 min. Log the digital/scanned counts and the mean `parse_ms` per route in `demo/CORPUS.md`.
- [ ] **Step 6: Commit** `feat(ingest): docling conversion to pages.jsonl`. Hand `data/pages.jsonl` to Member A (shared drive or copy; never commit it).

### Task 4: XLSX pages

**Files:**
- Create: `ingest/xlsx.py`
- Modify: `ingest/__main__.py` (route `*.xlsx` here)
- Test: `tests/test_xlsx.py`

**Interfaces:**
- Produces: `convert_xlsx(path: Path, doc_id: str, corpus_root: Path) -> list[dict]`: one page per sheet, `text` = `"Sheet: {name}"`, `tables_md` = [the sheet's used range as a Markdown table], `route` = `"digital"`.

- [ ] **Step 1: Write failing test** `two_sheets_two_pages` (an openpyxl-generated workbook; page 2 `tables_md[0]` contains `| Net profit | 210 |`).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement** with openpyxl, `values_only=True`.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(ingest): xlsx sheets as pages`.

### Task 5: Ledger extraction

**Files:**
- Create: `ledger/llm.py`, `ledger/extract.py`, `ledger/prompts.py`, `ledger/__main__.py`
- Test: `tests/test_extract.py`

**Interfaces:**
- Consumes: `pages.jsonl` records, `validate_obj`.
- Produces:
  - `ledger/llm.py: async def chat_json(client: httpx.AsyncClient, system: str, user: str, schema: dict, max_tokens: int = 1024) -> dict`: POST to `/v1/chat/completions` with `temperature: 0` and `response_format: {"type":"json_schema","json_schema":{"name":"out","schema":schema}}`, then `json.loads` the content. Raises on non-200 or invalid JSON
  - `ledger/extract.py: def quote_ok(quote: str, page: dict) -> bool`: collapse all whitespace runs to one space on both sides, then do a substring check against `text` and each `tables_md` entry
  - `async def extract_page(client, page: dict) -> list[dict]`: the schema asks for `facts: [{kind, entity, metric, value, unit, period, qualifier, qualifier_text, quote}]` (the facts schema without ids and `value_num`). Facts failing `quote_ok` are dropped; `fact_id`, `page_id` and `doc_id` are assigned; `value_num` comes from `normalise` (Task 6)
  - CLI: `uv run python -m ledger extract --pages data/pages.jsonl --out data/facts.jsonl [--concurrency 4] [--resume]`. An `asyncio.Semaphore(concurrency)` limits requests; the checkpoint is `data/facts.ckpt/{page_id}.json` (done) or `.failed`; each page gets 1 retry. At the end it prints pages, facts, the drop rate and wall time (LED-R8)
  - `prompts.EXTRACT_SYSTEM`, which must instruct the model to capture every number, date, obligation, exception (unless / except / notwithstanding / subject to) and definition, with `quote` copied verbatim (LED-R2)

- [ ] **Step 1: Write failing tests** (respx mocks llama-server):
  - `extracts_and_assigns_ids`: the fixture page `acme-ar-2023:p3` plus a mocked reply gives a fact with `fact_id == "acme-ar-2023:p3:f1"` that validates.
  - `invented_quote_dropped`.
  - `quote_check_normalises_whitespace`: a quote with `\n` where the page has a space passes.
  - `failed_page_is_retried_then_recorded`: two 500s give a `.failed` checkpoint, the other pages still complete, and `--resume` requests only that page.
  - `concurrency_is_bounded`: at most 4 requests are in flight (mock counter).
- [ ] **Step 2: Run** `uv run pytest tests/test_extract.py`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(ledger): per-page fact extraction`.

### Task 6: Value normalisation

**Files:**
- Create: `ledger/normalise.py`
- Test: `tests/test_normalise.py`

**Interfaces:**
- Produces: `normalise(value: str, unit: str | None) -> tuple[float | None, str | None]` returns `(value_num, unit)`; `norm_key(s: str) -> str` lowercases, collapses whitespace and strips punctuation.

- [ ] **Step 1: Write failing test** `normalises_indian_and_accounting_formats`, parametrised:

| input value, unit | expected |
|---|---|
| `"₹1,250 crore", None` | `(12500000000.0, "INR")` |
| `"1,25,000", "INR"` | `(125000.0, "INR")` |
| `"(1,200)", "USD"` | `(-1200.0, "USD")` |
| `"12.5%", None` | `(12.5, "%")` |
| `"3.4 million", "USD"` | `(3400000.0, "USD")` |
| `"2 lakh", "INR"` | `(200000.0, "INR")` |
| `"$1.2 billion", None` | `(1200000000.0, "USD")` |
| `"30 days", None` | `(30.0, "days")` |
| `"force majeure", None` | `(None, None)` |

- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Run extraction on the real corpus** (llama-server running): `uv run python -m ledger extract …`. Expected: ≤ 30 min, every line validates, and the drop rate is reported.
- [ ] **Step 6: Commit** `feat(ledger): value normalisation`.

### Task 7: Contradictions

**Files:**
- Create: `ledger/contradict.py`
- Modify: `ledger/__main__.py` (`contradict` subcommand)
- Test: `tests/test_contradict.py`

**Interfaces:**
- Produces:
  - `cluster_metrics(facts: list[dict], threshold: int = 90) -> dict[str, str]` maps each `norm_key(metric)` to a canonical name, using `rapidfuzz.fuzz.token_set_ratio ≥ threshold` within the same entity (LED-R8 / FR-LED-8)
  - `find_contradictions(facts: list[dict]) -> list[dict]`: group by `(norm_key(entity), canonical metric, norm_key(period))` and apply the Global Constraints rule. `conflict_type` is `date_mismatch` when `kind == "date"`, `exception_conflict` when the qualifiers differ, `rule_conflict` for obligations, and otherwise `value_mismatch`. Only facts from ≥ 2 different `page_id`s count
  - CLI: `uv run python -m ledger contradict --facts data/facts.jsonl --out data/contradictions.jsonl`

- [ ] **Step 1: Write failing tests:**
  - `fixture_has_one_contradiction`: the fixture facts give exactly 1 result, `value_mismatch`, citing the two FY2023 revenue facts.
  - `within_tolerance_not_flagged`: 100 vs 100.4 → no result.
  - `metric_names_cluster`: "revenue from operations" and "Revenue from Operations (net)" cluster together.
  - `same_page_not_flagged`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(ledger): contradiction detection`.

### Task 8: Summary + verification

**Files:**
- Create: `ledger/summary.py`
- Modify: `ledger/__main__.py` (`summarise` subcommand)
- Test: `tests/test_summary.py`

**Interfaces:**
- Consumes: `chat_json` (Task 5), facts, contradictions, the `veritas verify` CLI (Plan A Task 11: `--in claims.jsonl --out verdicts.jsonl`, one `{text, page_ids, verdict, score}` per line, in order).
- Produces:
  - `summarise_doc(client, doc_id: str, facts: list[dict]) -> dict` (a section): the LLM gets the facts as `[fact_id] kind | entity | metric | value | unit | period | qualifier` lines, ordered by page. Ask for bullets `{text, fact_ids}` that keep exact values and qualifiers (LED-R6). Docs with > 200 facts are batched by 200 and the batches merged. `page_ids` are derived from `fact_ids`. Bullets citing unknown `fact_id`s are dropped
  - `summarise_corpus(client, doc_sections: list[dict], contradictions: list[dict]) -> dict`: bullets cite the `fact_ids` of the underlying doc bullets, plus one bullet per contradiction
  - `verify_bullets(summary: dict, veritas_bin: str = "veritas") -> dict`: writes the claims, runs the subprocess, copies `verdict` and `score` back. If the binary is missing, every bullet is set to `unverified` and a warning is printed
  - CLI: `uv run python -m ledger summarise --facts … --contradictions … --out data/summary.json`, validated against `summary.schema.json`

- [ ] **Step 1: Write failing tests:**
  - `bullets_cite_known_facts_only` (respx; a reply with one unknown fact_id gives that bullet dropped).
  - `page_ids_derived_from_fact_ids`.
  - `contradiction_becomes_bullet`.
  - `missing_verifier_marks_unverified`.
  - `output_validates`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Run on the real corpus** once `veritas` is built. Expected: ≤ 5 min and ≥ 90 % of bullets `verified` (SRS §8.2). If it's lower, inspect the unverified bullets and tighten the prompt.
- [ ] **Step 6: Commit** `feat(ledger): verified map-reduce summary`.

### Task 9: Demo UI

**Files:**
- Create: `demo/app.py`, `demo/sse.py`, `demo/questions.txt`
- Test: `tests/test_sse.py`

**Interfaces:**
- Consumes: `veritas serve` (`POST /ask`, `GET /page/{page_id}`), `data/summary.json`, `data/contradictions.jsonl`, `data/facts.jsonl`, `data/eval_report.json` (Task 10).
- Produces:
  - `demo/sse.py: def iter_events(lines: Iterable[str]) -> Iterator[tuple[str, dict]]`: parses `event:` / `data:` blocks separated by blank lines
  - `demo/app.py` (`uv run streamlit run demo/app.py`) with five tabs per `demo/README.md`: Summary, Ask, Contradictions, Ours vs baseline, and a page viewer. In Ask, a background thread reads the SSE stream into a `queue.Queue`, and the main loop polls every 100 ms to update the countdown (`deadline_ms − elapsed`), the tool trace, the claims and their verdicts. On `done`, it shows `status`, `elapsed_ms` and a per-stage bar from `timings_ms` (DEMO-R1, R4). Unverified claims carry a visible "unverified" label (DEMO-R2). A citation opens the page viewer with the cited quote highlighted (DEMO-R3)
  - `demo/questions.txt`: ≥ 3 hard questions on the real corpus (numeric, exception, cross-document), one per line

- [ ] **Step 1: Write failing tests:** `parses_two_events`, `multiline_data_joined`, `ignores_comments` (`:` lines).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement `sse.py` and `app.py`.**
- [ ] **Step 4: Run the tests.** Expected: PASS. Then manually run the app against `veritas serve` on the fixtures and check all five tabs.
- [ ] **Step 5: Commit** `feat(demo): streamlit demo`.

### Task 10: Baseline + evaluation

**Files:**
- Create: `demo/eval/baseline.py`, `demo/eval/metrics.py`, `demo/eval/make_gold.py`, `demo/eval/__main__.py`
- Test: `tests/test_metrics.py`

**Interfaces:**
- Produces:
  - `baseline.py: run_baseline(pages: list[dict], query: str, k: int = 8) -> str`: chunk each page body into ~2,048-char (~512-token) chunks, embed with fastembed `BAAI/bge-base-en-v1.5`, retrieve the top-k for the query, then summarise with the same llama-server and `max_tokens: 1024`. The query is `"Summarise the key figures, dates, obligations and exceptions across all documents."`
  - `metrics.py: fact_recall(summary_text: str, gold: list[dict]) -> float`. A gold fact counts as present if its `value` appears (whitespace and comma-insensitive), or if its `value_num` appears formatted in any of the plain/comma/crore/million forms produced by `normalise`. Also `citation_precision(claims: list[dict]) -> float`, and `contradiction_recall(found: list[dict], known: list[dict]) -> float`
  - `make_gold.py`: samples 120 facts stratified by doc from `facts.jsonl` into `data/gold.jsonl`. A human then deletes the wrong ones, leaving ≥ 100 (FR-DEMO-5)
  - CLI: `uv run python -m demo.eval` writes `data/eval_report.json` `{ours: {fact_recall, citation_precision, contradiction_recall}, baseline: {fact_recall}, latency: {stage: {p50, p95}}}`. Latency comes from running `demo/questions.txt` through `/ask`

- [ ] **Step 1: Write failing tests:**
  - `recall_counts_value_variants`: gold `value_num` 12500000000 is found in the text "₹1,250 crore".
  - `recall_zero_on_empty`.
  - `citation_precision_ratio`: 3 verified out of 4 gives 0.75.
  - `contradiction_recall_matches_by_fact_ids`.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Run the full eval on the real corpus.** Expected: `ours.fact_recall > baseline.fact_recall`. Record the numbers in `demo/CORPUS.md`.
- [ ] **Step 6: Commit** `feat(demo): baseline and evaluation`.
