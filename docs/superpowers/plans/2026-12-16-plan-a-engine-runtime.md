# Plan A: Engine + Runtime (Member A) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the `veritas` Rust binary: hybrid page index, deadline-bounded RLM tool loop over llama-server, MiniCheck verifier, and HTTP/SSE API.

**Architecture:** Three crates. `engine` is a pure library (Tantivy BM25 + USearch dense + RRF + regex + mmap page store + facts index). `runtime` owns every LLM call and timer (root tool loop, `sub_llm_batch`, synthesis, verifier, deadline guard). `cli` contains wiring only (`index | ask | verify | serve`).

**Tech Stack:** Rust 1.99, tantivy 0.27, usearch 2.26, fastembed 7.8 (BGEM3), ort 2.0.0-rc.15 (pin to the version fastembed resolves), tokenizers, tokio 1.54, reqwest 0.13, axum 0.8, regex 1.13, rayon 1.12, memmap2 0.9, clap 4.6, serde/serde_json, anyhow, criterion 0.8.

**Spec:** `docs/SRS.md`, `docs/ARCHITECTURE.md`, `crates/*/README.md`, `contracts/README.md` (fixture canon), `contracts/*.schema.json`.

## Global Constraints

- The query path is Rust only. No Python is called at query time (NFR-2).
- `page_id` = `"{doc_id}:p{page_no}"`, and `page_no` is 1-based (contracts/README.md).
- Deadline default 20 s. Budgets: synthesis 6 s, verify 1.5 s, sub_llm_batch 7 s, root ≤ 2 turns (SRS §5.1).
- `T_stop_plan = deadline − (6 s + 1.5 s)`, `T_cut = deadline − 1.5 s`. Both are clamped to ≥ start. An answer is always returned by the deadline (SRS §5.3).
- llama-server at `http://127.0.0.1:8080`, OpenAI-compatible, `-np 4`, temperature 0, thinking off.
- `veritas serve` listens on port 7070, with routes `POST /ask`, `GET /page/{page_id}`, `GET /health`.
- SSE event order: `started`, `tool`, `hits`, `claim`, `verdict`, `done` (and `error`, which is followed by `done`).
- RRF k = 60, over the top 100 of each list. Defaults `top_k = 20`, `per_doc_cap = 4`.
- Verifier: MiniCheck-DeBERTa-v3-Large ONNX. Chunks are ≤ 400 tokens; a claim's score is the max over the chunks of all its cited pages; τ = 0.5 (configurable).
- Sub-tasks: ≤ 4 per batch, ≤ 3 pages per task, ≤ 150 output tokens per task.
- Synthesis `max_tokens = min(400, (t_cut − now) × decode_tok_s)`.
- Tests that need downloaded models or a live llama-server are marked `#[ignore]` and run with `cargo test -- --ignored`.

## Review Focus

1. **Non-ASCII text (₹, Devanagari, curly quotes) near a snippet window.** Snippet slicing must cut on char boundaries and never panic. Test: Task 3 `snippet_handles_multibyte`.
2. **A deadline shorter than the reserved budgets (e.g. 3 s).** `ask` must return by the deadline with `status = deadline_cut`, not panic or overrun. Test: Task 10 `tiny_deadline_returns_on_time`.
3. **llama-server down or returning HTTP 500.** `ask` returns `status = error` before the deadline, and the SSE stream sends `error` then `done`. Test: Task 10 `llm_down_returns_error_answer`.
4. **The LLM cites a page it was not shown, or emits a malformed JSON line.** That claim is dropped and the rest are kept (RT-R4). Test: Task 9 `synthesis_drops_unshown_citations_and_bad_lines`.
5. **A query with no lexical hits.** `hybrid_search` still returns dense hits, and `lexical_scan` returns an empty vector without error. Test: Task 5 `no_lexical_hits_still_returns_dense`.

---

### Task 1: Workspace, repo setup, shared types

**Files:**
- Create: `Cargo.toml` (workspace: `crates/engine`, `crates/runtime`, `crates/cli`), `.gitignore` (`/target`, `/data`, `/models`, `/.venv`, `__pycache__`), `crates/engine/Cargo.toml`, `crates/engine/src/lib.rs`, `crates/engine/src/types.rs`, `crates/runtime/Cargo.toml`, `crates/runtime/src/lib.rs`, `crates/cli/Cargo.toml`, `crates/cli/src/main.rs`
- Test: `crates/engine/tests/types.rs`

**Interfaces:**
- Produces (in `engine::types`, re-exported from `engine`):
  - `pub type PageId = String; pub type DocId = String;`
  - `pub enum Route { Digital, Scanned }` (serde `lowercase`)
  - `pub struct Page { page_id, doc_id, doc_title: Option<String>, page_no: u32, text: String, tables_md: Vec<String>, route: Route, source_path: String, doc_sha256: String, parse_ms: Option<u64> }`, plus `impl Page { pub fn body(&self) -> String }` = text + `"\n\n"` + tables joined with `"\n\n"`
  - `pub struct Fact` mirroring `facts.schema.json` (`qualifier` is an enum with serde `snake_case`, default `None`)
  - `pub enum HitSource { Lexical, Dense, Both }`
  - `pub struct Hit { page_id: PageId, doc_id: DocId, snippet: String, score: f32, source: HitSource }`
  - `pub fn load_jsonl<T: DeserializeOwned>(path: &Path) -> anyhow::Result<Vec<T>>`. An error names the 1-based line number.

If `contracts/fixtures/pages.jsonl` is not merged yet, write a 5-page version containing the `acme-ar-2023:p3`, `acme-ar-2023:p7`, `acme-ar-2024:p2`, `acme-ar-2024:p4` and `state-policy-2022:p2` canon rows on a `contracts/fixtures-seed` branch, and merge it via a `contracts/` PR.

- [ ] **Step 1: `git init`, write the workspace and `.gitignore`, run `cargo build`.** Expected: builds with empty crates.
- [ ] **Step 2: Write failing tests** `loads_fixture_pages` (asserts `pages.len() >= 5`, every `page_id == format!("{}:p{}", doc_id, page_no)`, and the page `acme-ar-2023:p3` text contains `"₹1,250 crore"`) and `bad_line_reports_line_number` (temp file with line 2 = `{oops`; error string contains `"line 2"`).
- [ ] **Step 3: Run** `cargo test -p engine --test types`. Expected: FAIL (types missing).
- [ ] **Step 4: Implement the types and `load_jsonl`** in `crates/engine/src/types.rs`.
- [ ] **Step 5: Run the tests.** Expected: PASS.
- [ ] **Step 6: Commit** `feat(engine): workspace and contract types`.

### Task 2: Page store (mmap)

**Files:**
- Create: `crates/engine/src/store.rs`
- Test: `crates/engine/tests/store.rs`

**Interfaces:**
- Produces: `pub struct PageStore`; `PageStore::build(pages: &[Page], dir: &Path) -> Result<()>` writes `pages.bin` (concatenated JSON records) and `pages.idx` (JSON `{page_id: [offset, len]}` plus an ordered `page_ids` list); `PageStore::open(dir: &Path) -> Result<PageStore>` (memmap2); `fn get(&self, id: &str) -> Option<Page>`; `fn page_ids(&self) -> &[PageId]`; `fn iter(&self) -> impl Iterator<Item = Page> + '_`.

- [ ] **Step 1: Write failing tests** `roundtrip_get` (build from fixtures into a tempdir, open, `get("acme-ar-2023:p7")` text contains `"clause 4.2(b)"`), `missing_id_is_none`, `page_ids_preserve_input_order`.
- [ ] **Step 2: Run** `cargo test -p engine --test store`. Expected: FAIL.
- [ ] **Step 3: Implement `store.rs`.**
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(engine): mmap page store`.

### Task 3: Lexical index and `lexical_scan`

**Files:**
- Create: `crates/engine/src/lexical.rs`, `crates/engine/src/snippet.rs`
- Test: `crates/engine/tests/lexical.rs`

**Interfaces:**
- Consumes: `Page`, `PageStore` (Task 2).
- Produces:
  - `pub struct Lexical`; `Lexical::build(pages: &[Page], dir: &Path) -> Result<()>`; `Lexical::open(dir: &Path) -> Result<Lexical>`
  - `fn bm25(&self, query: &str, doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<(PageId, f32)>>`
  - `pub fn lexical_scan(lex: &Lexical, store: &PageStore, terms: &[&str], regex: Option<&str>, doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<Hit>>`
  - `pub fn snippet(text: &str, byte_pos: usize, radius_chars: usize) -> String` (radius 80)

Schema (ENG-R1): `page_id` STRING|STORED, `doc_id` STRING|FAST, `page_no` u64 FAST, `body` TEXT using tokenizer `"veritas"`. Register `"veritas"` as `RegexTokenizer` with the pattern below, followed by `LowerCaser` and `Stemmer(English)`:

```
\p{N}+(?:[.,]\p{N}+)*(?:\([a-z0-9]{1,3}\))?|[\p{L}\p{N}]+
```

`lexical_scan` semantics:
- Terms only: BM25 over the terms. A term containing a space becomes a phrase query.
- Regex only: a parallel (rayon) sweep over the store, with score = match count.
- Both: the regex sweep restricted to the BM25 top 200, with score = BM25.

The snippet is centred on the first regex match, or the first term occurrence, or the page start. A bad regex returns `Err`.

- [ ] **Step 1: Write failing tests:**
  - `tokenizer_keeps_numbers_and_clauses`: the tokens of `"Revenue was ₹1,250 crore under clause 4.2(b)"` include `"1,250"` and `"4.2(b)"`.
  - `finds_exact_number`: `lexical_scan(&["1,250"], None, None, 10)` first hit is `acme-ar-2023:p3`.
  - `regex_sweep_finds_exceptions`: regex `(?i)\b(unless|notwithstanding)\b` returns a set equal to `{acme-ar-2023:p7, state-policy-2022:p2}`.
  - `doc_filter_restricts`: the same regex with filter `["state-policy-2022"]` returns only `state-policy-2022:p2`.
  - `invalid_regex_is_error`: `"("` gives `Err`.
  - `snippet_handles_multibyte`: `snippet("₹₹₹…(300 × '₹')", 150, 80)` does not panic, and its char count is ≤ 161.
- [ ] **Step 2: Run** `cargo test -p engine --test lexical`. Expected: FAIL.
- [ ] **Step 3: Implement `lexical.rs` and `snippet.rs`.**
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(engine): tantivy bm25, regex sweep, lexical_scan`.

### Task 4: Dense index

**Files:**
- Create: `crates/engine/src/dense.rs`
- Test: `crates/engine/tests/dense.rs`

**Interfaces:**
- Produces:
  - `pub struct Embedder` wrapping `fastembed::TextEmbedding` with `EmbeddingModel::BGEM3` (behind a `Mutex` if `embed` takes `&mut self`); `Embedder::new(cache_dir: &Path) -> Result<Embedder>`; `fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>>` (batch 16)
  - `pub struct Dense`; `Dense::build(pages: &[Page], emb: &Embedder, dir: &Path) -> Result<()>` writes `vectors.usearch` (dims 1024, `MetricKind::Cos`, `ScalarKind::F16`) and `vectors.keys.json` (key `u64` = position in the page_ids list); `Dense::open(dir: &Path) -> Result<Dense>` uses `Index::view`; `fn search(&self, qvec: &[f32], k: usize) -> Result<Vec<(PageId, f32)>>`, where score = 1 − distance

Embed `page.body()` truncated to 8,000 chars.

- [ ] **Step 1: Write failing test** `#[ignore] paraphrase_finds_revenue_page`: build the dense index from fixtures; the query `"how much did Acme earn from sales in 2024"` has `acme-ar-2024:p4` in its top 3.
- [ ] **Step 2: Run** `cargo test -p engine --test dense -- --ignored`. Expected: FAIL. (The first run downloads BGE-M3, about 2.3 GB.)
- [ ] **Step 3: Implement `dense.rs`.**
- [ ] **Step 4: Run the test.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(engine): bge-m3 + usearch dense index`.

### Task 5: RRF, facts index, `Engine` facade, `veritas index`

**Files:**
- Create: `crates/engine/src/rrf.rs`, `crates/engine/src/facts.rs`, `crates/engine/src/engine.rs`, `crates/engine/benches/query.rs`
- Modify: `crates/cli/src/main.rs` (add the `index` subcommand)
- Test: `crates/engine/tests/rrf.rs`, `crates/engine/tests/engine.rs`

**Interfaces:**
- Consumes: Tasks 2–4.
- Produces:
  - `pub fn rrf(lists: &[Vec<(PageId, f32)>], k: f32, per_doc_cap: usize, top_k: usize) -> Vec<(PageId, f32, usize /* bitmask of lists hit */)>`. The `doc_id` is derived from the text before the last `":p"`.
  - `pub struct FactsIndex` (a Tantivy index in `dir/facts`, fields `entity`, `metric` TEXT, `doc_id` STRING, `json` STORED); `fn lookup(&self, entity: Option<&str>, metric: Option<&str>, doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<Fact>>`
  - `pub struct Engine` with the public API exactly as in `crates/engine/README.md`, plus `pub fn store(&self) -> &PageStore`. `hybrid_search` = rrf(bm25 top 100, dense top 100, 60.0, per_doc_cap, top_k) → `Hit`, with `source` taken from the bitmask
  - `Engine::build(pages: &Path, facts: Option<&Path>, out: &Path) -> Result<BuildStats { pages: usize, facts: usize, secs: f32 }>`
- CLI: `veritas index --pages <path> [--facts <path>] --out <dir>`.

- [ ] **Step 1: Write failing tests:**
  - `rrf_scores_are_reciprocal`: lists `[[a,b],[b,c]]` with k = 60 give `b` a score of `1/61 + 1/62`, ranked first.
  - `rrf_respects_per_doc_cap`: 5 pages from `d1` and 1 from `d2`, cap 2 → result has ≤ 2 `d1` pages and includes `d2`.
  - `#[ignore] hybrid_returns_both_acme_years`: `hybrid_search("Acme revenue FY2023", 10, 4)` contains both `acme-ar-2023:p3` and `acme-ar-2024:p2`.
  - `#[ignore] no_lexical_hits_still_returns_dense`: `hybrid_search("zzqx unrelated gibberish", 5, 4)` has length 5; `lexical_scan(&["zzqx"], …)` is empty and `Ok`.
  - `facts_lookup_by_metric`: `lookup(None, Some("revenue"), None, 10)` returns ≥ 2 facts.
- [ ] **Step 2: Run** `cargo test -p engine`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement `rrf.rs`, `facts.rs`, `engine.rs` and the `index` subcommand.**
- [ ] **Step 4: Run** `cargo test -p engine && cargo test -p engine -- --ignored`. Expected: PASS.
- [ ] **Step 5: Add the criterion bench** `query.rs` (lexical_scan, hybrid_search without embedding, read_pages(20) on the fixture index). Run `cargo bench -p engine`. Expected: every result is within the `crates/engine/README.md` budgets. Record the numbers in the PR.
- [ ] **Step 6: Commit** `feat(engine): rrf hybrid search, facts index, veritas index`.

### Task 6: LLM client + mock server

**Files:**
- Create: `crates/runtime/src/llm.rs`, `crates/runtime/tests/support/mock_llm.rs`
- Test: `crates/runtime/tests/llm.rs`

**Interfaces:**
- Produces:
  - `pub struct LlmClient`; `LlmClient::new(base_url: &str) -> LlmClient`
  - `pub struct ChatRequest { messages: Vec<Message>, tools: Option<Vec<serde_json::Value>>, response_format: Option<serde_json::Value>, max_tokens: u32 }` (always sends `temperature: 0`)
  - `pub struct Message { role: String, content: String, tool_call_id: Option<String> }` (plus `tool_calls` on assistant messages)
  - `pub struct ToolCall { id: String, name: String, arguments: serde_json::Value }`
  - `pub struct ChatResponse { content: Option<String>, tool_calls: Vec<ToolCall>, completion_tokens: u32 }`
  - `async fn chat(&self, req: &ChatRequest) -> Result<ChatResponse>`
  - `fn chat_stream(&self, req: &ChatRequest) -> impl Stream<Item = Result<String>>` yields content deltas parsed from SSE `data:` lines until `[DONE]`. Dropping the stream cancels the request
  - `async fn measure_decode_tok_s(&self) -> Result<f32>`: one call with `max_tokens: 64`, returning tokens / elapsed
- Test support: `MockLlm::start(script: Vec<MockReply>) -> (String /*base_url*/, MockHandle)`. `MockReply` is one of `Json(Value)`, `Stream(Vec<String>)`, `Delay(Duration, Box<MockReply>)` or `Status(u16)`. Replies are served in order, and `handle.requests()` returns the received request bodies.

- [ ] **Step 1: Write failing tests:**
  - `parses_tool_calls`: the mock returns an OpenAI tool-call JSON; the response has `tool_calls[0].name == "hybrid_search"`, with `arguments["query"] == "x"`.
  - `streams_deltas`: the mock streams `["a","b","c"]`; the collected string is `"abc"`.
  - `sends_temperature_zero`: `requests()[0]["temperature"] == 0`.
  - `http_500_is_err`.
- [ ] **Step 2: Run** `cargo test -p runtime --test llm`. Expected: FAIL.
- [ ] **Step 3: Implement `llm.rs` and `mock_llm.rs`.**
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(runtime): llama-server client with mock`.

### Task 7: Deadline budget

**Files:**
- Create: `crates/runtime/src/deadline.rs`
- Test: unit tests in the same file

**Interfaces:**
- Produces: `pub struct BudgetCfg { synthesis: Duration /*6s*/, verify: Duration /*1.5s*/ }` (`Default`); `pub struct Budget { pub start: Instant, pub t_stop_plan: Instant, pub t_cut: Instant, pub deadline: Instant }`; `Budget::new(start: Instant, deadline: Duration, cfg: &BudgetCfg) -> Budget`; `fn left(&self, until: Instant) -> Duration` (saturating); `pub async fn within<F: Future>(until: Instant, f: F) -> Option<F::Output>` (`tokio::time::timeout_at`).

- [ ] **Step 1: Write failing tests:**
  - `budget_20s`: `t_stop_plan − start == 12.5 s` and `t_cut − start == 18.5 s`.
  - `budget_3s_clamps`: `t_stop_plan == start` and `t_cut == start + 1.5 s`.
  - `within_times_out`: `within(now + 50 ms, sleep(1 s))` is `None` and returns in < 100 ms.
- [ ] **Step 2: Run** `cargo test -p runtime deadline`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(runtime): deadline budget`.

### Task 8: Verifier

**Files:**
- Create: `tools/export_minicheck.sh`, `crates/runtime/src/verify.rs`
- Test: `crates/runtime/tests/verify.rs`

**Interfaces:**
- Consumes: `Engine::read_pages`.
- Produces:
  - `pub struct Verifier`; `Verifier::load(model_dir: &Path, tau: f32) -> Result<Verifier>` (loads `model.onnx` and `tokenizer.json`; ort with the CUDA execution provider, falling back to CPU)
  - `fn chunk(&self, text: &str) -> Vec<String>`, which splits into ≤ 400-token windows on whitespace
  - `fn score(&self, pairs: &[(String /*chunk*/, String /*claim*/)]) -> Result<Vec<f32>>`. Pair-encode `(chunk, claim)`, truncate the first sequence to 512, batch 16, return `softmax(logits)[1]`
  - `fn verify(&self, engine: &Engine, claims: &mut [Claim]) -> Result<()>`. For each claim, take the max score over all chunks of its cited pages, then set `score` and `verdict` (`Verified` if ≥ τ, else `Unverified`). Tables are included via `page.body()`
- `tools/export_minicheck.sh`: `uvx --from 'optimum[exporters,onnxruntime]' optimum-cli export onnx --model lytang/MiniCheck-DeBERTa-v3-Large --task text-classification models/minicheck/`. If the CUDA export works, add `--device cuda --dtype fp16`.

`Claim` and `Verdict` are defined in Task 9's `answer.rs`. Create that file in this task with just the `Claim`/`Verdict` types, and Task 9 adds the rest.

- [ ] **Step 1: Run** `bash tools/export_minicheck.sh`. Expected: `models/minicheck/model.onnx` and `tokenizer.json` exist.
- [ ] **Step 2: Write failing tests:**
  - `chunks_are_bounded`: a 2,000-word text gives chunks that are each ≤ 400 tokens.
  - `#[ignore] supported_claim_verifies`: the claim "Acme's FY2023 revenue from operations was ₹1,250 crore" with page `acme-ar-2023:p3` is `Verified`.
  - `#[ignore] false_claim_fails`: "Acme's FY2023 revenue was ₹3,000 crore" on the same page is `Unverified`.
  - `#[ignore] forty_claims_under_budget`: scoring 40 fixture claims takes < 1.5 s on the GPU.
- [ ] **Step 3: Run** `cargo test -p runtime --test verify -- --include-ignored`. Expected: FAIL.
- [ ] **Step 4: Implement `verify.rs`.**
- [ ] **Step 5: Run.** Expected: PASS. If `false_claim_fails` and `supported_claim_verifies` both pass only at a τ other than 0.5, set the default τ to the midpoint and note it in `veritas.toml.example`.
- [ ] **Step 6: Commit** `feat(runtime): minicheck onnx verifier`.

### Task 9: Answer types, sub_llm_batch, synthesis, default plan

**Files:**
- Create: `crates/runtime/src/answer.rs`, `crates/runtime/src/events.rs`, `crates/runtime/src/subtask.rs`, `crates/runtime/src/synth.rs`, `crates/runtime/src/prompts.rs`
- Test: `crates/runtime/tests/subtask.rs`, `crates/runtime/tests/synth.rs`

**Interfaces:**
- Consumes: `LlmClient` (Task 6), `Engine` (Task 5), `Budget` (Task 7).
- Produces:
  - In `answer.rs`, serde types mirroring `answer.schema.json`: `Claim { text, page_ids, verdict: Option<Verdict>, score: Option<f32> }`, `Verdict { Verified, Unverified }`, `Conflict { claim_a, page_a, claim_b, page_b, conflict_type: ConflictType }`, `Status { Complete, DeadlineCut, Error }`, `Timings { engine, plan, sub_llm, synthesis, verify: u64 }`, `TraceEntry { tool, args, elapsed_ms, result_count }`, `Answer { question, deadline_ms, elapsed_ms, status, claims, conflicts, timings_ms, trace }`
  - In `events.rs`: `pub enum Event { Started, Tool(TraceEntry), Hits(Vec<PageId>), Claim(Claim), Verdict { index: usize, verdict: Verdict, score: f32 }, Error(String), Done(Answer) }`, serialised as `{"type": "...", ...}`
  - In `subtask.rs`: `pub struct SubTask { instruction: String, page_ids: Vec<PageId> }`, `pub struct Extracted { text: String, page_id: PageId, quote: String }`, `pub async fn sub_llm_batch(llm: &LlmClient, engine: &Engine, tasks: Vec<SubTask>, until: Instant) -> Vec<Extracted>`. Truncate to 4 tasks and 3 pages each. Run concurrently with `max_tokens: 150` and `response_format` = JSON schema `{"facts": [{"text", "page_id", "quote"}]}`. Drop facts whose `page_id` is not in that task. Tasks still running at `until` are cancelled and contribute nothing
  - `pub fn default_plan(hits: &[Hit], question: &str) -> Vec<SubTask>`: the top 8 hits as 4 tasks of 2 pages each
  - `pub fn contradiction_task(hits: &[Hit], question: &str) -> Option<SubTask>`: if the hits span ≥ 2 docs, one task over the best page from each of the top 3 docs, with instruction `prompts::CONTRADICTION`
  - In `synth.rs`: `pub async fn synthesize(llm: &LlmClient, question: &str, facts: &[Extracted], budget: &Budget, decode_tok_s: f32, on_claim: impl FnMut(Claim)) -> Vec<Claim>`. Streams JSON lines `{"text","page_ids"}` with `max_tokens = min(400, left(t_cut) × decode_tok_s)`. Lines whose page_ids are not in `facts` are dropped, as are malformed lines. The stream stops at `t_cut`
  - In `prompts.rs`: `const SYSTEM_ROOT, SUBTASK, CONTRADICTION, SYNTHESIS: &str`. Page text is rendered as `<page id="{page_id}">{body}</page>` (RT-R2)

- [ ] **Step 1: Write failing tests (mock LLM):**
  - `subtask_drops_foreign_page_ids`: a reply citing `x:p9` is dropped.
  - `subtask_caps_4_tasks_3_pages`: 6 tasks of 5 pages give the mock 4 requests, each with 3 `<page` tags.
  - `subtask_cancelled_at_until`: a mock with `Delay(5 s)` and `until = now + 200 ms` returns empty in < 300 ms.
  - `default_plan_shape`: 10 hits → 4 tasks × 2 pages.
  - `contradiction_task_needs_two_docs`.
  - `synthesis_drops_unshown_citations_and_bad_lines`: the mock streams 3 lines (valid, cites unshown page, `{bad`) → 1 claim.
  - `synthesis_max_tokens_from_budget`: the request's `max_tokens` is ≤ 400.
- [ ] **Step 2: Run** `cargo test -p runtime --test subtask --test synth`. Expected: FAIL.
- [ ] **Step 3: Implement the five files.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(runtime): sub_llm_batch, synthesis, default plan`.

### Task 10: Root tool loop and `ask`

**Files:**
- Create: `crates/runtime/src/tools.rs`, `crates/runtime/src/ask.rs`
- Test: `crates/runtime/tests/ask.rs`

**Interfaces:**
- Consumes: Tasks 5–9.
- Produces:
  - In `tools.rs`: `pub fn tool_schemas() -> Vec<serde_json::Value>` for `hybrid_search`, `lexical_scan`, `facts_lookup`, `sub_llm_batch` and `answer` (args and caps as in ARCHITECTURE.md §4), and `pub fn dispatch(engine: &Engine, call: &ToolCall) -> Result<(String /*tool result for the prompt*/, TraceEntry, Vec<PageId>)>`
  - In `ask.rs`: `pub struct RuntimeCfg { slots: usize /*4*/, tau: f32, budget: BudgetCfg, decode_tok_s: f32 }`, `pub struct Ctx { engine: Arc<Engine>, llm: LlmClient, verifier: Option<Arc<Verifier>>, cfg: RuntimeCfg }`, and `pub async fn ask(ctx: &Ctx, question: &str, deadline: Duration, tx: mpsc::Sender<Event>) -> Answer`

Flow:
1. Send `Started`.
2. Root turns (≤ 2): send `SYSTEM_ROOT` and the tool schemas first (byte-identical every call, RT-R1). Dispatch engine tools; a `sub_llm_batch` call, an `answer` call, or reaching `t_stop_plan` ends planning.
3. If no valid `sub_llm_batch` was produced, use `default_plan` over `hybrid_search(question, 20, 4)`, and add `contradiction_task` if applicable.
4. Run `sub_llm_batch` with `until = min(now + 7 s, t_stop_plan)`, then `synthesize`.
5. Each claim is sent to a verifier task over an mpsc channel. That task batches up to 8 claims or 200 ms and sends `Verdict` events.
6. At `deadline`, unscored claims are `Unverified`. Set `status`, fill `timings_ms`, send `Done(answer.clone())`.

LLM errors produce `Error` followed by `Done` with `Status::Error`. Contradiction-task output (`conflict_type` + two sides) maps to `conflicts`.

- [ ] **Step 1: Write failing tests (mock LLM + fixture engine; `#[ignore]` if the fixture engine needs BGE-M3):**
  - `happy_path_events_in_order`: the event types are `Started, Tool…, Hits, Claim…, Verdict…, Done`, and `status == Complete`.
  - `invalid_tool_call_falls_back_to_default_plan`: the mock returns a tool call to `nonexistent`; the answer still has claims.
  - `tiny_deadline_returns_on_time`: mock delays of 2 s and a deadline of 3 s → returns in ≤ 3.05 s with `status == DeadlineCut`.
  - `llm_down_returns_error_answer`: base_url is an unused port → `status == Error`, the last two events are `Error` then `Done`, returned in < 1 s.
  - `root_prompt_prefix_is_stable`: the first two root requests share an identical `messages[0]` and `tools`.
- [ ] **Step 2: Run** `cargo test -p runtime --test ask -- --include-ignored`. Expected: FAIL.
- [ ] **Step 3: Implement `tools.rs` and `ask.rs`.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(runtime): root tool loop and ask`.

### Task 11: CLI `ask`, `verify`, `serve`

**Files:**
- Modify: `crates/cli/src/main.rs`
- Create: `crates/cli/src/serve.rs`, `veritas.toml.example`
- Test: `crates/cli/tests/serve.rs`

**Interfaces:**
- Consumes: `runtime::ask::{Ctx, ask}`, `runtime::verify::Verifier`, `engine::Engine`.
- Produces:
  - `veritas ask "<q>" --deadline 20s [--json]` prints the answer (or the JSON).
  - `veritas verify --in claims.jsonl --out verdicts.jsonl` writes one `Claim` with verdict and score per line, in input order.
  - `veritas serve --index <dir> --port 7070 --llm <url>` serves `POST /ask` `{question, deadline_ms}` as `text/event-stream` (event name = type, data = JSON), `GET /page/{page_id}` (the Page JSON or 404), and `GET /health` (`{"ok": true, "pages": n}`).
  - Config: flags > `veritas.toml` > defaults. Keys: `llm_url`, `slots`, `deadline_ms`, `tau`, `index_dir`, `minicheck_dir`, `embed_cache_dir`.
  - On startup: `Engine::open`, `Verifier::load`, `llm.measure_decode_tok_s()` (if this fails, warn and use 45.0).

- [ ] **Step 1: Write failing tests** (start the axum app on port 0 with a fixture engine and mock LLM): `health_reports_pages`, `page_404_for_unknown`, `ask_streams_started_first_and_done_last`, `first_event_under_300ms`.
- [ ] **Step 2: Run** `cargo test -p cli`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit** `feat(cli): ask, verify, serve`.

### Task 12: Real-corpus integration and latency report

**Files:**
- Create: `docs/LATENCY.md`
- Modify: `veritas.toml.example` (measured `decode_tok_s`, τ)

**Interfaces:**
- Consumes: `data/pages.jsonl` and `data/facts.jsonl` from Member B (Plan B Tasks 4 and 6), and a running llama-server.

- [ ] **Step 1: Run** `veritas index --pages data/pages.jsonl --facts data/facts.jsonl --out data/index`. Expected: `BuildStats.pages ≥ 1000`, `secs ≤ 600`.
- [ ] **Step 2: Start llama-server** with the README command, then run `veritas serve`. Expected: `/health` returns `pages ≥ 1000`, and the cold start takes ≤ 3 s.
- [ ] **Step 3: Run the demo question set** (`demo/questions.txt` from Plan B) through `veritas ask --json` 3 times each. Record the p50/p95 for each stage from `timings_ms` in `docs/LATENCY.md`, alongside the SRS §5.1 budgets. Expected: total p95 ≤ 20 s, and 0 answers past the deadline.
- [ ] **Step 4: If any stage is over budget**, tune only the caps (tasks, pages per task, `max_tokens`, root turns) and re-run. Record what changed.
- [ ] **Step 5: Commit** `docs: measured latency on demo corpus`.
