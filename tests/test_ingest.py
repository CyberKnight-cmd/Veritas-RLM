import re
import json
import subprocess
import sys
from pathlib import Path

import pytest

from contracts.validate import validate_jsonl, validate_obj
from ingest.convert import assign_doc_ids, convert_pdf
from ingest.router import route_pages

LONG = "Revenue for FY2023 was 1,250 crore, unless force majeure applies under clause 4.2(b)."


def test_digital_pdf_routes_digital(pdfs):
    assert route_pages(pdfs.digital("d.pdf", [LONG, LONG])) == ["digital", "digital"]


def test_scanned_pdf_routes_scanned(pdfs):
    assert route_pages(pdfs.scanned("s.pdf", 2)) == ["scanned", "scanned"]


def test_mixed_pdf_routes_per_page(pdfs):
    assert route_pages(pdfs.mixed("m.pdf")) == ["digital", "scanned", "digital"]


def test_doc_id_collision_suffix(tmp_path):
    a, b = tmp_path / "a" / "Report.pdf", tmp_path / "b" / "report.pdf"
    assert assign_doc_ids([a, b]) == {a: "report", b: "report-2"}


def test_doc_id_slug():
    p = Path("3M_2018_10K.pdf")
    assert assign_doc_ids([p]) == {p: "3m-2018-10k"}


def test_digital_pdf_text_extracted_and_valid(pdfs, tmp_path):
    pdf = pdfs.digital("Acme_AR_2023.pdf", [LONG, "Page two " + LONG])
    recs = convert_pdf(pdf, "acme-ar-2023", tmp_path)
    assert [r["page_id"] for r in recs] == ["acme-ar-2023:p1", "acme-ar-2023:p2"]
    assert "1,250 crore" in recs[0]["text"] and recs[1]["text"].startswith("Page two")
    assert recs[0]["doc_title"] == "Acme AR 2023"
    for r in recs:
        validate_obj(r, "pages")


def test_validate_rejects_bad_record():
    with pytest.raises(ValueError):
        validate_obj({"page_id": "x"}, "pages")


def _run(corpus: Path, out: Path, *extra):
    return subprocess.run([sys.executable, "-m", "ingest", "--corpus", str(corpus), "--out", str(out), "--no-ocr", *extra],
                          capture_output=True, text=True, encoding="utf-8", errors="replace", cwd=Path(__file__).parents[1])


def test_cli_skips_corrupt_pdf(pdfs, tmp_path):
    corpus = tmp_path / "corpus"
    corpus.mkdir()
    pdfs.digital("corpus/good.pdf", [LONG])
    (corpus / "bad.pdf").write_bytes(b"not a pdf at all")
    out = tmp_path / "pages.jsonl"
    r = _run(corpus, out)
    assert r.returncode == 0, r.stderr
    assert validate_jsonl(out, "pages") == 1
    assert "bad.pdf" in r.stderr
    assert re.search(r"^\[\d/2\] good\.pdf: 1 pages \(0 scanned\)$", r.stderr, re.M), "per-file progress for veritas add"


def test_cli_cache_hit_reuses_records(pdfs, tmp_path):
    corpus = tmp_path / "corpus"
    corpus.mkdir()
    pdfs.digital("corpus/good.pdf", [LONG])
    out, cache = tmp_path / "pages.jsonl", tmp_path / "cache"
    assert _run(corpus, out, "--cache", str(cache)).returncode == 0
    (entry,) = cache.glob("*.jsonl")
    rec = json.loads(entry.read_text())
    rec["text"] = "FROM CACHE"
    entry.write_text(json.dumps(rec) + "\n")
    assert _run(corpus, out, "--cache", str(cache)).returncode == 0
    assert json.loads(out.read_text())["text"] == "FROM CACHE"


def test_scanned_page_gets_ocr_text(pdfs, tmp_path):
    pytest.importorskip("docling")
    recs = convert_pdf(pdfs.scanned("Levy.pdf", 1), "levy", tmp_path)
    assert recs[0]["route"] == "scanned"
    assert "30 days" in recs[0]["text"]


def test_scanned_pages_of_one_file_are_ocrd_in_chunks_across_workers(pdfs, tmp_path):
    pytest.importorskip("docling")
    corpus = tmp_path / "corpus"
    corpus.mkdir()
    pdfs.scanned("corpus/scan.pdf", 3)
    out = tmp_path / "pages.jsonl"
    r = subprocess.run([sys.executable, "-m", "ingest", "--corpus", str(corpus), "--out", str(out), "--workers", "2", "--ocr-chunk", "1"],
                       capture_output=True, text=True, encoding="utf-8", errors="replace", cwd=Path(__file__).parents[1])
    assert r.returncode == 0, r.stderr
    recs = [json.loads(l) for l in out.open()]
    assert [x["page_no"] for x in recs] == [1, 2, 3]
    assert all("30 days" in x["text"] for x in recs), [x["text"] for x in recs]
    assert re.search(r"^ocr scan\.pdf: 3/3 scanned pages$", r.stderr, re.M), r.stderr
    assert re.search(r"^\[1/1\] scan\.pdf: 3 pages \(3 scanned\)$", r.stderr, re.M)


def test_ocr_falls_back_to_cpu_on_any_gpu_error(monkeypatch, tmp_path):
    from ingest import convert
    tried = []

    def fake(pdf, pages, device):
        tried.append(device)
        if device != "cpu":
            raise RuntimeError("CUDA error: CUDA-capable device(s) is/are busy or unavailable")
        return {p: "text" for p in pages}

    monkeypatch.setattr(convert, "_ocr_pages", fake)
    monkeypatch.setattr(convert, "_gpu_failed", False)
    assert convert.ocr_pages(tmp_path / "x.pdf", [1, 2]) == {1: "text", 2: "text"}
    assert convert.ocr_pages(tmp_path / "x.pdf", [3]) == {3: "text"}
    assert tried == ["auto", "cpu", "cpu"], "after one GPU failure the worker stays on CPU"
