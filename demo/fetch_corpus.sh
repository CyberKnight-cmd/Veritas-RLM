#!/usr/bin/env bash
# Real corpus: the 84 SEC filings (10-K/10-Q/8-K/earnings) that FinanceBench's 150 open-source questions cite.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -d data/financebench ] || git clone --depth 1 https://github.com/patronus-ai/financebench.git data/financebench
mkdir -p data/corpus
python3 - <<'PY'
import json, os
docs = {json.loads(l)["doc_name"] for l in open("data/financebench/data/financebench_open_source.jsonl")}
for d in sorted(docs):
    dst = f"data/corpus/{d}.pdf"
    if not os.path.exists(dst):
        os.symlink(os.path.abspath(f"data/financebench/pdfs/{d}.pdf"), dst)
print(len(docs), "filings linked into data/corpus/")
PY
