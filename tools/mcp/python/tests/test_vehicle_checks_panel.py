"""STU-VEH-CHECKS: one check list for a vehicle, with its sheet tags and history."""

import json

import pytest

from rust_engine_mcp import vehicle_document as vd

from test_study_equipment import lab  # noqa: F401
from test_vehicle_document import garage  # noqa: F401

tk = pytest.importorskip("tkinter")

from art_pipeline_suite import vehicle_checks_panel as vc  # noqa: E402
from art_pipeline_suite import vehicle_families_panel as families  # noqa: E402
from art_pipeline_suite.vehicle_workspace_panel import (  # noqa: E402
    CHECK_ORDER,
    vehicle_game_read_notes,
    vehicle_generation_history,
    vehicle_promotion_checks,
)


def of(result, group):
    return {item.title: item for item in result["items"] if item.group == group}


@pytest.fixture
def changed_tank_sheet(tmp_path, monkeypatch):
    """mbt_01 with its midday hull no longer the reviewed picture."""
    spec = families.load_vehicle_family_spec()
    sheet = next(f for f in spec["families"] if f["family_id"] == "mbt_01")["sheets"][0]
    sheet["sha256"] = "0" * 64
    (tmp_path / "spec.json").write_text(json.dumps(spec), encoding="utf-8")
    monkeypatch.setattr(families, "VEHICLE_SPEC_REL", tmp_path / "spec.json")
    return sheet["path"]


def test_the_civilian_truck_passes_every_check(garage):  # noqa: F811
    result = vc.vehicle_check_list("civ_truck_01")
    assert result["verdict"] == "Ready"
    assert {item.group for item in result["items"]} == {"passes"}
    assert len(result["items"]) == len(CHECK_ORDER) + 1  # and the shape


def test_the_tank_lists_its_missing_pictures_before_what_passes(garage):  # noqa: F811
    result = vc.vehicle_check_list("mbt_01")
    assert result["verdict"] == "Ready, with gaps"
    groups = [item.group for item in result["items"]]
    assert groups == sorted(groups, key=["wrong", "missing", "passes", "skipped"].index)
    missing = of(result, "missing")
    assert set(missing) == {"Loaded picture", "Night picture"}
    for item in missing.values():
        assert item.fix and item.target[0] == "sheet" and "_" not in item.text


def test_a_changed_tank_sheet_blocks_and_comes_first(garage, changed_tank_sheet):  # noqa: F811
    result = vc.vehicle_check_list("mbt_01")
    first = result["items"][0]
    assert result["verdict"] == "Blocked" and first.group == "wrong" and first.blocks
    assert first.target == ("sheet", changed_tank_sheet) and "reviewed" in first.fix


def test_a_vehicle_without_sheets_is_drawn_from_its_shape_and_not_blocked(garage):  # noqa: F811
    promo = vehicle_promotion_checks("train_engine_01")
    assert promo["verdict"] == "Promoted" and promo["shape_only"]
    assert [c["id"] for c in promo["checks"]] == list(CHECK_ORDER)
    assert "from its shape" in vehicle_game_read_notes(promo)[0]
    result = vc.vehicle_check_list("train_engine_01")
    assert result["verdict"] == "Ready" and "draws it from its shape" in of(result, "passes")["Drawn from its shape"].text


def test_an_unreadable_game_list_does_not_pass_a_vehicle_without_sheets(monkeypatch):
    from art_pipeline_suite import vehicle_workspace_panel as workspace

    monkeypatch.setattr(workspace, "load_vehicle_catalog", lambda *_a, **_k: {})
    assert vehicle_promotion_checks("train_engine_01")["verdict"] == "Blocked"


def test_an_unsaved_shape_fault_names_its_part(garage):  # noqa: F811
    doc = vd.VehicleDocument.open("civ_truck_01")
    doc.set_part("cab", "size_m", 0.0, 1)
    result = vc.vehicle_check_list("civ_truck_01", document=doc)
    assert result["verdict"] == "Blocked" and result["items"][0].target == ("part", "cab")


def test_history_and_sheet_tags_use_plain_words():
    lines = vehicle_generation_history("mbt_01", plain=True)
    assert lines[0].startswith("Shape:")
    assert not any(word in " ".join(lines) for word in ("sha ", "Grammar", "grammar", "full_"))
    title, tags, _path = vc.vehicle_sheet_rows("civ_truck_01")[0]
    assert title == "Empty midday" and tags[0][0] == "Empty"


def test_the_panel_lists_and_selects_by_keyboard(lab, garage, changed_tank_sheet):  # noqa: F811
    picked = []
    panel = vc.VehicleChecksPanel(lab, on_select=lambda *what: picked.append(what))
    panel.place(x=0, y=0, width=420, height=500)
    panel.show("mbt_01", vd.VehicleDocument.open("mbt_01"))
    lab.update()
    assert panel.verdict.cget("text") == "Blocked"
    first = panel.buttons[1]
    assert int(first.cget("takefocus")) == 1 and first.bind("<Return>")
    first.invoke()
    assert picked == [("sheet", changed_tank_sheet)]
    built = panel.body.winfo_children()[0]
    panel.show("mbt_01", panel.document)
    assert panel.body.winfo_children()[0] is built  # an unchanged vehicle keeps its list and focus
    panel.show("train_engine_01", vd.VehicleDocument.open("train_engine_01"))
    lab.update()
    assert panel.verdict.cget("text") == "Ready" and panel.buttons == [panel.again]
    assert not lab.errors
    panel.destroy()
