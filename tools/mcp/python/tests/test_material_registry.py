"""The shared material registry keeps custom and edited profiles when tools refresh it."""

import json

import pytest
from PIL import Image

from rust_engine_mcp import material_profiles, material_textures as mt


@pytest.fixture
def registry(tmp_path, monkeypatch):
    path = tmp_path / "material_profiles_v1.json"
    monkeypatch.setattr(mt, "profiles_registry_path", lambda: path)
    monkeypatch.setattr(material_profiles, "registry_path", lambda: path)
    mt.write_registry()
    return path


def test_refresh_keeps_custom_and_edited_rows_and_restores_missing_ones(registry):
    material_profiles.register_material_profile("my_custom_panel_01", generator="steel")
    data = json.loads(registry.read_text(encoding="utf-8"))
    data["profiles"]["steel_panel_01"]["roughness_base"] = 0.11
    del data["profiles"]["brick_red_01"]
    registry.write_text(json.dumps(data), encoding="utf-8")

    mt.write_registry()

    rows = json.loads(registry.read_text(encoding="utf-8"))["profiles"]
    assert rows["my_custom_panel_01"] == data["profiles"]["my_custom_panel_01"]
    assert rows["steel_panel_01"]["roughness_base"] == 0.11
    assert "brick_red_01" in rows
    assert [p.name for p in registry.parent.iterdir()] == [registry.name]


def test_refresh_never_replaces_an_unreadable_registry(registry):
    registry.write_text("{ half written", encoding="utf-8")
    with pytest.raises(ValueError):
        mt.write_registry()
    assert registry.read_text(encoding="utf-8") == "{ half written"


@pytest.fixture
def textures(registry, tmp_path, monkeypatch):
    folder = tmp_path / "textures"
    monkeypatch.setattr(mt, "texture_dir", lambda pid: folder / pid)
    monkeypatch.setattr(material_profiles, "texture_dir", lambda pid: folder / pid)
    return folder


def edit(registry, pid, **fields):
    data = json.loads(registry.read_text(encoding="utf-8"))
    data["profiles"][pid].update(fields)
    registry.write_text(json.dumps(data), encoding="utf-8")


@pytest.mark.parametrize("pid,fields,name", [
    ("steel_panel_01", dict(seed=7), "albedo"),
    ("steel_panel_01", dict(roughness_base=0.0), "roughness"),
    ("paint_oxide_red_01", dict(tint=[0.1, 0.2, 0.9]), "albedo"),
])
def test_saved_settings_of_a_built_in_change_its_generated_map(registry, textures, pid, fields, name):
    def make():
        mt.generate_profile(material_profiles.profile_def_for_id(pid), size=16)
        return (textures / pid / f"{name}.png").read_bytes()

    first = make()
    assert make() == first
    edit(registry, pid, **fields)
    assert make() != first and mt.hand_made_maps(pid) == ()


def test_registering_again_keeps_the_label_and_tint(registry):
    edit(registry, "paint_oxide_red_01", label="Red lead")
    material_profiles.register_material_profile("paint_oxide_red_01", generator="paint", seed=3)
    row = json.loads(registry.read_text(encoding="utf-8"))["profiles"]["paint_oxide_red_01"]
    assert row["label"] == "Red lead" and row["tint"] and row["seed"] == 3


def test_hand_made_maps_survive_until_replacement_is_confirmed(registry, textures):
    pid = "steel_panel_01"
    settings = material_profiles.profile_def_for_id(pid)
    mt.generate_profile(settings, size=16)
    albedo = textures / pid / "albedo.png"
    Image.new("RGB", (16, 16), (200, 10, 10)).save(albedo)
    mine = albedo.read_bytes()
    for _ in range(2):  # The first pass must not adopt the file as its own.
        assert mt.generate_profile(settings, size=16)["kept"] == ["albedo"]
        assert albedo.read_bytes() == mine and mt.hand_made_maps(pid) == ("albedo",)
    assert mt.generate_profile(settings, size=16, replace_hand_made=True)["kept"] == []
    assert albedo.read_bytes() != mine and mt.hand_made_maps(pid) == ()


def test_shipped_maps_are_known_as_generated_or_hand_made():
    """Every shipped manifest carries hashes, so Generate never asks about its own output."""
    from rust_engine_mcp.paths import repo_root
    for folder in (repo_root() / "assets/materials/textures").iterdir():
        assert "sha256" in json.loads((folder / "manifest.json").read_text(encoding="utf-8")), folder.name


def test_thumbnail_and_mean_colour_follow_the_albedo(textures, tmp_path, monkeypatch):
    from rust_engine_mcp import material_thumb_cache as cache, study_equipment
    monkeypatch.setattr(cache, "CACHE_DIR", tmp_path / "thumbs")
    monkeypatch.setattr(study_equipment, "repo_root", lambda: tmp_path)
    pid = "steel_panel_01"
    albedo = tmp_path / "assets/materials/textures" / pid / "albedo.png"
    albedo.parent.mkdir(parents=True)
    for stamp, rgb in enumerate(((200, 10, 10), (10, 10, 200)), 1):
        Image.new("RGB", (16, 16), rgb).save(albedo)
        import os
        os.utime(albedo, ns=(stamp * 10**12, stamp * 10**12))
        entry = material_profiles.MaterialProfileEntry(pid, "", "steel", "", albedo, None, None, 0, 0)
        assert cache.get_cached_thumb(entry).getpixel((0, 0)) == rgb
        assert cache.get_cached_thumb(entry).getpixel((0, 0)) == rgb
        assert study_equipment.finish_rgb(pid) == rgb
