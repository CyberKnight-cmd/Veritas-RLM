# Development

How the code is laid out, how to test it, and how to measure a change. Contribution rules (branches, PRs,
contracts) are in [CONTRIBUTING.md](../CONTRIBUTING.md).

## Layout

```
crates/
  engine/     page store, BM25 (Tantivy), vectors (USearch + fastembed), RRF fusion, ledger index. No network, no LLM.
  runtime/    the question pipeline: deadline, llama-server client, synthesis, verifier (ONNX Runtime). Owns every clock.
  cli/        the `veritas` binary: commands, terminal app (tui/), add pipeline (add.rs), HTTP API (serve.rs), config.
ingest/       Python: PDF -> pages.jsonl (page router, Docling OCR, cache)
ledger/       Python: table facts, narrative facts, contradictions, summaries
contracts/    JSON schemas between the halves, plus the fixture corpus every test uses
demo/         benchmark corpus, evaluation, question sets, a minimal web view of the API
scripts/      setup.sh, get-sample.sh
tools/        export_minicheck.sh (verifier -> ONNX)
tests/        Python tests
```

Rust runs everything a user waits on (search, the question pipeline, the app); Python runs the offline steps
whose libraries have no Rust equivalent (Docling, PyTorch). They meet only through the files in `contracts/`
and the `veritas` binary, which the pipeline calls.

| Crate / module | Key types and functions |
|---|---|
| `engine::Engine` | `build_with`, `open`, `hybrid_search`, `bm25_search`, `dense_search`, `ledger_search`, `ledger_browse`, `ledger_conflicts`, `store`, `stats` |
| `engine::dense` | `Embedder` (fastembed, model recorded per index), `Dense` (USearch, memory-mapped) |
| `engine::facts::FactsIndex` | entity-aware ledger search, word browse, conflict pairs |
| `runtime::ask::ask` | one question end to end; `RuntimeCfg` |
| `runtime::synth::synthesize` | streamed claim writing, inline arithmetic, citation resolution |
| `runtime::verify::Verifier` | MiniCheck scoring, GPU→CPU fallback, `figures_on_page` |
| `runtime::deadline` | `Budget`, `within` |
| `cli::add` | `run` (core half), `enrich` (background half), path parsing, progress notes |
| `cli::tui` | `App` (state, messages), `ui` (drawing) |

## Tests

```bash
cargo test --workspace                 # fast tests, no models needed (~1 min)
cargo test --workspace -- --ignored    # model-backed: BGE-M3, MiniCheck (needs models/ from setup.sh)
uv run pytest                          # Python
```

Tests run against `contracts/fixtures/` (20 pages from 3 documents with a planted contradiction, an exception
clause and a scanned page), so they need no corpus. The model-backed suite includes verifier calibration (prints
the score distribution of labelled claims) and latency checks; run it on a free GPU, since its timing tests
assume one.

Every bug fix comes with a test that failed before the fix. Recent examples: `a_bare_page_number_resolves_to_
the_one_document_that_has_it`, `a_figure_from_another_years_column_does_not_count`,
`direct_reading_takes_every_planned_page_up_to_the_setting`, `tests/test_eval_grader.py`.

## Measuring a change

A change to retrieval, prompts or verification is kept only if it moves the benchmark.

```bash
demo/fetch_corpus.sh                                         # FinanceBench: 84 filings, 12,013 pages, into data/
target/release/veritas add data/corpus --workspace data      # build the workspace (once; hours for the ledger)
target/release/veritas serve &                               # the eval talks to the API
uv run python -m demo.eval --stride 3 --out data/eval/mine.jsonl   # 50-question sample, ~15 min
uv run python -m demo.failures --pass mine --results data/eval/mine.jsonl   # buckets the misses, adds to the Eval tab
uv run python -m demo.compare data/eval/v9.jsonl data/eval/mine.jsonl       # question-by-question diff
```

- `--stride 3` is a fixed, company-balanced 50-question sample; run-to-run noise is about ±2-3 questions, so
  smaller differences are not evidence.
- The grader: a numeric shortcut accepts an answer only when its figures and the gold answer's are the same set
  (scale words included); everything else goes to an LLM judge with a strict rubric. `--rejudge` re-scores stored
  answers after a grader change.
- `demo/retrieval.py` measures recall@k of the gold page per retriever, with no LLM: use it for search changes.
- For a new document set, write questions with checked answers into a TSV (question, answer regex, document)
  and run `uv run python -m demo.check <file.tsv> --workspace <dir>` (example: `demo/india-finance.tsv`).

## Changing a model

See [MODELS.md](MODELS.md). The verifier's threshold must be recalibrated with the model-backed suite if the
verifier changes; the embedder is recorded per index, so a new one needs a re-index.

## Debugging a wrong answer

```bash
target/release/veritas ask "question" --workspace W --json
```

The `trace` shows how many ledger rows and search hits there were; `claims[].page_ids` and `score` show what was
cited and how well it was supported. `GET /search?q=…&mode=bm25|dense|hybrid|ledger` on `veritas serve` shows
each retriever's pages separately. The usual causes, in order: the right page was found but misread (a model
limit); the page was never found (a search problem: check each retriever); the ledger had no row (the question
names no known entity, or the background pass has not reached that page).
