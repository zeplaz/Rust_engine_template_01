"""ART-AUTHOR pass A: lot geometry, generated candidates, equipment instances, yard regions, orphans."""
from __future__ import annotations

from dataclasses import replace

import pytest

from rust_engine_mcp import study_equipment as se
from rust_engine_mcp.design_study import (Study, equipment_preview, read_project, write_study, yard_contours,
                                          yard_fills)
from rust_engine_mcp.study_plan import (crop_lot, lot_clips, paint_bay, reposition_offset, resize_lot,
                                        toggle_lock)
from rust_engine_mcp.study_variants import candidate_diff, diff_text, generate_design
from rust_engine_mcp.study_wall_finish import Finish, faces, orphan_note, orphaned_walls

from test_study_equipment import equip, open_refinery


def lots():
    """Non-square, offset, stepped and hollow lots (Custom edits over a block)."""
    square = Study(shape="Block", width=6, depth=6, floors=2, setback=0)
    non_square = Study(shape="Block", width=9, depth=5, floors=2, setback=0)
    offset = replace(Study(shape="Custom", width=10, depth=8),
                     edits=tuple((x, y, 2) for x in range(3, 7) for y in range(2, 6)))
    stepped = Study(shape="Stepped terrace", width=8, depth=7, floors=5, setback=0)
    hollow = Study(shape="Courtyard", width=8, depth=8, floors=3, setback=0, courtyard="Grass")
    return dict(square=square, non_square=non_square, offset=offset, stepped=stepped, hollow=hollow)


def decorated():
    s = replace(equip(open_refinery(), 3, 7, "fired_heater", 1), courtyard="Grass")
    s = equip(s, 0, 0, "prop_vent")
    s = se.set_finish(s, 3, 7, "fired_heater", "paint_oxide_red_01")
    wall = next(iter(faces(s)))
    s = replace(s, features=((4, 4, "Door"),), zones=((1, 1, "Workshop"),), yard=((10, 10, "Pool"),),
                primary_door=(4, 4), detail_seed=777, locks=((2, 2),),
                wall_finishes=((*wall, Finish(s.surface, "Paired", "FUEL")),))
    s = paint_bay(s, 2, 1, "Roof lamp")
    return s


METADATA = ("features", "zones", "lights", "equipment", "finishes", "wall_finishes", "detail_seed",
            "primary_door", "locks", "catalog_id", "surface", "door", "facade", "courtyard")


@pytest.mark.parametrize("name", list(lots()))
def test_grow_keeps_every_cell_and_new_strips_start_empty(name):
    source = lots()[name]
    grown = resize_lot(source, source.width + 2, source.depth + 2)
    assert grown.heights() == source.heights()
    assert all(getattr(grown, k) == getattr(source, k) for k in METADATA if k != "yard")
    fills = yard_fills(grown)
    assert {p: f for p, f in fills.items() if p[0] < source.width and p[1] < source.depth} == yard_fills(source)
    assert not any(p[0] >= source.width or p[1] >= source.depth for p in fills)


def test_grow_twice_keeps_metadata_and_round_trips(tmp_path):
    source = decorated()
    grown = resize_lot(resize_lot(source, 14, 12), 14, 15)
    assert grown.heights() == source.heights()
    for key in METADATA:
        assert getattr(grown, key) == getattr(source, key), key
    write_study(grown, 256, tmp_path)
    loaded, _ = read_project(tmp_path / "recipe.json")
    assert loaded == grown


def test_shrink_lists_every_clipped_object_with_full_spans():
    source = decorated()
    rows = lot_clips(source, 9, 8)
    kinds = {r["kind"] for r in rows}
    assert {"bay", "equipment", "equipment finish", "yard"} <= kinds
    heater = next(r for r in rows if r["kind"] == "equipment")
    assert len(heater["cells"]) == 6 and (5, 8) in heater["cells"]  # rotated 3 x 2 span
    assert any(r["kind"] == "yard" and (r["x"], r["y"]) == (10, 10) for r in rows)
    with_tag = replace(source, zones=((10, 2, "Storage"),), lights=())
    assert any(r["kind"] == "use tag" for r in lot_clips(with_tag, 9, 8))
    inactive = replace(source, features=((11, 11, "Vent"),))
    assert any(r["kind"] == "inactive feature" for r in lot_clips(inactive, 9, 8))
    assert lot_clips(source, source.width, source.depth) == []


def test_crop_removes_listed_rows_and_regrowth_never_resurrects():
    source = decorated()
    cropped = crop_lot(source, 9, 8)
    assert (cropped.width, cropped.depth) == (9, 8)
    assert all(p[0] < 9 and p[1] < 8 for p in cropped.heights())
    assert cropped.equipment == ((0, 0, "prop_vent", 0),) and cropped.finishes == ()
    regrown = resize_lot(cropped, 12, 12)
    assert regrown.heights() == cropped.heights()
    assert regrown.equipment == cropped.equipment and regrown.yard == tuple(
        r for r in regrown.yard if r[2] == "Ground" or (r[0], r[1]) in {(y[0], y[1]) for y in cropped.yard})
    assert not any(f != "Ground" for (x, y), f in yard_fills(regrown).items() if x >= 9 or y >= 8)


def test_crop_refuses_an_empty_building_and_resize_refuses_silent_loss():
    s = replace(Study(shape="Custom", width=8, depth=8), edits=((6, 6, 2),))
    with pytest.raises(ValueError, match="no floors"):
        crop_lot(s, 4, 4)
    with pytest.raises(ValueError, match="Move or clear"):
        resize_lot(decorated(), 9, 8)


def test_reposition_shifts_instead_of_cropping():
    s = replace(Study(shape="Custom", width=8, depth=6), edits=tuple((x, y, 2) for x in (5, 6) for y in (1, 2)),
                zones=((6, 2, "Storage"),))
    offset = reposition_offset(s, 4, 6)
    assert offset is not None and not lot_clips(s, 4, 6, *offset)
    moved = crop_lot(s, 4, 6, *offset)
    assert sorted(moved.heights().values()) == sorted(s.heights().values())
    assert moved.zones == ((6 - offset[0], 2 - offset[1], "Storage"),)


def test_generator_keeps_doors_tags_yard_openings_and_locks():
    source = open_refinery()
    source = replace(source, zones=((0, 0, "Workshop"),), features=((11, 0, "Vent"),),
                     yard=((6, 10, "Pool"),), locks=((5, 0),), primary_door=None)
    for seed in range(6):
        out = generate_design(source, seed)
        heights = out.heights()
        assert (0, 0) in heights and (11, 0) in heights
        assert (6, 10) not in heights
        assert heights.get((5, 0), 0) == source.heights().get((5, 0), 0)
        assert out.zones == source.zones and out.features == source.features
        assert not se.review(out)
        assert out == generate_design(source, seed)  # repeated seed, same design


def test_replacement_mode_keeps_hard_locked_pieces():
    source = equip(equip(open_refinery(), 3, 7, "fired_heater", 1), 8, 7, "vdu_column")
    locked = toggle_lock(source, 3, 7)
    out = generate_design(locked, 5, respect_existing=False)
    assert (3, 7, "fired_heater", 1) in out.equipment
    rows = [r for r in out.equipment if r[2] == "fired_heater"]
    assert len(rows) >= 1 and not se.review(out)


def test_candidate_diff_counts_and_first_blocked_repair():
    source = equip(open_refinery(), 3, 7, "fired_heater", 1)
    out = generate_design(source, 3, respect_existing=False)
    diff = candidate_diff(source, out)
    assert {"added", "removed_bays", "changed", "removed", "blocked", "first_blocked"} <= set(diff)
    assert diff["added"] == len(set(out.heights()) - set(source.heights()))
    if (3, 7, "fired_heater", 1) not in out.equipment:
        assert any("Fired heater" in r or "fired" in r.lower() for r in diff["removed"])
    text = diff_text(diff)
    assert "bays added" in text and "blocked" in text
    same = candidate_diff(source, source)
    assert (same["added"], same["removed_bays"], same["changed"], same["removed"]) == (0, 0, 0, [])


def test_rotated_tanks_and_roof_vents_obey_generator_exclusions():
    s = equip(equip(open_refinery(), 6, 6, "bullet_tank", 1), 1, 1, "prop_vent")
    for seed in (1, 2):
        out = generate_design(s, seed, respect_existing=True)
        assert {(6, 6, "bullet_tank", 1), (1, 1, "prop_vent", 0)} <= set(out.equipment)
        assert out.heights().get((1, 1)) == s.heights()[1, 1]
        assert not any(p in out.heights() for p in se.cells(se.library()[1]["bullet_tank"], 6, 6, 1))
        assert not se.review(out)


# ------------------------------------------------------------------ equipment instances

def test_instance_move_turn_swap_remove_and_reselect():
    s = equip(equip(open_refinery(), 3, 7, "fired_heater"), 8, 7, "vdu_column")
    s = se.set_finish(s, 3, 7, "fired_heater", "paint_oxide_red_01")
    index = s.equipment.index((3, 7, "fired_heater", 0))
    moved = se.move(s, index, 0, 6)
    assert se.finish_for(moved, 0, 6, "fired_heater") == "paint_oxide_red_01"
    assert se.finish_for(moved, 3, 7, "fired_heater") is None
    assert se.index_of(moved, (0, 6, "fired_heater", 0)) == moved.equipment.index((0, 6, "fired_heater", 0))
    # Self is excluded: turning in place over its own old cells is fine.
    turned = se.revise(moved, se.index_of(moved, (0, 6, "fired_heater", 0)), 0, 6, "fired_heater", 1,
                       "paint_oxide_red_01")
    assert (0, 6, "fired_heater", 1) in turned.equipment
    with pytest.raises(ValueError, match="same equipment family"):
        se.revise(s, index, 3, 7, "lift_overrun", 0, None)
    swapped = se.revise(s, index, 3, 7, "cdu_column", 0, None)
    assert (3, 7, "cdu_column", 0) in swapped.equipment and swapped.finishes == ()
    removed = se.remove(s, index)
    assert removed.equipment == ((8, 7, "vdu_column", 0),) and removed.finishes == ()
    with pytest.raises(ValueError, match="overlaps"):
        se.move(s, index, 7, 6)


# ------------------------------------------------------------------ damage (PK-0)

def test_preview_removes_on_origin_strike_only_and_follows_review():
    s = equip(open_refinery(), 3, 7, "fired_heater", 1)
    heights = s.heights()
    distal = se.cells(se.library()[1]["fired_heater"], 3, 7, 1)[-1]
    assert distal != (3, 7)
    assert len(equipment_preview(s, heights, {distal})) == 1
    assert equipment_preview(s, heights, {(3, 7)}) == []
    # A piece the review refuses (floors under a ground unit) is never previewed, struck or not.
    bad = replace(s, edits=tuple(e for e in s.edits if (e[0], e[1]) != (4, 8)))
    assert se.review(bad) and equipment_preview(bad, bad.heights()) == []
    assert se.export_rows(bad, {}) == []


# ------------------------------------------------------------------ yard regions

def test_yard_contours_split_diagonal_contact_and_keep_voids():
    diagonal = yard_contours({(0, 0): "Grass", (1, 1): "Grass"})
    assert [r["area_m2"] for r in diagonal] == [16, 16]
    ring = {(x, y): "Paved" for x in range(4) for y in range(4) if (x, y) not in ((1, 1), (2, 2))}
    (region,) = yard_contours(ring)
    assert region["area_m2"] == 14 * 16 and len(region["outer"]) == 1 and len(region["holes"]) == 2
    passage = {(x, 0): "Grass" for x in range(3)} | {(1, 1): "Grass"} | {(x, 2): "Grass" for x in range(3)}
    (narrow,) = yard_contours(passage)
    assert narrow["area_m2"] == 7 * 16 and len(narrow["outer"]) == 1 and not narrow["holes"]
    mixed = yard_contours({(0, 0): "Grass", (1, 0): "Pool"})
    assert sorted(r["fill"] for r in mixed) == ["Grass", "Pool"]


# ------------------------------------------------------------------ wall finish orphans

def test_orphaned_wall_finishes_are_listed_after_geometry_change():
    s = Study(shape="Block", width=4, depth=4, floors=2, setback=0)
    walls = sorted(faces(s))
    top = next(k for k in walls if k[2] == 1)
    s = replace(s, wall_finishes=((*top, Finish(s.surface, "Blank")),))
    assert orphaned_walls(s) == [] and orphan_note(s) == ""
    lowered = replace(s, floors=1)
    assert orphaned_walls(lowered) == [top]
    assert "no longer match a wall" in orphan_note(lowered)


def test_saved_shape_aligns_explicitly_and_never_scales():
    from rust_engine_mcp.study_shapes import align_shape
    edits = ((0, 0, 2), (1, 0, 2), (1, 1, 3))
    assert align_shape(edits, 2, 2, 6, 5) == edits
    assert align_shape(edits, 2, 2, 6, 5, "Street centre") == ((2, 3, 2), (3, 3, 2), (3, 4, 3))
    with pytest.raises(ValueError, match="Expand the lot"):
        align_shape(edits, 8, 2, 6, 5)
