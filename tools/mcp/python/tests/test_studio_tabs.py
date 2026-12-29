"""STU-NAV: header tabs, unsaved marks, Back, short pop-ups and tab fitting."""
from __future__ import annotations

from dataclasses import replace
from types import SimpleNamespace

import pytest

from rust_engine_mcp import vehicle_document as vd

from test_study_equipment import settle

tk = pytest.importorskip("tkinter")

TAB_NAMES = ["Designs", "Equipment kits", "Materials", "Vehicles", "Street lamps"]
OPENED = ["Library", "Equipment kits", "Materials", "Vehicles", "Street lamps"]


def build(size="1600x900", scaling=None):
    try:
        root = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    before = root.tk.call("tk", "scaling")
    if scaling:
        root.tk.call("tk", "scaling", before * scaling)
    from art_pipeline_suite.design_lab import DesignLab

    errors: list[BaseException] = []
    root.report_callback_exception = lambda typ, value, tb: errors.append(value)
    lab = DesignLab(root)
    lab.pack(fill="both", expand=True)
    lab.errors, lab.scaling_before = errors, before
    lab.editor()
    root.geometry(f"{size}+0+0")
    try:
        root.wm_attributes("-alpha", 0.0)
    except tk.TclError:
        pass
    root.update()
    lab.shell.relayout()
    root.update()
    return root, lab


def close(root, lab):
    settle(lab)
    root.tk.call("tk", "scaling", lab.scaling_before)
    root.destroy()


@pytest.fixture
def lab(tmp_path, monkeypatch):
    monkeypatch.setattr(vd, "drafts_root", lambda: tmp_path / "vehicle_drafts")
    root, widget = build()
    try:
        yield widget
    finally:
        close(root, widget)


def pump(lab):
    lab.update()
    assert not lab.errors, lab.errors


def plain(widget):
    return widget.cget("text").removeprefix("● ")


def packed_tabs(lab):
    tabs = set(lab.navigation.values())
    return [plain(w) for w in lab.navigation["Library"].master.pack_slaves() if w in tabs]


def font_of(widget):
    return str(widget.cget("font"))


def key(lab, sequence):
    lab.focus_force()
    pump(lab)
    lab.event_generate(sequence)
    pump(lab)


def popup(lab):
    current = getattr(lab.winfo_toplevel(), "_studio_popup", None)
    return current if current is not None and current.winfo_exists() else None


def on_screen(lab, widget):
    top = lab.winfo_toplevel()
    left = widget.winfo_rootx() - top.winfo_rootx()
    return widget.winfo_ismapped() and left >= 0 and left + widget.winfo_width() <= top.winfo_width()


def test_tabs_keep_the_plan_order_and_ctrl_keys_open_them(lab):
    assert packed_tabs(lab) == TAB_NAMES
    more = [row[0] for row in lab.shell.more_rows() if row]
    assert more == ["Create", "Catalogue admin", "Toolboxes"]
    for n, section in reversed(list(enumerate(OPENED, 1))):
        key(lab, f"<Control-Key-{n}>")
        assert lab.section == ("Create" if n == 1 else section)  # Ctrl+1: the design in hand
    key(lab, "<Control-Key-1>")  # pressed again: the list
    assert lab.section == "Library"
    step = lab.step
    lab.editor()
    key(lab, "<Alt-Key-3>")
    assert lab.step != step and lab.section == "Create"


def test_open_tab_reads_without_colour_and_designs_returns_in_one_press(lab):
    designs, materials = lab.navigation["Library"], lab.navigation["Materials"]
    assert "underline" in font_of(designs) and "underline" not in font_of(materials)
    materials.invoke()
    pump(lab)
    assert "underline" in font_of(materials) and "underline" not in font_of(designs)
    designs.invoke()  # back to the design in hand
    assert lab.section == "Create"
    designs.invoke()
    assert lab.section == "Library"
    lab.toolboxes()
    assert "underline" in font_of(lab.more_button) and "underline" not in font_of(designs)


def test_unsaved_work_shows_a_dot_and_names_it_from_each_page_state(lab):
    from art_pipeline_suite.studio_shell import unsaved_work

    assert unsaved_work(lab) == {}
    lab.commit(replace(lab.draft, floors=lab.draft.floors + 1), True)
    assert lab.navigation["Library"].cget("text") == "● Designs"
    assert "Unsaved work" in lab.shell.tip("Library")
    lab.travel(False)
    assert lab.navigation["Library"].cget("text") == "Designs"

    lab.vehicles()
    pump(lab)
    doc = lab.vehicle_docs["civ_truck_01"]
    doc.value["voxel_resolution_m"] = doc.value["voxel_resolution_m"] * 2  # an edit, noticed by the tick
    lab.kit_doc = SimpleNamespace(dirty=True, name="Tall heater", piece={})
    lab.material_library = SimpleNamespace(dirty=lambda: True, work={"brick_a": 1},
                                           fields=lambda pid: {"label": "Red brick"})
    lab.shell.refresh_marks(force=True)
    for title, word in (("Vehicles", "truck"), ("Equipment kits", "Tall heater"), ("Materials", "Red brick")):
        assert lab.navigation[title].cget("text").startswith("● "), title
        assert word.lower() in lab.shell.tip(title).lower()
    assert lab.navigation["Street lamps"].cget("text") == "Street lamps"
    lab.kit_doc = lab.material_library = None
    lab.vehicle_docs.clear()


def test_back_returns_to_the_page_item_and_scroll_place(lab):
    from art_pipeline_suite.studio_shell import scrollers

    assert not lab.shell.go_back() or lab.section
    lab.shell.trail.clear()
    lab.vehicles("ural_01")
    lab.winfo_toplevel().geometry("1600x480")
    pump(lab)
    lab.shell.relayout()
    page = lab.vehicle_page
    page.part = "bed_or_hull" if "bed_or_hull" in page.doc.value else page.part
    part = page.part
    pump(lab)
    fields = [w for w in scrollers(page.right) if isinstance(w, tk.Canvas)][0]
    fields.yview_moveto(0.5)
    pump(lab)
    at = fields.yview()[0]
    assert at > 0
    lab.materials()
    pump(lab)
    assert str(lab.back_nav.cget("state")) == "normal" and "Vehicles" in lab.shell.back_tip()
    key(lab, "<Alt-Left>")
    assert lab.section == "Vehicles" and lab.vehicle_picked == "ural_01" and lab.vehicle_page.part == part
    again = [w for w in scrollers(lab.vehicle_page.right) if isinstance(w, tk.Canvas)][0]
    assert again.yview()[0] == pytest.approx(at, abs=0.02)
    lab.back_nav.invoke()  # the page before the vehicles was the design
    assert lab.section == "Create"


def test_back_reopens_the_building_step(lab):
    lab.select("Building", "Lighting")
    lab.street_lamps()
    assert lab.shell.go_back()
    assert (lab.section, lab.step) == ("Create", "Lighting")


@pytest.mark.parametrize("scaling", [None, 1.5])
def test_every_tab_is_reachable_at_1280_by_720(tmp_path, monkeypatch, scaling):
    monkeypatch.setattr(vd, "drafts_root", lambda: tmp_path / "vehicle_drafts")
    root, lab = build("1280x720", scaling)
    try:
        for page in (lab.editor, lab.library, lab.street_lamps):
            page()
            pump(lab)
            folded = lab.shell.overflowed
            listed = [row[0] for row in lab.shell.more_rows() if row]
            for title, item in lab.navigation.items():
                if title in folded:
                    assert lab.shell.page_label(title) in listed and not item.winfo_ismapped()
                else:
                    assert on_screen(lab, item), (title, folded)
            tabs = [t for t in OPENED if t in folded]
            assert tabs == OPENED[len(OPENED) - len(tabs):]  # only the last ones fold
            assert on_screen(lab, lab.more_button) and on_screen(lab, lab.back_nav)
            if lab.section == "Create":
                assert on_screen(lab, lab.save_button)
        if scaling:
            key(lab, "<Control-Key-5>")
            assert lab.section == "Street lamps"
    finally:
        close(root, lab)


def test_popup_box_stays_on_the_screen():
    from art_pipeline_suite.studio_shell import popup_box

    screen = (0, 0, 1280, 720)
    assert popup_box((100, 40, 80, 30), (200, 150), screen) == (100, 70)
    assert popup_box((1240, 40, 40, 30), (200, 150), screen) == (1080, 70)
    assert popup_box((100, 680, 80, 30), (200, 150), screen) == (100, 530)
    assert popup_box((100, 300, 80, 30), (200, 700), screen) == (100, 20)


def test_more_popup_opens_beside_its_button_and_returns_the_keyboard(lab):
    button = lab.more_button
    button.focus_force()
    button.event_generate("<Return>")
    pump(lab)
    shown = popup(lab)
    assert shown and shown.control is button
    assert shown.winfo_rooty() >= button.winfo_rooty() + button.winfo_height() - 1
    assert lab.focus_get() is shown.items[0]
    shown.items[0].event_generate("<Down>")
    pump(lab)
    assert lab.focus_get() is shown.items[1]
    shown.items[1].event_generate("<Escape>")
    pump(lab)
    assert popup(lab) is None and lab.focus_get() is button

    button.invoke()
    pump(lab)
    lab.back_nav.master.event_generate("<ButtonPress-1>", x=1, y=1)  # a click outside
    pump(lab)
    assert popup(lab) is None and lab.focus_get() is button

    button.invoke()
    pump(lab)
    button.invoke()  # the control itself closes it
    assert popup(lab) is None

    button.invoke()
    pump(lab)
    next(w for w in popup(lab).items if w.cget("text") == "Toolboxes").invoke()
    pump(lab)
    assert popup(lab) is None and lab.section == "Toolboxes"


def test_leaving_catalogue_admin_asks_before_it_drops_edits(lab, monkeypatch):
    from art_pipeline_suite import game_buildings

    lab.materials()
    lab.game_buildings()
    page, asked, answer = lab.game_page, [], [False]
    monkeypatch.setattr(page, "dirty", lambda: True)
    monkeypatch.setattr(game_buildings.messagebox, "askyesno", lambda *_a, **_k: asked.append(1) or answer[0])
    lab.shell.open_tab("Vehicles")
    assert not lab.shell.go_back()
    assert lab.section == "Game buildings" and lab.game_page is page and len(asked) == 2
    answer[0] = True
    assert lab.shell.go_back()
    assert lab.section == "Materials"


def test_unsaved_role_drafts_are_named_and_asked_about_once(lab, monkeypatch):
    from tkinter import messagebox

    from art_pipeline_suite.studio_shell import unsaved_work

    asked = []
    monkeypatch.setattr(messagebox, "askyesnocancel", lambda _t, text, **_k: asked.append(text) or False)
    lab.role_doc = SimpleNamespace(dirty=True)
    assert unsaved_work(lab) == {"Vehicles": ["vehicle roles"]}
    lab.shell.refresh_marks(force=True)
    assert lab.navigation["Vehicles"].cget("text").startswith("● ")
    assert "vehicle roles" in lab.shell.tip("Vehicles")
    assert lab.can_close()
    assert asked == ["Keep drafts of vehicle roles?"]
    lab.role_doc = None
