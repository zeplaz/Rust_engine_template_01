"""STU-VEH-EDITOR: the vehicle page through real widgets."""

import json
from types import SimpleNamespace

import pytest

from rust_engine_mcp import vehicle_document as vd

from test_kit_workspace import type_in
from test_study_equipment import lab  # noqa: F401
from test_vehicle_document import garage  # noqa: F401

tk = pytest.importorskip("tkinter")
from tkinter import messagebox  # noqa: E402

from art_pipeline_suite import vehicle_editor as ve  # noqa: E402
from art_pipeline_suite import vehicle_families_panel as old  # noqa: E402


@pytest.fixture
def page(lab, garage):  # noqa: F811
    page = ve.open_vehicles(lab, "civ_truck_01")
    page.update()
    return page


def test_every_vehicle_draws_every_state_and_angle(page):
    for family in page.families:
        page.open(family)
        assert page.message.cget("text") == "" and page.sheet_error == "", family
        assert bool(page.rows) is not family.startswith(("train_", "dozer_", "excavator_", "loader_", "grader_")), family  # no sheets yet
        quads = {}
        for shown, state in ve.STATES.items():
            page.state.set(shown)
            page.draw()
            assert page.photos, (family, state)
            quads[state] = len(vd.mesh(page.doc.value, state))
        assert quads["night_full"] - quads["full"] == quads["night"] - quads["empty"], family


def test_typing_a_size_edits_the_vehicle_and_undo_returns(page):
    height = page.doc.value["proportions"]["height_m"]
    page.part = "cab"
    page.refresh()
    type_in(page, "Up (m)", "1.9")
    assert page.doc.value["cab"]["center_m"][1] == 1.9
    assert page.buttons["Publish to game…"].cget("state") == "normal"
    page.travel(False)
    page.update()
    assert not page.doc.dirty and page.doc.value["proportions"]["height_m"] == height
    assert page.buttons["Publish to game…"].cget("state") == "disabled"


def test_edits_survive_another_vehicle_and_publish_reaches_the_game_file(page, garage, monkeypatch):  # noqa: F811
    page.doc.set_part("cab", "size_m", 2.0, 1)
    page.refresh()
    page.open("bus_01")
    page.open("civ_truck_01")
    assert page.doc.value["cab"]["size_m"][1] == 2.0
    before = (garage / "civ_truck_01.ron").read_bytes()
    asked = []
    for answer in (False, True):
        monkeypatch.setattr(messagebox, "askokcancel", lambda *a, answer=answer, **_k: asked.append(a[1]) or answer)
        page.publish()
        page.update()
        assert ((garage / "civ_truck_01.ron").read_bytes() == before) is not answer
    assert "Cab size" in asked[0] and "restart" in asked[0]
    assert "2.000" in (garage / "civ_truck_01.ron").read_text(encoding="utf-8")


def test_clicking_a_part_selects_it(page):
    import numpy as np
    page.part_at = np.full((40, 40), vd.PARTS.index("cab"))
    page.pick_part(SimpleNamespace(x=20, y=20))
    assert page.part == "cab"
    page.pick_part(SimpleNamespace(x=900, y=20))
    assert page.part == "cab"


def test_all_six_truck_sheets_open_and_reused_sheets_are_named(page):
    page.view.set("Sprite sheets")
    page.show_view()
    assert len(page.rows) == 6
    for i in range(6):
        page.sheet_box.current(i)
        page.draw()
        assert page.photos and "cannot" not in page.note.cget("text")
    assert "empty midday, loaded midday" in ve.sheets("mbt_01")[0]["note"]


def test_a_broken_sheet_list_or_vehicle_file_is_shown(page, garage, monkeypatch, tmp_path):  # noqa: F811
    bad = tmp_path / "spec.json"
    bad.write_text("{ not json", encoding="utf-8")
    monkeypatch.setattr(old, "VEHICLE_SPEC_REL", bad)
    (garage / "aa_01.ron").write_text("(family_id: ", encoding="utf-8")
    page.open("aa_01")
    assert "cannot be opened" in page.message.cget("text") and "spec.json" in page.sheet_error
    page.open("bus_01")
    assert page.message.cget("text") == "" and page.doc is not None


def test_closing_offers_to_keep_a_draft(page, monkeypatch):
    page.doc.set_part("cab", "size_m", 2.0, 1)
    for answer, leaves, kept in ((None, False, False), (True, True, True)):
        monkeypatch.setattr(messagebox, "askyesnocancel", lambda *_a, answer=answer, **_k: answer)
        assert ve.confirm_leave(page.lab) is leaves
        assert page.doc.draft_path.is_file() is kept
    assert json.loads(page.doc.draft_path.read_text(encoding="utf-8"))["vehicle"]["cab"]["size_m"][1] == 2.0


def test_sliders_pose_the_preview_only_and_pivots_move_with_undo(page):
    page.open("ifv_01")
    page.part = "turret"
    page.refresh()
    page.update()
    assert page.canvas.find_withtag("pivot")
    before = vd.to_ron(page.doc.value)
    for part, angle in (("turret", 90), ("barrel", 20)):
        page.sliders[part].set(angle)
    page.draw()
    rest, posed = page.posed()
    assert any((a[0] != b[0]).any() for a, b in zip(rest, posed))
    assert vd.to_ron(page.doc.value) == before and not page.doc.dirty
    type_in(page, "Pivot forward (m)", "0.4")
    assert page.doc.value["turret"]["pivot_m"][0] == 0.4
    page.travel(False)
    page.update()
    assert vd.to_ron(page.doc.value) == before
    page.open("bus_01")
    page.update()
    assert not page.pose_bar.winfo_ismapped() and page.poses["turret"].get() == 0
