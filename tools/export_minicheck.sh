#!/usr/bin/env bash
# One-time offline export of MiniCheck-DeBERTa-v3-Large to fp16 ONNX for the Rust verifier (ort).
# fp16 (~830 MB) is what fits on a 6 GB GPU next to llama-server.
set -euo pipefail
OUT="${1:-models/minicheck}"
uvx --python 3.12 --with accelerate --from 'optimum[exporters,onnxruntime]' optimum-cli export onnx \
  --model lytang/MiniCheck-DeBERTa-v3-Large --task text-classification --device cuda --dtype fp16 "$OUT"
ls -lh "$OUT"
