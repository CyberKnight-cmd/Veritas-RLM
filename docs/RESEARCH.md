# Prior work: what produced their results, and what we measure against

This covers the works in our original research (RLM, CacheBlend, MiniCheck, Docling, Chain-of-Agents, GraphRAG), plus three benchmarks that match PS3 directly: FinanceBench, SummHay and Loong. For each one it notes the data, the baselines, the cause of the gain, and what we take from it.

## 1. Summary table

| Work | Data it was measured on | Baselines | Headline result | What actually caused it |
|---|---|---|---|---|
| **RLM** (arXiv 2512.24601) | S-NIAH (50 tasks); **BrowseComp-Plus, 1,000 documents, 6–11 M tokens**, 150 multi-hop questions; OOLONG (131k tokens, aggregation); OOLONG-Pairs (pairwise, O(n²)); LongBench-v2 CodeQA | Base model with the full context; compaction / summary agent; CodeAct + BM25; CodeAct with sub-calls; Claude Code / OpenCode | BrowseComp-Plus: **91.3 %** (RLM, GPT-5) vs **70.5 %** for compaction. OOLONG-Pairs F1: **76 %** vs **0.1 %** for the base model. Similar or lower cost | (1) The model gets a *handle* to the corpus and never has it pasted into its prompt; (2) sub-LM calls run on programmatically chosen slices; (3) outputs are built up outside the context. **Their stated weakness is latency from sequential sub-calls**, plus brittleness with weak coding models |
| **CacheBlend** (EuroSys '25, arXiv 2405.16444) | 2WikiMQA (200), MuSiQue (150), SAMSum (200), MultiNews (60); 6 retrieved chunks of 512 tokens | Full KV recompute, prefix caching, full KV reuse (PromptCache), MapReduce, MapRerank | **TTFT 2.2–3.3× faster**, throughput 2.8–5×, quality drop 0.01–0.03 F1/ROUGE-L | Reuses per-chunk KV caches and recomputes only about **15 %** of tokens to restore cross-chunk attention; KV loading is pipelined with recompute. Mistral-7B, Yi-34B, Llama-70B on vLLM |
| **MiniCheck** (EMNLP '24, arXiv 2404.10774) | LLM-AggreFact: 10 datasets, about 13k human-labelled (document, claim) pairs | GPT-4, Claude-3 Opus, AlignScore, SummaC | Balanced accuracy: **FT5 74.7 %, DeBERTa-L 72.6 %**, GPT-4 75.3 %, AlignScore 70.4 %. About **400× cheaper** than GPT-4 | **35k training examples**: 14k synthetic ones made with GPT-4 to need multi-sentence reasoning (C2D + D2C) plus 21k ANLI. Splitting claims into atomic facts at inference added only +0.3 %, so they advise against it |
| **Chain-of-Agents** (NeurIPS '24, arXiv 2406.02818) | HotpotQA, MuSiQue, NarrativeQA, Qasper, QuALITY, QMSum, GovReport, BookSum, RepoBench-P (4k–108k tokens on average) | Full-context ("Vanilla") up to 200k tokens; RAG | Up to +10 %; about +100 % over Vanilla beyond 400k tokens | Workers read the whole input in sequence, so nothing is skipped. Gains are largest **when RAG misses the gold chunk**. The cost is many sequential LLM calls, so high latency |
| **GraphRAG** (arXiv 2404.16130) | Podcast transcripts (about 1 M tokens), news (about 1.7 M tokens) | Vector RAG (semantic search), map-reduce over raw text | LLM-judge win rate against vector RAG: **72–83 % comprehensiveness**, 62–82 % diversity | Reads *every* chunk offline into an entity graph with community summaries, so "global" questions see the whole corpus. The cost is expensive LLM indexing; judged by an LLM, not against ground truth |
| **Docling** | DocLayNet / the Docling technical report | — | Layout + TableFormer conversion, about 0.5–2 s per page on GPU/CPU | Its layout and table models. **On born-digital 10-Ks the text layer is already there, so most of that cost isn't needed** (see §3) |
| **FinanceBench** (arXiv 2311.11944) | **10,231 questions over 360 public SEC filings**; 150 open-source questions with **gold answer + document + page**; human-graded | Closed book; one vector store shared by all filings; one store per filing; long context (filing in the prompt, cut at about 100k tokens); oracle (gold pages) | GPT-4-Turbo: closed book **9 %**, shared store **19 %**, store per filing 50 %, long context **79 %**, oracle **85 %**. Llama2 shared store: 19 % correct, **70 % wrong** | The gap between shared-store RAG and the oracle is **retrieval**: top-k chunks (LangChain + Chroma + ada-002) miss the page. When the model is shown the right page, accuracy reaches 85 % |
| **SummHay** (arXiv 2407.01370) | Synthetic "haystacks" of about 100 documents / 100k tokens with planted insights | Long-context LLMs, RAG with several retrievers, oracle; humans | Best system **about 36** joint score vs humans **56.1**; full context without retrieval **< 20** | **Coverage and citation pull against each other**: long context covers more but cites badly, RAG cites well but misses insights. A better reranker helped the most |
| **Loong** (arXiv 2406.17419) | 1,600 multi-document tasks over financial reports, legal cases and papers, 10k–250k tokens | Long-context LLMs with and without RAG | RAG made results *worse*; even with top-k = 50, **document recall was only 64 %** | Evidence is spread evenly across documents, so top-k retrieval drops some of it ("context fragmentation") |

## 2. What the evidence says for PS3

1. **Retrieval misses are the main failure** (FinanceBench 19 % vs 85 %, Loong 64 % recall, Chain-of-Agents' gains when RAG misses). Our design answers this with BM25 + dense + regex fused by RRF, `per_doc_cap`, and the offline fact ledger, which reads every page once.
2. **Reading everything works, but it's slow or costly** (Chain-of-Agents, GraphRAG, the RLM base model). We pay that cost **once, offline** (the ledger) and keep each query on a small handle-based budget. This is the RLM idea with a hard deadline added.
3. **Citations need their own check** (SummHay). MiniCheck shows a 0.4B DeBERTa is close to GPT-4 at that job, and it's what our verifier uses.
4. **CacheBlend's speedup needs vLLM + LMCache.** On our 6 GB laptop with llama.cpp we don't have it; `-np 4` slot reuse and the short ≤ 3-page sub-prompts are what we use instead. We don't claim CacheBlend numbers.

## 3. Our evaluation setup, copied from FinanceBench

| | FinanceBench paper | Ours |
|---|---|---|
| Corpus | 360 filings (shared store) | **the 84 filings the 150 open-source questions cite: 12,013 pages**, all in one index (= "shared store", the hard, realistic setting) |
| Questions | 150 open-source, human-graded | the same 150; answers graded against the gold answer (numeric tolerance ±1 % and an LLM/manual check for text) |
| Extra metric | — | **page-citation hit rate**: does any cited `doc:page` equal a gold evidence page (gold `evidence_page_num` is 0-based, so ours = gold + 1; ±1 tolerance because extraction can shift page breaks) |
| Baseline | Shared vector store: 19 % (GPT-4-Turbo), 19 % (Llama2) | **chunk-and-summarise on the same Qwen3.5-4B**: dense top-k chunks → one LLM call; plus the paper's numbers as external reference points |
| Latency | not reported | p50/p95 per stage under the deadline |

Ingest: born-digital pages use the PDF text layer directly (pdfium). Pages with < 50 text characters are routed to Docling OCR. FinanceBench's own `evidence_text_full_page` is a plain text-layer extraction, so this matches how the gold evidence was produced.

## Sources

- RLM: https://arxiv.org/abs/2512.24601
- CacheBlend: https://arxiv.org/abs/2405.16444
- MiniCheck: https://arxiv.org/abs/2404.10774
- Chain-of-Agents: https://arxiv.org/abs/2406.02818
- GraphRAG: https://arxiv.org/abs/2404.16130
- FinanceBench: https://arxiv.org/abs/2311.11944 · https://github.com/patronus-ai/financebench
- SummHay: https://arxiv.org/abs/2407.01370
- Loong: https://arxiv.org/abs/2406.17419
