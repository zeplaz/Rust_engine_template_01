from dataclasses import replace
import json

import numpy as np
import pytest
from PIL import Image

from rust_engine_mcp import assembly, design_study as lab
from rust_engine_mcp.surface_rules import PALETTES, Surface, generate_maps, relight
from rust_engine_mcp.study_geometry import bays, study_quads


@pytest.mark.parametrize("material", PALETTES)
def test_surface(material):
    rule = Surface(material=material)
    maps = generate_maps(rule, 256)
    repeat = generate_maps(rule, 256)
    assert len(maps) == 9
    for key, image in maps.items():
        assert image.tobytes() == repeat[key].tobytes()
    assert np.all(np.asarray(maps["height"]) + np.asarray(maps["depth"]) == 255)
    assert maps["orm"].tobytes() == Image.merge("RGB", tuple(
        maps[k] for k in ("ao", "roughness", "metallic"))).tobytes()
    normal = np.asarray(maps["normal"])/127.5-1
    assert np.allclose(np.linalg.norm(normal, axis=2), 1, atol=.008)
    assert maps["height"].getextrema()[1]-maps["height"].getextrema()[0] > 100
    assert relight(maps, 10).tobytes() != relight(maps, 220).tobytes()


def test_flat_and_wrapped_normals():
    flat = generate_maps(Surface(relief_mm=0), 256)
    assert flat["normal"].getpixel((0,0)) == (128,128,255)
    maps = generate_maps(Surface(relief_mm=30, joint=1), 256)
    height = np.asarray(maps["height"], dtype=float)/255
    normal = np.asarray(maps["normal"])/127.5-1
    for axis, channel, sign in ((1,0,1),(0,1,-1)):
        slope = sign*(np.roll(height,1,axis)-np.roll(height,-1,axis))*256*30/4000
        assert np.allclose(normal[:,:,channel], slope*normal[:,:,2], atol=.025)


def test_stage_replay(tmp_path, monkeypatch):
    monkeypatch.setattr(lab, "repo_root", lambda: tmp_path)
    study = lab.Study(sky="Night", shape="Courtyard")
    out = lab.stage(study, 256)
    assert lab.load_study(out/"recipe.json") == study
    recipe = json.loads((out/"recipe.json").read_text())
    assert len(recipe["columns"]) == len(study.heights())
    assert (3, 3) not in study.heights()
    rooms = list(bays(study.heights(), recipe["rules"]))
    assert sum(door for *_, door, lit in rooms) == 1
    quads = list(study_quads(recipe["columns"], recipe["rules"]))
    assert sum(kind == 0 for kind, _ in quads) == len(rooms)
    assert {kind for kind, _ in quads} == set(range(5))
    with pytest.raises(ValueError):
        list(study_quads(recipe["columns"] * 2, recipe["rules"]))
    assert len(list(out.glob("*.png"))) == 16
    assert lab.stage(study, 256) != out
    with pytest.raises(ValueError):
        replace(study, floors=300)


def test_design_controls():
    study = lab.Study()
    maps = generate_maps(study.surface, 256)
    shapes = [k for k in lab.SHAPES if k != "Custom"]
    assert len({tuple(replace(study, shape=k,width=12,depth=11).heights().items()) for k in shapes}) == len(shapes)
    assert len({lab.building_image(replace(study, sky=k), maps).tobytes() for k in lab.SKIES}) == 3
    assert len({lab.vehicle_image(replace(study, body=k), maps).tobytes() for k in lab.BODIES}) == 4


def test_preview_respects_saved_footprint():
    cells = assembly.footprint_cells_for_snapshot(dict(
        seed=42, archetype_id="Custom", district_style="Test",
        footprint=dict(width=8, depth=7, floors=3),
        grammar_rule_chain=dict(footprint_mode="yard_interior")))
    assert max(c["x"] for c in cells) == 7
    assert max(c["y"] for c in cells) == 6
    assert any(c["token"] == "Y" for c in cells)


def test_workspace_history_and_drafts(aps_app):
    aps_app._open_design_lab()
    editor = aps_app._lab
    try:
        editor.select("Building")
        original = editor.draft
        editor.vars["width"].set("14")
        editor.select("Texture")
        editor.next_seed()
        editor.select("Vehicle")
        assert editor.draft.surface.material == "Painted steel"
        editor.select("Building", "Materials")
        assert editor.draft.width == 14
        editor.apply_texture()
        assert editor.draft.surface.seed == 43
        editor.travel(False)
        assert editor.draft.surface == original.surface
        editor.travel(True)
        assert editor.draft.surface.seed == 43
        editor.select("Building", "Plan")
        # ART-TILE-LIMIT: a plan wider than 24 bays is now accepted.
        editor.vars["width"].set("28")
        assert editor.flush()
        assert editor.draft.width == 28
        # Below the 2-bay-per-axis minimum is still rejected and leaves the draft unchanged.
        editor.vars["width"].set("1")
        assert not editor.flush()
        assert editor.draft.width == 28
    finally:
        editor.pack_forget()
        aps_app._tools.pack(fill="both",expand=True)


def test_manual_bays_and_scoped_export(tmp_path, monkeypatch):
    monkeypatch.setattr(lab, "repo_root", lambda: tmp_path)
    s = lab.Study(edits=((0,0,0),(4,4,9)))
    out = lab.stage(s,256,"Building")
    restored, kind = lab.read_project(out/"recipe.json")
    assert kind == "Building" and restored == s
    assert (0,0) not in restored.heights()
    assert restored.heights()[4,4] == 9
    assert not (out/"vehicle.png").exists()
    texture = lab.stage(s,256,"Texture")
    assert not (texture/"building.png").exists()
    assert (texture/"normal.png").is_file()


def test_study_constructs_plans_beyond_24_bays():
    study = lab.Study(width=28, depth=12, edits=((27, 0, 3),), doors=((27, 0, 0),))
    assert (study.width, study.depth) == (28, 12)
    assert study.heights()[27, 0] == 3
    assert study.doors == ((27, 0, 0),)


def test_over_budget_draft_fails_export_visibly_without_clipping():
    from rust_engine_mcp.study_export_extent import study_limits

    study = lab.Study(shape="Block", width=1025, depth=64)
    report = study_limits(study)
    assert not report["ok"]
    assert "65536-bay budget" in report["reason"]
    # Nothing clips or loses draft space: the authored size and full footprint stay.
    assert (study.width, study.depth) == (1025, 64)
    assert len(study.heights()) == 1025 * 64


def test_details_are_kept_past_bay_24_on_a_wide_lot():
    from rust_engine_mcp.design_study import FEATURE_TYPES, Finish, Study, YARD_FILLS, ZONES

    at = (30, 2)
    study = Study(width=40, depth=4, wall_finishes=((*at, 0, 0, Finish(Study().surface)),), features=((*at, FEATURE_TYPES[0]),),
                  zones=((*at, tuple(ZONES)[0]),), yard=((*at, tuple(YARD_FILLS)[0]),), locks=(at,),
                  equipment=((*at, "cdu_column", 0),))
    assert study.locks == (at,)
    with pytest.raises(ValueError, match="bay lock"):
        Study(locks=((32768, 0),))
