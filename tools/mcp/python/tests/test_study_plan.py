from dataclasses import replace
import json

from PIL import Image
import pytest

from rust_engine_mcp import design_study as lab
from rust_engine_mcp.study_plan import paint_bay, export_plan, inactive_edits, DOOR_MODULES, entrance_review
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
