"""Per-page router: a page with a usable text layer is digital, otherwise scanned (ING-R1)."""
from pathlib import Path
from typing import Literal

import pypdfium2 as pdfium

Route = Literal["digital", "scanned"]


def page_texts(pdf: Path) -> list[str]:
    doc = pdfium.PdfDocument(pdf)
    try:
        return [doc[i].get_textpage().get_text_range() for i in range(len(doc))]
    finally:
        doc.close()


def route_of(text: str, min_chars: int = 50) -> Route:
    return "digital" if len("".join(text.split())) >= min_chars else "scanned"


def route_pages(pdf: Path, min_chars: int = 50) -> list[Route]:
    return [route_of(t, min_chars) for t in page_texts(pdf)]
