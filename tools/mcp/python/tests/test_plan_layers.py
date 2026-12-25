"""STU-PLAN-LAYERS: hide, lock and show alone on the building plan."""
from __future__ import annotations

from dataclasses import replace

import pytest

from art_pipeline_suite.plan_layers import LAYERS, changed, layer_of
from rust_engine_mcp import study_equipment as se
from rust_engine_mcp.study_plan import paint_bay

from test_design_lab_authoring import ev, start
from test_study_equipment import equip, lab, open_refinery, settle  # noqa: F401  (lab is a fixture)

KEYS = [key for key, _ in LAYERS]


def shown(lab):
    """Key and mouse events need the plan page on a shown window."""
    if lab.plan.winfo_ismapped():
        return
    window = lab.winfo_toplevel()
    window.geometry("1500x900+0+0")
    window.deiconify()
    lab.editor()
    settle(lab)
    assert lab.plan.winfo_ismapped()


def furnished():
    """Something on every layer: a roof piece, a room, a light and a courtyard mark."""
    study = equip(open_refinery(), 0, 0, "prop_vent")
    for x, y, brush in ((2, 2, "Storage"), (3, 2, "Roof lamp"), (1, 8, "Grass")):
        study = paint_bay(study, x, y, brush)
    return study


def toggle(lab, key, letter):
    """One key press on the focused list, as an artist does it."""
    shown(lab)
    layers = lab.plan.layers
    if not layers.is_open:
        layers.open()
    layers.list.select(key)
    lab.update()
    layers.list.tree.focus_force()
    layers.list.tree.event_generate(f"<KeyPress-{letter}>")
    lab.update()


def info(lab):
    return " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("info"))


def texts(lab):
    return [lab.plan.itemcget(i, "text") for i in lab.plan.find_all() if lab.plan.type(i) == "text"]


def test_every_brush_has_a_layer():
    assert KEYS == ["height", "rooms", "doors", "equipment", "lights", "yard"]
    for brush, key in (("Height", "height"), ("Storage", "rooms"), ("Door", "doors"), ("Vent", "equipment"),
                       (se.BRUSH_PREFIX + "prop_vent", "equipment"), ("Connect:Pipe", "equipment"),
                       ("Roof lamp", "lights"), ("Select", "lights"), ("Grass", "yard"), ("Road tie", "yard")):
        assert layer_of(brush) == key, brush
    assert layer_of("Clear") is None and layer_of("") is None


def test_list_offers_show_lock_and_only_from_the_keyboard(lab):
    start(lab, furnished())
    lab.plan.key(type("E", (), dict(keysym="y", state=0))())
    lab.update()
    layers = lab.plan.layers
    assert layers.is_open and str(layers.button.cget("takefocus")) == "1"
    assert [row.label for row in layers.list.rows.values()] == [name for _, name in LAYERS]
    toggle(lab, "rooms", "h")
    toggle(lab, "doors", "l")
    assert layers.hidden("rooms") and layers.locked("doors")
    assert layers.button.cget("text") == "Layers (Y)  ·  1 hidden, 1 locked"
    toggle(lab, "lights", "s")
    assert [k for k in KEYS if not layers.hidden(k)] == ["lights"]
    toggle(lab, "lights", "s")
    layers.list.tree.focus_force()
    lab.set_brush("Height")
    layers.list.tree.event_generate("<Escape>")
    lab.update()
    assert not layers.is_open and lab.brush.get() == "Height"


def test_mouse_opens_the_list_and_clicks_a_toggle(lab):
    start(lab, furnished())
    layers = lab.plan.layers
    shown(lab)
    layers.button.invoke()
    settle(lab)
    tree = layers.list.tree
    x, y, w, h = tree.bbox("equipment", "lock")
    tree.event_generate("<Button-1>", x=x + w // 2, y=y + h // 2)
    lab.update()
    assert layers.locked("equipment")
    layers.button.invoke()
    assert not layers.is_open and layers.locked("equipment")


@pytest.mark.parametrize("key,brush,bay", [
    ("height", "Height", (4, 2)), ("rooms", "Workshop", (4, 2)), ("equipment", "Vent", (4, 2)),
    ("lights", "Wall lamp", (4, 2)), ("yard", "Paved", (2, 8)),
])
def test_brush_skips_a_locked_layer_and_says_so(lab, key, brush, bay):
    start(lab, furnished())
    if key == "lights":  # Light brushes live on the Lighting step.
        lab.select("Building", "Lighting")
        settle(lab)
    toggle(lab, key, "l")
    lab.set_brush(brush)
    before, past = lab.draft, len(lab.history["Building"])
    lab.plan.click(ev(lab, *bay))
    lab.plan.drag_release(ev(lab, *bay))
    settle(lab)
    assert lab.draft == before and len(lab.history["Building"]) == past
    assert "locked" in info(lab)
    toggle(lab, key, "l")
    lab.plan.click(ev(lab, *bay))
    lab.plan.drag_release(ev(lab, *bay))
    settle(lab)
    assert lab.draft != before
    lab.travel(False)
    assert lab.draft == before


def test_clear_and_height_do_not_reach_into_a_locked_layer(lab):
    start(lab, furnished())
    toggle(lab, "rooms", "l")
    before = lab.draft
    lab.set_brush("Clear")
    lab.plan.click(ev(lab, 2, 2))
    assert lab.draft == before and "Rooms, which is locked" in info(lab)
    lab.set_brush("Height")
    lab.plan.cursor = (2, 2)
    heights = before.heights()
    for _ in range(heights[2, 2]):  # Lowering to nothing would drop the room tag too.
        lab.plan.activate(True)
        settle(lab)
    assert (2, 2, "Storage") in lab.draft.zones
    assert lab.draft.heights().get((2, 2), 0) >= 1


def test_right_click_passes_over_a_locked_light(lab):
    start(lab, paint_bay(furnished(), 2, 2, "Roof lamp"))
    toggle(lab, "lights", "l")
    lab.set_brush("Storage")
    lab.plan.click(ev(lab, 2, 2, num=3))
    settle(lab)
    assert (2, 2, "Storage") not in lab.draft.zones
    assert any(r[:3] == (2, 2, "Roof lamp") for r in lab.draft.lights)


def test_locked_equipment_is_not_picked_moved_turned_or_finished(lab):
    start(lab, furnished())
    lab.plan.pick(0)
    toggle(lab, "equipment", "l")
    assert lab.plan.picked is None
    before, inspected = lab.draft, []
    lab.plan.on_inspect = inspected.append
    lab.set_brush("")
    lab.plan.click(ev(lab, 0, 0))
    lab.plan.drag_motion(ev(lab, 4, 4))
    lab.plan.drag_release(ev(lab, 4, 4))
    assert "Equipment is locked" in info(lab)
    for keysym in ("r", "f"):
        lab.plan.cursor = (0, 0)
        lab.plan.key(type("E", (), dict(keysym=keysym, state=0))())
    settle(lab)
    assert lab.draft == before and not inspected


def test_locked_doors_refuse_the_door_brush(lab):
    start(lab, furnished())
    toggle(lab, "doors", "l")
    lab.set_brush("Door")
    before = lab.draft
    for num in (1, 3):
        lab.plan.click(ev(lab, 0, 4, num=num))
        lab.plan.drag_release(ev(lab, 0, 4, num=num))
    settle(lab)
    assert lab.draft == before and "Doors is locked" in info(lab)


def test_hidden_is_view_only(lab, tmp_path):
    start(lab, furnished())
    before, past = lab.draft, len(lab.history["Building"])
    for key in KEYS:
        toggle(lab, key, "h")
    assert lab.draft == before and len(lab.history["Building"]) == past
    assert not lab.plan.find_withtag("equipment") and not lab.plan.find_withtag("lights")
    assert not lab.plan.find_withtag("yard_bounds")
    assert not any(t.isdigit() for t in texts(lab))
    assert lab.recipe() == before  # What Save and Export are given.
    lab.set_brush("Workshop")
    lab.plan.click(ev(lab, 4, 2))
    assert lab.draft == before and "Rooms is hidden" in info(lab)
    for key in KEYS:
        toggle(lab, key, "h")
    assert lab.plan.find_withtag("equipment") and lab.plan.find_withtag("lights")


def test_show_alone_draws_one_layer_and_still_paints_it(lab):
    start(lab, furnished())
    toggle(lab, "rooms", "s")
    assert not lab.plan.find_withtag("equipment") and not lab.plan.find_withtag("lights")
    lab.set_brush("Workshop")
    lab.plan.click(ev(lab, 4, 2))
    lab.plan.drag_release(ev(lab, 4, 2))
    settle(lab)
    assert (4, 2, "Workshop") in lab.draft.zones
    lab.travel(False)
    settle(lab)
    assert (4, 2, "Workshop") not in lab.draft.zones


def test_changed_names_the_layers_an_edit_reaches(lab):
    study = furnished()
    assert changed(study, study) == []
    assert changed(study, replace(study, zones=())) == ["rooms"]
    assert changed(study, paint_bay(study, 3, 2, "Clear")) == ["equipment", "lights"]
