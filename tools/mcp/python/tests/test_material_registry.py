"""The shared material registry keeps custom and edited profiles when tools refresh it."""

import json

import pytest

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
