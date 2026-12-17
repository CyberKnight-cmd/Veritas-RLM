"""Quantities as written -> (value in base units, unit). One place that knows lakh and crore, million and billion,
currencies, percentages and physical units, used by every ledger pass (tables, narrative facts).

    parse_quantity("₹1,250 crore")       -> Quantity(12500000000.0, "INR")
    parse_quantity("$3.4bn")             -> Quantity(3400000000.0, "USD")
    parse_quantity("2.5 lakh hectares")  -> Quantity(2500000000.0, "m²")
    parse_quantity("50 bps")             -> Quantity(0.5, "pp")
    parse_quantity("5 gazillion")        -> None   (not a defined number, so never guessed)
    page_scale("(In ₹ crore)")           -> (10000000.0, "INR")

Rules
- Money keeps its own currency. Exchange rates change by date, so ₹ is never converted to or compared with $.
- Physical units go to SI base units (km -> m, hectare -> m², tonne -> kg, litre -> m³, °C -> K), with named units
  for power (W), energy (J) and pressure (Pa); durations go to days, as facts.schema.json expects.
- Percentages stay "%"; percentage points are "pp" and basis points become pp (25 bps = 0.25 pp).
- Ranges ("10-12%"), dates, ordinals, bare years and unknown magnitudes are None: no number is better than a wrong one.
"""
from __future__ import annotations

import re
from dataclasses import dataclass
from decimal import Decimal, InvalidOperation
from functools import lru_cache


@dataclass(frozen=True)
class Quantity:
    value: float
    unit: str | None  # None: a plain count ("1.2 crore farmers")


# Magnitude words, multiplied together in order ("2 lakh crore" = 2 × 10^5 × 10^7).
MAGNITUDES = {
    "thousand": 3, "thousands": 3, "hazar": 3, "हज़ार": 3, "हजार": 3,
    "lakh": 5, "lakhs": 5, "lac": 5, "lacs": 5, "लाख": 5,
    "crore": 7, "crores": 7, "cr": 7, "करोड़": 7, "करोड": 7,
    "arab": 9, "arabs": 9, "अरब": 9, "kharab": 11, "खरब": 11,
    "million": 6, "millions": 6, "mn": 6, "mln": 6, "mio": 6,
    "billion": 9, "billions": 9, "bn": 9, "bln": 9,
    "trillion": 12, "trillions": 12, "tn": 12, "trn": 12,
    "quadrillion": 15,
}
# Short forms that mean a magnitude only beside money ("$5m", "₹3L"); elsewhere "5 m" is five metres, "5 L" five litres.
MONEY_MAGNITUDES = {"k": 3, "m": 6, "mm": 6, "b": 9, "t": 12, "l": 5}
# Attached to a bare number, these are magnitudes even without money ("50K", "3M", "2B").
BARE_SUFFIX_MAGNITUDES = {"K": 3, "M": 6, "B": 9}
NOT_NUMBERS = re.compile(r"^(?:\w*zillion|\w*jillion|\w*squillion|\w*illion|umpteen|countless|myriad)s?$", re.I)

# Currency written before the number, longest first so "US$" wins over "$".
CURRENCY_PREFIX = [
    ("hk$", "HKD"), ("us$", "USD"), ("a$", "AUD"), ("c$", "CAD"), ("s$", "SGD"),
    ("rs.", "INR"), ("rs", "INR"), ("inr", "INR"), ("₹", "INR"),
    ("usd", "USD"), ("$", "USD"), ("eur", "EUR"), ("€", "EUR"), ("gbp", "GBP"), ("£", "GBP"),
    ("jpy", "JPY"), ("¥", "JPY"), ("cny", "CNY"), ("rmb", "CNY"), ("chf", "CHF"),
]
CURRENCY_WORDS = {
    "rupee": "INR", "rupees": "INR", "inr": "INR", "rs": "INR", "₹": "INR", "रुपये": "INR", "रुपए": "INR",
    "dollar": "USD", "dollars": "USD", "usd": "USD", "euro": "EUR", "euros": "EUR", "eur": "EUR",
    "sterling": "GBP", "gbp": "GBP", "yen": "JPY", "jpy": "JPY", "yuan": "CNY", "renminbi": "CNY", "cny": "CNY",
    "aud": "AUD", "cad": "CAD", "sgd": "SGD", "hkd": "HKD", "chf": "CHF",
}
PERCENT = {"%": "%", "percent": "%", "per cent": "%", "per-cent": "%", "pct": "%", "प्रतिशत": "%"}
POINTS = {"percentage point": 1, "percentage points": 1, "pp": 1, "ppt": 1, "pps": 1,
          "basis point": 0.01, "basis points": 0.01, "bps": 0.01, "bp": 0.01}
MULTIPLES = {"x": "x", "times": "x"}

# Units pint does not know, or knows with another meaning in these documents.
UNIT_ALIASES = {
    "mt": ("tonne", 1), "m.t.": ("tonne", 1), "metric tonne": ("tonne", 1), "metric tonnes": ("tonne", 1),
    "metric ton": ("tonne", 1), "metric tons": ("tonne", 1), "tonne": ("tonne", 1), "tonnes": ("tonne", 1),
    "ton": ("tonne", 1), "tons": ("tonne", 1),  # metric in Indian and most non-US documents
    "lmt": ("tonne", 1e5), "mmt": ("tonne", 1e6), "bcm": ("meter ** 3", 1e9), "tmc": ("foot ** 3", 1e9),
    "quintal": ("kilogram", 100), "quintals": ("kilogram", 100), "qtl": ("kilogram", 100),
    "kl": ("liter", 1e3), "cusec": ("foot ** 3 / second", 1), "cusecs": ("foot ** 3 / second", 1),
}
# Temperatures have an offset (0 °C is not 0 K), so they are converted on their own, to °C.
TEMPERATURES = {"°c": "C", "ºc": "C", "degc": "C", "deg c": "C", "degree celsius": "C", "degrees celsius": "C",
                "celsius": "C", "°f": "F", "ºf": "F", "degf": "F", "degree fahrenheit": "F", "degrees fahrenheit": "F",
                "fahrenheit": "F", "kelvin": "K"}
# Words pint would read as a unit but that are ordinary words after a number ("rose 5 points", "2 quarters").
NOT_UNITS = {
    "a", "an", "and", "as", "at", "be", "by", "for", "from", "in", "is", "it", "of", "on", "or", "out", "over",
    "than", "the", "to", "up", "with", "per", "each", "point", "points", "line", "lines", "hand", "hands",
    "quarter", "quarters", "turn", "turns", "count", "counts", "unit", "units", "link", "links", "chain", "chains",
    "rod", "rods", "pole", "poles", "perch", "stone", "stones", "cycle", "cycles", "pi", "e", "c", "dozen",
    "bar", "bars",  # "Rs. 1,000 per bar in silver": a bar of metal, not the pressure unit
}
# A plain noun after the number that can follow "per": "₹40 per kg", "$2.10 per share".
PER_WORDS = {"share": "share", "shares": "share", "unit": "unit", "person": "person", "capita": "person",
             "head": "person", "annum": "year", "year": "year", "month": "month", "day": "day"}
MONTHS = re.compile(r"^(jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\.?$", re.I)
APPROX = re.compile(r"^(?:about|around|approx\.?|approximately|nearly|almost|over|under|above|below|more than|less than|"
                    r"up to|upto|at least|at most|roughly|some|c\.|~|≈|<|>|≤|≥)\s*", re.I)
NAMED = {"[mass] * [length] ** 2 / [time] ** 3": "watt", "[mass] * [length] ** 2 / [time] ** 2": "joule",
         "[mass] / [length] / [time] ** 2": "pascal"}
DEVANAGARI_DIGITS = str.maketrans("०१२३४५६७८९", "0123456789")
NUMBER = re.compile(r"^\(?\s*[-+]?\s*\d[\d,]*(?:\.\d+)?(?:e[-+]?\d+)?(?:\s*\))?", re.I)


def parse_number(tok: str) -> Decimal | None:
    """'1,250' / '1,25,000' (Indian grouping) / '(1,200)' (negative) / '-3.5' / '1.2e6' -> Decimal."""
    t = tok.strip().translate(DEVANAGARI_DIGITS).replace("−", "-").replace("–", "-")
    neg = t.startswith("(") and t.endswith(")")
    t = t.strip("()").replace(" ", "").replace(",", "")
    if t.startswith("-"):
        neg, t = not neg, t[1:]
    try:
        v = Decimal(t.lstrip("+"))
    except InvalidOperation:
        return None
    return -v if neg else v


@lru_cache(maxsize=1)
def _ureg():
    import pint  # loaded on the first physical unit: building the registry takes a moment

    return pint.UnitRegistry(autoconvert_offset_to_baseunit=True)


@lru_cache(maxsize=4096)
def _physical(expr: str) -> tuple[float, str] | None:
    """(factor to the base unit, base unit) for a unit expression pint knows, e.g. 'km' -> (1000.0, 'm')."""
    if expr.lower() in NOT_UNITS:
        return None
    try:
        q = _ureg().Quantity(1, expr)
        if q.dimensionless or q.check("[temperature]"):
            return None  # temperatures go through TEMPERATURES
        if q.check("[time]"):
            q = q.to("day")
            return float(q.magnitude), "days"
        q = q.to_base_units()
        named = NAMED.get(str(q.dimensionality))
        if named:
            q = q.to(named)
        return float(q.magnitude), f"{q.units:~P}"
    except Exception:  # undefined or unparsable unit: not a physical quantity
        return None


def _unit_expr(words: str) -> str:
    """'sq km' -> 'km ** 2', 'cubic metres' -> 'metres ** 3', 'km²' -> 'km ** 2'."""
    w = words.replace("²", " ** 2").replace("³", " ** 3")
    m = re.match(r"^(?:sq\.?|square)\s+(.+)$", w, re.I)
    if m:
        return f"{m.group(1)} ** 2"
    m = re.match(r"^(?:cu\.?|cubic)\s+(.+)$", w, re.I)
    return f"{m.group(1)} ** 3" if m else w


def _physical_unit(words: list[str]) -> tuple[int, float, str] | None:
    """Longest run of 1-3 leading words that names a physical unit: (words used, factor, base unit)."""
    for n in (3, 2, 1):
        if len(words) < n:
            continue
        phrase = " ".join(words[:n])
        alias = UNIT_ALIASES.get(phrase.lower()) if phrase not in ("Mt",) else None  # "Mt" is a megatonne
        if alias:
            got = _physical(alias[0])
            if got:
                return n, got[0] * alias[1], got[1]
        expr = _unit_expr(phrase)
        # Several words name one unit only as an alias or "sq km"; two units side by side ("52-week year") do not.
        if n > 1 and expr == phrase:
            continue
        got = _physical(expr)
        if got:
            return n, got[0], got[1]
    return None


def _prefix_currency(s: str) -> tuple[str | None, str]:
    low = s.lower()
    for sym, code in CURRENCY_PREFIX:
        if low.startswith(sym):
            rest = s[len(sym):]
            # A code or "rs" must not run into a word ("usdollars" is not a prefix; "Rs.500" and "₹500" are).
            if sym[-1].isalpha() and rest[:1].isalpha():
                continue
            return code, rest.lstrip()
    return None, s


def parse_quantity(text: str | None) -> Quantity | None:
    """The quantity a short value string states, or None when it is not one well-defined quantity."""
    if not text:
        return None
    s = re.sub(r"\s+", " ", str(text).replace(" ", " ").replace("−", "-")).strip()
    s = APPROX.sub("", s)
    currency, s = _prefix_currency(s)
    s = APPROX.sub("", s)  # "Rs. about 5 crore"
    m = NUMBER.match(s.translate(DEVANAGARI_DIGITS))
    if not m:
        return None
    num = parse_number(m.group(0))
    if num is None:
        return None
    rest = s[m.end():]
    if re.match(r"^(st|nd|rd|th)\b", rest, re.I):
        return None  # an ordinal: "3rd"
    if re.match(r"^\s*(?:-|–|—|to)\s*[-+(]?\s*[\d.]", rest):
        return None  # a range ("10-12%", "2024-25") is not one number
    if re.match(r"^[/.]\d", rest):
        return None  # a date or version: "31/03/2024", "4.2.1"
    rest = re.sub(r"^-(?=[^\W\d])", "", rest)  # "5-year" reads as "5 year"
    attached = re.match(r"^[^\s\d,;:()]+", rest)  # "50K", "3.4bn", "12%", "5km²", "25°C"
    raw = ([attached.group(0)] + rest[attached.end():].split()) if attached else rest.split()
    words = [w.strip(",;:()") for w in raw]
    words = [w for w in words if w and w != "."]
    if not words and currency is None:
        if re.fullmatch(r"(?:19|20)\d\d", m.group(0).strip()):
            return None  # a bare year
        return Quantity(float(num), None)

    if words and words[0] == "K" and not attached and currency is None:
        return None  # "300 K": thousand or kelvin
    exp, i = 0, 0
    while i < len(words):
        w, low = words[i], words[i].lower().rstrip(".")
        if low in MAGNITUDES:
            exp += MAGNITUDES[low]
        elif i == 0 and currency and low in MONEY_MAGNITUDES:
            exp += MONEY_MAGNITUDES[low]
        elif i == 0 and attached and w in BARE_SUFFIX_MAGNITUDES:
            exp += BARE_SUFFIX_MAGNITUDES[w]
        elif NOT_NUMBERS.match(low):
            return None  # "5 gazillion": no defined value
        else:
            break
        i += 1
    words = words[i:]
    if words and words[0].startswith("/") and len(words[0]) > 1:
        words = ["per", words[0][1:]] + words[1:]  # "₹500/kg" reads as "₹500 per kg"
    first = words[0].lower().rstrip(".") if words else ""
    two = " ".join(words[:2]).lower()

    def done(unit: str | None, f: Decimal = Decimal(1)) -> Quantity:
        v = float(num * f * Decimal(10) ** exp)
        # A physical unit's factor is a float (0.0010000000000000002 for a litre): keep 12 significant digits.
        return Quantity(float(f"{v:.12g}") if f != 1 else v, unit)

    if currency is None and two in ("pound sterling", "pounds sterling"):
        currency, words = "GBP", words[2:]
    elif currency is None and first in CURRENCY_WORDS:
        currency, words = CURRENCY_WORDS[first], words[1:]
    if currency is not None:  # money, maybe per something: "₹40 per kg", "$2.10 per share"
        if len(words) > 1 and words[0].lower() in ("per", "a", "an"):
            per = words[1].lower().rstrip(".")
            if per in PER_WORDS:
                return done(f"{currency}/{PER_WORDS[per]}")
            if den := _physical_unit(words[1:2]):
                return done(f"{currency}/{den[2]}", Decimal(1) / Decimal(repr(den[1])))
            if per.isalpha():
                return done(f"{currency}/{per}")  # "Rs. 1,000 per bar" -> INR/bar
        return done(currency)
    if first in PERCENT or two in PERCENT:
        return done("%")
    for phrase in (two, first):
        if phrase in POINTS:
            return done("pp", Decimal(repr(POINTS[phrase])))
    if first in MULTIPLES:
        return done("x")
    if MONTHS.match(first):
        return None  # a date: "30 June 2023"
    for n in (2, 1):
        scale = TEMPERATURES.get(" ".join(words[:n]).lower())
        if scale and len(words) >= n:
            if exp:
                return None  # "5 lakh °C" is not a temperature anyone writes
            c = num if scale == "C" else (num - 32) * 5 / 9 if scale == "F" else num - Decimal("273.15")
            return Quantity(float(c), "°C")
    if phys := _physical_unit(words):
        n, f, base = phys
        if len(words) > n + 1 and words[n].lower() == "per" and (den := _physical_unit(words[n + 1:n + 2])):
            return done(f"{base}/{den[2]}", Decimal(repr(f)) / Decimal(repr(den[1])))
        return done(base, Decimal(repr(f)))
    return done(None)  # a count: "1.2 crore farmers"


CURRENCIES = {code for _, code in CURRENCY_PREFIX} | set(CURRENCY_WORDS.values())


def _as_written(text: str) -> Decimal | None:
    """The first number in `text` as written, before any magnitude word is applied."""
    s = APPROX.sub("", re.sub(r"\s+", " ", text).strip())
    s = APPROX.sub("", _prefix_currency(s)[1])
    m = NUMBER.match(s.translate(DEVANAGARI_DIGITS))
    return parse_number(m.group(0)) if m else None


def fact_quantity(kind: str, value: str | None, page_text: str | None = None) -> Quantity | None:
    """value_num and unit for a ledger fact. Dates are never numbers. A bare money figure ("$ 1,224.1") read from
    a page whose header sets a scale ("(in millions)") takes that scale, as the table pass does."""
    q = None if kind == "date" else parse_quantity(value)
    if q is None or not page_text or q.unit not in CURRENCIES | {None}:
        return q
    scale, currency = page_scale(page_text)
    unit = q.unit or currency
    if scale is None or unit is None or _as_written(value) != Decimal(repr(q.value)):
        return q  # no header scale, no money, or the value already says "million" / "crore"
    return Quantity(float(Decimal(repr(q.value)) * Decimal(repr(scale))), unit)


# Table headers that set the scale of every figure on the page. Indian scales first: a US filing never says crore,
# but an Indian page that says "(₹ crore)" may still mention "millions of farmers" in its prose.
# Rupees as a header writes them; Indian government PDFs often render ₹ as a backtick ("(In ` crores)").
RUPEE = r"(?:₹|`|\brs\.?|\binr\b|\brupees?)"


def _header(unit: str) -> re.Pattern:
    """'(₹ crore)', '(In ₹ crore)', '₹ in crore', 'in crore', '(crore)': a header's scale, not a figure in prose."""
    return re.compile(rf"{RUPEE}\s*(?:in\s+)?{unit}\b|\bin\s+{RUPEE}?\s*{unit}\b|\(\s*{unit}\s*\)", re.I)


INDIAN_SCALES = [(_header(r"lakh\s+crores?"), 1e12), (_header(r"crores?"), 1e7), (_header(r"(?:lakhs?|lacs?)"), 1e5)]
# The original pass's patterns, unchanged and in the same order, so US filings scale exactly as before.
SCALES = [(re.compile(r"\bin\s+billions|\(billions\)", re.I), 1e9),
          (re.compile(r"\bin\s+millions|\(millions\)|\$\s*millions|millions of", re.I), 1e6),
          (re.compile(r"\bin\s+thousands|\(thousands\)|thousands of", re.I), 1e3)]
# Explicit currency right beside a scale phrase: "(€ in millions)", "(in millions of euros)", "US$ million".
SCALE_CURRENCY = [
    (re.compile(r"(?:₹|\brs\.?|\binr\b|rupees?)", re.I), "INR"),
    (re.compile(r"(?:€|\beur\b|euros?)", re.I), "EUR"),
    (re.compile(r"(?:£|\bgbp\b|sterling)", re.I), "GBP"),
    (re.compile(r"(?:¥|\bjpy\b|\byen\b)", re.I), "JPY"),
    (re.compile(r"(?:\$|\busd\b|dollars?)", re.I), "USD"),
]


def page_scale(text: str) -> tuple[float | None, str | None]:
    """(multiplier, currency) a page's table header sets, e.g. (1e7, 'INR') for '(In ₹ crore)'. The currency is
    None unless the header names one (or the scale is Indian, which is rupees)."""
    for rx, scale in INDIAN_SCALES:
        if rx.search(text):
            return scale, "INR"
    for rx, scale in SCALES:
        if m := rx.search(text):
            # Only the header line itself: a table's rows may be in several currencies ("Euro € 2,487", "Yen ¥ ...").
            start, end = text.rfind("\n", 0, m.start()) + 1, text.find("\n", m.end())
            near = text[max(start, m.start() - 25): min(end if end >= 0 else len(text), m.end() + 25)]
            named = {code for crx, code in SCALE_CURRENCY if crx.search(near)}
            return scale, named.pop() if len(named) == 1 else None  # "(Dollars and Yen in millions)" names two
    return None, None
