"""Builds the stress suite: synthetic PDFs with known answers (short, 600-page, scanned, charts, tables, mixed,
slides, contract, French, a folder of short documents, edge cases, non-PDF files) plus real PDFs, and
`questions.json` with what each answer must contain and the page (and document) it must cite.

    uv run python -m demo.stress.build [--out data/stress/suite]

Real PDFs come from where the repo's scripts put them (demo/fetch_corpus.sh -> data/corpus, scripts/get-sample.sh ->
data/testset/india-finance) or are downloaded (BERT from arXiv, Form W-9 from irs.gov, the IPCC AR6 synthesis
report from ipcc.ch); a missing source skips that case. Needs the dev group (reportlab, pillow).
"""
import argparse
import io
import json
import random
import shutil
import sys
import urllib.request
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont
from reportlab.lib import pdfencrypt
from reportlab.lib.pagesizes import A4, landscape
from reportlab.lib.utils import ImageReader
from reportlab.pdfgen import canvas

ap = argparse.ArgumentParser()
ap.add_argument("--out", type=Path, default=Path("data/stress/suite"))
OUT = ap.parse_args().out
FONTS = ["C:/Windows/Fonts/arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/Library/Fonts/Arial.ttf",
         "/System/Library/Fonts/Supplemental/Arial.ttf"]
FONT = next((f for f in FONTS if Path(f).exists()), None)
DOWNLOADS = {
    "bert.pdf": "https://arxiv.org/pdf/1810.04805v2",
    "fw9.pdf": "https://www.irs.gov/pub/irs-pdf/fw9.pdf",  # always the current revision: the "March 2024" answer may age
    "ipcc_syr.pdf": "https://www.ipcc.ch/report/ar6/syr/downloads/report/IPCC_AR6_SYR_LongerReport.pdf",
}
LOCAL = {
    "AMD_2022_10K.pdf": "data/corpus/AMD_2022_10K.pdf",
    "ULTABEAUTY_2023Q4_EARNINGS.pdf": "data/corpus/ULTABEAUTY_2023Q4_EARNINGS.pdf",
    "SCAN_RBI_Currency_and_Finance_1958-59.pdf": "data/testset/india-finance/SCAN_RBI_Currency_and_Finance_1958-59.pdf",
}
rng = random.Random(7)
Q = {}  # case -> [{q, expect: [any of these substrings], page, doc?, note?}]

TOPICS = ["regional logistics", "warehouse staffing", "supplier audits", "freight scheduling", "inventory policy",
          "customer onboarding", "quality sampling", "vendor contracts", "procurement reviews", "fleet maintenance"]
VERBS = ["reviewed", "summarised", "discussed", "revisited", "outlined", "assessed", "considered", "documented"]


def font(size):
    return ImageFont.truetype(FONT, size) if FONT else ImageFont.load_default(size)


def filler(n_sent: int) -> str:
    out = []
    for _ in range(n_sent):
        t, v = rng.choice(TOPICS), rng.choice(VERBS)
        out.append(f"The committee {v} {t} for the period and noted that further work on {rng.choice(TOPICS)} "
                   f"would continue under the existing framework without changes to headcount or budget.")
    return " ".join(out)


def case(name):
    p = OUT / name
    p.mkdir(parents=True, exist_ok=True)
    return p


def text_page(c: canvas.Canvas, title: str, body: str, size=10, title_size=14):
    w, h = c._pagesize
    c.setFont("Helvetica-Bold", title_size)
    c.drawString(50, h - 60, title)
    c.setFont("Helvetica", size)
    y, line = h - 60 - title_size * 2, ""
    for word in body.split():
        if c.stringWidth(line + " " + word, "Helvetica", size) > w - 100:
            c.drawString(50, y, line.strip())
            y -= size * 1.4
            line = ""
            if y < 60:
                break
        line += " " + word
    if line:
        c.drawString(50, y, line.strip())
    c.showPage()


def raster(lines: list[str], noise=True, angle=0.0, size=(1240, 1754), fs=30) -> Image.Image:
    """A 'scan': text drawn into a 150-dpi A4 image, slightly blurred and skewed."""
    img = Image.new("L", size, 255)
    d, f = ImageDraw.Draw(img), font(fs)
    y = 120
    for ln in lines:
        d.text((100, y), ln, fill=0, font=f)
        y += int(fs * 1.6)
    if noise:
        px = img.load()
        for _ in range(size[0] * size[1] // 300):
            px[rng.randrange(size[0]), rng.randrange(size[1])] = rng.randrange(120, 255)
        img = img.filter(ImageFilter.GaussianBlur(0.6))
    if angle:
        img = img.rotate(angle, fillcolor=255, expand=False)
    return img


def image_page(c: canvas.Canvas, img: Image.Image, caption: str | None = None):
    w, h = c._pagesize
    buf = io.BytesIO()
    img.convert("RGB").save(buf, "PNG")
    buf.seek(0)
    iw, ih = img.size
    scale = min((w - 80) / iw, (h - 160) / ih)
    c.drawImage(ImageReader(buf), 40, h - 60 - ih * scale, iw * scale, ih * scale)
    if caption:
        c.setFont("Helvetica", 10)
        c.drawString(40, 50, caption)
    c.showPage()


def bar_chart(title: str, labels: list[str], vals: list[int]) -> Image.Image:
    img = Image.new("RGB", (1200, 800), "white")
    d = ImageDraw.Draw(img)
    f, fb = font(28), font(36)
    d.text((60, 30), title, fill="black", font=fb)
    top = max(vals)
    for i, (lab, v) in enumerate(zip(labels, vals)):
        x0 = 120 + i * 260
        bh = int(560 * v / top)
        d.rectangle([x0, 720 - bh, x0 + 160, 720], fill=(60, 110, 200))
        d.text((x0 + 30, 720 - bh - 40), str(v), fill="black", font=f)
        d.text((x0 + 20, 735), lab, fill="black", font=f)
    return img


def real(case_name: str, file: str) -> bool:
    """Puts a real PDF into its case folder, from the repo's data folders or the web; False when unavailable."""
    dst = case(case_name) / file
    if dst.exists():
        return True
    try:
        if file in LOCAL:
            shutil.copy(LOCAL[file], dst)
        else:
            req = urllib.request.Request(DOWNLOADS[file], headers={"User-Agent": "Mozilla/5.0"})
            with urllib.request.urlopen(req, timeout=120) as r:
                dst.write_bytes(r.read())
        return True
    except OSError as e:
        print(f"skipping {case_name}: {file} unavailable ({e})", file=sys.stderr)
        shutil.rmtree(OUT / case_name, ignore_errors=True)
        return False


# 1. short textual: one page
c = canvas.Canvas(str(case("short") / "halcyon-memo.pdf"), pagesize=A4)
text_page(c, "Internal memo: Project Halcyon", (
    "Project Halcyon has an approved budget of 4.2 million US dollars for fiscal year 2027. "
    "The project lead is Dr. Mira Okonkwo, who reports to the Chief Operating Officer. "
    "The final delivery deadline is 14 March 2027. Any change above 250,000 dollars requires board approval. "
    "The pilot will run in three cities: Lisbon, Accra and Hanoi. " + filler(4)))
c.save()
Q["short"] = [
    {"q": "What is the approved budget of Project Halcyon?", "expect": ["4.2 million"], "page": 1},
    {"q": "Who leads Project Halcyon?", "expect": ["Okonkwo"], "page": 1},
    {"q": "Which cities will the Halcyon pilot run in?", "expect": ["Accra"], "page": 1},
    {"q": "What change amount requires board approval?", "expect": ["250,000", "250000"], "page": 1},
    {"q": "What is the capital of Australia according to the memo?", "expect": [], "page": None, "refuse": True},
]

# 2. lengthy textual: 600 pages, needles at known pages
NEEDLES = {
    7: ("The northern depot recorded a cold-chain failure on 3 June that spoiled 1,180 crates of vaccine.",
        "How many crates were spoiled in the northern depot cold-chain failure?", ["1,180", "1180"]),
    150: ("Auditor Selin Vargas signed off the Tallinn warehouse inventory with a variance of 0.37 percent.",
          "What inventory variance did the Tallinn warehouse audit find?", ["0.37"]),
    301: ("The board fixed the new driver overtime rate at 31.50 euros per hour from 1 October.",
          "What is the new driver overtime rate?", ["31.50", "31.5"]),
    450: ("Contract VX-2291 with Meridian Freight was terminated for repeated late deliveries.",
          "Why was the Meridian Freight contract terminated?", ["late deliver"]),
    598: ("The final page notes that the Osaka hub will open in the second quarter of 2028 with 212 staff.",
          "How many staff will the Osaka hub open with?", ["212"]),
}
c = canvas.Canvas(str(case("long") / "ops-minutes-600p.pdf"), pagesize=A4)
for p in range(1, 601):
    body = filler(9)
    if p in NEEDLES:
        sents = body.split(". ")
        sents.insert(len(sents) // 2, NEEDLES[p][0].rstrip("."))
        body = ". ".join(sents)
    text_page(c, f"Operations committee minutes, session {p}", body)
c.save()
Q["long"] = [{"q": q, "expect": e, "page": p} for p, (_, q, e) in NEEDLES.items()]

# 3. visual, scanned: no text layer at all
c = canvas.Canvas(str(case("scanned") / "harbour-scan.pdf"), pagesize=A4)
SCAN = [
    ["HARBOUR AUTHORITY - ANNUAL RETURN 1964", "", "Total cargo handled: 2,415,000 tonnes.", "Number of vessels berthed: 3,862.",
     "Chief engineer: Mr. R. T. Halvorsen."],
    ["DREDGING WORKS", "", "The east channel was deepened to 11.6 metres.", "Cost of dredging: Rs. 48,70,000.",
     "Works completed on 22 November 1964."],
    ["STAFF", "", "Permanent staff on rolls: 1,204.", "Casual labour engaged: 655.", "Fatal accidents during the year: 2."],
]
for i, lines in enumerate(SCAN):
    image_page(c, raster(lines, angle=[0, 1.2, -0.8][i]))
c.save()
Q["scanned"] = [
    {"q": "How much cargo did the harbour handle in 1964?", "expect": ["2,415,000", "2415000", "2.415"], "page": 1},
    {"q": "To what depth was the east channel deepened?", "expect": ["11.6"], "page": 2},
    {"q": "How many permanent staff were on the rolls?", "expect": ["1,204", "1204"], "page": 3},
    {"q": "Who was the chief engineer of the harbour authority?", "expect": ["Halvorsen"], "page": 1},
]

# 4. visual, charts: values exist only inside images (pages have a text caption, so they route as digital)
c = canvas.Canvas(str(case("charts") / "sales-charts.pdf"), pagesize=A4)
text_page(c, "Quarterly sales deck", "This deck presents unit sales by region for 2026. The figures are shown in the charts "
          "on the following pages. Commentary on each chart is limited to the caption below it. " + filler(2))
image_page(c, bar_chart("Units sold by region, Q1 2026", ["North", "South", "East", "West"], [4310, 2875, 5120, 1990]),
           "Figure 1. Units sold by region in the first quarter of 2026, as reported by regional offices.")
# same chart, but the page has no text at all -> routes as scanned -> OCR
image_page(c, bar_chart("Units sold by region, Q2 2026", ["North", "South", "East", "West"], [4720, 3050, 4980, 2210]))
c.save()
Q["charts"] = [
    {"q": "How many units did the East region sell in Q1 2026?", "expect": ["5,120", "5120"], "page": 2, "note": "value only in image on a captioned (digital) page"},
    {"q": "How many units did the West region sell in Q2 2026?", "expect": ["2,210", "2210"], "page": 3, "note": "image-only page -> OCR"},
]

# 5. table-heavy with arithmetic
c = canvas.Canvas(str(case("tables") / "northwind-statements.pdf"), pagesize=A4)
w, h = A4
c.setFont("Helvetica-Bold", 14)
c.drawString(50, h - 60, "Northwind Holdings plc - Consolidated statement of income")
c.setFont("Helvetica", 10)
c.drawString(50, h - 80, "(in millions of US dollars, years ended 31 December)")
rows = [("", "2026", "2025", "2024"), ("Revenue", "8,412", "7,905", "7,118"), ("Cost of sales", "(5,233)", "(4,990)", "(4,602)"),
        ("Gross profit", "3,179", "2,915", "2,516"), ("Operating expenses", "(1,840)", "(1,702)", "(1,655)"),
        ("Operating income", "1,339", "1,213", "861"), ("Net income", "1,002", "918", "604")]
y = h - 120
for r in rows:
    c.drawString(50, y, r[0])
    for j, v in enumerate(r[1:]):
        c.drawRightString(330 + j * 90, y, v)
    y -= 18
c.showPage()
text_page(c, "Management discussion", "Revenue growth was driven by the logistics segment. " + filler(6))
c.save()
Q["tables"] = [
    {"q": "What was Northwind's revenue in 2026?", "expect": ["8,412", "8412", "8.4"], "page": 1},
    {"q": "By how much did Northwind's net income change from 2025 to 2026?", "expect": ["84"], "page": 1},
    {"q": "What was Northwind's gross margin in 2026 as a percentage of revenue?", "expect": ["37.8", "37.79"], "page": 1},
    {"q": "What was operating income in 2024?", "expect": ["861"], "page": 1},
]

# 6. mixed: digital prose, scanned page, chart, table
c = canvas.Canvas(str(case("mixed") / "clinic-report.pdf"), pagesize=A4)
text_page(c, "Riverbend Clinic annual report", "The clinic saw 18,240 outpatient visits during 2026, up from 16,905. "
          "The medical director is Dr. Ana Lindqvist. " + filler(5))
image_page(c, raster(["APPENDIX A - SCANNED LETTER", "", "The trust grant for 2026 was 640,000 pounds.",
                      "Signed: H. Mbeki, Trustee"]))
image_page(c, bar_chart("Beds occupied, monthly average", ["Jan", "Apr", "Jul", "Oct"], [41, 38, 52, 47]),
           "Figure 2. Average number of beds occupied by month in 2026, measured at midnight.")
text_page(c, "Staffing", "The clinic employed 96 nurses and 23 physicians at year end. " + filler(5))
c.save()
Q["mixed"] = [
    {"q": "How many outpatient visits did Riverbend Clinic have in 2026?", "expect": ["18,240", "18240"], "page": 1},
    {"q": "How large was the trust grant for 2026?", "expect": ["640,000", "640000"], "page": 2},
    {"q": "What was the average number of beds occupied in July?", "expect": ["52"], "page": 3, "note": "value only in image on captioned page"},
    {"q": "How many nurses did the clinic employ?", "expect": ["96"], "page": 4},
]

# 7. edge cases: each in its own folder so one failure is visible on its own
src = OUT / "short" / "halcyon-memo.pdf"
enc = pdfencrypt.StandardEncryption("secret", ownerPassword="owner", canPrint=0, canCopy=0)
c = canvas.Canvas(str(case("edge-encrypted") / "locked.pdf"), pagesize=A4, encrypt=enc)
text_page(c, "Locked memo", "The locked memo says the safe holds 37 gold bars. " + filler(3))
c.save()
data = src.read_bytes()
(case("edge-corrupt") / "truncated.pdf").write_bytes(data[: len(data) // 2])
(case("edge-corrupt") / "not-really.pdf").write_bytes(b"this is a text file with a .pdf name\n")
c = canvas.Canvas(str(case("edge-blank") / "blank.pdf"), pagesize=A4)
c.showPage()
c.save()
c = canvas.Canvas(str(case("edge-rotated") / "rotated.pdf"), pagesize=landscape(A4))
c.setPageRotation(90)
text_page(c, "Landscape schedule", "The ferry to Skerry Island departs at 07:45 and returns at 18:20 every weekday. " + filler(3))
c.save()
c = canvas.Canvas(str(case("edge-rotated") / "upside-scan.pdf"), pagesize=A4)
image_page(c, raster(["LIGHTHOUSE LOG", "", "The Skerry light was relit on 9 May 1971.", "Keeper: J. Abernathy"]).rotate(180))
c.save()
Q["edge-encrypted"] = [{"q": "How many gold bars does the safe hold?", "expect": ["37"], "page": 1}]
Q["edge-rotated"] = [
    {"q": "When does the ferry to Skerry Island depart?", "expect": ["07:45", "7:45"], "page": 1},
    {"q": "When was the Skerry light relit?", "expect": ["9 May 1971", "May 9, 1971"], "page": 1, "note": "upside-down scan"},
]

# 8. non-PDF formats next to a PDF
nonpdf = case("non-pdf")
(nonpdf / "notes.txt").write_text("The vault code is 4471.\n", encoding="utf-8")
(nonpdf / "notes.md").write_text("# Notes\nThe vault code is 4471.\n", encoding="utf-8")
(nonpdf / "page.html").write_text("<html><body><p>The vault code is 4471.</p></body></html>", encoding="utf-8")
raster(["The vault code is 4471."], noise=False).save(nonpdf / "scan.png")
try:
    import docx  # python-docx, if present

    d = docx.Document()
    d.add_paragraph("The vault code is 4471.")
    d.save(nonpdf / "notes.docx")
except ImportError:
    pass
try:
    import openpyxl

    wb = openpyxl.Workbook()
    wb.active.append(["item", "code"])
    wb.active.append(["vault", 4471])
    wb.save(nonpdf / "codes.xlsx")
except ImportError:
    pass
c = canvas.Canvas(str(nonpdf / "cover.pdf"), pagesize=A4)
text_page(c, "Cover sheet", "This cover sheet is the only PDF in the folder; the code is in the other files. " + filler(2))
c.save()
Q["non-pdf"] = [{"q": "What is the vault code?", "expect": ["4471"], "page": None, "note": "only in non-PDF files"}]

# Slide deck: landscape, a title and one or two short bullets per slide (well under 200 characters), one chart.
c = canvas.Canvas(str(case("slides") / "aurora-investor-update.pdf"), pagesize=landscape(A4))
for title, body in [
    ("Aurora Robotics", "Investor update, Q3 2026"),
    ("Team", "Headcount grew to 418 employees across 3 sites."),
    ("Margins", "Gross margin reached 61% in Q3 2026."),
]:
    text_page(c, title, body, size=24, title_size=36)
image_page(c, bar_chart("ARR by quarter (USD millions)", ["Q4 25", "Q1 26", "Q2 26", "Q3 26"], [18, 23, 29, 37]))
text_page(c, "Next", "Series C close expected in February 2027.", size=24, title_size=36)
c.save()
Q["slides"] = [
    {"q": "How many employees does Aurora Robotics have?", "expect": ["418"], "page": 2},
    {"q": "What gross margin did Aurora Robotics reach in Q3 2026?", "expect": ["61%", "61 percent", "61 per cent"], "page": 3},
    {"q": "When is the Aurora Robotics Series C expected to close?", "expect": ["February 2027"], "page": 5},
    {"q": "What was Aurora's ARR in Q3 2026?", "expect": ["37"], "page": 4, "note": "value only in a chart image"},
]

# Contract: conditions and exceptions, the narrative ledger's target.
c = canvas.Canvas(str(case("contract") / "supply-agreement.pdf"), pagesize=A4)
text_page(c, "Supply Agreement between Kestrel Foods Ltd and Brightwater Packaging GmbH", (
    "1. Definitions. In this Agreement, the Term means the period starting on 1 January 2027 and ending on 31 December 2029. "
    "2. Delivery. The Supplier shall deliver each order within 30 days of the purchase order, unless the order exceeds 5,000 units, "
    "in which case delivery shall be made within 45 days. Deliveries are made to the Buyer's warehouse in Rotterdam. "
    "3. Price. The unit price is 0.84 euros per carton, fixed for the first 18 months of the Term and thereafter indexed to the "
    "Eurostat producer price index for paper products."))
text_page(c, "Supply Agreement (continued)", (
    "7. Liability. Each party's total liability under this Agreement is limited to the fees paid in the preceding 12 months. "
    "8. Data. Notwithstanding clause 7, liability for breaches of data protection obligations is capped at 2 million euros. "
    "9. Termination. Either party may terminate this Agreement on 90 days' written notice, except during the first 12 months of the "
    "Term, when termination is permitted only for material breach. "
    "10. Governing law. This Agreement is governed by the laws of Ireland and the courts of Dublin have exclusive jurisdiction."))
c.save()
Q["contract"] = [
    {"q": "Within how many days must orders above 5,000 units be delivered?", "expect": ["45"], "page": 1},
    {"q": "How much notice is required to terminate the supply agreement?", "expect": ["90"], "page": 2},
    {"q": "Can the supply agreement be terminated for convenience during its first year?", "expect": ["material breach", "12 months", "first 12"], "page": 2},
    {"q": "What is the liability cap for data protection breaches?", "expect": ["2 million"], "page": 2},
    {"q": "Which country's law governs the supply agreement?", "expect": ["Ireland"], "page": 2},
    {"q": "What is the unit price per carton and how long is it fixed?", "expect": ["0.84"], "page": 1},
]

# Non-English: a French municipal report (fictional city), asked in English and in French.
c = canvas.Canvas(str(case("french") / "belcourt-rapport.pdf"), pagesize=A4)
text_page(c, "Ville de Belcourt - Rapport annuel 2026", (
    "Le budget de la ville de Belcourt pour 2026 s'élève à 1,2 milliard d'euros, dont 310 millions d'euros consacrés aux "
    "investissements. La ville compte 523 400 habitants selon le dernier recensement. La nouvelle ligne de tramway T9 ouvrira "
    "en septembre 2027 et reliera la gare centrale au campus universitaire. Le taux de chômage local est de 7,4 %."))
text_page(c, "Environnement", (
    "La ville a planté 12 000 arbres en 2026. L'objectif est de réduire les émissions de gaz à effet de serre de 40 % d'ici 2030 "
    "par rapport à 2015. Le réseau de pistes cyclables atteint désormais 214 kilomètres."))
c.save()
Q["french"] = [
    {"q": "What is the 2026 budget of the city of Belcourt?", "expect": ["1,2 milliard", "1.2 billion"], "page": 1},
    {"q": "Quand la ligne de tramway T9 ouvrira-t-elle ?", "expect": ["septembre 2027", "september 2027"], "page": 1},
    {"q": "How many inhabitants does Belcourt have?", "expect": ["523 400", "523,400", "523400"], "page": 1},
    {"q": "How many trees did Belcourt plant in 2026?", "expect": ["12 000", "12,000", "12000"], "page": 2},
]

# A folder of short, different documents: every one has a p1, which is where bare "p1" citations were dropped.
L = case("letters")
c = canvas.Canvas(str(L / "invoice-1187.pdf"), pagesize=A4)
w, h = A4
c.setFont("Helvetica-Bold", 16)
c.drawString(50, h - 60, "INVOICE 1187 - Larkspur Print Studio")
c.setFont("Helvetica", 11)
rows = [("Item", "Qty", "Amount (EUR)"), ("Brochures A5", "2,000", "1,860.00"), ("Posters A2", "150", "1,457.20"),
        ("Design hours", "14", "630.00"), ("Total due", "", "3,947.20")]
for i, r in enumerate(rows):
    c.drawString(50, h - 110 - i * 20, r[0])
    c.drawRightString(330, h - 110 - i * 20, r[1])
    c.drawRightString(480, h - 110 - i * 20, r[2])
c.drawString(50, h - 230, "Payment is due by 31 January 2027 to the account shown below. Late payments incur 2% interest per month.")
c.showPage()
c.save()
c = canvas.Canvas(str(L / "offer-letter.pdf"), pagesize=A4)
text_page(c, "Offer of employment", "Dear Ms. Duarte, we are pleased to offer you the position of Head of Data. Your start date "
          "is 6 April 2027 and your annual salary will be 128,000 dollars, paid monthly. The offer is conditional on references.")
c.save()
c = canvas.Canvas(str(L / "pharmacy-receipt.pdf"), pagesize=A4)
image_page(c, raster(["GREENLEAF PHARMACY", "Receipt no. 55120", "Vitamin D 1000IU    12.40", "Bandages            6.35",
                      "Prescription        40.00", "TOTAL               58.75", "Paid by card, 2 Dec 2026"]))
c.save()
c = canvas.Canvas(str(L / "it-memo.pdf"), pagesize=A4)
text_page(c, "IT security memo", "All company laptops must have full-disk encryption enabled by 15 March 2027. Exceptions "
          "require written approval from the CISO and are reviewed every six months. Devices not compliant will lose VPN access.")
c.save()
c = canvas.Canvas(str(L / "office-notice.pdf"), pagesize=A4)
text_page(c, "Facilities notice", "This notice covers holiday arrangements for the Harbour Street office. Details follow on the next page.")
text_page(c, "Holiday closure", "The office at 14 Harbour Street will close on 23 December 2026 and reopen on 4 January 2027. "
          "Security staff remain on site throughout the closure.")
c.save()
Q["letters"] = [
    {"q": "What is the total due on invoice 1187?", "expect": ["3,947.20", "3947.2"], "page": 1, "doc": "invoice-1187"},
    {"q": "When does Ms. Duarte start as Head of Data?", "expect": ["6 April 2027", "April 6, 2027"], "page": 1, "doc": "offer-letter"},
    {"q": "What was the total on the Greenleaf pharmacy receipt?", "expect": ["58.75"], "page": 1, "doc": "pharmacy-receipt"},
    {"q": "By when must laptops have full-disk encryption?", "expect": ["15 March 2027", "March 15, 2027"], "page": 1, "doc": "it-memo"},
    {"q": "Who must approve exceptions to the laptop encryption rule?", "expect": ["CISO"], "page": 1, "doc": "it-memo"},
    {"q": "When does the Harbour Street office reopen?", "expect": ["4 January 2027", "January 4, 2027"], "page": 2, "doc": "office-notice"},
]


# Real PDFs. Pages are 1-based and were checked in the text layer; FinanceBench and RBI answers are the gold ones.
if real("form-w9", "fw9.pdf"):
    Q["form-w9"] = [
        {"q": "What percentage of payments is withheld as backup withholding?", "expect": ["24%", "24 percent"], "page": 2},
        {"q": "Which revision of Form W-9 is this?", "expect": ["March 2024", "3-2024"], "page": 1},
    ]
if real("paper-bert", "bert.pdf"):
    Q["paper-bert"] = [
        {"q": "How many layers does BERT-LARGE have?", "expect": ["24"], "page": 3},
        {"q": "How many parameters does BERT-BASE have?", "expect": ["110M", "110 million"], "page": 3},
        {"q": "What percentage of tokens are masked during pre-training?", "expect": ["15%", "15 percent"], "page": 4},
        {"q": "How many words are in the BooksCorpus used for pre-training?", "expect": ["800M", "800 million"], "page": 5},
        {"q": "What GLUE score did BERT achieve?", "expect": ["80.5"], "page": 1},
    ]
if real("report-ipcc", "ipcc_syr.pdf"):
    Q["report-ipcc"] = [
        {"q": "What is the remaining carbon budget from 2020 for a 50% chance of limiting warming to 1.5°C?", "expect": ["500"], "page": 48},
        {"q": "What is the remaining carbon budget for limiting warming to 2°C with 67% likelihood?", "expect": ["1150", "1,150"], "page": 48},
        {"q": "How much had global surface temperature risen above 1850-1900 by 2011-2020?", "expect": ["1.1"], "page": 8},
        {"q": "How many people live in contexts highly vulnerable to climate change?", "expect": ["3.3"], "page": 17},
    ]
if real("earnings-ulta", "ULTABEAUTY_2023Q4_EARNINGS.pdf"):
    Q["earnings-ulta"] = [
        {"q": "What drove the reduction in SG&A expense as a percent of net sales in FY2023?", "expect": ["marketing"], "page": None},
        {"q": "What drove the increase in Ulta Beauty's merchandise inventories balance at end of FY2023?", "expect": ["new stores", "47"], "page": None},
        {"q": "What percent of Ulta Beauty's total spend on stock repurchases for FY 2023 occurred in Q4 of FY2023?", "expect": ["36"], "page": None},
        {"q": "Did Ulta Beauty's wages expense as a percent of net sales increase or decrease in FY2023?", "expect": ["increase"], "page": None},
    ]
if real("10k-amd", "AMD_2022_10K.pdf"):
    Q["10k-amd"] = [
        {"q": "Does AMD have a reasonably healthy liquidity profile based on its quick ratio for FY22?", "expect": ["1.57"], "page": None},
        {"q": "What are the major products and services that AMD sells as of FY22?", "expect": ["EPYC", "CPU", "GPU", "processor"], "page": None},
        {"q": "What drove revenue change as of the FY22 for AMD?", "expect": ["EPYC", "Xilinx", "server"], "page": None},
        {"q": "What drove operating margin change as of the FY22 for AMD?", "expect": ["amortization"], "page": None},
        {"q": "Among operations, investing, and financing activities, which brought in the most cash flow for AMD in FY22?", "expect": ["operating", "operations"], "page": None},
        {"q": "From FY21 to FY22, excluding Embedded, in which AMD reporting segment did sales proportionally increase the most?", "expect": ["Data Center"], "page": None},
        {"q": "Did AMD report customer concentration in FY22?", "expect": ["16%"], "page": None},
    ]
if real("scan-rbi-1958", "SCAN_RBI_Currency_and_Finance_1958-59.pdf"):
    Q["scan-rbi-1958"] = [
        {"q": "How much did agricultural production decline in 1957-58 according to the RBI Report on Currency and Finance?", "expect": ["8.4"], "page": None},
        {"q": "What level of foodgrain production was expected for 1958-59 according to the RBI report?", "expect": ["73 million"], "page": None},
        {"q": "What was the output of rice in 1958-59 according to the RBI report?", "expect": ["29.7"], "page": None},
        {"q": "By how much did US industrial output fall in 1958 according to the RBI report?", "expect": ["6.6"], "page": None},
        {"q": "How did Brazil change its discount rate according to the RBI report?", "expect": ["8 per cent", "8%", "8 percent"], "page": None},
    ]

(OUT / "questions.json").write_text(json.dumps(Q, indent=1, ensure_ascii=False), encoding="utf-8")
print(f"{sum(1 for p in OUT.rglob('*') if p.is_file()) - 1} files in {len(Q)} cases with questions -> {OUT}")
