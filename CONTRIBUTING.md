# Contributing

Two people, two halves, one contract folder.

## Getting started

```bash
scripts/setup.sh                                  # toolchains, build, models, veritas.toml
cargo test --workspace && uv run pytest           # fast suites (no models needed)
cargo test --workspace -- --ignored               # model-backed suites (BGE-M3, MiniCheck; GPU timing tests)
```

## Branches

```mermaid
gitGraph
    commit id: "docs + contracts"
    branch engine/search
    branch ingest/router
    checkout engine/search
    commit id: "tantivy index"
    commit id: "hybrid_search"
    checkout ingest/router
    commit id: "page router"
    commit id: "docling pages.jsonl"
    checkout main
    merge engine/search
    merge ingest/router
    branch contracts/facts-v2
    commit id: "schema change"
    checkout main
    merge contracts/facts-v2
```

| Prefix | Who | Touches |
|---|---|---|
| `engine/<topic>` | Member A | `crates/**` |
| `ingest/<topic>` | Member B | `ingest/`, `ledger/`, `demo/` |
| `contracts/<topic>` | either | `contracts/**`, needs **both** approvals |

Rules:
1. `main` always builds and passes tests. Merge with a PR only.
2. Never edit the other member's folders in your branch. If you need something from them, open an issue or a `contracts/` PR.
3. Build against `contracts/fixtures/`, not against the other member's live output. This is what lets you work in parallel.
4. A schema change bumps `schema_version` in the schema file and updates the fixtures in the same PR.
5. Keep PRs small: one primitive or one pipeline stage each.

## Definition of done (per PR)

- Tests pass: `cargo test` for `crates/`, `pytest` for `ingest/` and `ledger/`.
- Output validates against `contracts/*.schema.json`.
- If the change is on the query path, the PR description includes the measured latency against the budget in [docs/SRS.md](docs/SRS.md#5-latency-requirements).

## Local data (never committed)

`data/` (corpus, pages.jsonl, indexes), `models/`, `target/`, `.venv/`.
