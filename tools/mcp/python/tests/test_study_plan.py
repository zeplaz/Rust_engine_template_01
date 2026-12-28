from dataclasses import replace
import json

from PIL import Image
import pytest

from rust_engine_mcp import design_study as lab
from rust_engine_mcp.study_plan import paint_bay, export_plan, inactive_edits, DOOR_MODULES, entrance_review
from rust_engine_mcp.study_plan import edit_door
from rust_engine_mcp.study_geometry import entrance_sides, SIDES
from rust_engine_mcp.study_geometry import resolved_features, DOOR_STYLES
from dataclasses import asdict


def test_increment_decrement_new_bay_and_paint():
    s = lab.Study(shape="Open U", width=8)
    for i in range(1,13):
        s = paint_bay(s,4,4,"Height")
        assert s.heights()[4,4] == i
    assert paint_bay(s,4,4,"Height") == s
    s = paint_bay(paint_bay(s,4,4,"Lamp"),4,4,"Storage")
    for i in reversed(range(12)):
        s = paint_bay(s,4,4,"Height",True)
        assert s.heights().get((4,4),0)==i
    assert s.features == s.zones == ()
    assert paint_bay(s,4,4,"Height",True)==s


def test_doors_and_utility_coordinates(tmp_path):
    s = lab.Study(shape="Block",width=8,depth=6,door="Warehouse")
    with pytest.raises(ValueError,match="exposed"):
        paint_bay(s,1,1,"Door")
    s = paint_bay(s,3,5,"Door")
    s = paint_bay(paint_bay(s,4,3,"Transformer"),4,3,"Utility room")
    changed = replace(s,detail_seed=93,density=100)
    assert resolved_features(changed.heights(),asdict(changed))[4,3]=="Transformer"
    assert (4,3,"Transformer") in inactive_edits(replace(s,width=3))
    export_plan(changed,tmp_path)
    layout = json.loads((tmp_path/"building_bays.json").read_text())
    cells = {(c["x"],c["y"]):c for c in layout["cells"]}
    assert cells[3,5]["door_hint"]=="door_warehouse"
    assert cells[4,3]["prop_hint"]=="prop_transformer"
    assert cells[4,3]["zone"]=="Utility room"
    assert cells[4,3]["local_tile"] == [1,0]
    assert cells[4,3]["bay_in_tile"] == [0,3]
    assert set(DOOR_MODULES)==set(DOOR_STYLES)


def test_door_span_uses_registered_assets():
    draft = lab.Study(shape="Open U",wing=2,door="Industrial gate")
    gate = entrance_review(draft)
    assert gate["available"] and gate["span"]==4 and gate["blocked"]
    assert not entrance_review(replace(draft,door="Service"))["blocked"]
    assert not entrance_review(replace(draft,shape="Block"))["blocked"]


def test_primary_door_exports_on_the_street_bay(tmp_path):
    s = paint_bay(paint_bay(lab.Study(shape="Block", width=8, depth=6, door="Warehouse"), 2, 5, "Door"), 5, 5, "Door")
    s = replace(s, primary_door=(5, 5))
    review = entrance_review(s)
    assert review["primary"] == [5, 5]
    assert [2, 5] in review["street"] and [5, 5] in review["street"]
    export_plan(s, tmp_path)
    cells = {(c["x"], c["y"]): c for c in json.loads((tmp_path/"building_bays.json").read_text())["cells"]}
    assert cells[5, 5].get("primary") is True
    assert "primary" not in cells[2, 5]


@pytest.mark.parametrize("point,face", [((7, 2), 0), ((3, 5), 1), ((0, 2), 2), ((3, 0), 3)])
def test_explicit_face_survives_export_and_render(tmp_path, point, face):
    from rust_engine_mcp.study_geometry import bays

    s = edit_door(lab.Study(shape="Block", width=8, depth=6, doors=()), *point, face=face)
    assert entrance_sides(s.heights(), asdict(s)) == {point: face}
    rendered = {(x, y, side) for x, y, z, side, door, _ in bays(s.heights(), asdict(s)) if door}
    assert rendered == {(*point, face)}
    export_plan(s, tmp_path)
    cells = {(c["x"], c["y"]): c for c in json.loads((tmp_path/"building_bays.json").read_text())["cells"]}
    assert cells[point]["entrance_face"] == face
    assert cells[point]["door_hint"] == DOOR_MODULES[s.door]


def test_courtyard_face_move_remove_and_primary():
    s = lab.Study(shape="Open U", width=8, depth=6, wing=2, doors=())
    heights = s.heights()
    point, face = next((p, i) for p in sorted(heights) for i, (dx, dy) in enumerate(SIDES)
                       if (p[0]+dx, p[1]+dy) not in heights
                       and 0 <= p[0]+dx < s.width and 0 <= p[1]+dy < s.depth)
    s = edit_door(s, *point, face=face)
    street = (3, 5)
    if street not in heights:
        street = max((p for p in heights if (p[0], p[1]+1) not in heights), key=lambda p: p[1])
    moved = edit_door(s, *street, face=1, move_from=point)
    assert entrance_sides(moved.heights(), asdict(moved)) == {street: 1}
    removed = edit_door(moved, *street, remove=True)
    assert entrance_sides(removed.heights(), asdict(removed)) == {}


def test_competing_gate_anchors_report_insufficient_wall():
    s = lab.Study(shape="Block", width=8, depth=6, door="Industrial gate", doors=())
    s = edit_door(edit_door(s, 0, 5, face=1), 3, 5, face=1)
    review = entrance_review(s)
    assert review["span"] == 4
    assert [0, 5] in review["blocked"]


def test_door_preview_refuses_overlap_and_wrong_corner_face():
    from rust_engine_mcp.study_plan import door_edit_preview, door_spans

    s = lab.Study(shape="Block", width=8, depth=6, door="Industrial gate", doors=())
    s = edit_door(s, 2, 5, face=1)
    spans, blocked = door_spans(s, 4)
    assert not blocked and len(spans[2, 5]) == 4
    other = next(p for p in spans[2, 5] if p != (2, 5))
    candidate, _, reason = door_edit_preview(s, *other, face=1)
    assert candidate is None and reason
    with pytest.raises(ValueError, match="face"):
        edit_door(s, 2, 5, face=0, remove=True)
    assert door_spans(s, 4) == (spans, blocked)


def test_access_projection_preserves_ids_and_canonical_offset():
    from rust_engine_mcp.design_study import StudyAccess
    from rust_engine_mcp.study_plan import access_layout, enable_access, access_problems
    from rust_engine_mcp.study_export_extent import compute_extent, canonical_layout

    s = enable_access(lab.Study(shape="Block", width=8, depth=6, doors=((2, 5, 1),)))
    door_id = s.access.doors[0][0]
    a = replace(s.access, primary_door_id=door_id,
                ties=(("tie", 7, 4, 0, "pedestrian", True),),
                routes=(("route", "tie", door_id, ((7, 4), (7, 5))),))
    s = replace(s, access=a)
    assert access_layout(s)["doors"][0]["id"] == door_id
    assert access_problems(s)  # The path enters a built bay.
    source = dict(width=8, depth=6, cells=[dict(x=2,y=5)], access=access_layout(s))
    extent = compute_extent((8,6), [(2,5)], access_cells=[(7,4),(8,4),(7,5)])
    out, _ = canonical_layout(source, extent)
    ox, oy = extent.origin
    assert out["access"]["lot"] == [-ox,-oy,8,6]
    assert out["access"]["ties"][0]["x"] == 7-ox
    assert out["access"]["routes"][0]["cells"][0] == [7-ox,4-oy]


def test_access_disconnection_is_reported_not_a_placement_error():
    from rust_engine_mcp.study_plan import access_problems, access_status, enable_access

    s = enable_access(lab.Study(shape="Block", width=8, depth=6, doors=((2, 5, 1),)))
    door_id = s.access.doors[0][0]
    # Road absence is a status the game resolves, never a hard geometry failure.
    assert access_problems(s) == []
    status = access_status(s)
    assert status["unconnected_doors"] == [door_id]
    assert status["connected_doors"] == []
    assert status["pads"] == [] and status["reserved_open"] == []

    # A pad still reports its usable bay count, and a tie without a route is flagged unused.
    a = replace(s.access, pads=(("loading", "loading", ((0, 0),)),),
                reserved_open=((0, 1),))
    s = replace(s, access=a)
    assert access_problems(s)  # the pad sits on a built bay
    assert access_status(s)["pads"][0] == dict(id="loading", kind="loading", bays=1)


def test_all_masks_are_day_independent_and_not_baked_into_surface(tmp_path):
    s = paint_bay(lab.Study(sky="Day",power="Off",occupancy=100),0,0,"Lamp")
    export_plan(s,tmp_path)
    def read(name):
        with Image.open(tmp_path/f"emission_{name}.png") as image:
            return image.copy()
    on = read("powered")
    assert [hi for lo,hi in on.getextrema()]==[255,255,255]
    assert [hi for lo,hi in read("brownout").getextrema()]==[89,89,89]
    assert read("off").getbbox() is None
    export_plan(replace(s,sky="Night",power="Powered"),tmp_path)
    assert read("powered").tobytes()==on.tobytes()


def test_large_and_small_grids():
    for w,d in ((2,2),(2,24),(24,24),(24,2)):
        s = lab.Study(width=w,depth=d)
        assert len(s.heights()) <= w*d
        assert lab.plan_image(s).size==(640,560)


def test_brownout_matches_engine_short_supply():
    """Studio brownout and the engine's short-supply window output are one number."""
    import re
    from rust_engine_mcp.paths import repo_root
    from rust_engine_mcp.study_geometry import emission_scale
    rust = (repo_root()/"src/render/pixel_world/power_lights.rs").read_text(encoding="utf-8")
    engine = float(re.search(r"Self::Short\s*=>\s*([0-9.]+)", rust).group(1))
    assert emission_scale(dict(sky="Night", power="Brownout")) == pytest.approx(engine)
    assert emission_scale(dict(sky="Night", power="Off")) == 0.0


def test_power_review_reads_game_load_not_markers(tmp_path):
    from rust_engine_mcp.study_plan import power_review, power_note, catalog_rows, grid_roles
    painted = lab.Study(shape="Block", width=8, depth=6,
                        features=((1,1,"Transformer"),), zones=((2,2,"Workshop"),))
    loose = power_review(painted)
    assert loose["load_mw"] is None and "visual only" in loose["warnings"][0]
    row = json.loads((lab.repo_root()/"assets/configs/buildings/abm_site_v1.json").read_text(encoding="utf-8"))
    review = power_review(replace(painted, catalog_id="abm_site_v1"))
    assert review["load_mw"] == pytest.approx(row["power_consumption"]/4.0)
    assert review["transformer_share"] == pytest.approx(review["load_mw"]/10.0)
    assert review["markers"] == ["Transformer", "Workshop"]
    assert "do not change demand" in power_note(review)
    roles, ids = grid_roles()
    assert {"transformer", "substation", "hydro"} <= roles and "grid_substation" in ids
    if "grid_distribution_transformer" in catalog_rows():
        grid = power_review(replace(painted, catalog_id="grid_distribution_transformer"))
        assert grid["load_mw"] == 0.0 and "grid equipment" in grid["warnings"][0]
    assert "not found" in power_review(replace(painted, catalog_id="no_such_row"))["warnings"][0]
    with pytest.raises(ValueError, match="Catalog row"):
        lab.Study(catalog_id="../escape")
    out = tmp_path/"pkg"; out.mkdir()
    export_plan(replace(painted, catalog_id="abm_site_v1"), out)
    layout = json.loads((out/"building_bays.json").read_text(encoding="utf-8"))
    assert layout["power_review"]["load_mw"] == review["load_mw"]


def test_clear_brush_erases_a_bay_and_marks_built_ones():
    from rust_engine_mcp import study_equipment as se
    from rust_engine_mcp.design_study import Study
    s = Study(shape="Block", width=8, depth=6, floors=3, catalog_id="industrial_fuel_refinery")
    s = paint_bay(s, 1, 1, "Vent")
    s = paint_bay(s, 1, 1, "Storage")
    s = paint_bay(s, 1, 1, "Clear")
    assert s.features == ((1, 1, "Clear"),) and s.zones == ()
    assert paint_bay(s, 1, 1, "Clear", remove=True).features == ()
    # Open bay: courtyard fill and the equipment piece over it go; no mark, no refusal.
    s = replace(s, edits=tuple((x, y, 0) for x in range(8) for y in range(2, 6)))
    s = paint_bay(s, 2, 4, "Paved")
    s = paint_bay(s, 4, 5, se.BRUSH_PREFIX + "flare_stack")
    assert s.equipment == ((4, 5, "flare_stack", 0),)
    s = paint_bay(paint_bay(s, 2, 4, "Clear"), 4, 5, "Clear")
    assert s.yard == () and s.equipment == ()
    assert (2, 4, "Clear") not in s.features


def test_generated_designs_vary_and_plants_get_their_units():
    from rust_engine_mcp.study_plan import catalog_building
    from rust_engine_mcp.study_variants import generate_design
    from rust_engine_mcp import study_equipment as se
    _, s, _ = catalog_building("industrial_fuel_refinery")
    designs = [generate_design(s, seed) for seed in range(6)]
    assert generate_design(s, 3) == designs[3]  # same seed, same design
    assert len({(d.shape, d.floors, d.surface.material) for d in designs}) >= 4
    for d in designs:
        assert (d.width, d.depth, d.catalog_id) == (s.width, s.depth, s.catalog_id)
        assert se.review(d) == []  # every generated unit fits
        assert not se.summary(d)["missing"], se.summary(d)
    plain = generate_design(lab.Study(shape="Block", width=8, depth=6, floors=3), 1)
    assert plain.equipment == () and plain.floors >= 3  # no kit family: commercial profile, no units


def test_generated_plants_stay_behind_the_street():
    """GEN-STREET: every recipe building, seeds 1-8, batch lot sizes, publishable as generated."""
    from rust_engine_mcp import study_equipment as se, study_export_extent as extent, studio_batch
    from rust_engine_mcp.study_variants import generate_design

    catalogs = []
    kits, pieces = se.library()
    for kit in kits.values():
        for recipe in kit.get("recipes", []):
            target = recipe.get("target") or {}
            if "Catalog" in target:
                catalogs.append(target["Catalog"])
    assert catalogs
    for catalog_id in catalogs:
        for width, depth in studio_batch.LOTS:
            for seed in range(1, 9):
                study = generate_design(lab.Study(catalog_id=catalog_id, width=width, depth=depth), seed)
                report = extent.study_limits(study)
                blocking = [row for row in report["violations"] if row["blocks_export"]]
                assert not blocking, (catalog_id, width, depth, seed, blocking)
                if not study.equipment:
                    continue
                street = max(y for _, y in study.heights())
                for x, y, piece_id, turn in study.equipment:
                    _, piece_depth = se.footprint(pieces[piece_id], turn)
                    assert y + piece_depth - 1 <= street, (catalog_id, seed, piece_id, y, street)


def test_compact_refinery_search_is_deterministic_and_explains_impossible_plots():
    from rust_engine_mcp import study_equipment as se, study_variants as sv

    compact = lab.Study(shape="Block", width=8, depth=8, catalog_id="industrial_fuel_refinery")
    for seed in range(20):
        candidate = sv.generate_design(compact, seed)
        assert candidate == sv.generate_design(compact, seed)
        assert se.review(candidate) == []
        assert not se.summary(candidate)["missing"]

    tiny = replace(compact, width=2, depth=2)
    candidate = sv.generate_design(tiny, 0)
    assert se.summary(candidate)["missing"]
    assert "Required units without a valid placement" in sv.describe(candidate)


def test_connector_edits_survive_real_save_and_load(tmp_path):
    """PK-3 load_study round-trip from a real written export, not an in-memory mirror.

    A connector run is (kind, tier, points). Its "connection faces" are the two endpoints
    (snapped to equipment ports) and its "usable bays" are every bay cell the polyline
    crosses. Both, plus the resolved tier, must survive a write_study -> load_study reopen.
    """
    from rust_engine_mcp.study_plan import place_connector
    from rust_engine_mcp.study_geometry import run_bays

    s = lab.Study(shape="Block", width=8, depth=6)
    s = place_connector(s, "pipe run", ((1.0, 1.0), (4.0, 1.0), (4.0, 4.0)))
    s = place_connector(s, "cable", ((2.0, 0.0), (2.0, 5.0)))
    assert len(s.connectors) == 2
    assert s.connectors[1][1] == 1  # the crossing cable run rises one tier above the pipe run

    faces = [(pts[0], pts[-1]) for _, _, pts in s.connectors]
    bays = [run_bays(pts) for _, _, pts in s.connectors]

    out = tmp_path / "export"
    out.mkdir()
    lab.write_study(s, 512, out)
    recipe = out / "recipe.json"
    assert recipe.exists()

    reopened = lab.load_study(recipe)

    # Kind, tier and points all round-trip unchanged.
    assert reopened.connectors == s.connectors
    # Connection faces (endpoints snapped to ports) survive the reopen.
    assert [(pts[0], pts[-1]) for _, _, pts in reopened.connectors] == faces
    # Usable bays (cells the run passes through) survive the reopen.
    assert [run_bays(pts) for _, _, pts in reopened.connectors] == bays

    # The package export records the same runs, skipping nothing.
    layout = json.loads((out / "building_bays.json").read_text(encoding="utf-8"))
    assert [(r["kind"], r["tier"]) for r in layout["connectors"]] == [("PipeRun", 0), ("Cable", 1)]


_VALID_CONNECTOR_POINTS = ((0.0, 0.0), (1.0, 1.0))


@pytest.mark.parametrize("connectors", [
    ([["PipeRun", 0, [[0.0, 0.0], [1.0, 1.0]]]],),
    (("PipeRun", 0),),
    (("PipeRun", 0, _VALID_CONNECTOR_POINTS, "extra"),),
    ((7, 0, _VALID_CONNECTOR_POINTS),),
    (("SolarPanel", 0, _VALID_CONNECTOR_POINTS),),
    (("PipeRun", "high", _VALID_CONNECTOR_POINTS),),
    (("PipeRun", -1, _VALID_CONNECTOR_POINTS),),
    (("PipeRun", 8, _VALID_CONNECTOR_POINTS),),
    (("PipeRun", 0, [[0.0, 0.0], [1.0, 1.0]]),),
    (("PipeRun", 0, ((0.0, 0.0),)),),
    (("PipeRun", 0, tuple((float(i), 0.0) for i in range(65))),),
], ids=[
    "row-is-list", "row-too-short", "row-too-long", "kind-not-str", "kind-unknown",
    "tier-not-int", "tier-negative", "tier-eight", "points-not-tuple",
    "points-too-few", "points-too-many",
])
def test_invalid_connector_row_rejected(connectors):
    with pytest.raises(ValueError, match="Invalid connector"):
        lab.Study(shape="Block", width=8, depth=6, connectors=connectors)


@pytest.mark.parametrize("connectors", [
    (("PipeRun", 0, ([0.0, 0.0], (1.0, 1.0))),),
    (("PipeRun", 0, ((0.0, 0.0, 0.0), (1.0, 1.0))),),
    (("PipeRun", 0, ((True, 0.0), (1.0, 1.0))),),
    (("PipeRun", 0, (("a", 0.0), (1.0, 1.0))),),
    (("PipeRun", 0, ((float("nan"), 0.0), (1.0, 1.0))),),
    (("PipeRun", 0, ((float("inf"), 0.0), (1.0, 1.0))),),
], ids=[
    "point-is-list", "point-wrong-arity", "point-bool", "point-non-numeric",
    "point-nan", "point-inf",
])
def test_invalid_connector_point_rejected(connectors):
    with pytest.raises(ValueError, match="Invalid connector point"):
        lab.Study(shape="Block", width=8, depth=6, connectors=connectors)


def test_too_many_connectors_rejected():
    connectors = tuple(("PipeRun", 0, _VALID_CONNECTOR_POINTS) for _ in range(201))
    with pytest.raises(ValueError, match="Too many connectors"):
        lab.Study(shape="Block", width=8, depth=6, connectors=connectors)


def test_doors_on_courts_corners_and_resized_lots_keep_their_wall():
    """ART-DOOR-UX: every refusal names its reason and leaves the draft alone."""
    from rust_engine_mcp.study_plan import door_edit_preview, resize_lot

    ring = {(x, y): 2 for x in range(9) for y in range(9) if not (2 <= x <= 6 and 2 <= y <= 6)}
    s = lab.Study(shape="Custom", width=9, depth=9, door="Industrial gate", doors=(),
                  edits=tuple((x, y, h) for (x, y), h in sorted(ring.items())))
    assert s.heights() == ring
    # The south wall of the north wing looks into the court.
    inside, cells, reason = door_edit_preview(s, 4, 1, face=1)
    assert reason is None and len(cells) == 4 and {y for _x, y in cells} == {1}

    # Around the corner: the same bay order, another wall, one door.
    corner, _, reason = door_edit_preview(edit_door(s, 7, 8, face=1), 8, 7, face=0, move_from=(7, 8))
    assert reason is None
    sides = entrance_sides(corner.heights(), asdict(corner))
    assert sides == {(8, 7): 0} and corner.heights() == ring

    for blocked, why in ((replace(s, yard=((4, 2, "Pool"),)), "pool"),
                         (replace(s, yard=((3, 2, "Pool"), (5, 2, "Pool"))), "bay 5,2"),
                         (replace(s, equipment=((3, 2, "flare_stack", 0),)), "bay 5,2")):
        candidate, _, reason = door_edit_preview(blocked, 4, 1, face=1)
        assert candidate is None and why in reason and blocked.doors == ()

    wider = resize_lot(inside, 12, 11)
    assert wider.doors == inside.doors and wider.heights() == ring
    with pytest.raises(ValueError, match="before resizing"):
        resize_lot(inside, 4, 9)
