# ingest/ (Member B)

PDFs/XLSX → `data/pages.jsonl` (see `contracts/pages.schema.json`). Offline, run once per corpus.
SRS: FR-ING-1…6, latency §5.2.

```mermaid
flowchart LR
    C[(data/corpus/)] --> H{sha256 in cache?}
    H -->|yes| OUT
    H -->|no| R[router: pypdfium2<br/>chars per page]
    R -->|≥ 50 chars: digital| DG[Docling<br/>do_ocr=False<br/>TableFormer FAST]
    R -->|< 50 chars: scanned| DS[Docling<br/>do_ocr=True<br/>page_range]
    DG & DS --> M[merge by page_no<br/>text + tables_md]
    M --> OUT[(pages.jsonl)]
    X[(xlsx)] --> T[sheet → Markdown table, one page per sheet] --> OUT
```

## Requirements

| ID | Requirement |
|---|---|
| ING-R1 | Run the router before Docling. Only pages below the threshold go to OCR. Threshold: 50 chars, configurable |
| ING-R2 | Docling on CUDA (`AcceleratorOptions(device=CUDA)`), `TableFormerMode.FAST`; CPU workers run in parallel with the GPU worker |
| ING-R3 | Group items by `item.prov[0].page_no`; do not rely on `export_to_markdown(page_no=…)` (it breaks trailing pages on long PDFs) |
| ING-R4 | Tables go to `tables_md`, not to `text`, so that the engine and ledger can treat them separately |
| ING-R5 | Output is sorted by `(doc_id, page_no)`; `page_id` follows `contracts/README.md` |
| ING-R6 | Validate every line against the schema before writing |
| ING-R7 | Stop the LLM server while ingest runs (VRAM, SRS §6.1) |

## Latency budget (offline, laptop)

| Page type | Estimate per page |
|---|---|
| Digital (GPU) | ≈ 0.4–0.7 s |
| Scanned (GPU OCR) | ≈ 3–4 s |
| **1,000 pages, ~10 % scanned** | **≤ 15 min** |

These estimates are scaled from the Docling paper's L4/CPU numbers. Record measured values in the `parse_ms` field.

## First tasks

1. `contracts/fixtures/pages.jsonl` (about 20 pages, see `contracts/README.md`). **Member A is blocked on this.**
2. The router, plus the digital-page path.
3. The scanned path and the cache.
