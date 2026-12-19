# demo/: corpora, evaluation, example questions

The demo itself is the terminal app (`veritas open` / `veritas tui`, see the main README). This folder holds
what proves it works: the benchmark corpus, the evaluation against a RAG baseline, and question sets.

| File | What it does |
|---|---|
| `fetch_corpus.sh` | Downloads FinanceBench and its 84 SEC filings (12,013 pages) into `data/corpus/` ([CORPUS.md](CORPUS.md)) |
| `eval.py` | FinanceBench's 150 open questions through `veritas serve` and through a dense top-k RAG baseline on the same LLM; an LLM judge grades both against the gold answers. `--stride 3` gives the fixed 50-question sample used for A/B passes |
| `failures.py` | Sorts a pass's misses into buckets (retrieval miss, read miss, wrong with the gold page, no answer) and keeps the pass history the TUI's Eval tab shows |
| `compare.py` | Question-by-question diff of two passes |
| `chart.py` | Draws the README's results chart (`docs/assets/results.svg`) from a stored run |
| `retrieval.py` | Recall@k of the gold page per retriever (BM25, dense, hybrid, ledger), no LLM |
| `check.py` + `india-finance.tsv` | End-to-end check on any workspace: real `veritas ask` calls graded against expected answers and cited documents |
| `stress/` | Stress test on varied PDFs (scans, slides, charts, contracts, French, short-document folders, broken files, 600 pages) with known answers ([README](stress/README.md)) |
| `questions.txt` | Example questions for the FinanceBench workspace (↑ in the Ask box) |
| `demo_subset.py` | A narrative-heavy page subset for quick ledger experiments |
| `web/` | A minimal browser view of the HTTP API (`veritas serve`), kept for API testing |

```bash
demo/fetch_corpus.sh                                    # FinanceBench corpus
target/release/veritas serve &                          # the API the eval talks to
uv run python -m demo.eval --out data/eval/run.jsonl    # ~70 min for 150 questions (both systems) on a 6 GB laptop GPU
uv run python -m demo.failures --pass mypass --results data/eval/run.jsonl

scripts/get-sample.sh && target/release/veritas add data/testset/india-finance --workspace data/workspaces/india-finance
uv run python -m demo.check demo/india-finance.tsv --workspace data/workspaces/india-finance
```

Results and how to read them: [docs/EVAL.md](../docs/EVAL.md).
