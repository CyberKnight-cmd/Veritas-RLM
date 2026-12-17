# Models and hardware

Veritas uses three models, each behind a narrow interface, so each can be swapped without touching code.

| Role | Default | Interface | Swap with |
|---|---|---|---|
| **LLM**: reads pages, writes claims, extracts narrative facts, summarises | Qwen3.5-4B, Q4_K_M GGUF (Apache-2.0) | llama.cpp `llama-server`, OpenAI-style `/v1/chat/completions`, JSON-schema constrained output | `model` and `llama_args` in `veritas.toml` |
| **Verifier**: checks every claim against its cited page | MiniCheck-DeBERTa-v3-Large (MIT), ONNX | `ort`, `(page chunk, claim) → P(supported)` | `minicheck_dir` and `tau` |
| **Embedder**: dense half of hybrid search | BGE-M3 (MIT), via fastembed | fastembed text model by Hugging Face name | `embed_model` (re-index) |

`scripts/setup.sh` downloads and configures all three. Everything runs offline after that; no API key, no network.

## The LLM

veritas talks to the model only through llama-server's chat API, with prompts that ask for JSON validated against a schema (llama.cpp turns the schema into a grammar, so even a small model cannot return malformed output). It measures the model's decode speed at start-up and sizes every token budget to the time left before the deadline, so a faster or slower model changes timing, not behaviour.

To use another GGUF chat model, point `veritas.toml` at it:

```toml
model = "/models/Qwen3-8B-Q4_K_M.gguf"
llama_args = ["-ngl", "99", "-c", "16384", "-ub", "256", "--jinja", "--reasoning-budget", "0"]
llm_slots = 2
```

- `--jinja` uses the chat template inside the GGUF, so any model with one works.
- `--reasoning-budget 0` turns off "thinking" for Qwen3-style models (claims must stream fast). Drop it for a model without a thinking mode.
- `-c` is the total context, split across `llm_slots` parallel slots. Each slot needs about 5k tokens for the largest prompt (8 page excerpts plus ledger rows), so keep `c / llm_slots ≥ 8192`. On a 6-8 GB GPU keep `-c 16384`: at 32768 the model server takes the memory the verifier needs, and every answer is verified on the CPU instead (about 9 s instead of under 1 s).
- `llm_slots`: background work (narrative facts, summaries) takes all but two slots, leaving two for questions. On a 6 GB card keep 2: more leaves no VRAM for the verifier, which then falls back to the CPU (about 20 s per answer instead of 1 s).

Another OpenAI-compatible server (vLLM, for example) should work if it supports `response_format` JSON schemas: start it yourself and set `llm_url`. This is untested; veritas checks llama-server's `/health`, so it will warn that no model server is running even when yours is.

## The verifier

`tools/export_minicheck.sh` exports MiniCheck to ONNX: fp16 on an NVIDIA GPU (about 830 MB, fits beside the LLM on 6 GB), fp32 on CPU otherwise. Any ONNX text-pair classifier with a `logits` output of shape `[batch, 2]` (index 1 = supported) can replace it: set `minicheck_dir` to its folder (`model.onnx` plus `tokenizer.json`) and recalibrate `tau`, the threshold for ✓. The calibration test (`cargo test -p runtime --test verify -- --ignored`) prints the score distribution on labelled fixture claims.

Before the model, the verifier also accepts a claim whose every figure appears on a cited page, on a line sharing a word with the claim (MiniCheck reads table rows poorly). That check is model-independent.

## The embedder

`embed_model` takes any text model fastembed supports, by Hugging Face name (for example `BAAI/bge-m3`, `intfloat/multilingual-e5-large`, `Xenova/bge-small-en-v1.5`); an unknown name fails with the full list. Each index records the embedder that built it (`index/vectors.meta.json`) and queries always use that one, so changing `embed_model` takes effect on the next index build (`veritas add` on the workspace) and can never mix vectors from two models.

## Hardware

| Machine | What setup.sh picks | Expect |
|---|---|---|
| NVIDIA GPU, 6-8 GB (tested: RTX 4050 Laptop) | llama.cpp CUDA build, all layers on GPU, 16k context, 2 slots, verifier on GPU | answers in 3-10 s; ~45-50 tok/s decode |
| NVIDIA GPU, 12 GB+ | same, 32k context, 4 slots | faster background work |
| AMD / Intel GPU (Vulkan) | llama.cpp Vulkan build | not yet tested |
| Apple silicon | llama.cpp Metal build | not yet tested |
| CPU only | llama.cpp CPU build, 1 slot, 90 s deadline | answers in tens of seconds; everything still works |

OCR (Docling) and embedding run on the CPU when the GPU is busy with the LLM, and always at low CPU priority, so the app stays responsive while documents are being processed.
