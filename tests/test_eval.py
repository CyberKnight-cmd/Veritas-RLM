from demo.eval import gold_pages, page_hit, numbers, numeric_match

Q = {"evidence": [{"doc_name": "3M_2018_10K", "evidence_page_num": 59}]}


def test_gold_pages_are_one_based_slugs():
    assert gold_pages(Q) == {"3m-2018-10k:p60"}


def test_page_hit_tolerates_one_page():
    g = gold_pages(Q)
    assert page_hit(["3m-2018-10k:p61"], g)
    assert page_hit(["x:p1", "3m-2018-10k:p60"], g)
    assert not page_hit(["3m-2018-10k:p62"], g)
    assert not page_hit(["3m-2022-10k:p60"], g)


def test_numbers_parse_money_and_percent():
    assert numbers("$1577.00 and (1,200) and 12.5%") == [1577.0, 1200.0, 12.5]


def test_numeric_match_within_one_percent():
    assert numeric_match("Capex was $1,577 million.", "$1577.00")
    assert numeric_match("about 1.58 billion", "$1577.00") is False  # unit change is left to the judge
    assert numeric_match("It was 1,560", "$1577.00") is False
    assert numeric_match("anything", "Yes, it is capital intensive") is None


def test_baseline_shrinks_context_after_a_400(monkeypatch):
    import urllib.error
    from demo import eval as ev

    pages = {f"d:p{i}": {"page_id": f"d:p{i}", "doc_title": "D", "text": "x" * 5000} for i in range(5)}
    monkeypatch.setattr(ev, "_get", lambda url: [{"page_id": p} for p in pages] if "/search" in url else pages[url.rsplit("/", 1)[1].replace("%3A", ":")])
    sizes = []

    def chat(llm, messages, schema=None, max_tokens=300):
        n = len(messages[1]["content"])
        sizes.append(n)
        if n > 9000:
            raise urllib.error.HTTPError("u", 400, "Bad Request", {}, None)
        return '{"answer": "ok", "page_ids": ["d:p0"]}'

    monkeypatch.setattr(ev, "chat", chat)
    r = ev.run_baseline("http://api", "http://llm", "q?")
    assert r["answer"] == "ok" and len(sizes) == 2 and sizes[1] < sizes[0]


def test_summary_counts_verified_claims():
    from demo.eval import summarise
    v = {"correct": True, "cite_hit": True, "retr_hit": True, "wall_ms": 9000, "status": "complete",
         "verdicts": ["verified", "unverified", "verified"], "timings_ms": {"plan": 3000}}
    b = {"correct": False, "cite_hit": False, "retr_hit": False, "wall_ms": 3000}
    s = summarise([{"veritas": v, "baseline": b}])
    assert s["veritas"]["claims"] == 3 and s["veritas"]["claims_verified"] == 2


def test_numeric_match_percent_vs_ratio():
    assert numeric_match("Coca-Cola's FY2022 dividend payout ratio is 79.81%.", "0.8")
    assert numeric_match("The ratio is 0.66", "66%")
    assert numeric_match("It is 40%", "0.4") and not numeric_match("It is 40", "0.4")
