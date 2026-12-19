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


@pytest.mark.parametrize("scale", [1.0, 1.25, 1.5])
def test_door_click_faces_and_history(lab, scale):
    from rust_engine_mcp import design_study
    from rust_engine_mcp.study_geometry import entrance_sides
    from dataclasses import asdict

    source = design_study.Study(shape="Block", width=8, depth=6, doors=())
    start(lab, source)
    lab.set_brush("Door")
    lab.plan.on_door_edit = lab.edit_plan_door
    original_box = lab.plan.grid_box
    ox, oy, size = original_box
    scaled_size = max(8, round(size * scale))
    try:
        for point, face, fx, fy in [
            ((7, 2), 0, .9, .5), ((3, 5), 1, .5, .9),
            ((0, 2), 2, .1, .5), ((3, 0), 3, .5, .1),
        ]:
            lab.plan.grid_box = (ox, oy, scaled_size)
            size = scaled_size
            x, y = point
            event = type("E", (), dict(x=round(ox+(x+fx)*size), y=round(oy+(y+fy)*size),
                                      num=1, state=0))()
            lab.plan.click(event)
            settle(lab)
            assert entrance_sides(lab.draft.heights(), asdict(lab.draft))[point] == face
        after = lab.draft
        lab.travel(False)
        lab.travel(True)
        assert lab.draft == after
        lab.plan.key(type("E", (), dict(keysym="Escape"))())
        assert lab.draft == after
    finally:
        lab.plan.grid_box = original_box


def test_door_drag_escape_and_ctrl_selection_do_not_mutate(lab):
    from rust_engine_mcp import design_study
    from rust_engine_mcp.study_plan import edit_door

    source = edit_door(design_study.Study(shape="Block", width=8, depth=6, doors=()), 3, 5, face=1)
    start(lab, source)
    lab.set_brush("Door")
    original_box = lab.plan.grid_box
    ox, oy, p = original_box
    size = max(8, p)
    lab.plan.grid_box = (ox, oy, size)
    try:
        event = type("E", (), dict(x=ox+3*size+size//2, y=oy+5*size+size-1, num=1, state=0))()
        lab.plan.click(event)
        assert lab.plan.door_press == (3, 5)
        lab.plan.key(type("E", (), dict(keysym="Escape"))())
        assert lab.plan.door_press is None and lab.draft == source
        selected = []
        lab.plan.on_select_toggle = selected.append
        event.state = 0x4
        lab.plan.click(event)
        assert selected == [(3, 5)] and lab.draft == source
    finally:
        lab.plan.grid_box = original_box


def test_hover_coalesces_unchanged_target(lab):
    """Repeated pointer motion inside one bay must not tear down and rebuild the hover overlay."""
    start(lab, open_refinery())
    lab.set_brush("Height")
    lab.plan.cursor = (1, 6)
    lab.plan.describe()
    first = set(lab.plan.find_withtag("hover"))
    assert first
    lab.plan.hover(ev(lab, 1, 6))
    assert set(lab.plan.find_withtag("hover")) == first, "unchanged target should not rebuild hover"
    lab.plan.hover(ev(lab, 2, 6))
    assert set(lab.plan.find_withtag("hover")) != first


def test_hover_and_selection_have_distinct_signifiers(lab):
    """Prospective hover and committed selection use different outline colours."""
    from art_pipeline_suite import plan_canvas

    start(lab, open_refinery())
    lab.set_brush("Height")
    lab.plan.cursor = (1, 6)
    lab.plan.describe()
    hover = [i for i in lab.plan.find_withtag("hover") if lab.plan.type(i) == "rectangle"]
    assert hover and lab.plan.itemcget(hover[0], "outline") == plan_canvas.HOVER
    lab.shell.selection = {(1, 6)}
    lab.plan.selection = {(1, 6)}
    lab.plan.draw_selection()
    sel = [i for i in lab.plan.find_withtag("selection") if lab.plan.type(i) == "rectangle"]
    assert sel and lab.plan.itemcget(sel[0], "outline") == plan_canvas.LIGHT_PICKED
    assert plan_canvas.HOVER != plan_canvas.LIGHT_PICKED


def test_picked_equipment_survives_page_switch(lab):
    """One selected object stays selected across Plan ↔ Lighting page changes."""
    start(lab, equip(open_refinery(), 3, 7, "fired_heater", 1))
    lab.plan.pick(0)
    assert lab.plan.picked == (3, 7, "fired_heater", 1)
    lab.select("Building", "Lighting")
    settle(lab)
    assert lab.plan.picked == (3, 7, "fired_heater", 1)
    lab.select("Building", "Plan")
    settle(lab)
    assert lab.plan.picked == (3, 7, "fired_heater", 1)


def test_ctrl_click_selects_without_editing_on_equipment_brush(lab):
    """Ctrl+click selects bays and never places/moves equipment, whatever brush is armed."""
    start(lab, open_refinery())
    lab.set_brush(se.BRUSH_PREFIX + "cdu_column")
    before = lab.draft
    lab.plan.click(ev(lab, 1, 6, state=0x4))
    assert lab.draft == before
    assert (1, 6) in lab.shell.selection
    assert lab.plan.find_withtag("selection")


def test_equipment_ghost_reports_why_it_cannot_place(lab):
    """An invalid placement shows its reason in plain words on the plan's info line."""
    start(lab, open_refinery())
    lab.set_brush(se.BRUSH_PREFIX + "cdu_column")
    lab.plan.cursor = (0, 0)  # roofed bay: a ground-mount column needs open ground
    lab.plan.describe()
    info = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("info"))
    assert "open ground" in info


def test_wall_pick_hover_names_the_face(lab):
    """Materials wall picking shows a precise edge target, not a stale plan brush."""
    start(lab, open_refinery())
    lab.select("Building", "Materials")
    settle(lab)
    lab.plan.cursor = (1, 0)
    lab.plan.wall_face = 3  # north edge
    lab.plan.describe()
    info = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("info"))
    assert "Pick wall" in info and "north" in info
