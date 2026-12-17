# One-time export of MiniCheck-DeBERTa-v3-Large (MIT) to ONNX for the Rust verifier (ort). Windows twin of
# tools/export_minicheck.sh:
#   With an NVIDIA GPU: fp16 (~830 MB), which fits on a 6 GB card next to llama-server.
#   Without one (or if the GPU export fails, or with -Cpu): fp32 (~1.7 GB) on CPU, which ort runs on CPU too.
#
#   powershell -ExecutionPolicy Bypass -File tools\export_minicheck.ps1 [models\minicheck] [-Cpu]
param([string]$Out = "models\minicheck", [switch]$Cpu)
$ErrorActionPreference = "Stop"

function Export-Onnx([string[]]$extra) {
    # PyPI's Windows torch wheels are CPU-only, so the GPU export takes torch from PyTorch's CUDA index.
    $uvargs = @("--python", "3.12", "--with", "accelerate", "--from", "optimum[exporters,onnxruntime]") + $extra +
        @("optimum-cli", "export", "onnx", "--model", "lytang/MiniCheck-DeBERTa-v3-Large", "--task", "text-classification")
    if ($extra -contains "torch") { $uvargs += @("--device", "cuda", "--dtype", "fp16") }
    & uvx @uvargs $Out
    return $LASTEXITCODE -eq 0
}

$gpu = (-not $Cpu) -and [bool](Get-Command nvidia-smi -ErrorAction SilentlyContinue) -and [bool](& nvidia-smi 2>$null)
# CUDA 13 wheels need a driver that reports CUDA >= 13; older drivers take the CUDA 12.6 wheels.
$cu = "cu126"
if ($gpu) {
    $m = (& nvidia-smi | Select-String -Pattern "CUDA Version: (\d+)" | Select-Object -First 1)
    if ($m -and [int]$m.Matches[0].Groups[1].Value -ge 13) { $cu = "cu130" }
}
# An --index takes priority over PyPI for the packages it has, so torch comes from it (not PyPI's CPU-only wheel).
$cudaTorch = @("--with", "torch", "--index", "https://download.pytorch.org/whl/$cu")
if ($gpu -and (Export-Onnx $cudaTorch)) {
    Write-Host "MiniCheck exported (fp16, GPU)"
} else {
    if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
    if (-not (Export-Onnx @())) { Write-Host "MiniCheck export failed" -ForegroundColor Red; exit 1 }
    Write-Host "MiniCheck exported (fp32, CPU)"
}
Get-ChildItem $Out | Format-Table Name, Length
