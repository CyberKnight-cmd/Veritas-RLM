"""uv run python -m ingest --corpus data/corpus --out data/pages.jsonl [--workers N] [--cache DIR] [--no-ocr]"""
import argparse
import json
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

from contracts.validate import validate_obj
from ingest.convert import assign_doc_ids, convert_pdf, sha256


def _one(args):
    pdf, doc_id, corpus, cache, ocr = args
    key = cache / f"{sha256(pdf)}.jsonl" if cache else None
    if key and key.exists():
        recs = [json.loads(l) for l in key.open(encoding="utf-8")]
        return [dict(r, doc_id=doc_id, page_id=f"{doc_id}:p{r['page_no']}") for r in recs]
    recs = convert_pdf(pdf, doc_id, corpus, ocr=ocr)
    if key:
        key.write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in recs), encoding="utf-8")
    return recs


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--workers", type=int, default=os.cpu_count() or 4)
    ap.add_argument("--cache", type=Path)
    ap.add_argument("--no-ocr", action="store_true")
    a = ap.parse_args()
    if a.cache:
        a.cache.mkdir(parents=True, exist_ok=True)
    pdfs = sorted(a.corpus.rglob("*.pdf"))
    ids = assign_doc_ids(pdfs)
    t0 = time.perf_counter()
    recs, failed = [], 0
    with ProcessPoolExecutor(a.workers) as ex:
        futs = {ex.submit(_one, (p, ids[p], a.corpus, a.cache, not a.no_ocr)): p for p in pdfs}
        for k, f in enumerate(as_completed(futs), 1):
            p = futs[f]
            try:
                got = f.result()
                recs.extend(got)
                # Progress for `veritas add`, which parses this exact shape.
                print(f"[{k}/{len(pdfs)}] {p.name}: {len(got)} pages ({sum(r['route'] == 'scanned' for r in got)} scanned)", file=sys.stderr, flush=True)
            except Exception as e:  # one bad file must not sink the run
                failed += 1
                print(f"skip {p}: {e}", file=sys.stderr, flush=True)
    recs.sort(key=lambda r: (r["doc_id"], r["page_no"]))
    a.out.parent.mkdir(parents=True, exist_ok=True)
    with a.out.open("w", encoding="utf-8") as f:
        for r in recs:
            validate_obj(r, "pages")
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    scanned = sum(r["route"] == "scanned" for r in recs)
    print(f"{len(recs)} pages from {len(pdfs) - failed}/{len(pdfs)} files ({scanned} scanned) in {time.perf_counter() - t0:.1f}s", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
