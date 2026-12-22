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
    assert shed["archetype"] == "CivilHousing"
    assert gc.derive("x", dict(gc.TEMPLATE, building_size_x=3))["family"] == "Residential"
    mill = gc.derive("x", dict(gc.TEMPLATE, is_productive=True, segment="Industrial", building_size_x=3))
    assert mill["workers"] == 4 and any("supply-chain role" in w for w in mill["warnings"])
    assert any("'dam'" in w for w in gc.derive("x", dict(gc.TEMPLATE, asset_name="Adam works"))["warnings"])
    # Roles the engine does not parse are reported, not silently accepted.
    store = gc.derive("logistics_storage_warehouse", gc.read_row("logistics_storage_warehouse"))
    assert any("storage_warehouse" in w for w in store["warnings"])


def test_menu_placement_is_declared_and_new_rows_start_dev():
    """CAT-2: a player row needs a known library_subcategory; new and copied rows start dev (CAT-6)."""
    subs = gc.role_choices()["library_subcategory"]
    assert "logistics.warehouses" in subs and "defense.air_defense" in subs
    assert gc.TEMPLATE["library_visibility"] == "dev"
    assert not any("menu placement" in e for e in gc.check_row("x", dict(gc.TEMPLATE)))
    player = dict(gc.TEMPLATE, library_visibility="player")
    assert any("menu placement" in e for e in gc.check_row("x", player))
    assert any("not in library_taxonomy" in e for e in gc.check_row("x", dict(player, library_subcategory="industry.nope")))
    assert gc.check_row("x", dict(player, library_subcategory="industry.refineries")) == []
    assert gc.new_row("industrial_fuel_refinery")["library_visibility"] == "dev"


def test_role_rate_and_legacy_free_templates():
    for row in (gc.new_row(), gc.new_row("industrial_fuel_refinery")):
        assert row["role_only"] is True
        assert not set(gc.LEGACY_BUILD_FIELDS) & row.keys()
        assert type(row[gc.COST_RATE]) is int and row[gc.COST_RATE] > 0
    assert gc.new_row()[gc.COST_RATE] == 100
    for invalid in (None, 0, -1, 2**32, 1.5, True):
        assert gc.check_row("draft", dict(gc.TEMPLATE, **{gc.COST_RATE: invalid}))


def test_duplicate_stock_role_defaults_to_its_equipment_recipe():
    recipe_ids = gc.role_choices()["equipment_recipe_id"]
    assert "industrial_fuel_refinery" in recipe_ids
    assert gc.new_row().get("equipment_recipe_id") is None
    assert gc.new_row("industrial_fuel_refinery")["equipment_recipe_id"] == "industrial_fuel_refinery"


def test_production_controls_follow_the_effective_role():
    assert gc.production_fields("draft", {}) == set()
    assert {"supply_chain", "consumes_resources", "produces_resources"} <= gc.production_fields(
        "draft", {"is_productive": True}
    )
    assert "concrete_portland" in gc.role_choices()["supply_chain"]
    assert "concrete_type" in gc.production_fields("concrete_mixer_plant", {})
    assert "concrete_type" in gc.production_fields("draft", {"supply_chain_role": "integrated_plant"})
    assert "concrete_type" not in gc.production_fields(
        "concrete_mixer_plant", {"supply_chain_role": "cement_kiln", "concrete_type": "Geopolymer"}
    )


def test_check_and_write_keep_unknown_fields(tmp_path, monkeypatch):
    monkeypatch.setattr(gc, "folder", lambda: tmp_path)
    assert gc.check_row("Bad Id", gc.TEMPLATE)
    assert gc.check_row("ok_id", dict(gc.TEMPLATE, building_size_x=0))
    assert gc.check_row("ok_id", dict(gc.TEMPLATE, power_consumption=-1))
    row = dict(gc.TEMPLATE, sound_class="Machinery", supply_chain_role=None,
               library_subcategory="industry.refineries")
    gc.write_row("test_shed", row, new=True)
    with pytest.raises(ValueError):
        gc.write_row("test_shed", row, new=True)
    saved = json.loads((tmp_path/"test_shed.json").read_text(encoding="utf-8"))
    assert saved["sound_class"] == "Machinery" and "supply_chain_role" not in saved
    edited = dict(saved, power_consumption=4)
    gc.write_row("test_shed", edited, new=False)
    assert list(json.loads((tmp_path/"test_shed.json").read_text(encoding="utf-8"))) == list(saved)
    assert gc.changed_fields(saved, edited) == ["power_consumption"]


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


def test_new_role_is_dev_and_takes_a_design_but_cannot_ship_itself(tmp_path, monkeypatch):
    """CAT-6: the Studio proposes a role; promote works; only sign-off makes it a player role."""
    from PIL import Image
    from rust_engine_mcp import studio_promote
    from rust_engine_mcp.design_study import Study
    from rust_engine_mcp.study_plan import export_plan
    role = gc.new_row("industrial_fuel_refinery")
    source_row = gc.read_row("industrial_fuel_refinery")
    catalog = tmp_path/"assets/configs/buildings"
    catalog.mkdir(parents=True)
    monkeypatch.setattr(gc, "folder", lambda: catalog)
    with pytest.raises(ValueError, match="menu placement"):
        gc.write_row("lube_refinery", dict(role, library_subcategory=""), new=True)
    with pytest.raises(ValueError, match="Keep this role on dev"):
        gc.write_row("lube_refinery", dict(role, library_visibility="player"), new=True)
    path = gc.write_row("lube_refinery", role, new=True)
    saved = json.loads(path.read_text(encoding="utf-8"))
    assert saved["library_visibility"] == "dev"
    assert saved["library_subcategory"] == source_row["library_subcategory"]
    assert saved["power_consumption"] == source_row["power_consumption"]
    # A later edit cannot flip it either, by value or by dropping the key (absent means player).
    for flip in (dict(saved, library_visibility="player"), {k: v for k, v in saved.items() if k != "library_visibility"}):
        with pytest.raises(ValueError, match="Keep this role on dev"):
            gc.write_row("lube_refinery", flip, new=False)
    gc.write_row("lube_refinery", dict(saved, power_consumption=9), new=False)

    source = tmp_path/"exports/study_1"
    source.mkdir(parents=True)
    export_plan(Study(shape="Block", width=4, depth=4, floors=1), source)
    Image.new("RGB", (64, 64)).save(source/"albedo.png")
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    result = studio_promote.install_report(source, "lube_refinery", variant="small")
    assert (result["package"]/"library.json").is_file() and result["category"] == "industry"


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
    assert not {"building_height", "building_size_x", "building_size_y", "construction_cost"} & page.vars.keys()
    assert page.production_rows["concrete_type"].winfo_manager() == "pack"
    original = gc.read_row("concrete_mixer_plant")
    page.vars[gc.COST_RATE].set("450")
    lab.update()
    assert str(page.save_button.cget("state")) == "normal"
    monkeypatch.setattr(messagebox, "askyesno", lambda *a, **k: True)
    page.save()
    assert gc.read_row("concrete_mixer_plant") == dict(original, **{gc.COST_RATE: 450})
    # Link the open design: the design changes, the catalog row does not.
    before = (tmp_path/"concrete_mixer_plant.json").read_text(encoding="utf-8")
    lab.link_design("concrete_mixer_plant")
    lab.update()
    assert lab.drafts["Building"].catalog_id == "concrete_mixer_plant"
    assert (tmp_path/"concrete_mixer_plant.json").read_text(encoding="utf-8") == before
    page = lab.game_page
    page.links["concrete_mixer_plant"] = [(tmp_path/"project.json", "West works courtyard")]
    page.draw_links(page.designs_panel)
    page.tabs.select(page.design_area)
    assert page.tabs.tab(page.design_area, "text") == "Authored designs"
    page.search.set("west works")
    assert page.shown == ["concrete_mixer_plant"]
    page.search.set("dam")
    lab.update()
    assert page.shown and all("dam" in r or "Dam" in gc.read_row(r).get("asset_name", "") for r in page.shown)
    assert not lab.errors, lab.errors
