from rust_engine_mcp import study_operations as ops

BASE = {"entity": 1, "catalog_id": "industrial_fuel_refinery", "tick": 100, "ticks": 50}


def row(**kw):
    return {**BASE, "produced_by_tag": {"Gasoline": 15.0, "Diesel": 0.0}, **kw}


def test_unit_offline():
    r = ops.site_record(row(
        equipment=[{"instance_id": "b", "health_permille": 0, "state": "Destroyed"},
                   {"instance_id": "a", "health_permille": 1000, "state": "Online"}],
        refinery={"feed": "LightSweet", "capacity_permille": 1000, "missing": [], "offline": ["b"],
                  "shares_permille": {"Gasoline": 300, "Diesel": 250, "JetFuel": 120, "Residue": 330}}), 100)
    assert [u["instance_id"] for u in r["equipment"]] == ["a", "b"]
    text = "\n".join(ops.refinery_lines(r))
    assert "Diesel: measured 0/tick" in text and "planned 25%" in text
    assert "Unit b: Destroyed · health 0% · offline" in text
    assert "JetFuel: measured not measured" in text


def test_no_refinery_block():
    r = ops.site_record(row(), 100)
    assert r["refinery"] is None
    assert ops.refinery_lines(r) == ["Refinery: not measured"]


def test_stopped_missing_stages():
    r = ops.site_record(row(produced_by_tag={}, refinery={
        "feed": "LightSour", "capacity_permille": 0, "missing": ["heating"], "offline": ["fh"],
        "shares_permille": {"Gasoline": 0, "Diesel": 0, "JetFuel": 0, "Residue": 0}}), 100)
    text = "\n".join(ops.refinery_lines(r))
    assert "stopped (missing: heating)" in text
    assert "Gasoline: measured not measured vs planned 0%" in text


def test_stale_rejected():
    assert ops.site_record(row(), 500) is None


def test_stage_lines():
    dump = {"operations_stages": {"stages": [
        {"stage": "RefineryBaseline", "tick": 10, "sites": [{"catalog_id": "industrial_fuel_refinery",
            "equipment": [{"instance_id": "a", "health_permille": 1000, "state": "Online"}],
            "refinery": {"capacity_permille": 1000, "missing": [], "offline": []}}]},
        {"stage": "RefineryOutage", "tick": 20, "sites": [{"catalog_id": "industrial_fuel_refinery",
            "equipment": [{"instance_id": "a", "health_permille": 0, "state": "Destroyed"}],
            "refinery": {"capacity_permille": 0, "missing": ["heating"], "offline": ["a"]}}]}]}}
    lines = ops.stage_lines(dump)
    assert lines[0] == "RefineryBaseline @10: industrial_fuel_refinery: capacity 100% · units a=Online"
    assert "capacity 0% · missing heating · offline a · units a=Destroyed" in lines[1]
    assert ops.stage_lines({}) == ["Operations stages: not measured"]
