# demo/stress/: stress test on varied PDFs

A suite of PDFs that differ in length, layout and how their content is stored, each with questions whose answers
are known. It is for finding where Veritas breaks: unlike `demo/eval.py` (FinanceBench) it covers scans, slides,
charts, contracts, non-English text, folders of short documents and broken files.

| File | What it does |
|---|---|
| `build.py` | Writes the suite to `data/stress/suite/<case>/` plus `questions.json` (what each answer must contain, and the page and document it must cite). Synthetic PDFs are generated; real ones are copied from `data/corpus` (`demo/fetch_corpus.sh`) and `data/testset/india-finance` (`scripts/get-sample.sh`) or downloaded (BERT, Form W-9, IPCC AR6 SYR). A missing source skips its case |
| `run.py` | `veritas add` per case into `data/workspaces/stress-<case>`, every question through `veritas ask --json`, then 1/2/4/8 simultaneous questions against `veritas serve`. Resumable; progress in `data/stress/out/progress.log` |
| `concurrency.py` | The simultaneous-questions test on its own, against any running `veritas serve` |
| `analyze.py` | Per-case table and every miss with its answer |
| `results/` | The published run: `results.jsonl` and its analysis (`analyze.py demo/stress/results/results.jsonl`) |

```bash
uv run python -m demo.stress.build          # ~1 min; downloads ~6 MB
uv run python -u -m demo.stress.run         # ~2-3 h on an 8 GB laptop GPU, most of it the 298-page scan and the 600-page document
uv run python -m demo.stress.analyze
```

## Cases

| Case | Pages | What it tests |
|---|---:|---|
| `short` | 1 | One-page memo; includes an off-topic question that should be declined |
| `long` | 600 | Generated minutes with five one-sentence facts at pages 7, 150, 301, 450 and 598 |
| `scanned` | 3 | No text layer: skewed, noisy, blurred scans (OCR path) |
| `charts` | 3 | Values only inside bar-chart images, on a captioned page and on an image-only page |
| `tables` | 2 | An income statement, with arithmetic questions (change, margin) |
| `mixed` | 4 | Prose, a scanned letter, a chart and a staffing page in one file |
| `slides` | 5 | A landscape deck with a few words per slide and one chart |
| `contract` | 2 | Clauses with *unless*, *except* and *notwithstanding* |
| `french` | 2 | A French report, asked in English and in French |
| `letters` | 6 | Five short documents in one folder (invoice, offer letter, scanned receipt, memo, notice): every one has a page 1 |
| `form-w9` | 6 | IRS Form W-9: a real form with fields and instructions |
| `paper-bert` | 16 | A two-column research paper (arXiv 1810.04805) |
| `report-ipcc` | 81 | IPCC AR6 synthesis report: prose, figures, 7 pages without a text layer |
| `earnings-ulta`, `10k-amd` | 9, 121 | FinanceBench filings with their gold questions |
| `scan-rbi-1958` | 298 | A 1958 RBI report, every page a photocopy, with the hand-checked questions from `demo/india-finance.tsv` |
| `edge-*`, `non-pdf` | | Encrypted, truncated and fake PDFs; a blank page; rotated and upside-down pages; .txt/.md/.html/.png/.docx/.xlsx next to a PDF |

Grading is a substring check on the answer (digit-group commas ignored), so read the misses: a correct answer
worded differently can count as a miss, and an answer that mentions the expected figure in passing can count as
correct.

## Results (2026-12-19/20, Qwen3.5-4B Q4_K_M, RTX 4060 8 GB, Windows 11)

The run's data is in [`results/`](results/): `results.jsonl` has one row per step (`add`, `summary`, `ask` with
the answer, citations, verified count and timing, `concurrency`), and `analysis.txt` is `demo.stress.analyze` run on
it. Workspaces there are named `s2-<case>` (the runner's earlier name); the `long` rows are from its re-run on
2026-12-20.

**60 of 73 graded questions correct; no answer over the 20 s deadline** (median 1.2 s, slowest 8.2 s). By hand,
one more is right (W-9: "Rev. 3-2024"; the expected list now accepts it) and one counted correct is weak (AMD
segments: right numbers, no conclusion stated).

| Case | Pages (OCR) | Searchable | Enrichment | Facts | Summary ✓ | Correct | Notes |
|---|---:|---:|---:|---:|---:|---:|---|
| short | 1 (0) | 3 s | 22 s | 4 | 1/2 | 4/4 | off-topic question declined |
| scanned | 3 (3) | 3 s | 9 s | 0 | – | 4/4 | OCR text exact despite skew and noise |
| tables | 2 (0) | 4 s | 45 s | 18 | 0/6 | 4/4 | change and margin computed by the program |
| mixed | 4 (1) | 4 s | 31 s | 7 | 1/3 | 3/4 | miss: value inside a chart |
| charts | 3 (1) | 4 s | 10 s | 0 | – | 0/2 | one invented number (4200 for 5120), unverified |
| slides | 5 (5) | 17 s | 9 s | 0 | – | 3/4 | every slide sent to OCR; miss: chart value |
| contract | 2 (0) | 4 s | 23 s | 4 | 0/1 | 6/6 | conditions and exceptions all right |
| french | 2 (0) | 4 s | 25 s | 4 | 2/4 | 4/4 | asked in English and French |
| letters | 6 (1) | 4 s | 26 s | 4 | 3/4 | 6/6 | right document cited every time |
| form-w9 | 6 (0) | 4 s | 89 s | 17 | 6/6 | 0/2 | 1 right by hand; backup-withholding rate not found |
| paper-bert | 16 (0) | 5 s | 124 s | 26 | 6/6 | 5/5 | two-column layout fine |
| earnings-ulta | 9 (0) | 5 s | 97 s | 205 | 0/6 | 2/4 | had the buyback figures, did not compute the share |
| report-ipcc | 81 (7) | 21 s | 396 s | 156 | 6/6 | 4/4 | |
| 10k-amd | 121 (0) | 10 s | 486 s | 667 | 6/6 | 6/7 | quick ratio: no answer |
| scan-rbi-1958 | 298 (298) | 64 min OCR | 224 s* | 519 | 1/6 | 4/5 | wrong country's figure, verified (below) |
| long | 600 (0) | 17 s | 55 min | 1,757 | 3/6 | 3/5 | re-run 2026-12-20 on its own; pages 450 and 598 not reached (below) |
| edge-rotated | 2 (1) | 4 s | 10 s | 0 | – | 2/2 | was 0/2 before the citation fix |
| edge-encrypted, edge-corrupt | 0 | – | – | – | – | – | stop with "could not read any PDF: …" |
| edge-blank, non-pdf | 1, 1 | 3 s | 9 s | 0 | – | – | 6 non-PDF files ignored; their content unanswerable |

<sub>*resumed after an interruption; cold OCR of the 298 pages took 64 min with the model server loaded.</sub>

**Concurrency** (`veritas serve`, 2 model slots, 20 s deadline, AMD 10-K): 1 question 2.0 s; 2 at once 8.2 s;
4 at once 17.8 s slowest; 8 at once 18.6 s slowest, 4 of them `deadline_cut` (returned on time with what was
written). None over the deadline.

### What it found

Fixed (branch `fix/stress-test-findings`):

- **Correct answers vanished in folders of short documents.** The model often cites `p1` instead of `doc:p1`; when
  more than one document read for the question had a page 1, the claim was dropped and the answer came back empty
  (rotated/upside-down pair: 0/2). Now the page goes to the document whose text holds the claim: 2/2, and `letters`
  6/6 with the right document cited each time.
- **`veritas add` reported an empty set as ready** when every file was unreadable (encrypted, damaged, not a PDF),
  then built an empty index and ran enrichment over nothing. It now stops with an error naming the files.
- **On Windows, a script reading `veritas` output hung forever** whenever veritas had to start `llama-server`
  itself: the server inherited the script's pipe and kept it open (this suite, `demo/check.py`, `demo/eval.py`).

Open (each needs a design change and a re-run of the evaluation, not a one-line fix):

- **Hybrid search can bury a unique exact match.** In the 600-page document BM25 ranks the needle page first for
  both missed questions (p450, p598), but the hybrid ranking, dense weighted 3:1 over BM25 (tuned on 10-Ks,
  `crates/engine/src/engine.rs`), leaves it out of the top 20: 600 near-identical pages give dense search nothing
  to go on. The model then says it has no such fact, and the uncited claim is dropped, so the answer has no claims.
  Keeping BM25's top hit in the reading list would recover these; it needs a FinanceBench re-run.
- **The ledger held both missed answers, and the question never reached them.** Both facts were extracted ("Contract
  VX-2291 with Meridian Freight was terminated for repeated late deliveries", p450; the Osaka hub's staff, p598),
  but the ledger lookup (`FactsIndex::search`, `crates/engine/src/facts.rs`) returns nothing unless the question
  names a known entity, a company in FinanceBench. Outside filings the entity is the document's file name, which no
  one types, so for most documents questions skip the ledger and rely on page search alone.
- All 4 answers without claims were the model saying the facts do not contain the answer, with no citation, which
  is dropped by design. The TUI and the web page then say "No supported answer found"; plain `veritas ask` printed
  only the status line (fixed on this branch).

- **Figures and charts are not read.** A chart on a page with a caption is never looked at (the page has a text
  layer); on an image-only page Docling OCR keeps the title and drops the labels and values. Asked about them, the
  4B model once invented a number (marked unverified).
- **Sparse pages get no ledger facts and no summary.** `ledger/extract.py` skips pages under 200 characters, so the
  slide deck, the short scans and the chart pages have empty summaries. Questions still work through search.
  Slides with under 50 characters per page are also sent to OCR although they have a text layer.
- **The narrative ledger misses key facts in long prose.** At most 4 facts per page, from a prompt written for
  company filings, and the model spends them on boilerplate: page 7's "1,180 crates spoiled" is not in the ledger.
- **A verified claim can name the wrong subject.** On the 1958 scan the model gave India's 1.5% industrial growth as
  the US figure (6.6% on another page), and the verifier passed it: the cited page does say "industrial production
  ... 1.5 per cent".
- **OCR shares the GPU with the model server.** `veritas add` keeps `llama-server` loaded for the enrichment step,
  so the 298-page scan took 64 min (4.7 pages/min against ~14 documented) with the system's commit charge at 98%.
- Rotated pages keep their words but lose line order.
