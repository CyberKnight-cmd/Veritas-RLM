import pytest

from ledger.units import Quantity, fact_quantity, page_scale, parse_number, parse_quantity


def q(text):
    got = parse_quantity(text)
    return None if got is None else (pytest.approx(got.value, rel=1e-9), got.unit)


@pytest.mark.parametrize("text, value, unit", [
    # Indian magnitudes, with and without rupees
    ("₹1,250 crore", 12_500_000_000, "INR"),
    ("Rs. 1,250 cr.", 12_500_000_000, "INR"),
    ("Rs.500", 500, "INR"),
    ("INR 5 crore", 50_000_000, "INR"),
    ("₹2 lakh crore", 2e12, "INR"),
    ("₹1.25 lakh crore", 1.25e12, "INR"),
    ("5 crore rupees", 50_000_000, "INR"),
    ("₹3L", 300_000, "INR"),
    ("2 lakh", 200_000, None),
    ("1,25,000", 125_000, None),
    ("1.2 crore farmers", 12_000_000, None),
    ("3 arab", 3e9, None),
    ("₹5 करोड़", 50_000_000, "INR"),
    ("5 लाख करोड़ रुपये", 5e12, "INR"),
    # Western magnitudes and other currencies
    ("$1.2 billion", 1.2e9, "USD"),
    ("$3.4bn", 3.4e9, "USD"),
    ("$5m", 5e6, "USD"),
    ("US$ 250 million", 2.5e8, "USD"),
    ("USD 3.4 million", 3.4e6, "USD"),
    ("5 million USD", 5e6, "USD"),
    ("€5bn", 5e9, "EUR"),
    ("£40 million", 4e7, "GBP"),
    ("40 pounds sterling", 40, "GBP"),
    ("¥2 trillion", 2e12, "JPY"),
    ("50K", 50_000, None),
    ("3M", 3e6, None),
    ("(1,200)", -1200, None),
    ("$(1,200)", -1200, "USD"),
    ("-3.5", -3.5, None),
    ("about ₹5 crore", 50_000_000, "INR"),
    ("over 50%", 50, "%"),
    # per something
    ("$2.10 per share", 2.10, "USD/share"),
    ("₹40 per kg", 40, "INR/kg"),
    ("₹2,000 per quintal", 20, "INR/kg"),
    ("₹1,200 per capita", 1200, "INR/person"),
    ("₹500/kg", 500, "INR/kg"),
    ("Rs 5,000/-", 5000, "INR"),
    ("₹4.5 lakh per annum", 450_000, "INR/year"),
    ("Rs. 1,000 per bar in silver", 1000, "INR/bar"),  # a silver bar, not the pressure unit
    ("52-week year", 364, "days"),  # not week × year
    ("6.5 lakh metric tonnes", 6.5e8, "kg"),
    ("8 GW", 8e9, "W"),
    ("nearly 2,200 miles", 3_540_556.8, "m"),
    # percentages and points
    ("12.5%", 12.5, "%"),
    ("4.3 per cent", 4.3, "%"),
    ("4.3 percent", 4.3, "%"),
    ("50 bps", 0.5, "pp"),
    ("25 basis points", 0.25, "pp"),
    ("1.5 percentage points", 1.5, "pp"),
    ("2.5x", 2.5, "x"),
    # physical units, to SI base units (time to days)
    ("5 km", 5000, "m"),
    ("12 cm", 0.12, "m"),
    ("5 m", 5, "m"),
    ("3 mm", 0.003, "m"),
    ("500 sq km", 5e8, "m²"),
    ("2.5 lakh hectares", 2.5e9, "m²"),
    ("100 acres", 404_685.64224, "m²"),
    ("10 lakh MT", 1e9, "kg"),
    ("250 LMT", 2.5e10, "kg"),
    ("40 quintals", 4000, "kg"),
    ("10 L", 0.01, "m³"),
    ("1,500 MW", 1.5e9, "W"),
    ("2 kWh", 7.2e6, "J"),
    ("120 km/h", 33.333333333, "m/s"),
    ("30 days", 30, "days"),
    ("6 weeks", 42, "days"),
    ("5-year", 1826.25, "days"),
    ("25°C", 25, "°C"),
    ("77 °F", 25, "°C"),
])
def test_quantities_normalise_to_base_units(text, value, unit):
    assert q(text) == (value, unit)


@pytest.mark.parametrize("text", [
    "5 gazillion",       # not a defined number
    "3 zillion rupees",
    "10-12%",            # a range is not one number
    "2024-25",           # a fiscal year
    "₹5 to 7 crore",
    "30 June 2023",      # a date
    "31/03/2024",
    "2023",              # a bare year
    "3rd",               # an ordinal
    "300 K",             # thousand or kelvin
    "Section 3",         # not a quantity at all
    "force majeure",
    "FY2023",
    "",
    None,
])
def test_not_one_well_defined_quantity(text):
    assert parse_quantity(text) is None


def test_ordinary_words_after_a_number_are_counts_not_units():
    assert q("rose 5 points") is None  # does not start with a number
    assert q("5 points") == (5, None)  # pint would read "point" as 1/72 inch
    assert q("2 quarters") == (2, None)  # and "quarter" as a weight


def test_money_short_forms_need_money():
    assert q("$5m") == (5e6, "USD") and q("5m") == (5, "m")  # million beside money, metres without
    assert q("₹5 L") == (500_000, "INR") and q("5 L") == (0.005, "m³")


def test_indian_and_western_grouping_parse_the_same():
    assert parse_number("1,25,00,000") == parse_number("12,500,000") == 12_500_000
    assert parse_number("(1,200)") == -1200 and parse_number("१२५") == 125


def test_physical_conversions_carry_no_float_noise():
    assert parse_quantity("35 crore litres").value == 350_000  # not 350000.00000000006
    assert parse_quantity("1 lb").value == 0.45359237


def test_large_values_stay_exact():
    assert parse_quantity("₹3.4 crore").value == 34_000_000  # no float noise: 3.4 * 1e7
    assert parse_quantity("₹1,23,45,678.90").value == 12_345_678.9


def test_a_bare_money_figure_takes_the_page_header_scale():
    page = "(in millions)\nForeign currency exposure 2022 2021\nTotal $ 1,224.1 $ 1,100.0"
    assert fact_quantity("number", "$ 1,224.1", page) == Quantity(1_224_100_000, "USD")
    assert fact_quantity("number", "$12 million", page) == Quantity(12_000_000, "USD")  # says its own scale
    assert fact_quantity("number", "28", page) == Quantity(28, None)  # no money: a count stays a count
    assert fact_quantity("number", "21%", page) == Quantity(21, "%")
    assert fact_quantity("number", "177061.47", "(In ₹ crore)\n...") == Quantity(1_770_614_700_000, "INR")
    assert fact_quantity("number", "Rs. 50,000", "No header here.") == Quantity(50_000, "INR")


def test_dates_are_never_numbers_in_facts():
    assert fact_quantity("date", "31 March 2024") is None
    assert fact_quantity("number", "₹1,250 crore") == Quantity(12_500_000_000, "INR")
    assert fact_quantity("obligation", "30 days") == Quantity(30, "days")


@pytest.mark.parametrize("header, scale, currency", [
    ("(In ₹ crore)", 1e7, "INR"),
    ("(₹ crore)", 1e7, "INR"),
    ("(Rs. in lakh)", 1e5, "INR"),
    ("Figures in Rs. crore", 1e7, "INR"),
    ("(Amount in ₹ lakh crore)", 1e12, "INR"),
    ("(In millions, except per share amounts)", 1e6, None),
    ("(Dollars in millions)", 1e6, "USD"),
    ("(€ in millions)", 1e6, "EUR"),
    ("Scheduled Maturity (Dollars and Yen in millions)", 1e6, None),  # two currencies: not one
    ("(in millions) 2022 2021\nEuro € 2,487 € 2,209", 1e6, None),  # rows, not the header, name currencies
    ("(in thousands)", 1e3, None),
    ("(in billions)", 1e9, None),
    ("Revenue grew strongly.", None, None),
])
def test_page_scale_reads_table_headers(header, scale, currency):
    assert page_scale(header) == (scale, currency)


def test_indian_scale_wins_over_prose_millions():
    assert page_scale("(In ₹ crore)\nThe scheme reached millions of farmers.") == (1e7, "INR")


def test_a_rupee_rendered_as_a_backtick_still_counts():
    assert page_scale("Notes on Demands for Grants\n(In ` crores)\nActual 2024-2025") == (1e7, "INR")


def test_lakh_crore_in_prose_does_not_rescale_the_table():
    assert page_scale("(In ₹ crore)\nThe outlay of ₹1.5 lakh crore was met.") == (1e7, "INR")
    assert page_scale("The outlay of ₹1.5 lakh crore was met.") == (None, None)


def test_years_crore_is_not_rupees():
    assert page_scale("over the years crore of people moved") == (None, None)
