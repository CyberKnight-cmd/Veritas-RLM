from pathlib import Path

import pytest
from PIL import Image, ImageDraw
from reportlab.pdfgen import canvas


def make_digital_pdf(path: Path, texts: list[str]) -> Path:
    c = canvas.Canvas(str(path))
    for t in texts:
        c.drawString(72, 720, t)
        c.showPage()
    c.save()
    return path


def make_scanned_pdf(path: Path, n: int, text: str = "Levy due in 30 days") -> Path:
    imgs = []
    for _ in range(n):
        im = Image.new("RGB", (1240, 1754), "white")
        ImageDraw.Draw(im).text((100, 200), text, fill="black", font_size=48)
        imgs.append(im)
    imgs[0].save(path, save_all=True, append_images=imgs[1:], resolution=150)
    return path


def make_mixed_pdf(path: Path) -> Path:
    import pypdfium2 as pdfium

    a = make_digital_pdf(path.with_suffix(".a.pdf"), ["Digital page one with plenty of characters to pass the router threshold."] * 2)
    s = make_scanned_pdf(path.with_suffix(".s.pdf"), 1)
    out, da, ds = pdfium.PdfDocument.new(), pdfium.PdfDocument(a), pdfium.PdfDocument(s)
    out.import_pages(da, [0])
    out.import_pages(ds, [0])
    out.import_pages(da, [1])
    out.save(path)
    return path


@pytest.fixture
def pdfs(tmp_path):
    class P:
        digital = staticmethod(lambda name, texts: make_digital_pdf(tmp_path / name, texts))
        scanned = staticmethod(lambda name, n=1: make_scanned_pdf(tmp_path / name, n))
        mixed = staticmethod(lambda name: make_mixed_pdf(tmp_path / name))
    return P
