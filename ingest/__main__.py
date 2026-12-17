"""uv run python -m ingest --corpus data/corpus --out data/pages.jsonl [--workers N] [--cache DIR] [--no-ocr]"""
import argparse
import json
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

from contracts.validate import validate_obj
from ingest.convert import assign_doc_ids, convert_pdf, ocr_pages, scanned_pages, sha256


def _cached(pdf, doc_id, cache):
    key = cache / f"{sha256(pdf)}.jsonl" if cache else None
    if key and key.exists():
        recs = [json.loads(l) for l in key.open(encoding="utf-8")]
        return [dict(r, doc_id=doc_id, page_id=f"{doc_id}:p{r['page_no']}") for r in recs]
    return None


def _store(pdf, recs, cache):
    if cache:
        (cache / f"{sha256(pdf)}.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in recs), encoding="utf-8")
    return recs


def _one(args):
    pdf, doc_id, corpus, cache, ocr = args
    return _store(pdf, convert_pdf(pdf, doc_id, corpus, ocr=ocr), cache)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--workers", type=int, default=os.cpu_count() or 4)
    ap.add_argument("--cache", type=Path)
    ap.add_argument("--no-ocr", action="store_true")
    ap.add_argument("--ocr-chunk", type=int, default=16, help="scanned pages per OCR job, so one long scan spreads over every worker")
    a = ap.parse_args()
    if a.cache:
        a.cache.mkdir(parents=True, exist_ok=True)
    pdfs = sorted(a.corpus.rglob("*.pdf"))
    ids = assign_doc_ids(pdfs)
    t0 = time.perf_counter()
    recs, failed, done = [], 0, 0

    def finish(p, got):
        nonlocal done
        done += 1
        recs.extend(got)
        # Progress for `veritas add`, which parses this exact shape.
        print(f"[{done}/{len(pdfs)}] {p.name}: {len(got)} pages ({sum(r['route'] == 'scanned' for r in got)} scanned)", file=sys.stderr, flush=True)

    def skip(p, e):
        nonlocal failed
        failed += 1
        print(f"skip {p}: {e}", file=sys.stderr, flush=True)  # one bad file must not sink the run

    with ProcessPoolExecutor(a.workers) as ex:
        futs, ocr = {}, {}  # ocr: pdf -> [texts so far, pages done, pages in all, chunks left]
        for p in pdfs:
            if (got := _cached(p, ids[p], a.cache)) is not None:
                finish(p, got)
                continue
            try:
                sc = [] if a.no_ocr else scanned_pages(p)
            except Exception as e:
                skip(p, e)
                continue
            if not sc:
                futs[ex.submit(_one, (p, ids[p], a.corpus, a.cache, not a.no_ocr))] = (p, 0)
                continue
            chunks = [sc[i:i + a.ocr_chunk] for i in range(0, len(sc), max(a.ocr_chunk, 1))]
            ocr[p] = [{}, 0, len(sc), len(chunks)]
            for c in chunks:
                futs[ex.submit(ocr_pages, p, c)] = (p, len(c))
        for f in as_completed(futs):
            p, n = futs[f]
            if p in ocr and ocr[p][3] < 0:
                continue  # an earlier chunk of this file already failed
            try:
                if not n:
                    finish(p, f.result())
                    continue
                st = ocr[p]
                st[0].update(f.result())
                st[1] += n
                st[3] -= 1
                print(f"ocr {p.name}: {st[1]}/{st[2]} scanned pages", file=sys.stderr, flush=True)
                if st[3] == 0:
                    finish(p, _store(p, convert_pdf(p, ids[p], a.corpus, ocr=True, ocr_texts=st[0]), a.cache))
            except Exception as e:
                if p in ocr:
                    ocr[p][3] = -1
                skip(p, e)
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
