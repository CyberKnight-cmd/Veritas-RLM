# Troubleshooting

## What Veritas handles by itself

These are not errors; each is a fallback that keeps things working, tested on real failures:

| Situation | What happens | What you see |
|---|---|---|
| No model server running | veritas starts llama-server from `veritas.toml` and waits until it is healthy | `starting the model server.... ready` |
| GPU full when the verifier loads, or mid-run | verifier moves to the CPU (fp32 copy) for the session | `verifier: GPU busy, using CPU (…)` once; answers verify more slowly |
| GPU full during OCR | OCR continues on the CPU for the rest of the run | nothing; slower OCR |
| A file is not a readable PDF | skipped, the rest are processed | `could not read <file>: …` |
| A scanned page (no text layer) | OCR'd automatically | `ipcc_syr.pdf: 81 pages (7 scanned)` |
| A document re-added unchanged | conversion read from cache, index reused | seconds instead of minutes |
| The pipeline was interrupted | the next `add` resumes: cached conversions, pages already read are skipped | |
| Background work while you ask | it runs at low CPU priority, on all model slots but two, verifying on the CPU | questions stay fast |
| The model cites "p5" instead of "report:p5" | mapped to the one page read with that number | nothing |
| The model loops on one sentence | repeats dropped, stream ended | nothing |
| Writing or verification runs long | cut at the deadline, written claims kept | `DeadlineCut`, some claims `?` |
| The narrative pass fails on a page | the page is logged in `facts.llm.jsonl.failed`, the rest continue | |

## Problems and fixes

**`no search index at … yet`**
The workspace has no index: add documents (`veritas add <PDFs> --workspace <dir>`), or wait for the add that is
running to reach "ready for questions".

**`warning: no model server at http://127.0.0.1:8080`**
`veritas.toml` has no `llama_server` / `model`. Re-run `scripts/setup.sh` (it writes them), or start a model
server yourself and set `llm_url`.

**`the model server did not come up in 3 minutes; see data/llama.log`**
Look at the end of `data/llama.log`. Common causes: the model path is wrong; the port is taken by another program
(change `llm_url`); out of GPU memory (lower `-c` in `llama_args`, or `-ngl` to put fewer layers on the GPU).

**Answers are slow (15 s or more) or often `DeadlineCut` on a GPU machine**
Look for `verifier: GPU busy, using CPU` at start-up: the verifier did not fit next to the model.
- On a 6-8 GB card keep `-c 16384` in `llama_args` (setup.sh's default). 32768 leaves no room for the verifier.
- Close other programs holding GPU memory (`nvidia-smi` lists them), including a second `veritas` app.
- Raise the deadline (`+` in the app, or `deadline_ms`).

**An answer is wrong**
Open the cited page (`o`). The commonest cause is the right page read from the wrong row or column of a dense
table; claims the verifier did not confirm (`?`) deserve the first look. Naming the document or the exact term
in the question helps on large sets. The Ledger screen shows every extracted row for a term across all documents.

**An answer says the documents do not mention it, but they do**
Search found the wrong pages. Try the exact wording the document uses, or name the document. Questions that need
one figure from a long table are found more reliably once the background ledger pass has finished.

**The Summary screen is empty**
It appears a minute or two after the documents become searchable (first summary), and is replaced by the full
summary when the background pass ends. `veritas add` prints `ledger and summary ready` when it is done.

**OCR is slow**
About 14 scanned pages a minute on an 8-core laptop CPU. It is done once per file (cached by content).

**`uv sync` or the build fails in setup.sh**
Re-run `scripts/setup.sh`; it resumes. For a corporate proxy, set `HTTPS_PROXY`. For Python packages, delete
`.venv` and re-run. For the Rust build, `rustup update`.

**Windows**
Run `scripts\setup.ps1` from PowerShell (`powershell -ExecutionPolicy Bypass -File scripts\setup.ps1`); WSL2 is
not needed. If the build fails with a linker error, the Visual Studio C++ Build Tools are missing or incomplete:
install the "Desktop development with C++" workload and re-run. The verifier's GPU export needs an NVIDIA driver
that reports CUDA 12 or 13 (`nvidia-smi`); without it setup exports the CPU model and everything still works.
Use Windows Terminal, so that dropping a file onto the window pastes its path.

## Logs

| File | |
|---|---|
| `data/llama.log` | the model server veritas started |
| `data/tui.log` | the app |
| `data/serve.log` | if you redirect `veritas serve` there |
| `<workspace>/facts.llm.jsonl.failed` | pages the narrative pass could not read |
