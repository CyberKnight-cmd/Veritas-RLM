#!/usr/bin/env bash
# A public test set of ~1,800 pages: the Government of India's Union Budget 2026-27 documents and Economic
# Survey 2025-26 (digital), plus scanned reports from the Reserve Bank of India and Parliament (1950s-80s,
# via the Internet Archive's Digital Library of India). Into data/testset/india-finance/.
set -euo pipefail
cd "$(dirname "$0")/.."
D=data/testset/india-finance
mkdir -p "$D"
get() { # name url
  [ -s "$D/$1" ] && { echo "  have $1"; return; }
  echo "  get  $1"
  curl -fL --retry 3 -C - -A "Mozilla/5.0" -o "$D/$1.part" "$2" && mv "$D/$1.part" "$D/$1"
}
ia() { # name archive.org-identifier: its first PDF
  local f
  f=$(curl -fsS "https://archive.org/metadata/$2" | python3 -c "import json,sys; print(next(f['name'] for f in json.load(sys.stdin)['files'] if f['name'].lower().endswith('.pdf')))")
  get "$1" "https://archive.org/download/$2/$f"
}
B=https://www.indiabudget.gov.in
get Budget_Speech_2026-27.pdf "$B/doc/budget_speech.pdf"
get Budget_at_a_Glance_2026-27.pdf "$B/doc/Budget_at_Glance/budget_at_a_glance.pdf"
get Receipt_Budget_2026-27.pdf "$B/doc/rec/allrec.pdf"
get Expenditure_Budget_2026-27.pdf "$B/doc/eb/allsbe.pdf"
get Memorandum_Finance_Bill_2026.pdf "$B/doc/memo.pdf"
get Economic_Survey_2025-26.pdf "$B/economicsurvey/doc/echapter.pdf"
ia SCAN_RBI_Currency_and_Finance_1958-59.pdf in.ernet.dli.2015.100622   # 298 scanned pages (slow mirror)
ia SCAN_ARC_Report_on_RBI.pdf dli.Report-52.GoI
ia SCAN_Estimates_Committee_47th_Report_1987.pdf eparlib.nic.in.759894
ia SCAN_Committee_36th_Report_1975.pdf eparlib.nic.in.58644
echo "Done: $D ($(ls "$D"/*.pdf | wc -l) PDFs). Open it with:  target/release/veritas open $D"
