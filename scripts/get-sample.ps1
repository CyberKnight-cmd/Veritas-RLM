# A public test set of ~1,800 pages: the Government of India's Union Budget 2026-27 documents and Economic
# Survey 2025-26 (digital), plus scanned reports from the Reserve Bank of India and Parliament (1950s-80s,
# via the Internet Archive's Digital Library of India). Into data\testset\india-finance\.
# Windows twin of scripts/get-sample.sh:   powershell -ExecutionPolicy Bypass -File scripts\get-sample.ps1
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Set-Location (Split-Path -Parent $PSScriptRoot)
$D = "data\testset\india-finance"
New-Item -ItemType Directory -Force $D | Out-Null

function Get-Pdf($name, $url) {
    if ((Test-Path "$D\$name") -and (Get-Item "$D\$name").Length -gt 0) { Write-Host "  have $name"; return }
    Write-Host "  get  $name"
    & curl.exe -fL --retry 3 -C - -A "Mozilla/5.0" -o "$D\$name.part" $url
    if ($LASTEXITCODE -ne 0) { Write-Host "  failed: $url" -ForegroundColor Red; return }
    Move-Item -Force "$D\$name.part" "$D\$name"
}
function Get-Archive($name, $id) {  # the item's first PDF
    $meta = Invoke-RestMethod "https://archive.org/metadata/$id"
    $f = ($meta.files | Where-Object { $_.name.ToLower().EndsWith(".pdf") } | Select-Object -First 1).name
    Get-Pdf $name "https://archive.org/download/$id/$f"
}

$B = "https://www.indiabudget.gov.in"
Get-Pdf "Budget_Speech_2026-27.pdf" "$B/doc/budget_speech.pdf"
Get-Pdf "Budget_at_a_Glance_2026-27.pdf" "$B/doc/Budget_at_Glance/budget_at_a_glance.pdf"
Get-Pdf "Receipt_Budget_2026-27.pdf" "$B/doc/rec/allrec.pdf"
Get-Pdf "Expenditure_Budget_2026-27.pdf" "$B/doc/eb/allsbe.pdf"
Get-Pdf "Memorandum_Finance_Bill_2026.pdf" "$B/doc/memo.pdf"
Get-Pdf "Economic_Survey_2025-26.pdf" "$B/economicsurvey/doc/echapter.pdf"
Get-Archive "SCAN_RBI_Currency_and_Finance_1958-59.pdf" "in.ernet.dli.2015.100622"   # 298 scanned pages (slow mirror)
Get-Archive "SCAN_ARC_Report_on_RBI.pdf" "dli.Report-52.GoI"
Get-Archive "SCAN_Estimates_Committee_47th_Report_1987.pdf" "eparlib.nic.in.759894"
Get-Archive "SCAN_Committee_36th_Report_1975.pdf" "eparlib.nic.in.58644"
$n = (Get-ChildItem "$D\*.pdf").Count
Write-Host "Done: $D ($n PDFs). Open it with:  target\release\veritas.exe open $D"
