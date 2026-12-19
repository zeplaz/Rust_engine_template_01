"""Pass S refinery acceptance through the Studio model and package boundary."""
from dataclasses import replace
import json
from pathlib import Path

import pytest

from rust_engine_mcp import game_test, study_equipment as kit, study_materials as materials
from rust_engine_mcp import study_role_link as role, study_export_extent as extent
from rust_engine_mcp.design_study import Study, StudyAccess, equipment_preview, read_project, write_study
from rust_engine_mcp.studio_promote import write_frontage
from rust_engine_mcp.study_plan import (access_problems, access_status, crop_lot, door_spans,
                                        export_plan, lot_clips, paint_bay, resize_lot)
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


@pytest.fixture
def refinery_access():
    structure = (
        (x, y, 2)
        for y in range(4, 16)
        for x in range(4, 16)
        if y < 8 or x < 8 or x >= 12
    )
    doors = (("court", 7, 11, 0), ("south", 13, 15, 1),
             ("west", 4, 9, 2), ("staff", 9, 4, 3))
    lane = tuple((x, 16) for x in range(19, 7, -1)) + tuple((8, y) for y in range(15, 10, -1))
    return Study(
        shape="Custom", width=20, depth=20, edits=tuple(structure), door="Service",
        doors=tuple((x, y, face) for _, x, y, face in doors),
        access=StudyAccess(
            doors=doors,
            primary_door_id="court",
            ties=(("vehicle-east", 19, 16, 0, "vehicle", True),
                  ("vehicle-west", 0, 17, 2, "vehicle", False),
                  ("staff-north", 9, 0, 3, "pedestrian", False)),
            routes=(("to-court", "vehicle-east", "court", lane),
                    ("to-loading", "vehicle-east", "loading", lane + ((9, 11),)),
                    ("to-staff", "staff-north", "staff", tuple((9, y) for y in range(4)))),
            pads=(("loading", "loading", ((10, 10), (11, 10), (10, 11), (11, 11))),),
            reserved_open=((10, 14), (11, 14)),
        ),
    )


@pytest.fixture
def refinery_access_package(refinery_access, tmp_path):
    export_plan(refinery_access, tmp_path)
    source = json.loads((tmp_path / "building_bays.json").read_text(encoding="utf-8"))
    package_extent = extent.extent_from_layout(source)
    canonical, _ = extent.canonical_layout(source, package_extent)
    write_frontage(canonical, tmp_path)
    frontage = json.loads((tmp_path / "frontage.json").read_text(encoding="utf-8"))
    return source, canonical, package_extent, frontage


def test_refinery_access_projects_the_studio_geometry_once(refinery_access, refinery_access_package):
    source, canonical, package_extent, frontage = refinery_access_package
    access = frontage["access"]
    assert access == canonical["access"]
    assert access["version"] == 1
    x0, y0 = package_extent.origin
    assert access["lot"] == [-x0, -y0, refinery_access.width, refinery_access.depth]
    assert package_extent.origin != (0, 0)
    assert (frontage["width"], frontage["depth"]) == package_extent.size

    translate = package_extent.to_canonical
    span = source["entrance_review"]["span"]
    spans, blocked = door_spans(refinery_access, span)
    assert not blocked
    expected_doors = {}
    for door_id, x, y, face in refinery_access.access.doors:
        first = min(spans[x, y])
        expected_doors[door_id] = (translate(*first), face, len(spans[x, y]))
    assert len(access["doors"]) == len(expected_doors) == 4
    assert {row["id"]: ((row["x"], row["y"]), row["face"], row["span"])
            for row in access["doors"]} == expected_doors
    assert [row["id"] for row in access["doors"] if row.get("primary")] == ["court"]

    for tie_id, x, y, face, service, primary in refinery_access.access.ties:
        row = next(row for row in access["ties"] if row["id"] == tie_id)
        assert ((row["x"], row["y"]), row["face"], row["service"], row.get("primary", False)) == (
            translate(x, y), face, service, primary,
        )
    assert len(access["ties"]) == 3
    assert {row["tie_id"] for row in access["routes"]} == {"vehicle-east", "staff-north"}
    assert {row["id"]: (row["tie_id"], row["target_id"], tuple(map(tuple, row["cells"])))
            for row in access["routes"]} == {
        route_id: (tie_id, target_id, tuple(translate(*cell) for cell in cells))
        for route_id, tie_id, target_id, cells in refinery_access.access.routes
    }
    assert [tuple(cell) for cell in access["pads"][0]["cells"]] == [
        translate(*cell) for cell in refinery_access.access.pads[0][2]
    ]
    assert set(map(tuple, access["reserved_open"])) == {translate(*cell) for cell in refinery_access.access.reserved_open}
    physical_bays = {(row["x"], row["y"]) for row in canonical["cells"]}
    assert len(physical_bays) == len(frontage["cells"]) == len(refinery_access.heights())
    assert all((row["x"], row["y"]) in physical_bays for row in access["doors"])
    for row in [*access["routes"], *access["pads"]]:
        assert physical_bays.isdisjoint(map(tuple, row["cells"]))


@pytest.mark.parametrize("mirror", [False, True])
@pytest.mark.parametrize("turns", range(4))
def test_refinery_access_package_pose_preserves_open_tiles(refinery_access_package, turns, mirror):
    _, canonical, package_extent, frontage = refinery_access_package
    access = frontage["access"]
    width, depth = package_extent.size

    def pose(x, y, *, edge=False):
        offset = 0 if edge else 1
        if mirror:
            x = width - offset - x
        return ((x, y), (depth - offset - y, x),
                (width - offset - x, depth - offset - y), (y, width - offset - x))[turns]

    def tile(point):
        return tuple(coordinate // 4 for coordinate in point)

    occupied = {tile(pose(row["x"], row["y"])) for row in canonical["cells"]}
    tile_width, tile_depth = package_extent.tiles
    mask = package_extent.mask
    if mirror:
        mask = tuple(mask[y * tile_width + tile_width - 1 - x]
                     for y in range(tile_depth) for x in range(tile_width))
    rotated = extent.rotated_tiles(mask, turns, package_extent.tiles)
    assert occupied == set(map(tuple, rotated["tiles"]))
    assert len(occupied) == package_extent.occupied_tiles

    loading = {tile(pose(*point)) for point in access["pads"][0]["cells"]}
    routes = {tile(pose(*point)) for row in access["routes"] for point in row["cells"]}
    explicit = {tile(pose(*point)) for point in access["reserved_open"]}
    reservations = (loading | routes | explicit) - occupied
    assert loading <= reservations
    open_bays = {tuple(p) for row in [*access["routes"], *access["pads"]] for p in row["cells"]}
    open_bays.update(map(tuple, access["reserved_open"]))
    canonical_occupied = {tile((row["x"], row["y"])) for row in canonical["cells"]}
    assert len(reservations) == len({tile(p) for p in open_bays} - canonical_occupied)

    east = next(row for row in access["ties"] if row["id"] == "vehicle-east")
    court = next(row for row in access["doors"] if row["id"] == "court")
    tie_point = pose(east["x"] + 1, east["y"] + 0.5, edge=True)
    court_point = pose(court["x"] + 1, court["y"] + court["span"] / 2, edge=True)
    assert tie_point != court_point
    lane = next(row["cells"] for row in access["routes"] if row["id"] == "to-court")
    assert pose(*lane[0]) == pose(east["x"], east["y"])
    assert pose(*lane[-1]) == pose(court["x"] + 1, court["y"])


def test_refinery_access_canonical_extent_uses_tie_anchor_only(refinery_access, refinery_access_package):
    from rust_engine_mcp.study_geometry import SIDES

    source, canonical, package_extent, frontage = refinery_access_package
    access = frontage["access"]

    # The canonical extent is identical whether read from the authored Study or from its export.
    assert extent.extent_from_study(refinery_access) == extent.extent_from_layout(source)

    # Each tie's on-lot anchor bay belongs in the extent; its outward (road-side) bay never does.
    # Including the outward bay would shift the canonical origin off the on-lot grid and smear an
    # adjacent open courtyard onto mixed tiles.
    cells = extent.access_extent_cells(access)
    for row in access["ties"]:
        dx, dy = SIDES[row["face"]]
        assert (row["x"], row["y"]) in cells
        assert (row["x"] + dx, row["y"] + dy) not in cells

    # vehicle-west anchors at x = 0 (on-lot); its outward bay is x = -1. The extent's west edge
    # stays at x = 0, never -1.
    west = next(row for row in access["ties"] if row["id"] == "vehicle-west")
    assert west["x"] == 0
    assert package_extent.origin[0] == 0


def test_blocked_primary_tie_reports_primary_and_alternate_usable(refinery_access, tmp_path):
    a = refinery_access.access
    west_route = (("to-west", "vehicle-west", "west",
                   tuple((0, y) for y in range(17, 8, -1)) + tuple((x, 9) for x in range(1, 4))),)
    blocked = replace(a,
                      ties=(("vehicle-east", 7, 7, 0, "vehicle", True),
                            ("vehicle-west", 0, 17, 2, "vehicle", False),
                            ("staff-north", 9, 0, 3, "pedestrian", False)),
                      routes=(west_route[0],
                              ("to-staff", "staff-north", "staff", tuple((9, y) for y in range(4)))))
    study = replace(refinery_access, access=blocked)

    # The blocked primary tie is a hard geometry error; the alternate tie stays clear.
    errors = access_problems(study)
    assert errors and all("vehicle-east" in e for e in errors)
    assert not any("vehicle-west" in e for e in errors)

    # The alternate tie carries the west door; the blocked primary stays unused and its former
    # court route is reported unconnected, never silently rewired to the alternate tie.
    status = access_status(study)
    assert "west" in status["connected_doors"]
    assert "vehicle-west" not in status["unused_ties"]
    assert "vehicle-east" in status["unused_ties"]
    assert "court" in status["unconnected_doors"]
    assert status == access_status(study)  # deterministic

    # The export records the blocked primary tie and refuses to promote a fabricated layout.
    export_plan(study, tmp_path)
    layout = json.loads((tmp_path / "building_bays.json").read_text(encoding="utf-8"))
    assert any("vehicle-east" in e for e in layout["access_errors"])
    assert not any("vehicle-west" in e for e in layout["access_errors"])
    with pytest.raises(ValueError, match="vehicle-east"):
        write_frontage(layout, tmp_path)


def test_no_road_then_road_added_distinguishes_unconnected_from_invalid(refinery_access):
    no_road = replace(refinery_access, access=replace(refinery_access.access, routes=()))

    # No road: every door is valid geometry with a non-blocking "unconnected" verdict.
    assert access_problems(no_road) == []
    assert set(access_status(no_road)["unconnected_doors"]) == {"court", "south", "west", "staff"}
    assert access_status(no_road)["connected_doors"] == []

    # Road added: doors with an in-lot approach link up; the others stay unconnected.
    with_road = replace(no_road, access=replace(no_road.access, routes=refinery_access.access.routes))
    status = access_status(with_road)
    assert set(status["connected_doors"]) == {"court", "staff"}
    assert set(status["unconnected_doors"]) == {"south", "west"}

    # A blocked tie is invalid geometry (blocking), distinct from the non-blocking road verdict.
    blocked = replace(no_road.access,
                      ties=(("vehicle-east", 7, 7, 0, "vehicle", True),
                            ("vehicle-west", 0, 17, 2, "vehicle", False),
                            ("staff-north", 9, 0, 3, "pedestrian", False)))
    assert access_problems(replace(no_road, access=blocked))
    assert not access_problems(no_road)


def test_reserved_open_survives_reload_round_trip(refinery_access, tmp_path):
    write_study(refinery_access, 256, tmp_path)
    loaded, _ = read_project(tmp_path / "recipe.json")

    # The full access block, including reserved_open, survives the save/reload round-trip.
    assert loaded == refinery_access
    assert loaded.access == refinery_access.access
    assert loaded.access.reserved_open == refinery_access.access.reserved_open

    # Re-exporting the reloaded study reproduces the same canonical reservation.
    export_plan(loaded, tmp_path)
    source = json.loads((tmp_path / "building_bays.json").read_text(encoding="utf-8"))
    package_extent = extent.extent_from_layout(source)
    canonical, _ = extent.canonical_layout(source, package_extent)
    write_frontage(canonical, tmp_path)
    frontage = json.loads((tmp_path / "frontage.json").read_text(encoding="utf-8"))
    assert [tuple(p) for p in frontage["access"]["reserved_open"]] == [
        tuple(p) for p in canonical["access"]["reserved_open"]
    ]
    assert set(map(tuple, frontage["access"]["reserved_open"])) == {
        package_extent.to_canonical(*p) for p in refinery_access.access.reserved_open
    }


def test_game_placement_comparison_rejects_duplicate_occupied_tiles(refinery_access_package, tmp_path):
    _, canonical, package_extent, _ = refinery_access_package
    expected = dict(
        catalog_id="industrial_fuel_refinery", columns=len(canonical["cells"]), floors_max=2,
        placement=game_test.expected_plot_placement(canonical, package_extent.tiles, 1),
    )
    origin = (21, 32)
    tiles = [[x + origin[0], z + origin[1]] for x, z in expected["placement"]["occupied_tiles"]]
    row = dict(site_id=2, package_id="industrial_fuel_refinery",
               catalog_id="industrial_fuel_refinery-p1", revision=3, origin=origin,
               occupied_tiles=tiles, quarter_turns=1, mirror_x=False)
    data = dict(studio_placements=[row])
    findings, extra = game_test.dump_findings(data, expected, tmp_path)
    assert next(f for f in findings if f["name"] == "Studio placement")["status"] == game_test.READS
    assert extra["placements"] == [row]

    tiles.append(tiles[0])
    findings, _ = game_test.dump_findings(data, expected, tmp_path)
    assert next(f for f in findings if f["name"] == "Studio placement")["status"] == game_test.ERROR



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
