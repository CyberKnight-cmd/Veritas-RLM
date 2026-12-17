"""Per-file work for the `python -m ingest` process pool.

These live in an importable module, not in `__main__`: on Windows (and macOS) pool workers are started with
"spawn" and look jobs up by module name, and a function defined in `ingest/__main__.py` cannot be found there,
so every file was skipped.
"""
import json

from ingest.convert import convert_pdf, sha256


def cached(pdf, doc_id, cache):
    key = cache / f"{sha256(pdf)}.jsonl" if cache else None
    if key and key.exists():
        recs = [json.loads(l) for l in key.open(encoding="utf-8")]
        return [dict(r, doc_id=doc_id, page_id=f"{doc_id}:p{r['page_no']}") for r in recs]
    return None


def store(pdf, recs, cache):
    if cache:
        (cache / f"{sha256(pdf)}.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in recs), encoding="utf-8")
    return recs


def convert_one(args):
    pdf, doc_id, corpus, cache, ocr = args
    return store(pdf, convert_pdf(pdf, doc_id, corpus, ocr=ocr), cache)
