# Answering a question: the runtime in detail

What happens in the seconds between a question and a cited, verified answer (`crates/runtime/src/ask.rs`). The
document side is in [PIPELINE.md](PIPELINE.md).

```mermaid
sequenceDiagram
    autonumber
    participant U as App / API
    participant R as runtime
    participant E as engine
    participant L as llama-server
    participant V as verifier
    U->>R: question, deadline
    R-->>U: started
    R->>E: ledger rows for the question
    R->>E: hybrid search (BM25 + vectors)
    E-->>R: pages
    R-->>U: tool, hits
    R->>E: read a 2,000-char window of each of 8 pages
    R->>L: synthesis: ledger rows + 8 windows (streamed)
    loop each claim as it arrives
        L-->>R: {"text", "page_ids"}
        R-->>U: claim
        R->>V: claim vs its pages (batched)
        V-->>R: score
        R-->>U: verdict ✓ / ?
    end
    R-->>U: done (always before the deadline)
```

## 0. The deadline comes first

Before anything runs, the deadline is split into checkpoints (`deadline.rs`):

| Checkpoint | When (20 s deadline) | What stops there |
|---|---|---|
| `t_stop_plan` | deadline − 7.5 s | planning and page reading |
| `t_cut` | deadline − 1.5 s | writing: the model's stream is dropped |
| `deadline` | 20 s | verification: unchecked claims are returned as unverified |

The model's output budget is sized from the time left and its decode speed, measured once at start-up
(`max_tokens = seconds to t_cut × tokens per second`, at most 400). A slower or faster machine changes how much
the model writes, never whether the answer arrives on time. Each stage runs under `tokio::time::timeout_at`, so a
stuck call is dropped rather than waited for. On FinanceBench's 150 questions, the slowest answer took 20.03 s, measured at the client.

## 1. Ledger rows

The ledger is searched first (`FactsIndex::search`). Rows must match an entity the question names (a company,
a document's subject), and the question's other words must match the row's metric. When the question names a
year, rows for that year and the year before are required, and the named year is ranked higher. Up to 20 rows go
into the prompt as exact lines:

```
[3m-2018-10k:p60] 3M | capital expenditure | Purchases of PP&E | cash flow statement | FY2018 | (1,577) (= -1577000000 USD)
```

This is where the offline reading pays off: the figure, its period and its page are already known, from a page
that search might not have ranked. The pages of the first 3 rows also go on the reading list. Questions that
name no known entity (most questions about a single paper or report) get no rows and rely on search.

## 2. Hybrid search

`Engine::hybrid_search` runs BM25 (Tantivy) and dense search (BGE-M3, USearch) and fuses the two ranked lists
with weighted reciprocal-rank fusion (k = 60, dense weighted 3:1). At most 4 pages per document are kept when
there are many documents, so one long filing cannot crowd out the rest; with few documents the cap rises
(20 hits ÷ number of documents) so a single report still fills the reading list.

The reading list is the 3 ledger pages interleaved with the search hits, deduplicated, cut to `direct_pages`
(8).

## 3. Reading pages

Each page on the list is read through a 2,000-character window, the part of the page with the most distinct
question terms (`focus_window`); short pages are read whole. Eight windows plus the ledger rows fit one 8k-token
model slot with room for the answer.

Pages are always shown to the model under their `doc:page` handle. The model never sees an unlabelled passage,
which is what makes the citations exact.

(With `planner_turns > 0` the model first gets tool calls — `hybrid_search`, `lexical_scan`, `facts_lookup`,
`sub_llm_batch` — to plan its own reading, and `direct_pages = 0` switches to per-page extraction calls in
parallel. Both cost more time than they bought with a 4B model on FinanceBench, so they are off by default; see
[EVAL.md](EVAL.md).)

## 4. Writing claims

The synthesis prompt asks for one JSON object per line, one atomic claim each, citing only pages it was given:

```json
{"text": "The FY2019-FY2020 revenue growth rate was {= (9497578 - 4713500) / 4713500 * 100}%.", "page_ids": ["block-2020-10k:p56"]}
```

- **Arithmetic is not the model's job.** Every calculation is written as `{= expression}` and evaluated by the
  runtime (`evalexpr`) before the claim is shown. This one change was the largest single gain on FinanceBench's sample (13 to 19 of 50).
- **Citations are checked on arrival.** A claim citing a page the model was not given is dropped. A bare page
  ("p5") is mapped to the one page read with that number; if two documents have a p5, the claim is dropped.
- **Repeats are dropped.** Small models sometimes loop; a repeated claim is ignored, and two repeats in a row end
  the stream.
- Claims are streamed: each is sent to the app the moment its line is complete.

## 5. Verification

Every claim is checked against the pages it cites, while the model keeps writing (claims are batched: up to 8,
or whatever arrived within 200 ms).

1. **MiniCheck** (DeBERTa-v3-large, ONNX Runtime). Each cited page is split into ~400-token chunks, each prefixed
   with the document title; the claim is scored against every chunk and the best score is kept. A claim citing
   several pages is also scored against its best chunks joined. A score of at least `tau` (0.15, calibrated on
   labelled claims) is ✓.
2. **Figure check**, for claims MiniCheck scores below `tau` (it reads table rows poorly). The claim is accepted
   when every figure in it (years excluded) appears on a cited page:
   - on a line that shares a content word with the claim (so "revenue was 52" fails on a "Sales 52" row);
   - and, when the claim names a year, in that year's column: the year is on the row itself, or the figure sits
     under that year in the nearest header line above, counting columns from the right. "Revenue in 2024 was 80"
     fails where 80 is in the 2023 column.

The verifier runs on the GPU. If the GPU runs out of memory it moves to the CPU (an fp32 copy of the model, about
3× faster there than the fp16 one) for the rest of the session, with a one-line notice; answers still arrive by
the deadline, with fewer claims checked.

## 6. Done

At the deadline, or when writing and verification are both finished, the answer is assembled: claims with
verdicts and scores, ledger contradictions touching the rows used, per-stage timings, and the trace of every
lookup. Status is `complete`, or `deadline_cut` if writing or verification was cut. The shape is in
[API.md](API.md).

## Where the time goes (FinanceBench, free 6 GB GPU)

| Stage | Typical |
|---|---|
| Ledger + search + reading pages | 50-120 ms |
| Writing (first claim after ~1 s, streamed) | 5-7 s |
| Verification (overlaps writing) | 0.5-1 s after the last claim |
| **Answer** | **2-11 s; 8.9 s median on FinanceBench** |
