# ingest/ (Member B)

PDFs/XLSX → `data/pages.jsonl` (see `contracts/pages.schema.json`). Offline, run once per corpus.
SRS: FR-ING-1…6, latency §5.2.

```mermaid
flowchart LR
    C[(data/corpus/)] --> H{sha256 in cache?}
    H -->|yes| OUT
    H -->|no| R[router: pypdfium2<br/>chars per page]
    R -->|≥ 50 chars: digital| DG[pdfium text layer]
    R -->|< 50 chars: scanned| DS[Docling OCR<br/>page_range, GPU→CPU fallback]
    DG & DS --> M[merge by page_no<br/>text + tables_md]
    M --> OUT[(pages.jsonl)]
    X[(xlsx)] --> T[sheet → Markdown table, one page per sheet] --> OUT
```

## Requirements

| ID | Requirement |
|---|---|
| ING-R1 | Run the router before Docling. Only pages below the threshold go to OCR. Threshold: 50 chars, configurable |
| ING-R2 | Docling (OCR) only for scanned pages; GPU when it has room, CPU on CUDA OOM |
| ING-R3 | Group items by `item.prov[0].page_no`; do not rely on `export_to_markdown(page_no=…)` (it breaks trailing pages on long PDFs) |
| ING-R4 | Tables go to `tables_md` when Docling parses them; on the text-layer path they stay inline in `text` (see ruling below) |
| ING-R5 | Output is sorted by `(doc_id, page_no)`; `page_id` follows `contracts/README.md` |
| ING-R6 | Validate every line against the schema before writing |
| ING-R7 | Stop the LLM server while ingest runs (VRAM, SRS §6.1) |

## Measured (FinanceBench corpus, 84 filings, 12,013 pages, this laptop)

| Step | Time |
|---|---|
| Text layer for all 12,013 pages (pdfium, 16 processes) | **6.3 s** |
| OCR of the 105 pages without a text layer (Docling, CPU) | ~34 min CPU time; 80 pages yielded text, 25 are blank or image-only |
| **1,000 born-digital pages** | **< 1 s** |

Ruling (2026-12-16): born-digital pages use the PDF text layer directly instead of Docling. Docling over every page
would take ~0.5 s/page (~100 min for 12k pages); the text layer keeps statement rows on one line, which the
statement ledger parses, and FinanceBench's own gold evidence is a text-layer extraction. Cost: `tables_md` is empty
for digital pages (tables stay inline in `text`); a Docling table pass can fill it later.

Run: `uv run python -m ingest --corpus data/corpus --out data/pages.jsonl --cache data/cache [--no-ocr]`.

## First tasks

1. `contracts/fixtures/pages.jsonl` (about 20 pages, see `contracts/README.md`). **Member A is blocked on this.**
2. The router, plus the digital-page path.
3. The scanned path and the cache.
