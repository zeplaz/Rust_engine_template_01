"""Artist parity v2 pass C: canonical export extent, game limits, Studio-only slots, PAR-0 fixture."""
import json
from dataclasses import replace
from pathlib import Path

import pytest
from PIL import Image

from rust_engine_mcp import game_test as gt
from rust_engine_mcp import studio_promote
from rust_engine_mcp import study_export_extent as ee
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.studio_projects import save_project
from rust_engine_mcp.study_plan import export_plan, resize_lot
from rust_engine_mcp.study_wall_finish import Finish

FIXTURE = Path(__file__).parent/"fixtures"/"par0_refinery_v1.json"
BASE = "industrial_fuel_refinery"


def _promote(tmp_path, monkeypatch, study, name="study_1", row="new_building", row_text="{}", recipe=None):
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    catalog = tmp_path/"assets/configs/buildings"
    catalog.mkdir(parents=True, exist_ok=True)
    (catalog/f"{row}.json").write_text(row_text, encoding="utf-8")
    source = tmp_path/"exports"/name
    source.mkdir(parents=True)
    export_plan(study, source)
    Image.new("RGB", (16, 16)).save(source/"albedo.png")
    if recipe is not None:
        save_project(source/"recipe.json", "Building", "Test", recipe)
    return studio_promote.install_report(source, row)


def _package(result):
    folder = result["package"]
    return (json.loads((folder/"building_bays.json").read_text(encoding="utf-8")),
            json.loads((folder/"frontage.json").read_text(encoding="utf-8")))


def _door_layout(frontage):
    """DoorLayout::parse: street doors are entrance_face 1 on the last package row."""
    return [(c["x"], c["y"], bool(c.get("primary"))) for c in frontage["cells"]
            if c["entrance_face"] == 1 and c["y"] + 1 == frontage["depth"]]


# ---- C5: PAR-0 asymmetric refinery ------------------------------------------------------------

def test_par0_fixture_has_every_required_feature():
    study = gt.par0_refinery_study()
    extent = ee.extent_from_study(study)
    assert extent.mask == (1, 1, 0, 0,
                           1, 0, 1, 0,
                           1, 1, 1, 1)
    assert (1, 1) in extent.interior_empty_tiles                   # fully empty interior tile
    assert {(2, 1), (1, 2), (2, 2)} <= set(extent.mixed_tiles)     # mixed courtyard tiles
    assert extent.reserved["court"]                                 # courtyard reserved, not occupied
    tank, twin = [r for r in study.equipment if r[2] == gt.PAR0_TANK]
    assert tank[3] == 1 and tank[2] == twin[2]                     # rotated tank, identical twin
    xs = {(x - extent.origin[0]) // 4 for x in range(tank[0], tank[0] + 3)}
    assert xs == {1, 2}                                             # crosses tile boundary x = 8
    assert study.primary_door and study.finishes
    assert extent.lot[0] > extent.occupied_size[0] and extent.lot[1] > extent.occupied_size[1]  # blank margin
    assert extent.padding == {"x_far": 2, "y_rear": 1}


def test_par0_table_source_to_package_to_variant_to_turns(tmp_path, monkeypatch):
    """One assertion table: source -> promoted package -> variant mask -> occupied tiles per turn."""
    expected = json.loads(FIXTURE.read_text(encoding="utf-8"))
    study = gt.par0_refinery_study(tuple(expected["offset"]), tuple(expected["lot"]))
    result = _promote(tmp_path, monkeypatch, study, row=BASE)
    package, frontage = _package(result)
    extent = ee.extent_from_layout(package)          # re-reading the package changes nothing
    library = ee.variant_library(extent, expected["library"]["variant_id"], BASE,
                                 expected["library"]["display_name"], 3.0 * max(c["floors"] for c in package["cells"]))
    turns = [ee.rotated_tiles(extent, t) for t in range(4)]
    table = [
        ("source lot", [study.width, study.depth], expected["lot"]),
        ("exported origin", result["extent"]["origin"], expected["origin"]),
        ("padding", result["extent"]["padding"], expected["padding"]),
        ("package bays", [package["width"], package["depth"]], expected["package_bays"]),
        ("built bays", sorted([[c["x"], c["y"]] for c in package["cells"]], key=lambda p: (p[1], p[0])),
         expected["built_bays"]),
        ("court", [list(p) for p in extent.reserved["court"]], expected["court_bays"]),
        ("door", _door_layout(frontage), [(*expected["door"]["bay"], True)]),
        ("door span", package["entrance_review"]["span"], expected["door"]["span"]),
        ("equipment", [dict(piece_id=r["piece_id"], x=r["x"], y=r["y"], turn=r["turn"], material=r["material"])
                       for r in package["equipment"]], expected["equipment"]),
        ("outlets", [dict(outlet_id=o["outlet_id"], kind=o["kind"], local_m=o["local_m"]) for o in package["outlets"]],
         expected["outlets"]),
        ("variant library", library, expected["library"]),
        ("cost basis", extent.occupied_tiles, expected["occupied_tiles"]),
        ("variant accepted", ee.variant_problems(library, library["variant_id"],
                                                 (package["width"], package["depth"]), {BASE}), []),
        ("mixed tiles", [list(t) for t in extent.mixed_tiles], expected["mixed_tiles"]),
        ("interior empty", [list(t) for t in extent.interior_empty_tiles], expected["interior_empty_tiles"]),
        ("turns", turns, expected["turns"]),
    ]
    failures = [(stage, got, want) for stage, got, want in table if got != want]
    assert not failures, failures
    assert result["extent"]["occupied_tiles"] == 8 and result["limits"]["ok"]
    # Quarter turns swap dims and keep the hole: tile (1, 1) maps to (d-1-1, 1) = (1, 1) at turn 1.
    assert turns[1]["dims"] == [3, 4] and [1, 1] not in turns[1]["tiles"]
    assert all(len(t["tiles"]) == 8 for t in turns)


def test_variant_rules_match_read_studio_variant():
    lib = dict(variant_id=f"{BASE}.par0", base_catalog_id=BASE, display_name="x", height_m=6.0,
               footprint=dict(w=4, d=3, cells=[1, 1, 0, 0, 1, 0, 1, 0, 1, 1, 1, 1]))
    assert ee.variant_problems(lib, f"{BASE}.par0", (16, 12), {BASE}) == []
    assert ee.variant_problems(lib, "other", (16, 12), {BASE})[0]["id"] == "variant.id"
    assert ee.variant_problems(lib, f"{BASE}.par0", (16, 12), set())[0]["id"] == "catalog.base"
    bays = ee.variant_problems(lib, f"{BASE}.par0", (14, 12), {BASE})[0]
    assert bays["id"] == "limit.footprint_bays" and "bay column x=14 (tile x=3)" in bays["reason"]
    assert ee.variant_problems(dict(lib, height_m=0), f"{BASE}.par0", (16, 12), {BASE})[0]["id"] == "variant.meta"


# ---- C1: canonical extent -----------------------------------------------------------------------

def test_enlarging_or_moving_the_lot_margin_keeps_cost_ids_doors_and_outlets(tmp_path, monkeypatch):
    base = gt.par0_refinery_study()
    grown = resize_lot(base, base.width + 4, base.depth + 3)
    moved = gt.par0_refinery_study(offset=(5, 2), lot=(22, 15))
    results = [_promote(tmp_path/str(i), monkeypatch, study, name=f"study_{i}")
               for i, study in enumerate((base, grown, moved))]
    packages = [_package(r) for r in results]
    first_layout, first_frontage = packages[0]
    for (layout, frontage), result in zip(packages[1:], results[1:]):
        assert result["extent"]["occupied_tiles"] == results[0]["extent"]["occupied_tiles"]
        assert result["extent"]["mask"] == results[0]["extent"]["mask"]
        assert [o["outlet_id"] for o in layout["outlets"]] == [o["outlet_id"] for o in first_layout["outlets"]]
        assert layout["equipment"] == first_layout["equipment"]
        assert _door_layout(frontage) == _door_layout(first_frontage)
        assert layout["cells"] == first_layout["cells"] and layout["width"] == first_layout["width"]
    assert results[2]["extent"]["origin"] == [5, 2] and results[2]["extent"]["lot"] == [22, 15]
    for name in ("emission_powered.png", "emission_off.png"):
        images = [Image.open(r["package"]/name) for r in results]
        assert all(im.tobytes() == images[0].tobytes() for im in images)


def test_layers_stay_separate_and_margin_yard_is_reported(tmp_path, monkeypatch):
    study = replace(gt.par0_refinery_study(), yard=((7, 6, "Paved"), (17, 3, "Grass")))
    extent = ee.extent_from_study(study)
    assert [6, 6] in [list(p) for p in extent.reserved["yard"]]       # inside the court
    assert extent.outside["yard"] == [(17, 3)]                         # in the lot margin
    assert extent.outside["door_approach"] == [(6, 12)]
    assert extent.occupied_tiles == 8                                  # open areas never cost
    result = _promote(tmp_path, monkeypatch, study)
    package, _ = _package(result)
    assert [c for c in package["yard"]["cells"] if c[2] != "ground"] == [[6, 6, "paved"]]
    assert all(0 <= x < package["width"] and 0 <= y < package["depth"] for x, y, _ in package["yard"]["cells"])
    assert {"layer": "yard", "lot": [17, 3], "value": "grass"} in result["extent"]["dropped"]


def test_extent_from_study_matches_the_export(tmp_path):
    study = gt.par0_refinery_study(offset=(2, 1), lot=(20, 14))
    export_plan(study, tmp_path)
    layout = json.loads((tmp_path/"building_bays.json").read_text(encoding="utf-8"))
    assert ee.extent_from_layout(layout) == ee.extent_from_study(study)


def test_partial_tile_street_row_stays_last_after_padding(tmp_path, monkeypatch):
    study = Study(shape="Block", width=6, depth=5, floors=1)
    result = _promote(tmp_path, monkeypatch, study)
    layout, frontage = _package(result)
    assert (layout["width"], layout["depth"]) == (8, 8)
    assert result["extent"]["padding"] == {"x_far": 2, "y_rear": 3} and result["extent"]["origin"] == [0, -3]
    assert _door_layout(frontage) and all(c["y"] >= 3 for c in layout["cells"])
    assert all(c["local_tile"] == [c["x"] // 4, c["y"] // 4] for c in layout["cells"])
    assert result["fits_catalog"] is None


# ---- C2: limits before export -------------------------------------------------------------------

def test_mask_problems_mirror_the_engine_messages():
    p = ee.variant_mask_problems
    assert p(3, 2, [1, 0, 1, 1, 1, 1], (12, 8)) == []
    bays = p(3, 2, [1] * 6, (12, 12))[0]
    assert "package has 12x12" in bays["reason"] and "bay row z=8 (tile z=2)" in bays["reason"]
    short = p(3, 2, [1, 1, 1, 1], (12, 8))[0]
    assert "mask has 4" in short["reason"] and short["at"] == [[1, 1]]
    assert p(2, 2, [1] * 5, (8, 8))[0]["at"] == [[0, 2]]
    wild = p(3, 2, [1, 1, 1, 1, 2, 1], (12, 8))[0]
    assert "(1,1)=2" in wild["reason"] and wild["at"] == [[1, 1]]
    assert p(7, 1, [1] * 7, (28, 4)) == []       # seven tiles per axis is no longer capped
    over = p(257, 257, [1] * (257 * 257), (1028, 1028))[0]
    assert over["id"] == "limit.footprint" and "65536-bay budget" in over["reason"]
    assert "no occupied tile" in p(2, 1, [0, 0], (8, 4))[0]["reason"]


def test_study_limits_list_unknown_base_and_invalid_equipment():
    study = Study(shape="Block", width=8, depth=4, floors=1, equipment=((0, 0, gt.PAR0_TANK, 0),))
    report = ee.study_limits(study, base_catalog_id="no_such_row", known_rows={BASE})
    ids = [v["id"] for v in report["violations"]]
    assert ids == ["catalog.base", "equipment.placement"]
    equip = report["violations"][1]
    assert equip["at"] == [[0, 0]] and not equip["blocks_export"] and equip["frame"] == "lot bay"
    assert not report["ok"] and report["reason"] == "unknown base catalog ID 'no_such_row'"
    assert report["limits"]["min_bays_per_axis"] == 2 and report["limits"]["bays_per_tile"] == 4
    assert report["limits"]["max_total_bays"] == 65536
    ok = ee.study_limits(gt.par0_refinery_study(), base_catalog_id=BASE, known_rows={BASE})
    assert ok["ok"] and ok["violations"] == [] and ok["tiles"] == [4, 3]


def test_equipment_in_front_of_the_street_blocks_export(tmp_path, monkeypatch):
    study = Study(shape="Custom", width=8, depth=6, floors=1,
                  edits=tuple((x, y, 1) for x in range(4) for y in range(4)),
                  equipment=((5, 3, gt.PAR0_TANK, 0),))
    assert not ee.study_limits(study)["ok"]
    violation = ee.study_limits(study)["violations"][0]
    assert violation["id"] == "limit.street_row" and violation["at"] == [[5, 4], [5, 5]]
    with pytest.raises(ValueError, match="limit.street_row"):
        _promote(tmp_path, monkeypatch, study)
    assert any(r["name"] == "Limit limit.street_row" for r in gt.coverage(study))


# ---- C4: facade and sign slots now export through wall_sections ----------------------------------

def _signed():
    base = gt.par0_refinery_study()
    finish = Finish(base.surface, "Paired", "REFINERY", (1, 2))
    return replace(base, wall_finishes=((6, 11, 0, 1, finish),))


def test_wall_slots_trace_to_readers_and_export_gate_stays_open():
    study = _signed()
    trace = ee.slot_trace(study)
    reads = {r["slot"] for r in trace if r["status"] == "Reads"}
    assert reads == {"facade", "door", "equipment_finish",
                     "wall_surface", "wall_opening", "sign_text", "sign_pixels"}
    assert ee.studio_only(trace) == []
    material = next(r for r in trace if r["slot"] == "wall_surface")
    assert material["location"] == dict(x=6, y=11, storey=0, face="South")
    assert material["export_key"] == "wall_sections[].material"
    gate = ee.export_gate(study, base_catalog_id=BASE, known_rows={BASE})
    assert gate["enabled"] and not gate["reason"] and gate["wall_problems"] == []
    assert gate["limits"]["ok"]


def test_compatible_copy_is_a_noop_once_wall_finishes_export():
    study = _signed()
    copy, stripped = ee.compatible_copy(study)
    assert stripped == [] and copy.wall_finishes == study.wall_finishes
    assert ee.export_gate(copy, base_catalog_id=BASE, known_rows={BASE})["enabled"]
    assert copy.equipment == study.equipment and copy.finishes == study.finishes


def test_promotion_writes_canonical_wall_sections(tmp_path, monkeypatch):
    study = _signed()
    result = _promote(tmp_path, monkeypatch, study, row=BASE)
    layout, _ = _package(result)
    rows = layout["wall_sections"]
    assert len(rows) == 1
    row = rows[0]
    assert row["style"] == "Paired" and row["material"] == "brick_red_01"
    assert row["sign_ref"].startswith("sign_")
    extent = ee.extent_from_study(study)
    assert (row["x"], row["y"], row["storey"], row["face"]) == (
        6 - extent.origin[0], 11 - extent.origin[1], 0, 1)
    assert ee.wall_section_problems(layout) == []


def test_wall_section_problems_reject_invalid_material_and_sign():
    cells = [dict(x=0, y=0, floors=1), dict(x=1, y=0, floors=1)]
    layout = dict(width=2, depth=2, cells=cells, wall_sections=[
        dict(x=0, y=0, storey=0, face=1, material="Kiln brick"),
        dict(x=0, y=0, storey=0, face=3, sign_ref="   "),
        dict(x=1, y=0, storey=0, face=3, sign_ref="x" * 129),
    ])
    problems = ee.wall_section_problems(layout)
    assert all(p["id"] == "wall_sections" and p["blocks_export"] for p in problems)
    reasons = [p["reason"] for p in problems]
    assert any("invalid material id" in r for r in reasons)
    assert sum("invalid sign reference" in r for r in reasons) == 2
    good = dict(width=2, depth=2, cells=cells,
                wall_sections=[dict(x=0, y=0, storey=0, face=1, material="brick_red_01",
                                    sign_ref="sign_ref")])
    assert ee.wall_section_problems(good) == []
