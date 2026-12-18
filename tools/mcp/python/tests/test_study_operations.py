"""B2.11 Operations projection: dated, labelled projection; missing samples never become zero."""
import datetime as dt
from dataclasses import replace

from rust_engine_mcp import study_equipment as se
from rust_engine_mcp import study_operations as ops
from rust_engine_mcp.study_plan import catalog_building

REFINERY = "industrial_fuel_refinery"


def draft(catalog_id=REFINERY):
    _, base, _ = catalog_building(REFINERY)
    s = replace(base, catalog_id=catalog_id,
                edits=tuple((x, y, 0) for y in range(5, base.depth) for x in range(base.width)))
    return se.place(s, 3, 7, "cdu_column")


def test_projection_is_dated_and_labelled():
    p = ops.projection(draft(), today=dt.date(2026, 12, 18))
    assert p["kind"] == "projection" and p["date"] == "2026-12-18"
    assert "Projection" in p["label"] and "not a measured tick" in p["label"]


def test_hidden_predictions_name_missing_input():
    p = ops.projection(draft())
    names = {h["name"]: h["missing_input"] for h in p["hidden"]}
    # Unit numbers give the CDU a rated capacity, so output per tick is no longer hidden.
    assert p["installed"]["installed_capacity_per_tick"] is not None
    assert "Output per tick" not in names and "Actual output" in names
    assert all(h["missing_input"] for h in p["hidden"])


def test_missing_values_are_none_never_zero():
    p = ops.projection(draft(""))
    assert all(c["value"] is None and c["text"] == "not available" for c in p["costs"])
    assert "No role" in p["headline"]
    assert ops.format_value(None, "MW") == "not available" and ops.format_value(0, "MW") == "0 MW"


def test_bottleneck_selection_returns_plan_cells():
    s = draft()
    p = ops.projection(s)
    assert p["primary"]["kind"] == "missing"
    status = {row["stage"]: row["status"] for row in p["stages"]}
    assert status["distillation"] in ("installed", "unconnected") and status["flare"] == "missing"
    loose = [i for i, b in enumerate(p["bottlenecks"]) if b["kind"] == "unconnected"]
    if loose:
        cells = ops.bottleneck_cells(s, loose[0])
        assert cells and all(0 <= x < s.width and 0 <= y < s.depth for x, y in cells)
    blocked = replace(s, equipment=((3, 7, "cdu_column", 0),), edits=s.edits + ((3, 4, 0),))
    assert all(isinstance(b["cells"], list) for b in ops.bottlenecks(blocked))
