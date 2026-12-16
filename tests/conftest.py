"""Test PDF builders shared by the ingest tests.

A "digital" page has a real text layer (reportlab text). A "scanned" page is an image
of rendered text with no text layer at all, which is what a photocopied page looks like.
"""

from __future__ import annotations

from pathlib import Path

import pytest
from PIL import Image, ImageDraw, ImageFont
from reportlab.lib.pagesizes import A4
from reportlab.lib.utils import ImageReader
from reportlab.pdfgen import canvas

PAGE_W, PAGE_H = A4
SCAN_DPI = 150


def render_scan(text: str) -> Image.Image:
    """An A4 greyscale 'photocopy' of `text`: black glyphs on white, no text layer."""
    size = (int(PAGE_W / 72 * SCAN_DPI), int(PAGE_H / 72 * SCAN_DPI))
    img = Image.new("L", size, color=255)
    draw = ImageDraw.Draw(img)
    font = ImageFont.load_default(size=36)
    y = 150
    for line in text.splitlines() or [""]:
        draw.text((120, y), line, fill=0, font=font)
        y += 60
    return img


def _draw_text_page(c: canvas.Canvas, text: str) -> None:
    obj = c.beginText(72, PAGE_H - 72)
    obj.setFont("Helvetica", 11)
    for line in text.splitlines():
        obj.textLine(line)
    c.drawText(obj)


def _draw_scan_page(c: canvas.Canvas, text: str) -> None:
    c.drawImage(ImageReader(render_scan(text)), 0, 0, width=PAGE_W, height=PAGE_H)


def build_pdf(path: Path, pages: list[tuple[str, str]]) -> Path:
    """pages: [(kind, text)] where kind is "digital" or "scanned"."""
    c = canvas.Canvas(str(path), pagesize=A4)
    for kind, text in pages:
        (_draw_text_page if kind == "digital" else _draw_scan_page)(c, text)
        c.showPage()
    c.save()
    return path


def make_digital_pdf(path: Path, texts: list[str]) -> Path:
    return build_pdf(path, [("digital", t) for t in texts])


def make_scanned_pdf(path: Path, n: int, text: str = "Scanned page {i}. Levy due in 30 days.") -> Path:
    return build_pdf(path, [("scanned", text.format(i=i)) for i in range(1, n + 1)])


def make_mixed_pdf(path: Path) -> Path:
    """digital, scanned, digital."""
    return build_pdf(path, [
        ("digital", "Revenue from operations for FY2023 was 1,250 crore.\nThe board recommends a dividend."),
        ("scanned", "Notwithstanding section 3, small enterprises are exempt."),
        ("digital", "Employers must pay the levy within 30 days of notice.\nThis section has no exceptions."),
    ])


@pytest.fixture
def pdfs(tmp_path):
    """Access to the builders with a per-test directory: pdfs.digital("a.pdf", [...])."""

    class Builders:
        def digital(self, name: str, texts: list[str]) -> Path:
            return make_digital_pdf(tmp_path / name, texts)

        def scanned(self, name: str, n: int, **kw) -> Path:
            return make_scanned_pdf(tmp_path / name, n, **kw)

        def mixed(self, name: str = "mixed.pdf") -> Path:
            return make_mixed_pdf(tmp_path / name)

        def raw(self, name: str, pages: list[tuple[str, str]]) -> Path:
            return build_pdf(tmp_path / name, pages)

    return Builders()
