# From a fresh clone to a working Veritas on Windows, in one command (PowerShell, from the repo folder):
#
#   powershell -ExecutionPolicy Bypass -File scripts\setup.ps1
#
# The Windows twin of scripts/setup.sh: installs what is missing (Visual Studio C++ build tools, Git, CMake,
# Rust, uv), builds veritas, fetches llama-server (a prebuilt llama.cpp for your GPU, or CPU), the LLM
# (Qwen3.5-4B Q4_K_M, Apache-2.0), the MiniCheck verifier (MIT) and the BGE-M3 embedder, then writes
# veritas.toml. Safe to re-run: every step skips what is done. Windows 10/11, x64 or arm64.
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"  # Invoke-WebRequest is many times slower with its progress bar
Set-Location (Split-Path -Parent $PSScriptRoot)
$ROOT = (Get-Location).Path
$LLAMA_TAG = "b13385"
$MODEL_URL = "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf"
$MODEL = "models\llm\Qwen3.5-4B-Q4_K_M.gguf"

function Step($m) { Write-Host ""; Write-Host "==> $m" -ForegroundColor Blue }
function Ok($m) { Write-Host "    + $m" -ForegroundColor Green }
function Warn($m) { Write-Host "    ! $m" -ForegroundColor Yellow }
function Die($m) { Write-Host ""; Write-Host "xx $m" -ForegroundColor Red; exit 1 }
function Have($c) { [bool](Get-Command $c -ErrorAction SilentlyContinue) }
function Refresh-Path {
    $env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User") +
        ";$env:USERPROFILE\.cargo\bin;$env:USERPROFILE\.local\bin"
}
function Fetch($url, $dest) {  # resumable, atomic (curl.exe ships with Windows 10 1803 and later)
    New-Item -ItemType Directory -Force (Split-Path -Parent $dest) | Out-Null
    & curl.exe -fL --retry 3 -C - -o "$dest.part" $url
    if ($LASTEXITCODE -ne 0) { Die "download failed: $url" }
    Move-Item -Force "$dest.part" $dest
}
function Winget-Install($id, $extra) {
    if (-not (Have winget)) { Die "winget is missing (install 'App Installer' from the Microsoft Store), or install $id yourself, then re-run" }
    $wargs = @("install", "--id", $id, "-e", "--accept-source-agreements", "--accept-package-agreements") + $extra
    & winget @wargs
    Refresh-Path
}

$ARCH = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }
$GPU = "cpu"
$VRAM_MB = 0
if ((Have nvidia-smi) -and (& nvidia-smi 2>$null)) {
    $GPU = "cuda"
    $VRAM_MB = [int]((& nvidia-smi --query-gpu=memory.total --format=csv,noheader,nounits | Select-Object -First 1).Trim())
} elseif (Test-Path "$env:WINDIR\System32\vulkan-1.dll") {
    $GPU = "vulkan"  # AMD and Intel drivers install the Vulkan loader
}
$vram = if ($VRAM_MB) { " ($VRAM_MB MB)" } else { "" }
Write-Host "Veritas setup: Windows/$ARCH, accelerator: $GPU$vram"

Step "1/8 System build tools"
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$msvc = (Test-Path $vswhere) -and (& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if (-not $msvc) {
    Warn "missing: Visual Studio C++ build tools (Rust and the C++ parts of the search index need them; ~5 GB)"
    Winget-Install "Microsoft.VisualStudio.2022.BuildTools" @("--override", "--wait --quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended")
}
if (-not (Have git)) { Winget-Install "Git.Git" @() }
if (-not (Have cmake)) { Winget-Install "Kitware.CMake" @() }
if (-not (Have curl.exe)) { Die "curl.exe is missing; Windows 10 1803 or later ships it" }
Ok "C++ build tools, git, cmake, curl"

Step "2/8 Rust"
Refresh-Path
if (-not (Have cargo)) {
    $init = "$env:TEMP\rustup-init.exe"
    $rarch = if ($ARCH -eq "arm64") { "aarch64" } else { "x86_64" }
    Invoke-WebRequest "https://static.rust-lang.org/rustup/dist/$rarch-pc-windows-msvc/rustup-init.exe" -OutFile $init
    & $init -y --profile minimal
    Refresh-Path
}
Ok (& cargo --version)

Step "3/8 uv and Python packages (ingest, ledger, OCR)"
if (-not (Have uv)) {
    Invoke-RestMethod https://astral.sh/uv/install.ps1 | Invoke-Expression
    Refresh-Path
}
# pyproject.toml takes torch from PyTorch's CUDA index on Windows (PyPI's Windows wheels are CPU-only).
& uv sync --frozen
if ($LASTEXITCODE -ne 0) { Die "uv sync failed" }
Ok "$(& uv --version); Python environment in .venv"

Step "4/8 Build veritas"
& cargo build --release
if ($LASTEXITCODE -ne 0) { Die "cargo build failed" }
Ok "target\release\veritas.exe"

Step "5/8 llama-server"
$LLAMA = $env:LLAMA_SERVER
if (-not $LLAMA -and (Have llama-server)) { $LLAMA = (Get-Command llama-server).Source }
if (-not $LLAMA) {
    $found = Get-ChildItem -Recurse -Filter llama-server.exe "models\llama.cpp" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($found) { $LLAMA = $found.FullName }
}
if (-not $LLAMA) {
    $base = "https://github.com/ggml-org/llama.cpp/releases/download/$LLAMA_TAG"
    switch ("$ARCH/$GPU") {
        "x64/cuda" {
            # CUDA 13 builds need a driver that reports CUDA >= 13; otherwise the 12.4 build.
            $cv = 12
            $m = (& nvidia-smi | Select-String -Pattern "CUDA Version: (\d+)" | Select-Object -First 1)
            if ($m) { $cv = [int]$m.Matches[0].Groups[1].Value }
            $cu = if ($cv -ge 13) { "13.5" } else { "12.4" }
            $pkgs = @("llama-$LLAMA_TAG-bin-win-cuda-$cu-x64.zip", "cudart-llama-bin-win-cuda-$cu-x64.zip")
        }
        "x64/vulkan" { $pkgs = @("llama-$LLAMA_TAG-bin-win-vulkan-x64.zip") }
        "x64/cpu" { $pkgs = @("llama-$LLAMA_TAG-bin-win-cpu-x64.zip") }
        "arm64/vulkan" { $pkgs = @("llama-$LLAMA_TAG-bin-win-vulkan-arm64.zip") }
        default { $pkgs = @("llama-$LLAMA_TAG-bin-win-cpu-arm64.zip") }
    }
    New-Item -ItemType Directory -Force "models\llama.cpp" | Out-Null
    foreach ($p in $pkgs) {
        Fetch "$base/$p" "models\llama.cpp\$p"
        Expand-Archive -Force "models\llama.cpp\$p" "models\llama.cpp"
        Remove-Item "models\llama.cpp\$p"
    }
    $found = Get-ChildItem -Recurse -Filter llama-server.exe "models\llama.cpp" | Select-Object -First 1
    if (-not $found) { Die "llama-server.exe not found in the download; set LLAMA_SERVER=C:\path\to\llama-server.exe and re-run" }
    $LLAMA = $found.FullName
    # The CUDA runtime zip unpacks beside the zips; llama-server needs its DLLs in its own folder.
    Get-ChildItem "models\llama.cpp\*.dll" | Where-Object { $_.DirectoryName -ne $found.DirectoryName } | Move-Item -Force -Destination $found.DirectoryName
}
& $LLAMA --version *> $null
if ($LASTEXITCODE -ne 0) { Die "$LLAMA does not run here; set LLAMA_SERVER=C:\path\to\a working llama-server.exe and re-run" }
Ok $LLAMA

Step "6/8 LLM weights (Qwen3.5-4B Q4_K_M, ~2.7 GB)"
if (-not (Test-Path $MODEL)) { Fetch $MODEL_URL $MODEL }
Ok $MODEL

Step "7/8 Verifier (MiniCheck, exported to ONNX)"
if (-not (Test-Path "models\minicheck\model.onnx")) { & "$PSScriptRoot\..\tools\export_minicheck.ps1" "models\minicheck" }
# The fp16 export fits the GPU; when the GPU is full the verifier falls back to the CPU, where fp32 is ~3x faster.
if (((Get-Item "models\minicheck\model.onnx").Length -lt 1200000000) -and -not (Test-Path "models\minicheck-fp32\model.onnx")) {
    & "$PSScriptRoot\..\tools\export_minicheck.ps1" "models\minicheck-fp32" -Cpu
}
# ONNX Runtime's CUDA provider (beside veritas.exe) is built for CUDA 13 and loads cuBLAS, cuFFT and cuDNN, which
# Windows does not have: without them the verifier silently runs on the CPU. NVIDIA's own wheels on PyPI carry the
# DLLs; pinned to CUDA 13.0, which any driver reporting CUDA >= 13 runs. ~1.3 GB.
$cudaVer = 0
if ($GPU -eq "cuda") {
    $m = (& nvidia-smi | Select-String -Pattern "CUDA Version: (\d+)" | Select-Object -First 1)
    if ($m) { $cudaVer = [int]$m.Matches[0].Groups[1].Value }
}
if ($cudaVer -ge 13 -and -not (Test-Path "target\release\cudnn64_9.dll")) {
    $tmp = "$env:TEMP\veritas-cuda"
    & uv pip install --target $tmp --python-platform x86_64-pc-windows-msvc --python-version 3.12 --no-deps `
        "nvidia-cuda-runtime==13.0.*" "nvidia-cublas==13.0.*" "nvidia-cufft==12.0.*" "nvidia-cudnn-cu13==9.24.*"
    if ($LASTEXITCODE -ne 0) { Die "downloading the CUDA libraries for the verifier failed; re-run" }
    Get-ChildItem $tmp -Recurse -Filter *.dll | Where-Object { $_.Name -match "^(cudart64_13|cublas64_13|cublasLt64_13|cufft64_12|cudnn.*64_9)\.dll$" } |
        Copy-Item -Force -Destination "target\release"
    Remove-Item -Recurse -Force $tmp
}
if ($cudaVer -ge 13) { Ok "models\minicheck (GPU)" }
elseif ($GPU -eq "cuda") { Warn "the driver reports CUDA $cudaVer; the verifier needs CUDA 13 on the GPU (update the NVIDIA driver), so it runs on the CPU" }
else { Ok "models\minicheck (CPU)" }

Step "8/8 Configuration"
if (-not (Test-Path veritas.toml)) {
    if ($GPU -eq "cpu") { $ngl = 0; $slots = 1; $ctx = 16384; $deadline = 90000 }  # CPU-only: slow but complete answers
    else {
        $ngl = 99; $deadline = 20000
        # 8k tokens a slot; on 6-8 GB cards a bigger context leaves the verifier no VRAM (it falls back to the slow CPU).
        if ($VRAM_MB -ge 12000) { $slots = 4; $ctx = 32768 } else { $slots = 2; $ctx = 16384 }
    }
    # TOML literal strings ('...') keep Windows backslashes as they are.
    $toml = @"
# Written by scripts/setup.ps1; see docs/MODELS.md to swap models.
llama_server = '$LLAMA'
model = '$ROOT\$MODEL'
llm_slots = $slots
llama_args = ["-ngl", "$ngl", "-c", "$ctx", "-ub", "256", "--jinja", "--reasoning-budget", "0"]
deadline_ms = $deadline
"@
    [IO.File]::WriteAllText("$ROOT\veritas.toml", $toml + "`n")
    Ok "veritas.toml written"
} else {
    Ok "veritas.toml kept (delete it and re-run to regenerate)"
}

Step "Warm-up: download the BGE-M3 embedder (~2.3 GB) and index the fixture set"
$tmp = Join-Path $env:TEMP ("veritas-" + [guid]::NewGuid())
$env:VERITAS_EMBED_CACHE = "models/fastembed"
& target\release\veritas.exe index --pages contracts\fixtures\pages.jsonl --out $tmp | Out-Null
if ($LASTEXITCODE -ne 0) { Die "the embedder warm-up failed" }
Remove-Item -Recurse -Force $tmp
Ok "embedder ready"

Write-Host @"

All set. Try it:

  powershell -ExecutionPolicy Bypass -File scripts\get-sample.ps1   # ~1,800 pages of Indian budget documents and 1950s RBI scans
  target\release\veritas.exe open data\testset\india-finance        # or any folder / PDF of your own

veritas starts the model server itself; the app opens as soon as the pages are searchable.
"@
