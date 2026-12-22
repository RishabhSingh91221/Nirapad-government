from rainfall.extract import mean_over_mask, to_candidate_row

def test_mean():
    assert abs(mean_over_mask([1.0, 3.0, 5.0]) - 3.0) < 1e-9
    assert mean_over_mask([]) is None

def test_candidate():
    r = to_candidate_row("U1", 12.5, "2024-06-01")
    assert r["source"] == "varsha-drishti"
    assert r["unit_code"] == "U1"
