# Configuration reference

All settings live in `veritas.toml` in the repository root (another file with `--config FILE`). `scripts/setup.sh`
writes one for your machine; every key has a default, so the file may be empty or missing. Command-line flags
(`--workspace`, `--llm`, `--index`) override it.

## Keys

### Answers

| Key | Default | Meaning |
|---|---|---|
| `deadline_ms` | `20000` | Time limit per answer. The runtime plans its token budget to it and returns by it, whatever happens. setup.sh sets 90000 on CPU-only machines. The app's `+`/`-` changes it per session |
| `direct_pages` | `8` | Pages read for each question. Each is read through a 2,000-character window centred on the question's terms. More pages: more recall, longer prompts, slower answers |
| `planner_turns` | `0` | Tool-calling turns the model gets to plan its own searches before answering. 0 uses the fixed plan (ledger rows, then hybrid search), the best setting for a 4B model; try 1-2 with a larger model ([QUERY.md](QUERY.md)) |
| `slots` | `2` | Parallel LLM requests one question may use (used by the planner path) |
| `tau` | `0.15` | Verifier threshold: a claim is ✓ when MiniCheck's support probability reaches it. Calibrated on labelled fixture claims; recalibrate if you change the verifier |

### Model server

| Key | Default | Meaning |
|---|---|---|
| `llm_url` | `http://127.0.0.1:8080` | Where the OpenAI-compatible model server listens |
| `llama_server` | none | Path to llama.cpp's `llama-server`. When set together with `model`, veritas starts the server itself whenever nothing answers at `llm_url` (log: `data/llama.log`) |
| `model` | none | Path to the GGUF model file |
| `llm_slots` | `2` | Parallel slots of a llama-server that veritas starts (`-np`). Background work (narrative facts, summaries) uses all but two, so questions always have a free slot |
| `llama_args` | `["-ngl", "99", "-c", "16384", "-ub", "256", "--jinja", "--reasoning-budget", "0"]` | Extra llama-server flags; veritas adds `-m`, `-np` and `--port` |

About `llama_args`:

- `-ngl 99` puts every layer on the GPU; `-ngl 0` for CPU only.
- `-c` is the total context, shared by the slots: keep `c / llm_slots ≥ 8192` (the largest prompt is about
  5k tokens). **On a 6-8 GB GPU keep `-c 16384`**: at 32768 the model server takes the memory the verifier
  needs, the verifier moves to the CPU, and answers slow from ~5 s to ~15 s.
- `--jinja` uses the chat template stored in the GGUF, so any chat model works.
- `--reasoning-budget 0` turns off "thinking" in Qwen3-style models; remove it for models without a thinking mode.

### Verifier and embedder

| Key | Default | Meaning |
|---|---|---|
| `minicheck_dir` | `models/minicheck` | Folder with the verifier's `model.onnx` and `tokenizer.json`. A sibling `<dir>-fp32` is used for the CPU fallback when present |
| `embed_model` | `BAAI/bge-m3` | fastembed model for new search indexes (Hugging Face name). Each index records its own model, so a change applies the next time a workspace is indexed |
| `embed_cache_dir` | `models/fastembed` | Where embedder weights are cached |

### Paths (set per workspace by `--workspace`)

| Key | Default | Meaning |
|---|---|---|
| `index_dir` | `data/index` | Search index |
| `corpus_dir` | `data/corpus` | Source PDFs, for opening pages in a viewer |
| `summary_path` | `data/summary.json` | Summary the app shows |
| `eval_dir` | `data/eval` | Benchmark results for the Eval screen |

`--workspace DIR` sets `index_dir = DIR/index`, `corpus_dir = DIR/corpus`, `summary_path = DIR/summary.json`.

## Environment variables

| Variable | Meaning |
|---|---|
| `VERITAS_EMBED_MODEL` | Overrides `embed_model` for the Python side (set by veritas for the pipeline it runs) |
| `VERITAS_EMBED_CACHE` | Overrides `embed_cache_dir` |
| `LLAMA_SERVER` | For `setup.sh`: use this llama-server instead of finding or downloading one |

## Examples

**A 12 GB+ GPU** (setup.sh writes this): more slots, so background work finishes faster.

```toml
llm_slots = 4
llama_args = ["-ngl", "99", "-c", "32768", "-ub", "256", "--jinja", "--reasoning-budget", "0"]
```

**CPU only**:

```toml
llm_slots = 1
deadline_ms = 90000
llama_args = ["-ngl", "0", "-c", "16384", "-ub", "256", "--jinja", "--reasoning-budget", "0"]
```

**A larger model** on a bigger GPU: see [MODELS.md](MODELS.md).

```toml
model = "/models/Qwen3-8B-Q4_K_M.gguf"
planner_turns = 1
```

**Your own model server** (vLLM, a llama-server on another machine): leave `llama_server` unset and point
`llm_url` at it. It must support OpenAI-style `/v1/chat/completions` with `response_format` JSON schemas.
