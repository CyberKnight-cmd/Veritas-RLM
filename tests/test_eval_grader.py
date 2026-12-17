"""The numeric shortcut in demo/eval.py may only say "correct" when the answer's figures are exactly the gold's."""
from demo.eval import numeric_match


def test_a_missing_scale_word_is_not_a_match():
    assert not numeric_match("$100", "$100 million")


def test_the_gold_figure_beside_a_different_final_answer_is_not_a_match():
    assert not numeric_match("Prior year was 100, but the answer is 300", "100")


def test_every_gold_figure_must_be_present():
    assert not numeric_match("200", "200 and 500")


def test_true_matches_still_pass():
    assert numeric_match("The FY2018 capital expenditure was 1,577 million USD.", "$1577.00")
    assert numeric_match("79.81%", "0.8")
    assert numeric_match("$100 million", "$100 million")
    assert numeric_match("Revenue was 200 in 2019 and 500 in 2020.", "200 and 500")


def test_no_gold_number_is_left_to_the_judge():
    assert numeric_match("yes", "Yes, it did.") is None


def test_an_amount_in_the_year_range_is_still_an_amount():
    # Codex review on PR #5: "$2,000" was dropped as the year 2000.
    assert not numeric_match("$500", "$2,000 revenue and $500 profit")
    assert numeric_match("$2,000 revenue and $500 profit", "$2,000 revenue and $500 profit")
