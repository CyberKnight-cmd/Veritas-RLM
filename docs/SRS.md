# Software Requirements Specification: Veritas-RLM

Version 0.1 · 2026-12-16

## 1. Purpose

Lawyers, auditors and analysts need answers drawn from thousands of pages at once. Retrieval-only tools summarise a few matching chunks, so they drop numbers and exceptions and never compare documents that disagree. Veritas-RLM must produce **complete, traceable, fast** summaries and answers over a 1,000+ page corpus.

### 1.1 Why the design looks like this

| PS requirement | How we meet it |
|---|---|
| Completeness, no lost numbers or exceptions | **Fact ledger**: every page is read once offline and its facts are stored as typed rows. The summary is built from the ledger, not from retrieved chunks |
| Contradictions | Ledger rows grouped by `(entity, metric, period)`; differing values become flagged conflicts |
| Hybrid search + ranking | Tantivy BM25 + dense vectors, fused with RRF, with a per-document cap |
| Parallel processing | Parallel ingest/extraction offline; parallel sub-LLM calls online |
| Every statement traced to a page | Every claim carries `page_id`s; a verifier checks each claim against its cited text |
| Time limit, shown in the demo | Hard deadline guard in the runtime; live countdown in the demo |

### 1.2 Goals, non-goals and anti-goals

- **Goals:** a 1,000+ page corpus; page-level citations on every claim; flagged contradictions; answers within the deadline on the target laptop; a measurable win over chunk-and-summarise.
- **Non-goals:** multi-user serving, authentication, cloud deployment, real-time ingest of new documents during a query, languages other than English.
- **Anti-goals (a failure even if it "works"):** a claim shown as verified that its cited page does not support; an answer that arrives after the displayed deadline; a summary that drops numbers the ledger has.

## 2. System context

```mermaid
flowchart TB
    U([Analyst / Judge]) -->|question, deadline| DEMO[Demo UI]
    DEMO -->|POST /ask, SSE| CLI[veritas serve<br/>Rust]
    CLI --> RT[runtime]
    RT --> ENG[engine]
    RT -->|OpenAI-compatible HTTP| LS[llama-server<br/>Qwen3.5-4B Q4_K_M]
    RT --> VER[verifier ONNX]
    ENG --> IDX[(data/index<br/>Tantivy + USearch + page store)]
    DEMO --> SUM[(data/summary.json<br/>data/contradictions.jsonl)]
    subgraph OFF[Offline]
        PDF[(corpus PDFs)] --> ING[ingest] --> PG[(pages.jsonl)]
        PG --> LED[ledger] --> F[(facts.jsonl)]
        LED -->|uses| LS
        PG & F --> IX[veritas index] --> IDX
    end
```

## 3. Functional requirements

Priority: **M** = must (the PS requires it), **S** = should, **C** = could. Owner: **A** = Member A (engine/runtime), **B** = Member B (ingest/ledger/demo).

### 3.1 Ingestion (B)

| ID | Requirement | Pri |
|---|---|---|
| FR-ING-1 | Accept a directory of PDFs (and XLSX, converted to tables) totalling ≥ 1,000 pages | M |
| FR-ING-2 | Classify each page as **digital** (text layer has ≥ 50 chars) or **scanned**. OCR runs only on scanned pages | M |
| FR-ING-3 | Extract tables as Markdown, attached to the page they appear on | M |
| FR-ING-4 | Emit one record per page to `pages.jsonl` per `contracts/pages.schema.json`, with a stable `page_id = "{doc_id}:p{page_no}"` | M |
| FR-ING-5 | Process documents in parallel; cache results by file SHA-256 so re-runs skip unchanged files | M |
| FR-ING-6 | Log per-page time and route (digital/scanned) for the latency report | S |

### 3.2 Fact ledger (B)

| ID | Requirement | Pri |
|---|---|---|
| FR-LED-1 | For every page, extract facts (numbers, dates, obligations, exceptions, definitions) into `facts.jsonl` per `contracts/facts.schema.json` | M |
| FR-LED-2 | Every fact carries a verbatim `quote` that is an exact substring of the page text. Facts failing this check are dropped and counted | M |
| FR-LED-3 | Use llama-server with JSON-schema-constrained output so every response parses | M |
| FR-LED-4 | Run extraction with ≥ 4 concurrent requests | M |
| FR-LED-5 | Detect contradictions: same normalised `(entity, metric, period)` with values that differ (numeric relative difference > 0.5 %, or differing non-numeric value) → `contradictions.jsonl` | M |
| FR-LED-6 | Produce `summary.json`: a corpus summary plus one summary per document, built from ledger facts. Every bullet cites `fact_id`s, and therefore `page_id`s | M |
| FR-LED-7 | Pass summary bullets through `veritas verify`; unsupported bullets are marked `unverified` | M |
| FR-LED-8 | Cluster near-duplicate metric names (e.g. "revenue" vs "total revenue") before contradiction grouping | S |

### 3.3 Engine (A)

| ID | Requirement | Pri |
|---|---|---|
| FR-ENG-1 | `veritas index` builds a Tantivy index (BM25, phrase queries, fast fields `doc_id`, `page_no`) and a USearch HNSW index from `pages.jsonl`, plus a facts index from `facts.jsonl` | M |
| FR-ENG-2 | `lexical_scan(terms, regex, doc_filter)` returns exact matches `(page_id, snippet, score)` | M |
| FR-ENG-3 | `hybrid_search(query, top_k, per_doc_cap)` fuses BM25 and dense ranks with RRF (k = 60) and caps hits per document | M |
| FR-ENG-4 | `read_pages(page_ids)` returns full page text and tables from a memory-mapped store | M |
| FR-ENG-5 | `facts_lookup(entity?, metric?, doc_filter?)` returns ledger rows | S |
| FR-ENG-6 | Indexes open read-only via mmap; opening takes < 1 s | M |

### 3.4 Runtime (A)

| ID | Requirement | Pri |
|---|---|---|
| FR-RT-1 | The root model plans by calling engine primitives as **tools** (OpenAI tool-calling via llama-server `--jinja`). No Python REPL | M |
| FR-RT-2 | `sub_llm_batch(tasks)` accepts only `page_id` handles, never free text, and runs the tasks concurrently (≤ llama-server slot count) | M |
| FR-RT-3 | When hits on the same topic span ≥ 2 documents, issue a contradiction-diff sub-task returning `{claim_a, page_a, claim_b, page_b, conflict_type}` | M |
| FR-RT-4 | The final answer is a list of atomic claims, each with ≥ 1 `page_id` | M |
| FR-RT-5 | Deadline guard: see §5.3. An answer is **always** returned by the deadline | M |
| FR-RT-6 | Stream progress events (tool calls, hits, claims, verdicts, timings) over SSE | M |
| FR-RT-7 | Emit `answer.json` per `contracts/answer.schema.json`, including per-stage timings | M |

### 3.5 Verifier (A)

| ID | Requirement | Pri |
|---|---|---|
| FR-VER-1 | Score every `(cited text, claim)` pair with MiniCheck (DeBERTa-v3-large variant, exported to ONNX, run with `ort`) in batches | M |
| FR-VER-2 | Premise = the cited page split into ≤ 400-token chunks; claim score = max over chunks of all cited pages | M |
| FR-VER-3 | score ≥ τ → `verified`; below → `unverified` (shown with a label, never as verified). τ = 0.15, calibrated on 16 labelled fixture claims (false ≤ 0.041, true ≥ 0.256); re-check on the real corpus | M |
| FR-VER-4 | Exposed as `veritas verify --in claims.jsonl` for the ledger summary | M |

### 3.6 Demo and evaluation (B)

| ID | Requirement | Pri |
|---|---|---|
| FR-DEMO-1 | Show the corpus summary with clickable `[doc p.N]` citations that open the source page | M |
| FR-DEMO-2 | Ask a question; show a live deadline countdown, streamed tool calls, then claims with citations and verdicts | M |
| FR-DEMO-3 | Show a contradictions panel (both sides, both citations) | M |
| FR-DEMO-4 | Baseline: chunk (512 tokens) → top-k retrieve → summarise, using the same LLM | M |
| FR-DEMO-5 | Report **fact recall**: share of a gold set (≥ 100 hand-checked ledger facts) whose value appears in the summary, ours vs baseline | M |
| FR-DEMO-6 | Report citation precision (verified / total claims) and contradiction recall on a seeded set | S |
| FR-DEMO-7 | Show the latency breakdown per stage for every answer | M |

## 4. Non-functional requirements

| ID | Requirement |
|---|---|
| NFR-1 | Runs fully offline on the target laptop (§6) |
| NFR-2 | Query-time path is Rust only; Python is allowed only in offline `ingest/` and `ledger/` |
| NFR-3 | Any stage can be replaced (e.g. the Python ingest by Rust) without touching other stages, because stages talk only through `contracts/` |
| NFR-4 | Root-model prompt size is independent of corpus size (only tool results enter the prompt) |
| NFR-5 | Deterministic re-runs: same corpus + same model + temperature 0 → same facts and index |
| NFR-6 | Every stage logs wall-clock timings in a machine-readable form |

## 5. Latency requirements

### 5.1 Query path (target: 20 s p95, hard cut at the deadline)

Throughput assumptions for the RTX 4050 Laptop + Qwen3.5-4B Q4_K_M are **estimates, to be replaced with measured values**: prefill ≈ 2,000 tok/s; decode ≈ 45 tok/s single stream and ≈ 25–30 tok/s per stream with 4 parallel streams.

| # | Stage | Owner | Budget p95 | Notes |
|---|---|---|---|---|
| 1 | Engine calls (all, per query) | A | ≤ 0.1 s | each `lexical_scan` ≤ 10 ms, `hybrid_search` ≤ 15 ms + query embedding ≤ 80 ms (CPU), `read_pages(20)` ≤ 5 ms |
| 2 | Root planning turn(s) | A | ≤ 3.5 s | system prompt + tool schemas reused via llama-server prompt cache; ≤ 150 output tokens per turn; max 2 turns |
| 3 | `sub_llm_batch` (≤ 4 parallel) | A | ≤ 7 s | ≤ 3 pages per task, ≤ 150 output tokens per task |
| 4 | Synthesis | A | ≤ 6 s | streamed; first claim ≤ 1.5 s after start; `max_tokens` derived from remaining time |
| 5 | Verification | A | ≤ 1.5 s | batched ONNX on GPU, ≤ 40 claims; pipelined with synthesis as claims stream in |
| — | Slack | — | 1.9 s | |
| | **Total** | | **≤ 20 s** | |

```mermaid
gantt
    title Query budget (seconds, p95)
    dateFormat X
    axisFormat %S
    section Retrieve
    Engine calls        :e, 0, 1
    section Plan
    Root turn(s)        :p, after e, 3
    section Extract
    sub_llm_batch x4    :s, after p, 7
    section Answer
    Synthesis (stream)  :y, after s, 6
    Verify (pipelined)  :v, after s, 7
    section Reserve
    Slack               :after v, 2
```

### 5.2 Other latency targets

| What | Target |
|---|---|
| First SSE event after `/ask` | ≤ 300 ms |
| Corpus/document summary display | ≤ 200 ms (precomputed `summary.json`) |
| `veritas serve` cold start (indexes mmapped, model already loaded in llama-server) | ≤ 3 s |
| Ingest, 1,000 pages, ~10 % scanned (offline) | ≤ 15 min |
| Ledger extraction, 1,000 pages (offline) | ≤ 30 min |
| `veritas index`, 1,000 pages incl. embeddings (offline) | ≤ 10 min |

### 5.3 Deadline guard behaviour

```mermaid
stateDiagram-v2
    [*] --> Planning
    Planning --> Extracting: tool calls done
    Planning --> Synthesizing: now >= T_stop_plan
    Extracting --> Planning: turn 2 allowed and time left
    Extracting --> Synthesizing: batch done or now >= T_stop_plan
    Synthesizing --> Verifying: claims complete or now >= T_cut
    Verifying --> Done: all scored or now >= T_deadline
    Done --> [*]
```

- `T_stop_plan = deadline − (synthesis budget + verify budget)`: no new tool calls or sub-tasks after this point. In-flight sub-tasks are cancelled and their partial results are discarded.
- `T_cut = deadline − verify budget`: synthesis is stopped and the claims emitted so far are kept.
- At `T_deadline`, any claim not yet scored is returned as `unverified`, and `status = "deadline_cut"`.

## 6. Technical requirements

### 6.1 Hardware and VRAM budget (6 GB)

| Resident on GPU during queries | Estimate |
|---|---|
| llama-server, Qwen3.5-4B Q4_K_M, `-c 16384 -np 4 -ub 256` (weights + KV + buffers) | **4.07 GB measured** |
| MiniCheck DeBERTa-v3-large, FP16 ONNX (832 MB) + arena | ≈ 1.0 GB |
| **Total** | **≈ 5.1 GB of 6.1 GB** |

Measured: with `-c 32768 -ub 512` llama-server takes 4.9 GB and the verifier fails to allocate. The verifier falls back to CPU if CUDA allocation fails, but CPU takes 5.1 s for 40 claims (over budget), so keep the smaller llama-server settings.

The query embedding model runs on CPU. Docling and the LLM are never on the GPU at the same time: ingest runs first, then the server is started.

### 6.2 Stack

| Concern | Choice | Notes |
|---|---|---|
| Language (query path) | Rust stable, edition 2021, `tokio` | |
| Lexical index | `tantivy` | BM25, phrase, fast fields |
| Vector index | `usearch` | HNSW, f16, `view()` mmap |
| Embeddings | `fastembed` (Rust, ONNX), BGE-M3 dense | offline on GPU or CPU; query time on CPU |
| Regex sweeps | `regex` + `rayon` | over the page store |
| LLM serving | llama.cpp `llama-server` (CUDA), Qwen3.5-4B Q4_K_M, thinking off | OpenAI-compatible `/v1/chat/completions`, tools, `json_schema` |
| LLM client | `reqwest` + `serde_json` | |
| Verifier | MiniCheck DeBERTa-v3-large → ONNX, `ort` (CUDA EP) + `tokenizers` | |
| HTTP/SSE | `axum` | `veritas serve` |
| Ingest | Python 3.11+, `docling`, `pypdfium2` | offline only |
| Ledger | Python or Rust (Member B's choice) | talks to llama-server over HTTP |
| Demo UI | Member B's choice | consumes the `answer.json` stream + `summary.json` |

### 6.3 Interfaces

All schemas live in `contracts/`. The README there is the reference for each file.

| Interface | Producer → Consumer |
|---|---|
| `pages.jsonl` | ingest → ledger, engine |
| `facts.jsonl`, `contradictions.jsonl` | ledger → engine, demo |
| `summary.json` | ledger → demo |
| `answer.json` / SSE events | runtime → demo |
| `POST /ask`, `GET /page/{page_id}` | `veritas serve` → demo |

## 7. Demo corpus

A public, real-world set: ~10–15 annual reports or government policy documents, **≥ 1,000 pages** in total, including **≥ 50 genuinely scanned pages** and table-heavy financial statements. Include at least two documents that overlap in subject (e.g. the same company in consecutive years, or an act and its amendment) so that real contradictions exist. Member B picks the set and records the sources in `demo/CORPUS.md`.

## 8. Acceptance criteria (demo day)

1. The full corpus (≥ 1,000 pages) is ingested and indexed; the page count is shown.
2. The corpus summary is shown, every bullet has a working page citation, and ≥ 90 % of bullets are `verified`.
3. Three or more hard questions (numeric, exception/clause, cross-document) are each answered within the displayed deadline, with citations and verdicts.
4. Contradictions are shown with both sources.
5. The fact-recall comparison against the baseline is shown, with ours higher.
6. The per-stage latency breakdown is shown for each answer.

## 9. Risks

| Risk | Mitigation |
|---|---|
| Real throughput is below the estimates in §5.1 | Measure in week 1; adjust the deadline or task caps, not the architecture |
| A 4B model gives weak tool plans | Restrict to ≤ 2 turns; provide a scripted default plan (hybrid_search → sub_llm_batch → synthesize) when the model's tool call is invalid |
| Metric names do not match across documents, so contradictions are missed | FR-LED-8 clustering; also the runtime contradiction diff (FR-RT-3) |
| MiniCheck ONNX export fails | Fall back to the `flan-t5-large` MiniCheck variant, or run on CPU with a smaller claim batch |
| Docling is slow on table-heavy pages | `TableFormerMode.FAST`; GPU; parallel CPU workers |
