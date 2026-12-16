# demo/ (Member B)

The demo UI and the baseline comparison. This is where the PS's "what to show" list is met.
SRS: FR-DEMO-1…7, acceptance criteria §8.

```mermaid
flowchart LR
    subgraph UI
        SUM[Summary tab<br/>bullets + citations]
        ASK[Ask tab<br/>countdown, tool trace,<br/>claims + verdicts, timings]
        CON[Contradictions tab]
        CMP[Ours vs baseline tab]
        PV[Page viewer]
    end
    SJ[(summary.json)] --> SUM
    CT[(contradictions.jsonl)] --> CON
    API[veritas serve :7070] -->|SSE| ASK
    API -->|/page/id| PV
    SUM & ASK & CON -->|click citation| PV
    EV[eval script] --> CMP
```

## Requirements

| ID | Requirement |
|---|---|
| DEMO-R1 | The countdown starts when `/ask` is sent and uses the same `deadline_ms`. Show `elapsed_ms` and `status` when the answer arrives |
| DEMO-R2 | Show each claim's verdict: verified (plain), unverified (labelled warning). Never hide the label |
| DEMO-R3 | A citation opens the page text, and the source PDF page if available, with the cited quote highlighted |
| DEMO-R4 | Show the per-stage timing bar from `answer.timings_ms` |
| DEMO-R5 | `CORPUS.md`: lists the sources, page counts, scanned-page count and download links |

## Baseline and evaluation (`demo/eval/`)

```mermaid
flowchart LR
    P[(pages.jsonl)] --> CH[chunk 512 tokens] --> RET[top-k=8 by embedding] --> S1[summarise, same LLM] --> B[baseline summary]
    SJ[(summary.json)] --> O[our summary]
    G[(gold.jsonl<br/>≥100 hand-checked facts)] --> M{value present?}
    B --> M
    O --> M
    M --> R[fact recall: ours vs baseline<br/>+ citation precision<br/>+ contradiction recall]
```

| Metric | Definition |
|---|---|
| Fact recall | Share of gold facts whose `value` (normalised) appears in the summary |
| Citation precision | `verified` claims / all claims |
| Contradiction recall | Planted or known conflicts found / total |
| Latency | p50/p95 per stage over the demo question set |

## Hard questions to prepare (at least one of each)

1. Numeric: "What was X's net profit in FY2024 and how did it change from FY2023?"
2. Exception: "Under which conditions does clause Y not apply?"
3. Cross-document: "Do documents A and B agree on Z?"
