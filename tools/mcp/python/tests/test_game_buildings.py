"""Game buildings page: catalog rows read, derived and saved the way the engine loads them."""
from __future__ import annotations

import json
import time

import pytest

from rust_engine_mcp import game_catalog as gc

tk = pytest.importorskip("tkinter")


def test_derive_mirrors_engine_inference():
    coal = gc.derive("utilities_coal_plant", gc.read_row("utilities_coal_plant"))
    assert (coal["archetype"], coal["family"], coal["generation_mw"]) == ("PowerPlant", "Power", 650.0)
    dam = gc.derive("dam_gravity_v1", gc.read_row("dam_gravity_v1"))
    assert dam["archetype"] == "Dam" and dam["family"] == "Civic" and dam["load_mw"] == 0
    shed = gc.derive("x", dict(gc.TEMPLATE))
    assert shed["archetype"] == "CivilHousing" and shed["construction_ticks"] == 34
    shop = gc.derive("x", dict(gc.TEMPLATE, building_size_x=3))
    assert shop["family"] == "Retail"
    mill = gc.derive("x", dict(gc.TEMPLATE, is_productive=True, segment="Industrial", building_size_x=3))
    assert mill["workers"] == 4 and any("supply-chain role" in w for w in mill["warnings"])
    assert any("'dam'" in w for w in gc.derive("x", dict(gc.TEMPLATE, asset_name="Adam works"))["warnings"])
    # Roles the engine does not parse are reported, not silently accepted.
    store = gc.derive("logistics_storage_warehouse", gc.read_row("logistics_storage_warehouse"))
    assert any("storage_warehouse" in w for w in store["warnings"])


def test_menu_placement_is_declared_and_new_rows_start_dev():
    """CAT-2: a player row needs a known library_subcategory; new and copied rows start dev."""
    subs = gc.role_choices()["library_subcategory"]
    assert "logistics.warehouses" in subs and "defense.air_defense" in subs
    assert gc.TEMPLATE["library_visibility"] == "dev"
    assert not any("menu placement" in e for e in gc.check_row("x", dict(gc.TEMPLATE)))
    player = dict(gc.TEMPLATE, library_visibility="player")
    assert any("menu placement" in e for e in gc.check_row("x", player))
    assert any("not in library_taxonomy" in e for e in gc.check_row("x", dict(player, library_subcategory="industry.nope")))
    assert gc.check_row("x", dict(player, library_subcategory="industry.refineries")) == []
    assert gc.new_row("industrial_fuel_refinery")["library_visibility"] == "dev"


def test_check_and_write_keep_unknown_fields(tmp_path, monkeypatch):
    monkeypatch.setattr(gc, "folder", lambda: tmp_path)
    assert gc.check_row("Bad Id", gc.TEMPLATE)
    assert gc.check_row("ok_id", dict(gc.TEMPLATE, building_size_x=0))
    assert gc.check_row("ok_id", dict(gc.TEMPLATE, power_consumption=-1))
    row = dict(gc.TEMPLATE, sound_class="Machinery", supply_chain_role=None)
    gc.write_row("test_shed", row, new=True)
    with pytest.raises(ValueError):
        gc.write_row("test_shed", row, new=True)
    saved = json.loads((tmp_path/"test_shed.json").read_text(encoding="utf-8"))
    assert saved["sound_class"] == "Machinery" and "supply_chain_role" not in saved
    edited = dict(saved, building_height=4)
    gc.write_row("test_shed", edited, new=False)
    assert list(json.loads((tmp_path/"test_shed.json").read_text(encoding="utf-8"))) == list(saved)
    assert gc.changed_fields(saved, edited) == ["building_height"]


@pytest.fixture
def lab():
    try:
        root = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    root.withdraw()
    from art_pipeline_suite.design_lab import DesignLab
    errors = []
    root.report_callback_exception = lambda typ, value, tb: errors.append(value)
    widget = DesignLab(root)
    widget.pack(fill="both", expand=True)
    widget.errors = errors
    yield widget
    deadline = time.perf_counter() + 20
    while widget.running or widget.timer:
        widget.update()
        assert time.perf_counter() < deadline
        time.sleep(0.01)
    root.destroy()


def test_page_edits_and_links_without_touching_the_catalog(lab, tmp_path, monkeypatch):
    from tkinter import messagebox
    for row in gc.row_ids():
        (tmp_path/f"{row}.json").write_text(json.dumps(gc.read_row(row)), encoding="utf-8")
    monkeypatch.setattr(gc, "folder", lambda: tmp_path)
    lab.game_buildings("concrete_mixer_plant")
    lab.update()
    page = lab.game_page
    assert page.rid == "concrete_mixer_plant" and lab.section == "Game buildings"
    assert str(page.save_button.cget("state")) == "disabled"      # nothing changed yet
    page.vars["building_height"].set("9")
    lab.update()
    assert str(page.save_button.cget("state")) == "normal"
    monkeypatch.setattr(messagebox, "askyesno", lambda *a, **k: True)
    page.save()
    assert gc.read_row("concrete_mixer_plant")["building_height"] == 9
    # Link the open design: the design changes, the catalog row does not.
    before = (tmp_path/"concrete_mixer_plant.json").read_text(encoding="utf-8")
    lab.link_design("concrete_mixer_plant")
    lab.update()
    assert lab.drafts["Building"].catalog_id == "concrete_mixer_plant"
    assert (tmp_path/"concrete_mixer_plant.json").read_text(encoding="utf-8") == before
    page = lab.game_page
    page.search.set("dam")
    lab.update()
    assert page.shown and all("dam" in r or "Dam" in gc.read_row(r).get("asset_name", "") for r in page.shown)
    assert not lab.errors, lab.errors
