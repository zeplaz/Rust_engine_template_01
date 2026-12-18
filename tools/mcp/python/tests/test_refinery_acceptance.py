"""Pass S refinery acceptance through the Studio model and package boundary."""
from dataclasses import replace
import json
from pathlib import Path

import pytest

from rust_engine_mcp import study_equipment as kit, study_materials as materials
from rust_engine_mcp import study_role_link as role, study_export_extent as extent
from rust_engine_mcp.design_study import equipment_preview, read_project, write_study
from rust_engine_mcp.study_plan import resize_lot, lot_clips, crop_lot, export_plan, paint_bay
from rust_engine_mcp.study_variants import generate_design, candidate_diff
from rust_engine_mcp.study_wall_finish import Finish, faces
from test_study_equipment import open_refinery


@pytest.fixture
def refinery():
    base = open_refinery()
    # Remove a rear corner and an interior bay to create the L and a courtyard.
    base = replace(base, shape="Custom", detail_seed=777,
                   edits=tuple((x, y, h) for (x, y), h in base.heights().items()) + tuple((x, y, 0) for x in range(3) for y in range(2))
                   + ((6, 2, 0),), features=((4, 4, "Door"),), primary_door=(4, 4))
    return kit.place(base, 3, 7, "fired_heater", 1)


def test_rotation_cancel_and_port(refinery):
    original = refinery
    piece = kit.library()[1]["fired_heater"]
    assert kit.footprint(piece, 1) == (3, 2)
    assert kit.rotate_point(piece, 4, 10.8, 1) == pytest.approx((1.2, 4))
    rotated = kit.revise(original, 0, 3, 7, "fired_heater", 0, None)
    assert rotated.equipment != original.equipment
    assert refinery == original


def test_resize_generate_and_cancel(refinery):
    grown = resize_lot(refinery, refinery.width + 2, refinery.depth)
    assert grown.heights() == refinery.heights()
    assert all(x < refinery.width for x, y in grown.heights())
    assert lot_clips(refinery, refinery.width, 8)
    cropped = crop_lot(refinery, refinery.width, 8)
    assert not cropped.equipment and refinery.equipment
    candidate = generate_design(refinery, 17, respect_existing=True)
    assert candidate_diff(refinery, candidate)
    assert refinery.equipment and candidate == generate_design(refinery, 17, respect_existing=True)


def test_material_edit_undo_and_tag_inspection(refinery):
    tagged = replace(refinery, zones=((3, 7, "Workshop"),))
    assert kit.piece_at(tagged, 5, 8)
    painted = kit.set_finish(tagged, 3, 7, "fired_heater", "paint_oxide_red_01")
    assert painted.finishes != tagged.finishes
    assert tagged.heights() == painted.heights()
    wall = next(k for k, door in faces(tagged).items() if not door)
    styled, _ = materials.apply_scope(painted, wall, "Section", Finish(tagged.surface, "Paired", "FUEL"))
    assert materials.resolve(styled, wall)["source"] == "override"
    removed = paint_bay(styled, 5, 8, kit.BRUSH_PREFIX + "fired_heater", remove=True)
    assert removed.heights() == tagged.heights() and not removed.equipment


def test_role_preserves_court_and_reports_access(refinery):
    linked = role.apply_role(refinery, "industrial_fuel_refinery")
    assert replace(linked, catalog_id=refinery.catalog_id) == refinery
    facts = role.compare(linked, "industrial_fuel_refinery")
    assert facts["plan"]["sockets"]
    assert (6, 2) not in linked.heights()
    assert facts["discrepancies"]


def test_export_damage_reload_and_rollback(refinery, tmp_path):
    write_study(refinery, 256, tmp_path)
    loaded, _ = read_project(tmp_path / "recipe.json")
    assert loaded == refinery
    assert equipment_preview(loaded, loaded.heights(), {(5, 8)})
    assert not equipment_preview(loaded, loaded.heights(), {(3, 7)})
    export_plan(loaded, tmp_path)
    package = json.loads((tmp_path / "building_bays.json").read_text())
    assert any(r["piece_id"] == "fired_heater" and r["turn"] == 1 for r in package["equipment"])
    outlet = next(r for r in package["outlets"] if r["outlet_id"] == "fired_heater_03_07_stack")
    assert outlet["local_m"] == pytest.approx([13.2, 35, 32])
    assert extent.extent_from_study(loaded).occupied_tiles > 0
    assert read_project(tmp_path / "recipe.json")[0] == refinery


def test_invalid_edit_keeps_last_valid_revision(refinery):
    with pytest.raises(ValueError):
        kit.revise(refinery, 0, 99, 99, "fired_heater", 1, None)
    assert refinery.equipment == ((3, 7, "fired_heater", 1),)
    assert not kit.review(refinery)



def test_cascade_matches_shared_fixture():
    from rust_engine_mcp.paths import repo_root
    from rust_engine_mcp.process_kits import parse_ron
    from rust_engine_mcp.refinery_model import cascade, sulfur_kg, volume_m3
    data = parse_ron((repo_root() / "assets/configs/refinery_scenarios.ron").read_text(encoding="utf-8"))
    cases = json.loads((Path(__file__).parent / "fixtures" / "refinery_forecast_cases.json").read_text())
    assert cases
    for case in cases:
        feed = next(r for r in data["grades"] if r["grade"] == case["grade"])
        got = cascade(feed, data["upgrades"], set(case["stages"]), case["kg"])
        expect = dict(case["expect"])
        assert got["processed"] == expect.pop("processed"), case
        assert got["products"] == expect, case
    assert sulfur_kg(1_000_000, 3000) == 3000
    assert volume_m3(834, 834) == 1.0


def test_cascade_rejects_underflow():
    from rust_engine_mcp.refinery_model import cascade
    bad = {"sour": False, "cuts": [600, 600, 0]}
    with pytest.raises(ValueError):
        cascade(bad, [], set(), 1000)
