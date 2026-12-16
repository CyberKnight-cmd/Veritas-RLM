# crates/engine (Member A)

A pure Rust library for indexing and searching pages and ledger facts. It contains no network code, no LLM calls and no clock logic.
SRS: FR-ENG-1…6, latency §5.1 row 1.

```mermaid
flowchart LR
    P[(pages.jsonl)] --> B[build]
    F[(facts.jsonl)] --> B
    B --> T[(tantivy/<br/>pages + facts)]
    B --> EMB[fastembed BGE-M3] --> U[(vectors.usearch)]
    B --> ST[(pages.bin<br/>page store)]
    subgraph Query
        LS[lexical_scan] --> T
        LS --> RX[regex + rayon over store]
        HS[hybrid_search] --> T
        HS --> QE[embed query, CPU] --> U
        HS --> RRF[RRF k=60 + per_doc_cap]
        RP[read_pages] --> ST
        FL[facts_lookup] --> T
    end
```

## Public API (draft)

```rust
pub struct Engine { /* mmapped indexes */ }

impl Engine {
    pub fn build(pages: &Path, facts: Option<&Path>, out: &Path) -> Result<BuildStats>;
    pub fn open(dir: &Path) -> Result<Engine>;                       // < 1 s

    pub fn lexical_scan(&self, terms: &[&str], regex: Option<&str>,
                        doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<Hit>>;
    pub fn hybrid_search(&self, query: &str, top_k: usize,
                         per_doc_cap: usize) -> Result<Vec<Hit>>;
    pub fn read_pages(&self, ids: &[PageId]) -> Result<Vec<Page>>;
    pub fn facts_lookup(&self, entity: Option<&str>, metric: Option<&str>,
                        doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<Fact>>;
}

pub struct Hit { pub page_id: PageId, pub snippet: String, pub score: f32, pub sources: HitSource } // Lexical | Dense | Both
```

The `Page` and `Fact` structs mirror `contracts/pages.schema.json` and `facts.schema.json` (`serde`).

## Requirements

| ID | Requirement |
|---|---|
| ENG-R1 | Tantivy schema: `page_id` (STRING, STORED), `doc_id` (STRING, FAST), `page_no` (u64, FAST), `body` (TEXT = text + tables_md, English stemmer). Facts are a second schema in the same directory |
| ENG-R2 | Phrase queries and number tokens survive tokenisation. Use a tokenizer that keeps `12.5`, `₹1,200`, `2024-03-31` and clause IDs such as `4.2(b)` as single tokens |
| ENG-R3 | Dense: BGE-M3 dense vectors (1024-d) per page, stored as f16, cosine HNSW, opened with `Index::view` |
| ENG-R4 | RRF: `score = Σ 1/(60 + rank)` over the BM25 and dense lists (top 100 each), then `per_doc_cap`, then `top_k` |
| ENG-R5 | The regex sweep runs in parallel over the page store and supports `doc_filter` |
| ENG-R6 | All query methods are `&self` and safe to call from many tokio tasks at once (`Send + Sync`) |

## Latency budget (1,000–5,000 pages, p95, warm)

| Call | Budget |
|---|---|
| `open` | < 1 s |
| `lexical_scan` | ≤ 10 ms |
| `hybrid_search` excluding query embedding | ≤ 15 ms |
| query embedding (CPU) | ≤ 80 ms |
| `read_pages(20)` | ≤ 5 ms |
| `build`, 1,000 pages incl. embeddings | ≤ 10 min |

## Tests

- Unit tests run against `contracts/fixtures/pages.jsonl`. A known number must be found by `lexical_scan`, a paraphrased question by `hybrid_search`, and `per_doc_cap` must hold.
- Criterion benches for each call, reported in PRs.
