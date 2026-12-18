"""Courtyard fills: Study fields, palette brush, artist_bays_v1 `yard` export and promote checks."""
from dataclasses import replace
import json

from PIL import Image
import pytest

from rust_engine_mcp import studio_promote
from rust_engine_mcp.design_study import Study, building_scene, plan_image, yard_fills, write_study
from rust_engine_mcp.study_plan import export_plan, export_yard, paint_bay
from rust_engine_mcp.surface_rules import generate_maps


def layout_of(study, folder):
    export_plan(study, folder)
    return json.loads((folder/"building_bays.json").read_text(encoding="utf-8"))


def test_export_omits_yard_when_all_ground(tmp_path):
    study = Study(shape="Open U", width=6, depth=5, wing=1, floors=1)
    assert "yard" not in layout_of(study, tmp_path)
    # An explicit Ground override on a Ground default changes nothing.
    assert export_yard(paint_bay(study, 2, 1, "Ground")) is None


def test_open_u_grass_covers_exactly_the_open_bays(tmp_path):
    study = Study(shape="Open U", width=6, depth=5, wing=1, floors=1, courtyard="Grass", detail_seed=7)
    heights = study.heights()
    layout = layout_of(study, tmp_path)
    yard = layout["yard"]
    assert yard["seed"] == 7
    expected = [[x, y, "grass"] for y in range(5) for x in range(6) if (x, y) not in heights]
    assert expected and yard["cells"] == expected
    assert {(x, y) for x, y, _ in yard["cells"]}.isdisjoint((c["x"], c["y"]) for c in layout["cells"])


def test_overrides_paint_open_bays_and_drop_on_built_bays(tmp_path):
    study = Study(shape="Open U", width=6, depth=5, wing=1, floors=1)
    with pytest.raises(ValueError, match="open bays"):
        paint_bay(study, 0, 0, "Pool")
    study = paint_bay(paint_bay(study, 2, 2, "Pool"), 3, 2, "Trees")
    assert yard_fills(study) == {(2, 2): "Pool", (3, 2): "Trees"}
    assert export_yard(study)["cells"][0] == [1, 1, "ground"]
    # An override left on a bay that later gets floors is dropped from the export.
    built = replace(study, edits=((3, 2, 2),))
    assert built.yard == study.yard
    assert [3, 2, "trees"] not in export_yard(built)["cells"]
    assert all((x, y) != (3, 2) for x, y, _ in export_yard(built)["cells"])
    # Building through the palette clears the override; right click clears too.
    assert (3, 2, "Trees") not in paint_bay(study, 3, 2, "Height").yard
    assert paint_bay(study, 2, 2, "Pool", remove=True).yard == ((3, 2, "Trees"),)


def test_study_rejects_unknown_fill():
    with pytest.raises(ValueError):
        Study(courtyard="Lava")
    with pytest.raises(ValueError):
        Study(yard=((1, 1, "Lava"),))


def test_preview_draws_fills_deterministically():
    study = Study(shape="Open U", width=6, depth=5, wing=1, floors=2, courtyard="Trees")
    maps = generate_maps(study.surface, 256)
    a, _ = building_scene(study, maps)
    b, _ = building_scene(study, maps)
    bare, _ = building_scene(replace(study, courtyard="Ground"), maps)
    assert a.tobytes() == b.tobytes() and a.tobytes() != bare.tobytes()
    pool, _ = building_scene(replace(study, courtyard="Pool", sky="Night"), maps)
    assert pool.size == (640, 560)
    assert plan_image(study).size == (640, 560)


def _package(tmp_path, monkeypatch, study):
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    catalog = tmp_path/"assets/configs/buildings"
    catalog.mkdir(parents=True, exist_ok=True)
    (catalog/"new_building.json").write_text("{}", encoding="utf-8")
    source = tmp_path/"exports/study_7"
    source.mkdir(parents=True)
    export_plan(study, source)
    Image.new("RGB", (16, 16)).save(source/"albedo.png")
    return source


def test_promote_passes_yard_through(tmp_path, monkeypatch):
    study = Study(shape="Open U", width=6, depth=5, wing=1, floors=1, courtyard="Paved")
    source = _package(tmp_path, monkeypatch, study)
    destination = studio_promote.promote(source, "new_building")
    installed = json.loads((destination/"building_bays.json").read_text(encoding="utf-8"))
    # The package is written in canonical extent coordinates: every per-bay key shifts by the
    # exported origin (here 3 bays of rear padding so the street row stays last).
    from rust_engine_mcp.study_export_extent import extent_from_study
    ox, oy = extent_from_study(study).origin
    lot = export_yard(study)
    assert installed["yard"] == dict(lot, cells=[[x-ox, y-oy, fill] for x, y, fill in lot["cells"]])
    built = {(c["x"], c["y"]) for c in installed["cells"]}
    assert not built & {(x, y) for x, y, _ in installed["yard"]["cells"]}


@pytest.mark.parametrize("cell,message", [
    ([1, 1, "lava"], "Unknown courtyard fill"),
    ([0, 0, "grass"], "built bay"),
    ([9, 1, "grass"], "outside"),
])
def test_promote_rejects_invalid_yard(tmp_path, monkeypatch, cell, message):
    study = Study(shape="Open U", width=6, depth=5, wing=1, floors=1, courtyard="Grass")
    source = _package(tmp_path, monkeypatch, study)
    path = source/"building_bays.json"
    layout = json.loads(path.read_text(encoding="utf-8"))
    layout["yard"]["cells"][0] = cell
    path.write_text(json.dumps(layout), encoding="utf-8")
    with pytest.raises(ValueError, match=message):
        studio_promote.promote(source, "new_building")


def test_recipe_round_trip_keeps_yard(tmp_path):
    from rust_engine_mcp.design_study import read_project
    study = paint_bay(Study(shape="Open U", width=6, depth=5, wing=1, floors=1, courtyard="Grass"), 2, 2, "Pool")
    write_study(study, 256, tmp_path, "Building")
    assert read_project(tmp_path/"recipe.json")[0].yard == study.yard


def test_design_lab_courtyard_controls():
    """Tk walk: the Courtyard selector sets the default fill, the palette paints and clears a bay."""
    tk = pytest.importorskip("tkinter")
    from test_design_lab_walk import settle
    try:
        root = tk.Tk()
    except tk.TclError as exc:  # no display
        pytest.skip(f"Tk unavailable: {exc}")
    root.withdraw()
    from art_pipeline_suite.design_lab import DesignLab
    errors = []
    root.report_callback_exception = lambda typ, value, tb: errors.append(value)
    lab = DesignLab(root)
    lab.errors = errors
    try:
        lab.pack(fill="both", expand=True)
        lab.select("Building", "Plan")
        settle(lab)
        lab.commit(replace(lab.draft, shape="Open U", width=6, depth=5, wing=1, edits=()), True)
        settle(lab)
        assert "courtyard" in lab.vars and "Pool" in lab.palette_buttons
        lab.vars["courtyard"].set("Grass")
        lab.flush()
        settle(lab)
        assert lab.draft.courtyard == "Grass"
        lab.palette_buttons["Pool"].invoke()
        lab.paint(2, 2)
        settle(lab)
        assert lab.draft.yard == ((2, 2, "Pool"),)
        lab.paint(0, 0)  # built bay: refused with a message, design unchanged
        assert "open bays" in lab.status.get() and lab.draft.yard == ((2, 2, "Pool"),)
        lab.paint(2, 2, True)
        settle(lab)
        assert lab.draft.yard == ()
        legend = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("legend")
                          if lab.plan.type(i) == "text")
        assert "Grass" in legend
    finally:
        settle(lab)
        root.destroy()


def test_leftover_items_holding_open_bays_at_ground_are_reported_and_clearable():
    from rust_engine_mcp.study_plan import clear_yard_leftovers, inactive_edits, yard_held_bays
    study = Study(shape="Block", width=6, depth=5, floors=1, courtyard="Grass")
    study = paint_bay(paint_bay(study, 2, 2, "Tank"), 3, 2, "Tank")
    # Lowering the bays to open ground leaves the painted tanks behind as inactive rows.
    study = replace(study, edits=((2, 2, 0), (3, 2, 0), (4, 2, 0)), features=((2, 2, "Tank"), (3, 2, "Tank")))
    assert (2, 2) not in study.heights() and (4, 2) not in study.heights()
    assert {(x, y) for x, y, _ in inactive_edits(study)} == {(2, 2), (3, 2)}
    # Export contract: inactive bays never appear in the yard.
    cells = {(x, y) for x, y, _ in export_yard(study)["cells"]}
    assert (2, 2) not in cells and (3, 2) not in cells and (4, 2) in cells
    assert yard_held_bays(study) == [(2, 2), (3, 2)]
    # A Ground override on a held bay means nothing is lost there.
    assert yard_held_bays(paint_bay(study, 3, 2, "Ground")) == [(2, 2)]
    cleared = clear_yard_leftovers(study)
    assert yard_held_bays(cleared) == [] and cleared.features == ()
    cells = {(x, y) for x, y, _ in export_yard(cleared)["cells"]}
    assert {(2, 2), (3, 2)} <= cells
    assert clear_yard_leftovers(cleared) is cleared
