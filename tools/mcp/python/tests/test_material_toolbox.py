"""Artist Studio surface type, reusable sources and game lighting controls."""
from dataclasses import replace
import json

import pytest
from PIL import Image

from rust_engine_mcp import material_library as ml, material_textures as mt, material_view as mv
from test_material_library import root  # noqa: F401
from test_material_workspace import page, lab, wait, type_in  # noqa: F401


def test_custom_surface_group_maps_and_water_history(root):
    lib = ml.MaterialLibrary()
    pid = "river_ink"
    image = root / "ink.png"
    Image.new("RGB", (64, 64), (12, 78, 211)).save(image)
    lib.create(pid, "ripples")
    lib.use_image(pid, image)
    original = (mt.texture_dir(pid) / "albedo.png").read_bytes()
    values = dict(surface_type="Wet silk", category="Textiles / dyed", specular=.45, specular_tint=(.7, .8, .4),
                  normal_strength=.8, coat_roughness=.4, clearcoat=.2, anisotropy=.6, grain_angle=74,
                  metallic=.1, roughness_base=.3, occlusion=.4, foam_strength=.7, stroke_strength=.1, ripple_strength=.3)
    for key, value in values.items():
        lib.set_field(pid, key, value)
    lib.save(pid)
    lib = ml.MaterialLibrary()
    assert all(lib.fields(pid)[k] == v for k, v in values.items())
    assert "Wet silk" in lib.choices("surface_type") and "Textiles / dyed" in lib.choices("category")
    assert (mt.texture_dir(pid) / "albedo.png").read_bytes() == original
    path = lib.water_path()
    path.parent.mkdir(parents=True)
    raw = b'(\r\n    strokes: "lake", // retained\r\n    foam: "foam_a",\r\n)\r\n'
    path.write_bytes(raw)
    lib.assign_water(pid, "strokes", "lake")
    assert path.read_bytes() == raw.replace(b"lake", b"river_ink")
    assert lib.travel() and path.read_bytes() == raw
    assert lib.travel(True) and lib.water_roles() == {"strokes": pid, "foam": "foam_a"}
    path.write_bytes(raw)
    with pytest.raises(ValueError):
        lib.travel()
    assert path.read_bytes() == raw
    for key in (*ml.EXTRA, "roughness_base", "metallic"):
        with pytest.raises(ValueError):
            lib.set_field(pid, key, -1 if key != "specular_tint" else (-1, 0, 1))


def test_generated_patterns_and_lighting(root):
    lib = ml.MaterialLibrary()
    for generator, kind in (("ripples", "Water"), ("weave", "Fabric")):
        lib.create(generator, generator)
        f = lib.fields(generator)
        assert f["surface_type"] == kind
        maps = lib.preview_maps(generator)
        for view in mv.VIEWS:
            assert mv.preview(maps, f, view, "Daylight").mode == "RGB"
        def draw(**options):
            return mv.preview(maps, dict(f, **options), "Lit sphere", "Low sun").tobytes()
        first = draw()
        for key in ("specular", "metallic", "clearcoat", "occlusion", "normal_strength", "anisotropy"):
            assert first != draw(**{key: .95}), key
        assert draw(anisotropy=.65) != draw(anisotropy=.65, grain_angle=80)
        assert draw(clearcoat=.5) != draw(clearcoat=.5, coat_roughness=.9)
        assert draw(specular_tint=(1., 0., .1)) != first


def test_shading_and_water_tabs_save_and_reopen(page):
    page.open_section("Shading")
    type_in(page, "Specular", "0.65")
    type_in(page, "Direction (°)", "90")
    page.open_section("Water")
    type_in(page, "Foam mask gain", "0.33")
    page.save()
    wait(page)
    values = page.library.saved("brick_red_01")
    assert (values["specular"], values["grain_angle"], values["foam_strength"]) == (.65, 90, .33)
    page.open_section("Surface")
    assert page.view.get() == "Lit sphere"

def test_full_building_finish_is_exported_for_the_site_atlas(tmp_path):
    from rust_engine_mcp.design_study import Study
    from rust_engine_mcp.study_plan import export_plan

    study = Study()
    export_plan(replace(study, surface=replace(study.surface, material="texture_024_01")), tmp_path)
    assert json.loads((tmp_path / "building_bays.json").read_bytes())["wall_finish"] == "texture_024_01"
    export_plan(study, tmp_path)
    assert "wall_finish" not in json.loads((tmp_path / "building_bays.json").read_bytes())
