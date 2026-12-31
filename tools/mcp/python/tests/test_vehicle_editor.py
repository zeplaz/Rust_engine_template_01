"""STU-VEH-EDITOR: the vehicle page through real widgets."""

import json
import time
from types import SimpleNamespace

import numpy as np
import pytest

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_roles as vr

from test_kit_workspace import type_in
from test_study_equipment import lab  # noqa: F401
from test_vehicle_document import garage  # noqa: F401

tk = pytest.importorskip("tkinter")
from tkinter import messagebox  # noqa: E402

from art_pipeline_suite import vehicle_editor as ve  # noqa: E402
from art_pipeline_suite import vehicle_handles as vh  # noqa: E402
from art_pipeline_suite import vehicle_families_panel as old  # noqa: E402


@pytest.fixture
def roles(garage, tmp_path, monkeypatch):  # noqa: F811
    """A role file in a private folder, with the plan's first rows."""
    rows = [("cargo_light", "civ_truck_01", "truck"), ("cargo_heavy", "ural_01", "truck"),
            ("passenger", "bus_01", "bus"), ("unit_mechanized", "ifv_01", "ifv"),
            ("unit_engineer", "ural_01", "truck, excavator"), ("machine_excavator", "excavator_01", "excavator")]
    copy = tmp_path / "vehicle_roles.ron"
    copy.write_text("(\n  schema_version: 1,\n  roles: [\n" + "".join(
        f'    (id: "{i}", family: "{f}", kinds: [{k}]),\n' for i, f, k in rows) + "  ],\n)\n", encoding="utf-8")
    monkeypatch.setattr(vr, "path", lambda: copy)
    return copy


@pytest.fixture
def page(lab, garage, roles):  # noqa: F811
    page = ve.open_vehicles(lab, "civ_truck_01")
    page.update()
    return page


def show(lab, width=1280, height=720):
    """The Studio on screen, so sizes, focus and clicks are real."""
    top = lab.winfo_toplevel()
    top.deiconify()
    top.geometry(f"{width}x{height}+0+0")
    for _ in range(3):
        top.update()


def machine(garage):  # noqa: F811
    """An excavator made from the tank: a boom on the upper body, a stick on it and a bucket on that."""
    data = vd.parse((garage / "mbt_01.ron").read_text(encoding="utf-8"))
    data.update(family_id="excavator_01", kind="excavator", barrel=None)
    data["state_rules"] = {k: {**v, "parts": [p for p in v["parts"] if p != "barrel"]}
                           for k, v in data["state_rules"].items()}
    data["implements"] = []
    carrier, at = "house", 0.6
    for name, rest, low, high in (("boom", 30.0, -10.0, 60.0), ("stick", -60.0, -150.0, -20.0),
                                  ("bucket", -15.0, -120.0, 60.0)):
        data["implements"].append(dict(
            name=name, parent=carrier, pivot_m=[at, 2.2, 0.0], rest_deg=rest, range_deg=[low, high],
            parts=[dict(size_m=[1.8, 0.4, 0.4], center_m=[at + 0.9, 2.2, 0.0], color_slot="body")]))
        carrier, at = name, at + 1.8
    data["sockets"].append(dict(name="work_tip", translation_m=[at, 2.2, 0.0]))
    (garage / "excavator_01.ron").write_text(vd.to_ron(data), encoding="utf-8")


@pytest.fixture
def shown(lab, garage, roles):  # noqa: F811
    machine(garage)
    show(lab)
    page = ve.open_vehicles(lab, "civ_truck_01")
    for _ in range(3):
        page.update()
    return page


def press(widget, sequence):
    widget.focus_force()
    widget.update()
    widget.event_generate(sequence)
    widget.update()


def screen(page, point):
    scale, origin = page.frame
    return vh.to_screen(point, page.facing, scale, origin)


def click(page, x, y):
    page.canvas.event_generate("<Button-1>", x=int(x), y=int(y))
    page.canvas.event_generate("<ButtonRelease-1>", x=int(x), y=int(y))
    page.update()


def pixel_of(page, key):
    """A pixel well inside what the picture shows of one tree row."""
    mask = page.part_at == page.part_names.index(key)
    inner = mask.copy()
    for axis in (0, 1):
        for by in (-2, 2):
            inner &= np.roll(mask, by, axis)
    ys, xs = np.nonzero(inner if inner.any() else mask)
    at = len(xs) // 2
    return int(xs[at]), int(ys[at])


def highlighted(page):
    buttons = [page.buttons["Publish to game…"], page.copy_button, page.view_buttons["Role"]]
    if page.role_panel:
        buttons.append(page.role_panel.buttons["give"])
    from art_pipeline_suite import design_lab as ui
    return [b for b in buttons if b.cget("bg") == ui.ACCENT]


def test_every_vehicle_draws_every_state_and_angle(page):
    for family in page.families:
        page.open(family)
        assert page.message.cget("text") == "" and page.sheet_error == "", family
        no_sheet = family.endswith("_refit") or family.startswith(("train_", "dozer_", "excavator_", "loader_", "grader_", "roller_", "fire_engine_", "tanker_"))
        assert bool(page.rows) is not no_sheet, family  # 3D-only refits and machines
        quads = {}
        for shown, state in ve.STATES.items():
            page.state.set(shown)
            page.draw()
            assert page.photos, (family, state)
            quads[state] = len(vd.mesh(page.doc.value, state))
        assert quads["night_full"] - quads["full"] == quads["night"] - quads["empty"], family


def test_equipment_dialog_applies_one_undoable_swap(page):
    page.open("aa_01")
    page.update()
    before = vd.to_ron(page.doc.value)
    page.equipment()
    page.update()
    win = next(w for w in page.winfo_children() if isinstance(w, tk.Toplevel) and w.title() == "Vehicle equipment")
    frame = win.winfo_children()[0]
    widgets = frame.winfo_children()
    options = [w for w in widgets if w.winfo_class() == "TCombobox"]
    options[0].set("8 wheels")
    options[2].set("Radar")
    next(w for w in widgets if w.winfo_class() == "TButton" and w.cget("text") == "Apply to draft").invoke()
    page.update()
    assert page.doc.value["wheels"]["count"] == 8 and not page.doc.value.get("tracks")
    assert "kit_sensor_radar" in vd.to_ron(page.doc.value)
    page.travel(False)
    page.update()
    assert vd.to_ron(page.doc.value) == before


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
    page.part_at, page.part_names = np.zeros((40, 40), int), ["part:cab"]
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


def test_posing_never_makes_the_vehicle_dirty_and_pivots_move_with_undo(shown):
    page = shown
    page.open("ifv_01")
    page.select("part:turret")
    page.update()
    assert page.canvas.find_withtag("pivot") and page.poser.winfo_ismapped()
    before, rest = vd.to_ron(page.doc.value), page.posed()[1]
    page.poser.set("turret", 90)
    page.poser.set("barrel", 20)
    page.update()
    assert any((a[0] != b[0]).any() for a, b in zip(rest, page.posed()[1]))
    page.poser.straight()
    page.poser.sweep()
    page.poser.stop()
    assert vd.to_ron(page.doc.value) == before and not page.doc.dirty and not page.doc.can_undo
    type_in(page, "Pivot forward (m)", "0.4")
    assert page.doc.value["turret"]["pivot_m"][0] == 0.4
    page.travel(False)
    page.update()
    assert vd.to_ron(page.doc.value) == before
    page.open("bus_01")
    page.update()
    assert not page.poser.winfo_ismapped() and page.poser.pose() == {}


def rows(page):
    return [row.label for row in page.tree_rows.values()]


def test_the_tree_lists_the_excavator_and_hides_and_locks_without_saving(shown):
    page = shown
    page.open("excavator_01")
    page.update()
    before = vd.to_ron(page.doc.value)
    assert {"Chassis", "Bed or hull", "Upper body", "Boom", "Stick", "Bucket", "Box 1"} <= set(rows(page))
    boom = next(k for k, r in page.tree_rows.items() if r.label == "Boom")
    page.select("part:bed_or_hull")
    press(page.layers.tree, "<space>")
    assert page.layers.hidden("part:bed_or_hull") and "part:bed_or_hull" not in page.part_names
    assert str(page.parts.buttons["all"].cget("state")) == "normal"
    press(page.layers.tree, "<space>")
    page.select(boom)
    press(page.layers.tree, "<l>")
    type_in(page, "Name", "arm")
    assert "locked" in page.message.cget("text").lower() or str(field_of(page, "Name").cget("state")) == "disabled"
    page.apply(lambda: page.doc.resize("length_m", 20))
    page.update()
    assert "Locked: Boom" in page.message.cget("text")
    assert vd.to_ron(page.doc.value) == before and not page.doc.dirty
    press(page.layers.tree, "<l>")
    press(page.layers.tree, "<Control-d>")
    assert "Boom 2" in rows(page) and page.tree_rows[page.view_state.sel].label == "Boom 2"
    press(page.layers.tree, "<Control-z>")
    assert vd.to_ron(page.doc.value) == before


def field_of(page, title):
    from test_kit_workspace import field
    return field(page, title)


def test_typing_an_angle_out_of_order_says_why(shown):
    page = shown
    page.open("excavator_01")
    page.select(next(k for k, r in page.tree_rows.items() if r.label == "Boom"))
    page.update()
    before = vd.to_ron(page.doc.value)
    type_in(page, "Lowest angle (°)", "179")
    assert "lowest, then rest" in page.message.cget("text") and vd.to_ron(page.doc.value) == before


def test_a_click_passes_through_a_hidden_part_and_picks_a_box_second(shown):
    page = shown
    page.open("excavator_01")
    page.face(2)
    page.update()
    boom = next(k for k, r in page.tree_rows.items() if r.label == "Boom")
    x, y = pixel_of(page, f"{boom}/box0")
    click(page, x, y)
    assert page.view_state.sel == boom
    page.handles.target = None
    click(page, x, y)
    assert page.view_state.sel == f"{boom}/box0"
    x, y = pixel_of(page, "part:turret")
    page.layers.toggle_show("part:turret")
    page.update()
    assert page.key_at(x, y) != "part:turret"


def test_one_drag_is_one_undo_step_and_escape_restores(shown):
    page = shown
    page.open("excavator_01")
    page.face(2)
    page.select("part:chassis")
    page.update()
    before = vd.to_ron(page.doc.value)
    centre = page.doc.value["chassis"]["center_m"]
    start = screen(page, centre) + (vh.ARROW_PX, 0)
    drag = lambda x: page.canvas.event_generate("<B1-Motion>", x=int(x), y=int(start[1]), state=0x100)
    down = lambda: page.canvas.event_generate("<Button-1>", x=int(start[0]), y=int(start[1]))
    frame = page.frame
    press(page.canvas, "<Shift_L>")
    down()
    for step in (20, 40, 60):
        drag(start[0] + step)
    assert page.preview["chassis"]["center_m"] != centre and page.frame == frame
    assert vd.to_ron(page.doc.value) == before
    page.canvas.event_generate("<Escape>")
    page.canvas.event_generate("<ButtonRelease-1>")
    page.update()
    assert page.preview is None and vd.to_ron(page.doc.value) == before and not page.doc.can_undo
    down()
    for step in (20, 40, 60):
        drag(start[0] + step)
    page.canvas.event_generate("<ButtonRelease-1>")
    page.update()
    moved = page.doc.value["chassis"]["center_m"]
    assert moved[0] != centre[0] and moved[1:] == centre[1:]
    assert page.doc.undo() and vd.to_ron(page.doc.value) == before and not page.doc.can_undo


def test_hidden_and_locked_parts_have_no_handles(shown):
    page = shown
    page.select("part:cab")
    page.update()
    assert page.canvas.find_withtag("handle")
    for toggle in (page.layers.toggle_lock, page.layers.toggle_show):
        toggle("part:cab")
        page.update()
        assert not page.canvas.find_withtag("handle")
        toggle("part:cab")


def test_reopening_the_page_does_not_pile_up_window_bindings(shown):
    page = shown
    page.open("excavator_01")
    top, lab = page.winfo_toplevel(), page.lab
    once = top.bind("<Button>")
    for _ in range(4):
        ve.open_vehicles(lab, "excavator_01").update()
    assert top.bind("<Button>") == once


@pytest.mark.parametrize("size", [(1280, 720), (1920, 1080), (960, 600)])
def test_what_is_always_visible_is_inside_the_window(shown, size):
    page = shown
    if page.winfo_screenwidth() < size[0] or page.winfo_screenheight() < size[1]:
        pytest.skip("screen too small")
    show(page.lab, *size)
    top = page.winfo_toplevel()
    must = [page.title, page.state_line, page.buttons["Publish to game…"], page.layers.tree, page.canvas,
            page.heading_label]
    if size[0] >= 1100:
        must.append(page.buttons["Undo"])
    for widget in must:
        assert widget.winfo_ismapped(), widget
        assert widget.winfo_rootx() + widget.winfo_width() <= top.winfo_rootx() + top.winfo_width(), widget
        assert widget.winfo_rooty() + widget.winfo_height() <= top.winfo_rooty() + top.winfo_height(), widget
    assert page.listing.winfo_ismapped() is (1 if size[0] >= 1500 else 0)
    wide = page.canvas.winfo_width()
    page.select("part:wheels")
    page.update()
    assert page.canvas.winfo_width() == wide


def test_five_presses_publish_a_copy_and_its_role(shown, garage, roles, monkeypatch):  # noqa: F811
    page = shown
    monkeypatch.setattr(messagebox, "askokcancel", lambda *a, **_k: asked.append(a[1]) or True)
    asked, told = [], []
    monkeypatch.setattr(page.lab.search_box, "changed", lambda: told.append(1))
    page.copy_button.invoke()                                    # 1
    page.update()
    popup = page.popup
    popup.name.delete(0, "end")
    popup.name.insert(0, "con")
    assert popup.check() is None and str(popup.create.cget("state")) == "disabled"
    popup.name.delete(0, "end")
    popup.name.insert(0, "Long truck")
    assert popup.check() == "long_truck_01" and popup.roles[0] is None
    popup.listing.selection_clear(0, "end")
    popup.listing.selection_set(popup.roles.index("cargo_light"))  # 2
    popup.create.invoke()                                        # 3
    page.update()
    assert page.family == "long_truck_01" and not (garage / "long_truck_01.ron").exists()
    assert page.used_as() == "Used as: Light freight" and told
    page.count_checks()
    assert page.view_buttons["Check"].cget("text") == "3 Check"
    assert highlighted(page) == [page.buttons["Publish to game…"]]
    page.buttons["Publish to game…"].invoke()                    # 4 and 5 (the pop-up)
    page.update()
    assert (garage / "long_truck_01.ron").is_file()
    assert vr.parse(roles.read_text(encoding="utf-8"))["cargo_light"].family == "long_truck_01"
    assert "Light freight: Civilian truck → Long truck 01" in asked[0] and "restart" in asked[0]
    assert len(told) >= 2 and highlighted(page) == [page.copy_button]


def test_one_button_is_highlighted_in_each_state(shown, garage, monkeypatch):  # noqa: F811
    page = shown
    publish = page.buttons["Publish to game…"]
    assert highlighted(page) == [page.copy_button] and str(publish.cget("state")) == "disabled"
    page.apply(lambda: page.doc.copy("Spare"))
    page.make_copy("Plain copy", None)
    page.update()
    assert highlighted(page) == [publish] and publish.cget("text") == "Publish…"
    page.apply(lambda: page.doc.set_part("cab", "size_m", 0.0, 1))
    page.update()
    assert highlighted(page) == [publish] and publish.cget("text") == "Show what blocks"
    publish.invoke()
    page.update()
    assert page.view.get() == "Check" and page.checks.winfo_ismapped()
    assert page.view_buttons["Check"].cget("text").startswith("3 Check ✖")
    page.travel(False)
    page.update()
    page.go("Role")
    page.update()
    assert highlighted(page) == [page.role_panel.buttons["give"]]
    assert not page.role_panel.buttons["publish"].winfo_ismapped()


def test_an_unused_published_vehicle_points_at_role(shown, garage):  # noqa: F811
    data = vd.parse((garage / "civ_truck_01.ron").read_text(encoding="utf-8"))
    data["family_id"] = "spare_truck_01"
    (garage / "spare_truck_01.ron").write_text(vd.to_ron(data), encoding="utf-8")
    shown.families = vd.families()
    shown.open("spare_truck_01")
    shown.update()
    assert highlighted(shown) == [shown.view_buttons["Role"]]


def test_a_failed_role_keeps_the_vehicle_and_offers_retry(shown, garage, roles, monkeypatch):  # noqa: F811
    page = shown
    monkeypatch.setattr(messagebox, "askokcancel", lambda *a, **_k: True)
    page.make_copy("Long truck", "cargo_light")
    write = vd._write

    def refuse(path, text):
        if path == roles:
            raise OSError("The disk is full.")
        write(path, text)
    monkeypatch.setattr(vd, "_write", refuse)
    page.publish()
    page.update()
    publish = page.buttons["Publish to game…"]
    assert (garage / "long_truck_01.ron").is_file()
    assert page.message.cget("text").startswith("Vehicle published. Role not")
    assert publish.cget("text") == "Try again" and highlighted(page) == [publish]
    monkeypatch.setattr(vd, "_write", write)
    publish.invoke()
    page.update()
    assert '"long_truck_01"' in roles.read_text(encoding="utf-8") and publish.cget("text") == "Publish…"


def test_discarding_a_new_copy_deletes_it_and_shows_another(shown, monkeypatch):
    page = shown
    page.make_copy("Long truck", "cargo_light")
    page.update()
    page.go("Check")
    page.count_checks()
    assert page.checks.result["verdict"] == "Ready"  # a copy that is only a draft
    page.go("3D shape")
    asked = []
    monkeypatch.setattr(messagebox, "askyesno", lambda *a, **_k: asked.append(a[1]) or True)
    page.discard()
    page.update()
    assert "never published" in asked[0] and page.family == "civ_truck_01"
    assert "long_truck_01" not in page.families and "long_truck_01" not in page.docs
    assert page.used_as() == "Used as: Light freight" and not page.role_doc.value


def test_banners_for_unreadable_damaged_newer_and_a_failed_write(shown, garage, monkeypatch):  # noqa: F811
    page = shown
    (garage / "aa_01.ron").write_text("(family_id: ", encoding="utf-8")
    page.open("aa_01")
    page.update()
    assert set(page.banner_buttons) == {"Try again", "Open folder"} and highlighted(page) == []
    assert any("cannot be read" in text for text in page.picker.cget("values"))
    vd.drafts_root().mkdir(parents=True, exist_ok=True)
    (vd.drafts_root() / "bus_01.json").write_text("{", encoding="utf-8")
    page.open("bus_01")
    page.banner_buttons["Open the game's file"].invoke()
    page.update()
    assert page.doc is not None and (vd.drafts_root() / "bus_01.json.set_aside").is_file()
    page.doc.set_part("cab", "size_m", 2.0, 1)
    page.doc.save_draft()
    path = garage / "bus_01.ron"
    path.write_text(path.read_text(encoding="utf-8") + "// changed\n", encoding="utf-8")
    page.refresh()
    page.update()
    assert set(page.banner_buttons) == {"Keep mine", "Take the game's"}
    page.banner_buttons["Keep mine"].invoke()
    monkeypatch.setattr(messagebox, "askokcancel", lambda *a, **_k: True)
    monkeypatch.setattr(vd.os, "replace", lambda *_a: (_ for _ in ()).throw(OSError("Read only.")))
    page.publish()
    page.update()
    assert "Not published" in page.message.cget("text") and page.buttons["Publish to game…"].cget("text") == "Try again"
    assert page.doc.value["cab"]["size_m"][1] == 2.0


def test_the_picture_is_drawn_once_on_opening_and_quickly(lab, garage, roles, monkeypatch):  # noqa: F811
    machine(garage)
    show(lab)
    ve.open_vehicles(lab, "civ_truck_01").update()  # the first visit pays for imports
    lab.materials()
    lab.update()
    drawn, real = [], vd.render
    monkeypatch.setattr(vd, "render", lambda *a, **k: drawn.append(a[1]) or real(*a, **k))
    start = time.perf_counter()
    page = ve.open_vehicles(lab, "excavator_01")
    page.update()
    took = time.perf_counter() - start
    print(f"open {took:.3f} s, renders {drawn}")
    assert len(drawn) == 9
    start = time.perf_counter()
    page.apply(lambda: page.doc.set_part("chassis", "size_m", 1.7, 1))
    page.update_idletasks()
    print(f"edit shown {time.perf_counter() - start:.3f} s")
    assert took < 1.0


def test_a_cut_off_part_name_is_readable_in_a_tooltip_and_below_the_list(shown):
    from art_pipeline_suite.aps_tooltips import _Tooltip

    parts = shown.parts.list
    key = next(k for k, row in parts.rows.items() if k.startswith("part:"))
    parts.tree.column("#0", width=30, minwidth=10, stretch=False)
    shown.update()
    x, y, _w, h = parts.tree.bbox(key, "#0")
    parts._hover(SimpleNamespace(x=x + 4, y=y + h // 2))
    said = [w.cget("text") for w in _Tooltip._current._top.winfo_children()]
    assert said == [parts.rows[key].label.strip()]
    parts._hover(SimpleNamespace(x=parts.tree.winfo_width() - 5, y=y + h // 2))
    assert parts._tipped == parts.tip  # off the name: the key help again
    parts._show_tip(None)
    group = next(k for k, row in parts.rows.items() if not row.toggles)
    parts.select(group)
    assert parts.status.cget("text") == parts.rows[group].label.strip()


def test_at_150_percent_text_nothing_is_cut_off(lab, garage, roles):  # noqa: F811
    top = lab.winfo_toplevel()
    before = top.tk.call("tk", "scaling")
    top.tk.call("tk", "scaling", before * 1.5)
    try:
        show(lab, 1280, 800)
        page = ve.open_vehicles(lab, "ifv_01")
        for _ in range(4):
            page.update()
        page.relayout()
        page.update()
        cut = [str(w.cget("text")) for w in page.parts.buttons.values() if w.winfo_width() < w.winfo_reqwidth()]
        assert cut == []

        def walk(widget):
            yield widget
            for child in widget.winfo_children():
                yield from walk(child)

        entries = [w for w in walk(page.fields) if w.winfo_class() == "TEntry" and w.winfo_ismapped()]
        assert entries and all(w.winfo_width() >= w.winfo_reqwidth() for w in entries)
        tree = page.parts.list.tree
        assert int(tree.column("#0", "width")) >= 110
        card = page.canvas.find_withtag("handle:card")
        if card:
            box = page.canvas.bbox(card[0])
            words = [page.canvas.bbox(i) for i in page.canvas.find_withtag("handle")
                     if page.canvas.type(i) == "text" and page.canvas.coords(i)[0] == 16]
            assert words and all(w[2] <= box[2] and w[3] <= box[3] for w in words)
    finally:
        top.tk.call("tk", "scaling", before)
