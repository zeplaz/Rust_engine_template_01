"""ART-AUTHOR pass A in the Studio widget: strokes, targeting, lot buffering, crop, generate, yard hover."""
from __future__ import annotations

from dataclasses import replace

import pytest

from rust_engine_mcp import study_equipment as se

from test_study_equipment import equip, lab, open_refinery, settle  # noqa: F401  (lab is a fixture)


def ev(lab, x, y, num=1, state=0):
    ox, oy, p = lab.plan.grid_box
    return type("E", (), dict(x=ox + x * p + p // 2, y=oy + y * p + p // 2, num=num, state=state))()


def start(lab, study):
    lab.select("Building", "Plan")
    settle(lab)
    lab.commit(study, rebuild=True)
    settle(lab)


def test_height_stroke_is_one_undo_and_visits_each_bay_once(lab):
    start(lab, open_refinery())
    before, past = lab.draft, len(lab.history["Building"])
    lab.set_brush("Height")
    path = [(1, 6), (2, 6), (3, 6), (2, 6), (1, 6), (1, 7)]
    lab.plan.click(ev(lab, *path[0]))
    for cell in path[1:]:
        lab.plan.drag_motion(ev(lab, *cell))
    lab.plan.drag_release(ev(lab, *path[-1]))
    settle(lab)
    heights = lab.draft.heights()
    assert all(heights[c] == 1 for c in {(1, 6), (2, 6), (3, 6), (1, 7)})
    assert len(lab.history["Building"]) == past + 1
    assert lab.brush.get() == "Height"
    lab.travel(False)
    assert lab.draft == before


def test_stroke_marks_refused_bays_and_keeps_the_tool(lab):
    start(lab, equip(open_refinery(), 3, 7, "fired_heater", 1))
    lab.set_brush("Height")
    lab.plan.click(ev(lab, 1, 8))
    for cell in ((2, 8), (3, 8), (4, 8)):
        lab.plan.drag_motion(ev(lab, *cell))
    lab.plan.drag_release(ev(lab, 4, 8))
    assert {(3, 8), (4, 8)} <= set(lab.plan.stroke_blocked)
    assert lab.plan.find_withtag("stroke_blocked")
    assert lab.draft.equipment == ((3, 7, "fired_heater", 1),)
    assert lab.brush.get() == "Height"


def test_click_on_piece_inspects_and_shift_paints_through(lab):
    start(lab, equip(open_refinery(), 0, 0, "prop_vent"))
    lab.set_brush("Workshop")
    inspected = []
    lab.plan.on_inspect = inspected.append
    before = lab.draft
    lab.plan.click(ev(lab, 0, 0))
    lab.plan.drag_release(ev(lab, 0, 0))
    assert inspected == [0] and lab.draft == before
    lab.plan.click(ev(lab, 0, 0, state=0x1))  # Shift: paint the tag under the roof vent
    settle(lab)
    assert (0, 0, "Workshop") in lab.draft.zones
    assert lab.draft.equipment == before.equipment
    lab.set_brush("Height")
    lab.plan.hover(ev(lab, 0, 0, state=0x1))
    info = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("info"))
    assert "through" in info
    lab.plan.click(ev(lab, 0, 0, state=0x1))  # support-breaking: refused, brush kept
    assert lab.draft.heights()[0, 0] == before.heights()[0, 0]
    assert "Move the equipment" in lab.status.get() and lab.brush.get() == "Height"


def test_delete_clears_tag_before_lowering_one_storey(lab):
    s = replace(open_refinery(), zones=((2, 2, "Storage"),))
    start(lab, s)
    lab.set_brush("Height")
    floors = s.heights()[2, 2]
    lab.plan.cursor = (2, 2)
    lab.plan.key(type("E", (), dict(keysym="Delete"))())
    assert lab.draft.zones == () and lab.draft.heights()[2, 2] == floors
    lab.plan.key(type("E", (), dict(keysym="Delete"))())
    assert lab.draft.heights().get((2, 2), 0) == floors - 1
    assert lab.brush.get() == "Height"


def test_typed_lot_size_waits_and_shrink_defaults_to_cancel(lab, monkeypatch):
    source = equip(open_refinery(), 3, 7, "fired_heater", 1)
    start(lab, source)
    past = len(lab.history["Building"])
    lab.vars["width"].set("2")  # half-typed "2" of "24": buffered, not a resize
    lab.flush(lot=False)
    assert lab.draft == source and "pending" in lab.status.get()
    lab.vars["width"].set("9")
    lab.vars["depth"].set("8")
    outlined = []
    monkeypatch.setattr(lab, "ask_crop", lambda pair, rows: outlined.append(len(lab.plan.find_withtag("clips"))))
    assert lab.resize_lot_command() is False
    assert lab.draft == source and len(lab.history["Building"]) == past
    assert lab.vars["width"].get() == str(source.width)
    assert outlined[0] > 6 and not lab.plan.find_withtag("clips")  # outlined while asking, then cleared
    lab.vars["width"].set("9")
    lab.vars["depth"].set("8")
    monkeypatch.setattr(lab, "ask_crop", lambda pair, rows: (0, 0))
    assert lab.resize_lot_command() is True
    settle(lab)
    assert (lab.draft.width, lab.draft.depth) == (9, 8) and lab.draft.equipment == ()
    assert len(lab.history["Building"]) == past + 1
    lab.travel(False)
    assert lab.draft == source


def test_grow_by_two_through_the_lot_command(lab):
    source = equip(open_refinery(), 3, 7, "fired_heater", 1)
    start(lab, source)
    lab.vars["depth"].set(str(source.depth + 2))
    assert lab.resize_lot_command()
    settle(lab)
    assert lab.draft.heights() == source.heights() and lab.draft.equipment == source.equipment


def test_generate_dialog_shows_counts_and_cancel_keeps_seed(lab, monkeypatch):
    from art_pipeline_suite import design_lab

    start(lab, equip(open_refinery(), 3, 7, "fired_heater", 1))
    seen = []
    monkeypatch.setattr(design_lab.simpledialog, "askinteger", lambda *a, **k: 21)
    monkeypatch.setattr(design_lab.messagebox, "askyesnocancel", lambda *a, **k: True)
    monkeypatch.setattr(design_lab.messagebox, "askyesno", lambda *a, **k: seen.append(a[1]) or False)
    seed, past, before = getattr(lab, "design_seed", 0), len(lab.history["Building"]), lab.draft
    lab.generate_design()
    assert seen and "bays added" in seen[0] and "blocked" in seen[0]
    assert lab.draft == before and len(lab.history["Building"]) == past
    assert getattr(lab, "design_seed", 0) == seed


def test_yard_hover_reports_region_area_and_held_reason(lab):
    s = replace(open_refinery(), courtyard="Grass", features=((6, 9, "Vent"),))
    start(lab, s)
    lab.plan.cursor = (1, 9)
    assert "m² region" in lab.plan.yard_text((1, 9))
    assert "Held at Ground" in lab.plan.yard_text((6, 9))
    assert lab.plan.find_withtag("yard_bounds") and lab.plan.find_withtag("yard_held")


def test_l_locks_the_bay_under_the_cursor(lab):
    start(lab, open_refinery())
    lab.plan.cursor = (2, 2)
    lab.plan.key(type("E", (), dict(keysym="l"))())
    assert lab.draft.locks == ((2, 2),)
    lab.plan.key(type("E", (), dict(keysym="l"))())
    assert lab.draft.locks == ()
