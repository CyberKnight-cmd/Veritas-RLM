from demo.failures import bucket


def row(**v):
    base = {"correct": False, "answer": "x", "cite_hit": False, "retr_hit": False, "status": "complete", "verdicts": ["verified"]}
    return {"veritas": {**base, **v}}


def test_buckets_are_exclusive_and_ordered():
    assert bucket(row(correct=True)) == "correct"
    assert bucket(row(status="error")) == "error"
    assert bucket(row(answer="", verdicts=[])) == "no answer"
    assert bucket(row(status="deadline_cut", answer="")) == "no answer"
    assert bucket(row()) == "retrieval miss"
    assert bucket(row(retr_hit=True)) == "read miss"
    assert bucket(row(retr_hit=True, cite_hit=True)) == "wrong despite gold page"
    assert bucket(row(cite_hit=True)) == "wrong despite gold page"
