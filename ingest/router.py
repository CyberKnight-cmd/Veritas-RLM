"""Page router (ING-R1): decide per page whether Docling needs OCR.

A page whose text layer has at least `min_chars` non-whitespace characters is
"digital"; anything less (including a blank page or a pure image) is "scanned".
Routing per page, not per file, means a mostly digital PDF with a few photocopied
pages only pays the OCR cost for those pages.
"""

from __future__ import annotations

from pathlib import Path
from typing import Literal

import pypdfium2 as pdfium

Route = Literal["digital", "scanned"]
DEFAULT_MIN_CHARS = 50


def visible_chars(text: str) -> int:
    return sum(1 for ch in text if not ch.isspace())


def route_pages(pdf: Path | str, min_chars: int = DEFAULT_MIN_CHARS) -> list[Route]:
    """Route every page of `pdf`; index i is page_no i + 1.

    Raises pypdfium2.PdfiumError for unreadable or encrypted files; the caller logs and skips them.
    """
    doc = pdfium.PdfDocument(str(pdf))
    try:
        routes: list[Route] = []
        for i in range(len(doc)):
            page = doc[i]
            textpage = page.get_textpage()
            try:
                n = visible_chars(textpage.get_text_range())
            finally:
                textpage.close()
                page.close()
            routes.append("digital" if n >= min_chars else "scanned")
        return routes
    finally:
        doc.close()
