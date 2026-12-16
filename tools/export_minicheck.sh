#!/usr/bin/env bash
# One-time export of MiniCheck-DeBERTa-v3-Large (MIT) to ONNX for the Rust verifier (ort).
# With an NVIDIA GPU: fp16 (~830 MB), which fits on a 6 GB card next to llama-server.
# Without one (or if the GPU export fails): fp32 (~1.7 GB) on CPU, which ort runs on CPU too.
set -euo pipefail
OUT="${1:-models/minicheck}"   # add --cpu as the second argument to force the fp32 CPU export
export_onnx() {
  uvx --python 3.12 --with accelerate --from 'optimum[exporters,onnxruntime]' optimum-cli export onnx \
    --model lytang/MiniCheck-DeBERTa-v3-Large --task text-classification "$@" "$OUT"
}
if [ "${2:-}" != --cpu ] && command -v nvidia-smi >/dev/null 2>&1 && nvidia-smi >/dev/null 2>&1 && export_onnx --device cuda --dtype fp16; then
  echo "MiniCheck exported (fp16, GPU)"
else
  rm -rf "$OUT"
  export_onnx
  echo "MiniCheck exported (fp32, CPU)"
fi
ls -lh "$OUT"
