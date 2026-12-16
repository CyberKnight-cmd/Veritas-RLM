#!/usr/bin/env bash
# One-time offline export of MiniCheck-DeBERTa-v3-Large to ONNX for the Rust verifier (ort).
set -euo pipefail
OUT="${1:-models/minicheck}"
uvx --python 3.12 --from 'optimum[exporters,onnxruntime]' optimum-cli export onnx \
  --model lytang/MiniCheck-DeBERTa-v3-Large --task text-classification "$OUT"
ls -lh "$OUT"
