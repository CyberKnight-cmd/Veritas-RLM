"""PDF -> page records (contracts/pages.schema.json).

Digital pages take the pdfium text layer directly; scanned pages go through Docling OCR.
shortcut: digital tables stay inline in `text` (tables_md empty); run a Docling table pass if the ledger needs structure.
"""
import functools
import hashlib
import re
import time
from pathlib import Path

from ingest.router import page_texts, route_of


def assign_doc_ids(paths: list[Path]) -> dict[Path, str]:
    seen: dict[str, int] = {}
    out = {}
    for p in paths:
        base = re.sub(r"[^a-z0-9]+", "-", p.stem.lower()).strip("-") or "doc"
        seen[base] = seen.get(base, 0) + 1
        out[p] = base if seen[base] == 1 else f"{base}-{seen[base]}"
    return out


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _clean(text: str) -> str:
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    return re.sub(r"[ \t]+\n", "\n", text).strip()


_gpu_failed = False  # per worker process: after one GPU failure, stay on CPU


def ocr_pages(pdf: Path, page_nos: list[int]) -> dict[int, str]:
    """Docling OCR for the given 1-based pages; returns page_no -> text. GPU when it has room, else CPU."""
    global _gpu_failed
    if not _gpu_failed:
        try:
            return _ocr_pages(pdf, page_nos, "auto")
        except Exception as e:  # any GPU trouble (out of memory, busy, driver) is worth a CPU retry; other errors are real
            if "out of memory" not in str(e) and "cuda" not in str(e).lower():
                raise
            _gpu_failed = True
    return _ocr_pages(pdf, page_nos, "cpu")


@functools.cache
def _converter(device: str):
    """One Docling converter per worker process: loading its models costs seconds, so do it once."""
    from docling.datamodel.accelerator_options import AcceleratorOptions
    from docling.datamodel.base_models import InputFormat
    from docling.datamodel.pipeline_options import PdfPipelineOptions
    from docling.document_converter import DocumentConverter, PdfFormatOption

    opts = PdfPipelineOptions(do_ocr=True, do_table_structure=False, accelerator_options=AcceleratorOptions(device=device))
    return DocumentConverter(format_options={InputFormat.PDF: PdfFormatOption(pipeline_options=opts)})


def _ocr_pages(pdf: Path, page_nos: list[int], device: str) -> dict[int, str]:
    conv = _converter(device)
    out: dict[int, list[str]] = {}
    for n in page_nos:
        doc = conv.convert(pdf, page_range=(n, n)).document
        for item, _ in doc.iterate_items():
            if getattr(item, "text", None) and item.prov:
                out.setdefault(item.prov[0].page_no, []).append(item.text)
    return {n: "\n".join(t) for n, t in out.items()}


def scanned_pages(pdf: Path, min_chars: int = 50) -> list[int]:
    """1-based numbers of the pages that need OCR."""
    return [i + 1 for i, t in enumerate(page_texts(pdf)) if route_of(t, min_chars) == "scanned"]


def convert_pdf(pdf: Path, doc_id: str, corpus_root: Path, ocr: bool = True, min_chars: int = 50,
                ocr_texts: dict[int, str] | None = None) -> list[dict]:
    """`ocr_texts`, when given, is OCR already done for the scanned pages (in chunks, by the caller)."""
    t0 = time.perf_counter()
    texts = page_texts(pdf)
    routes = [route_of(t, min_chars) for t in texts]
    scanned = [i + 1 for i, r in enumerate(routes) if r == "scanned"]
    if ocr and scanned:
        for n, t in (ocr_pages(pdf, scanned) if ocr_texts is None else ocr_texts).items():
            texts[n - 1] = t
    per_page = int((time.perf_counter() - t0) * 1000 / max(len(texts), 1))
    digest = sha256(pdf)
    try:
        rel = str(pdf.resolve().relative_to(corpus_root.resolve()))
    except ValueError:
        rel = pdf.name
    return [
        {
            "page_id": f"{doc_id}:p{i}",
            "doc_id": doc_id,
            "doc_title": pdf.stem.replace("_", " "),
            "page_no": i,
            "text": _clean(t),
            "tables_md": [],
            "route": routes[i - 1],
            "source_path": rel,
            "doc_sha256": digest,
            "parse_ms": per_page,
        }
        for i, t in enumerate(texts, 1)
    ]
