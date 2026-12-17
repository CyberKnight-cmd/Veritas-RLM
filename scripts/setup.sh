#!/usr/bin/env bash
# From a fresh clone to a working Veritas, in one command:   scripts/setup.sh
#
# Installs what is missing (build tools, Rust, uv), builds veritas, fetches llama-server (a prebuilt
# llama.cpp for your GPU, or CPU), the LLM (Qwen3.5-4B Q4_K_M, Apache-2.0), the MiniCheck verifier (MIT)
# and the BGE-M3 embedder, then writes veritas.toml. Safe to re-run: every step skips what is done.
# Linux (x86_64, arm64) and macOS (Apple silicon). On Windows, run it inside WSL2 (Ubuntu).
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
LLAMA_TAG=b13385
MODEL_URL=https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf
MODEL=models/llm/Qwen3.5-4B-Q4_K_M.gguf

step() { printf '\n\033[1;34m==> %s\033[0m\n' "$*"; }
ok() { printf '    \033[32m✓\033[0m %s\n' "$*"; }
warn() { printf '    \033[33m!\033[0m %s\n' "$*"; }
die() { printf '\n\033[1;31mxx %s\033[0m\n' "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }
fetch() { # url dest: resumable, atomic
  mkdir -p "$(dirname "$2")"
  curl -fL --retry 3 -C - -o "$2.part" "$1" && mv "$2.part" "$2"
}

OS=$(uname -s)
ARCH=$(uname -m)
GPU=cpu
if have nvidia-smi && nvidia-smi >/dev/null 2>&1; then
  GPU=cuda
elif [ "$OS" = Darwin ]; then
  GPU=metal
elif grep -q 'libvulkan.so.1' < <(ldconfig -p 2>/dev/null) && ls /dev/dri/renderD* >/dev/null 2>&1; then
  GPU=vulkan
fi
VRAM_MB=0
[ "$GPU" = cuda ] && VRAM_MB=$(nvidia-smi --query-gpu=memory.total --format=csv,noheader,nounits | head -1 | tr -d ' ')
echo "Veritas setup: $OS/$ARCH, accelerator: $GPU${VRAM_MB:+ (${VRAM_MB} MB)}"

step "1/8 System build tools"
missing=()
for t in curl git tar cc c++ cmake pkg-config; do have "$t" || missing+=("$t"); done
if [ "$OS" = Linux ] && ! pkg-config --exists openssl 2>/dev/null; then missing+=(openssl-headers); fi
if [ ${#missing[@]} -gt 0 ]; then
  warn "missing: ${missing[*]}"
  SUDO=$([ "$(id -u)" = 0 ] && echo "" || echo sudo)
  if have apt-get; then $SUDO apt-get update && $SUDO apt-get install -y curl git tar build-essential cmake pkg-config libssl-dev
  elif have dnf; then $SUDO dnf install -y curl git tar gcc gcc-c++ make cmake pkgconf-pkg-config openssl-devel
  elif have pacman; then $SUDO pacman -S --needed --noconfirm curl git tar base-devel cmake pkgconf openssl
  elif have zypper; then $SUDO zypper install -y curl git tar gcc gcc-c++ make cmake pkg-config libopenssl-devel
  elif have brew; then brew install cmake pkg-config git
  elif [ "$OS" = Darwin ]; then xcode-select --install || true; die "install Homebrew (https://brew.sh), then re-run"
  else die "install: a C/C++ compiler, cmake, pkg-config, git, curl and OpenSSL headers, then re-run"
  fi
fi
ok "compiler, cmake, pkg-config, git, curl"

step "2/8 Rust"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
if ! have cargo; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  . "$HOME/.cargo/env"
fi
ok "$(cargo --version)"

step "3/8 uv and Python packages (ingest, ledger, OCR)"
export PATH="$HOME/.local/bin:$PATH"
have uv || curl -LsSf https://astral.sh/uv/install.sh | sh
uv sync --frozen
ok "$(uv --version); Python environment in .venv"

step "4/8 Build veritas"
cargo build --release
ok "target/release/veritas"

step "5/8 llama-server"
LLAMA=${LLAMA_SERVER:-}
[ -z "$LLAMA" ] && have llama-server && LLAMA=$(command -v llama-server)
[ -z "$LLAMA" ] && [ -x models/llama.cpp/llama-server ] && LLAMA=$ROOT/models/llama.cpp/llama-server
if [ -z "$LLAMA" ]; then
  base=https://github.com/ggml-org/llama.cpp/releases/download/$LLAMA_TAG
  case "$OS/$ARCH/$GPU" in
    Darwin/arm64/*) pkgs=("llama-$LLAMA_TAG-bin-macos-arm64.tar.gz") ;;
    Linux/x86_64/cuda)
      # CUDA 13 builds need a driver that reports CUDA >= 13; otherwise the 12.8 build.
      cv=$(nvidia-smi | grep -oE 'CUDA Version: [0-9]+' | grep -oE '[0-9]+$' || echo 12)
      cu=$([ "${cv:-12}" -ge 13 ] && echo 13.5 || echo 12.8)
      pkgs=("llama-$LLAMA_TAG-bin-ubuntu-cuda-$cu-x64.tar.gz" "cudart-llama-$LLAMA_TAG-bin-ubuntu-cuda-$cu-x64.tar.gz") ;;
    Linux/x86_64/vulkan) pkgs=("llama-$LLAMA_TAG-bin-ubuntu-vulkan-x64.tar.gz") ;;
    Linux/x86_64/*) pkgs=("llama-$LLAMA_TAG-bin-ubuntu-x64.tar.gz") ;;
    Linux/aarch64/*) pkgs=("llama-$LLAMA_TAG-bin-ubuntu-arm64.tar.gz") ;;
    *) die "no prebuilt llama.cpp for $OS/$ARCH: build llama-server (https://github.com/ggml-org/llama.cpp) and re-run with LLAMA_SERVER=/path/to/llama-server" ;;
  esac
  mkdir -p models/llama.cpp
  for p in "${pkgs[@]}"; do
    fetch "$base/$p" "models/llama.cpp/$p"
    tar xzf "models/llama.cpp/$p" -C models/llama.cpp --strip-components=1
    rm -f "models/llama.cpp/$p"
  done
  LLAMA=$ROOT/models/llama.cpp/llama-server
fi
"$LLAMA" --version >/dev/null 2>&1 || die "$LLAMA does not run here; set LLAMA_SERVER=/path/to/a working llama-server and re-run"
ok "$LLAMA"

step "6/8 LLM weights (Qwen3.5-4B Q4_K_M, ~2.7 GB)"
[ -f "$MODEL" ] || fetch "$MODEL_URL" "$MODEL"
ok "$MODEL"

step "7/8 Verifier (MiniCheck, exported to ONNX)"
[ -f models/minicheck/model.onnx ] || bash tools/export_minicheck.sh models/minicheck
# The fp16 export fits the GPU; when the GPU is full the verifier falls back to the CPU, where fp32 is ~3x faster.
if [ "$(wc -c < models/minicheck/model.onnx)" -lt 1200000000 ] && [ ! -f models/minicheck-fp32/model.onnx ]; then
  bash tools/export_minicheck.sh models/minicheck-fp32 --cpu
fi
ok "models/minicheck"

step "8/8 Configuration"
if [ ! -f veritas.toml ]; then
  case "$GPU" in
    cpu) ngl=0; slots=1; ctx=16384; deadline=90000 ;;   # CPU-only: slow but complete answers
    *) ngl=99; deadline=20000
       # 8k tokens a slot; on 6-8 GB cards a bigger context leaves the verifier no VRAM (it falls back to the slow CPU).
       if [ "${VRAM_MB:-0}" -ge 12000 ]; then slots=4; ctx=32768; else slots=2; ctx=16384; fi ;;
  esac
  cat > veritas.toml <<EOF
# Written by scripts/setup.sh; see docs/MODELS.md to swap models.
llama_server = "$LLAMA"
model = "$ROOT/$MODEL"
llm_slots = $slots
llama_args = ["-ngl", "$ngl", "-c", "$ctx", "-ub", "256", "--jinja", "--reasoning-budget", "0"]
deadline_ms = $deadline
EOF
  ok "veritas.toml written"
else
  ok "veritas.toml kept (delete it and re-run to regenerate)"
fi

step "Warm-up: download the BGE-M3 embedder (~2.3 GB) and index the fixture set"
tmp=$(mktemp -d)
VERITAS_EMBED_CACHE=models/fastembed target/release/veritas index --pages contracts/fixtures/pages.jsonl --out "$tmp" >/dev/null
rm -rf "$tmp"
ok "embedder ready"

cat <<'EOF'

All set. Try it:

  scripts/get-sample.sh                                   # ~1,800 pages of Indian budget documents and 1950s RBI scans
  target/release/veritas open data/testset/india-finance  # or any folder / PDF of your own

veritas starts the model server itself; the app opens as soon as the pages are searchable.
EOF
