import pytest

from ingest.router import route_pages

LONG = "Revenue from operations for FY2023 was 1,250 crore, up from the previous year."


def test_digital_pdf_routes_digital(pdfs):
    assert route_pages(pdfs.digital("d.pdf", [LONG, LONG])) == ["digital", "digital"]


def test_scanned_pdf_routes_scanned(pdfs):
    assert route_pages(pdfs.scanned("s.pdf", 2)) == ["scanned", "scanned"]


def test_mixed_pdf_routes_per_page(pdfs):
    assert route_pages(pdfs.mixed()) == ["digital", "scanned", "digital"]


def test_blank_page_routes_scanned(pdfs):
    assert route_pages(pdfs.digital("blank.pdf", [""])) == ["scanned"]


@pytest.mark.parametrize(("chars", "route"), [(49, "scanned"), (50, "digital")])
def test_threshold_is_inclusive_at_min_chars(pdfs, chars, route):
    assert route_pages(pdfs.digital("t.pdf", ["x" * chars])) == [route]


def test_whitespace_does_not_count(pdfs):
    # 40 visible chars spread over many lines and spaces stays below 50.
    text = "\n".join(["a b c d e f g h"] * 5)
    assert route_pages(pdfs.digital("ws.pdf", [text])) == ["scanned"]


def test_min_chars_is_configurable(pdfs):
    pdf = pdfs.digital("c.pdf", ["x" * 20])
    assert route_pages(pdf, min_chars=10) == ["digital"]
    assert route_pages(pdf, min_chars=50) == ["scanned"]


def test_accepts_str_path(pdfs):
    assert route_pages(str(pdfs.digital("p.pdf", [LONG]))) == ["digital"]


def test_file_is_released_after_routing(pdfs):
    # Windows refuses to delete an open file; the router must close the document.
    pdf = pdfs.digital("r.pdf", [LONG])
    route_pages(pdf)
    pdf.unlink()
