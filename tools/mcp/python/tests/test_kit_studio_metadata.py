from rust_engine_mcp import process_kits
from rust_engine_mcp import study_equipment_browser as browser
from types import SimpleNamespace
from dataclasses import replace
import pytest
from rust_engine_mcp import study_equipment as equipment
from rust_engine_mcp.study_plan import catalog_building


def test_refinery_studio_metadata():
    kits = process_kits.load_kits()
    pieces = {p["piece_id"]: p for kit in kits.values() for p in kit["pieces"]}
    tank = pieces["crude_tank_floating"]
    assert tank["studio_capacity"] == {"value": 707.0, "unit": "m3"}
    assert tank["studio_clearance_bays"] == 1
    assert tank["studio_attachments"][0]["piece_id"] in pieces
    study = SimpleNamespace(catalog_id="", equipment=[])
    card = browser.card(study, "crude_tank_floating")
    assert card["capacity"] == tank["studio_capacity"]
    assert card["clearance_m"] == 4


def test_clearance_applies_in_both_placement_orders():
    _, base, _ = catalog_building("industrial_fuel_refinery")
    base = replace(base, edits=tuple((x, y, 0) for y in range(5, base.depth) for x in range(base.width)))
    tank = equipment.place(base, 1, 7, "crude_tank_floating")
    assert "clearance" in equipment.placement_problem(tank, 4, 7, "cdu_column", 0)
    column = equipment.place(base, 4, 7, "cdu_column")
    with pytest.raises(ValueError, match="clearance"):
        equipment.place(column, 1, 7, "crude_tank_floating")
    assert equipment.placement_problem(tank, 1, 7, "crude_tank_floating", 0, skip_index=0) is None


def test_clearance_rejects_building_in_halo():
    _, base, _ = catalog_building("industrial_fuel_refinery")
    base = replace(base, edits=tuple((x, y, 0) for y in range(5, base.depth) for x in range(base.width)))
    assert "clear ground" in equipment.placement_problem(base, 1, 5, "crude_tank_floating", 0)
