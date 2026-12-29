"""STU-FLOW: each tab walked through its real controls, counting steps and timing against the plan's table.

A step is one click or one key press on a named control; typing a value and confirming it is one step.
Time limits leave headroom for a busy computer; the measured values are printed (``-s``).
Everything written goes to temporary folders. Nothing is published into the repository.
"""

import shutil
import time

import pytest

from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp import kit_document as kd
from rust_engine_mcp import process_kits as pk
from rust_engine_mcp import sheet_review as sr
from rust_engine_mcp import studio_projects
from rust_engine_mcp import vehicle_sheets as vs
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_instances import instances

from art_pipeline_suite import lamp_panel
from art_pipeline_suite.studio_shell import DIRTY_MARK, unsaved_work

from test_kit_workspace import two_flares, type_in, walk
from test_material_library import root  # noqa: F401
from test_material_workspace import page, wait  # noqa: F401
from test_sheet_review import choose, drawn, files, game, pump  # noqa: F401
from test_study_equipment import lab, settle  # noqa: F401
from test_vehicle_document import garage  # noqa: F401
from test_vehicle_editor import roles, show  # noqa: F401

tk = pytest.importorskip("tkinter")
from tkinter import messagebox, ttk  # noqa: E402

# Seconds. The plan asks 0.3 for a tab and 0.1 for an edit; the limits fail a page that has slowed down.
OPEN_GOAL, EDIT_GOAL, OPEN_LIMIT, EDIT_LIMIT = 0.3, 0.1, 1.0, 0.5
TABS = ("Library", "Equipment kits", "Materials", "Vehicles", "Street lamps")


class Walk:
    def __init__(self, lab, name):
        self.lab, self.name, self.steps = lab, name, []

    def step(self, what, action):
        action()
        self.lab.update()
        self.steps.append(what)
        assert not self.lab.errors, self.lab.errors

    def done(self, goal):
        met = "no goal" if goal is None else "met" if len(self.steps) <= goal else "NOT MET"
        print(f"\nFLOW {self.name}: {len(self.steps)} steps (goal {goal}) {met}: {' > '.join(self.steps)}")
        return len(self.steps)


def timed(lab, name, action, goal, limit):
    start = time.perf_counter()
    action()
    lab.update()
    took = time.perf_counter() - start
    print(f"\nTIME {name}: {took:.2f} s (goal {goal} s) {'met' if took <= goal else 'NOT MET'}")
    assert took < limit, (name, took)


def button(parent, text):
    """The button, menu button or tick box carrying ``text``, as a player finds it."""
    found = [w for w in walk(parent) if isinstance(w, (tk.Button, ttk.Button, tk.Menubutton, ttk.Checkbutton))
             and str(w.cget("text")).startswith(text)]
    assert found, f"no control named {text!r}"
    return found[0]


@pytest.fixture
def private_designs(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_projects, "projects_root", lambda: tmp_path / "designs")


def test_each_tab_opens_in_time(lab, private_designs):
    show(lab)
    settle(lab)
    for visit in ("first", "again"):
        lab.toolboxes()
        lab.update()
        for tab in TABS:
            timed(lab, f"open {tab} ({visit})", lab.navigation[tab].invoke, OPEN_GOAL, OPEN_LIMIT)
            settle(lab)


def test_designs_reopen_the_last_design(lab, private_designs):
    show(lab)
    path = studio_projects.new_project("Building", "Harbour depot", Study())
    walked = Walk(lab, "Designs, new session")
    lab.library()
    lab.update()
    walked.step("Edit on the newest row", button(lab.page, "Edit").invoke)
    settle(lab)
    assert lab.section == "Create" and lab.paths["Building"] == path
    assert walked.done(1) == 1
    timed(lab, "edit Designs (width of the lot)", lambda: _widen(lab), EDIT_GOAL, EDIT_LIMIT)
    settle(lab)
    lab.navigation["Materials"].invoke()
    settle(lab)
    walked = Walk(lab, "Designs, from another tab")
    walked.step("Designs tab", lab.navigation["Library"].invoke)
    assert lab.section == "Create" and lab.paths["Building"] == path
    assert walked.done(1) == 1


def _widen(lab):
    box = lab.lot_fields[0]
    before = lab.draft.width
    box.delete(0, "end")
    box.insert(0, str(before + 1))
    lab.resize_lot_command()
    assert lab.draft.width == before + 1


@pytest.fixture
def kit_studio(lab, tmp_path, monkeypatch):
    """The Studio with its kit library and drafts in a temporary folder."""
    (tmp_path / pk.KIT_DIR).mkdir(parents=True)
    for path in pk.kit_files():
        if not path.name.startswith("zz_"):
            for source in (path, path.with_suffix(".json")):
                shutil.copy(source, tmp_path / pk.KIT_DIR)
    finishes = pk.finishes()
    for module in (pk, variants, kd):
        monkeypatch.setattr(module, "repo_root", lambda: tmp_path)
    monkeypatch.setattr(pk, "finishes", lambda: finishes)
    return lab


def test_equipment_kit_publish_and_swap(kit_studio, private_designs):
    lab = kit_studio
    show(lab)
    lab.commit(two_flares(), rebuild=True)
    settle(lab)
    first = next(iid for iid, row in instances(lab.drafts["Building"]) if row[2] == "flare_stack")
    lab.navigation["Equipment kits"].invoke()
    lab.update()
    chooser = lab.kit_page
    chooser.query.set("flare stack")
    lab.update()
    walked = Walk(lab, "Equipment kits")
    walked.step("double-click the kit", chooser.open)
    editor = lab.kit_page
    timed(lab, "edit Equipment kits (workers)", lambda: type_in(editor, "Workers", "2"), EDIT_GOAL, EDIT_LIMIT)
    walked.step("name the new version", lambda: editor.slug.set("crewed"))
    walked.step("tick the placed piece", button(editor.swap_row, first).invoke)
    walked.step("Publish", editor.publish_button.invoke)
    assert dict(instances(lab.drafts["Building"]))[first][2] == "flare_stack__crewed"
    assert walked.done(4) <= 4


def test_material_edit_and_use(page, lab):  # noqa: F811
    show(lab)
    walked = Walk(lab, "Materials")
    timed(lab, "edit Materials (seed)", lambda: walked.step("change Seed", lambda: type_in(page, "Seed", "77")),
          EDIT_GOAL, EDIT_LIMIT)
    wait(page)
    assert str(page.buttons["Use"].cget("state")) == "normal", "using saves first"
    walked.step("Use on building", page.fill_use_menu)  # opening the menu runs this
    walked.step("All walls", lambda: page.use_menu.invoke(0))
    wait(page)
    assert not page.library.dirty()
    assert lab.drafts["Building"].surface.material == "brick_red_01"
    assert walked.done(3) <= 3


def test_vehicle_copy_role_and_publish(lab, garage, roles, private_designs, monkeypatch):  # noqa: F811
    show(lab)
    asked = []
    monkeypatch.setattr(messagebox, "askokcancel", lambda *a, **_k: asked.append(a[1]) or True)
    lab.navigation["Vehicles"].invoke()
    lab.update()
    vehicles = lab.vehicle_page
    vehicles.open("civ_truck_01")
    lab.update()
    entry = next(w for w in walk(vehicles.fields) if isinstance(w, (ttk.Entry, ttk.Spinbox))
                 and not isinstance(w, ttk.Combobox))

    def nudge():
        value = float(entry.get())
        entry.delete(0, "end")
        entry.insert(0, f"{value + 0.1:g}")
        entry.event_generate("<Return>")

    entry.focus_force()
    timed(lab, "edit Vehicles (first size field)", nudge, EDIT_GOAL, EDIT_LIMIT)
    walked = Walk(lab, "Vehicles")
    walked.step("Copy vehicle", vehicles.copy_button.invoke)
    popup = vehicles.popup
    popup.name.delete(0, "end")
    popup.name.insert(0, "Flow truck")
    walked.step("pick the role", lambda: (popup.listing.selection_clear(0, "end"),
                                          popup.listing.selection_set(popup.roles.index("cargo_light"))))
    walked.step("Create", popup.create.invoke)
    walked.step("Publish", vehicles.buttons["Publish to game…"].invoke)
    walked.steps.append("confirm")
    assert len(asked) == 1 and (garage / "flow_truck_01.ron").is_file()
    assert walked.done(5) <= 5


def test_street_lamps(lab, private_designs, tmp_path, monkeypatch):
    from rust_engine_mcp import street_lamp_document as sd

    real = sd.path().read_bytes()
    game = tmp_path / "lamps.json"
    game.write_bytes(real)
    monkeypatch.setattr(sd, "path", lambda: game)
    monkeypatch.setattr(sd, "drafts_root", lambda: tmp_path / "drafts")
    asked = []
    monkeypatch.setattr(messagebox, "askyesnocancel", lambda *a, **_k: asked.append(a[0]))  # Cancel
    show(lab)
    lab.navigation["Street lamps"].invoke()
    lab.update()
    state = [w for w in walk(lab.page) if isinstance(w, ttk.Combobox)][1]

    def change():
        state.set("flooded")
        state.event_generate("<<ComboboxSelected>>")

    timed(lab, "edit Street lamps (state)", change, EDIT_GOAL, EDIT_LIMIT)
    panel = lamp_panel.current(lab)
    walked = Walk(lab, "Street lamps")
    walked.step("change Post spacing", lambda: type_in(panel, "Post spacing (m)", "44"))
    assert lab.lamp_doc.dirty and "Street lamps" in unsaved_work(lab)  # The dot on the tab.
    assert lab.navigation["Street lamps"].cget("text").startswith(DIRTY_MARK)
    assert not lamp_panel.confirm_leave(lab) and asked == ["Unsaved lamps"]  # The question on closing.
    walked.step("Publish", panel.publish_button.invoke)
    assert walked.done(2) == 2
    assert game.read_bytes() != real and not lab.lamp_doc.dirty
    assert "Street lamps" not in unsaved_work(lab)
    assert (sd.repo_root() / sd.STYLE_PACK).read_bytes() == real


def first_drawn(window):
    deadline = time.perf_counter() + 20
    window.update()
    while window.view_key() not in window.pictures or window.draw_job:
        assert time.perf_counter() < deadline
        time.sleep(.005)
        window.update()


def test_review_new_art(lab, garage, roles, game, private_designs, monkeypatch):  # noqa: F811
    """Vehicles, New art, accept a sheet. The review reads and writes copies of the staging and game files."""
    monkeypatch.setattr(sr, "repo_root", lambda: game)
    before = files(vs.staging(), game)
    show(lab)
    lab.navigation["Vehicles"].invoke()
    lab.update()
    deadline = time.perf_counter() + 20
    while lab.vehicle_page._check_job:  # Nobody reaches New art before the page's own checks are in.
        lab.update()
        assert time.perf_counter() < deadline
    walked = Walk(lab, "Review new art")
    timed(lab, "open the New art window", lambda: walked.step("New art", button(lab.vehicle_page, "New art").invoke),
          OPEN_GOAL, OPEN_LIMIT)
    window = lab.winfo_toplevel()._sheet_review
    timed(lab, "New art first vehicle drawn", lambda: first_drawn(window), EDIT_GOAL, OPEN_LIMIT)
    pump(window)
    choose(window, "ural_01")
    walked.step("Accept", window.accept_button.invoke)
    walked.step("Put it in the game", window.confirm_button.invoke)
    pump(window)
    assert "is in the game" in window.said.cget("text")
    assert walked.done(None) == 3
    window.undo_button.invoke()
    pump(window)
    assert files(vs.staging(), game) == before
    window.destroy()


# The page standard's lines (plan_studio_editors_v1.md "Every Studio page").
STANDARD = ("Header", "Next action", "Other actions", "State", "Preview", "Undo", "Words", "Reach", "Size",
            "Look", "Speed")


def shown_buttons(lab):
    return [w for w in walk(lab) if isinstance(w, (tk.Button, ttk.Button)) and w.winfo_ismapped()]


def checklist(lab, tab, opened):
    """One result per line of the page standard. What only a person can judge says "operator"."""
    from art_pipeline_suite import design_lab as ui
    from test_studio_contrast import audit, stray_accent

    buttons = shown_buttons(lab)
    names = [str(b.cget("text")) for b in buttons]
    lit = [str(b.cget("text")) for b in buttons if isinstance(b, tk.Button) and b.cget("bg") == ui.ACCENT]
    unreachable = [str(b.cget("text")) for b in buttons if str(b.cget("takefocus")) == "0"]
    clipped = [str(b.cget("text")) for b in buttons
               if b.winfo_rootx() + b.winfo_width() > lab.winfo_rootx() + lab.winfo_width() + 1]
    found: dict = {}
    audit(lab, tab, found)
    stray = stray_accent(lab)
    return {
        "Header": "ok" if lab.back_nav.winfo_ismapped() else "no Back",
        "Next action": "ok" if len(lit) <= 1 else f"{len(lit)} highlighted: {', '.join(lit)}",
        "Other actions": "operator",
        "State": "operator",
        "Preview": "operator",
        "Undo": "ok" if any(n.startswith("Undo") for n in names) else "no Undo shown",
        "Words": "operator",
        "Reach": "ok" if not unreachable else f"not by keyboard: {', '.join(unreachable)}",
        "Size": "ok" if not clipped else f"clipped: {', '.join(clipped)}",
        "Look": "ok" if not found and not stray else f"low contrast {found}, stray accent {stray}",
        "Speed": f"{opened:.2f} s" + ("" if opened <= OPEN_GOAL else " NOT MET"),
    }


def test_each_tab_has_a_page_standard_checklist(private_designs):
    from art_pipeline_suite.aps_theme import init_aps_ttk
    from art_pipeline_suite.design_lab import DesignLab

    top = tk.Tk()
    init_aps_ttk(top)  # As the Studio window does before the lab is built.
    errors: list = []
    top.report_callback_exception = lambda typ, value, tb: errors.append(value)
    lab = DesignLab(top)
    lab.pack(fill="both", expand=True)
    lab.errors = errors
    table = {}
    try:
        show(lab)
        settle(lab)
        for tab in TABS:
            start = time.perf_counter()
            lab.navigation[tab].invoke()
            lab.update()
            opened = time.perf_counter() - start
            settle(lab)
            table[tab] = checklist(lab, tab, opened)
            assert tuple(table[tab]) == STANDARD
            assert table[tab]["Look"] == "ok", (tab, table[tab]["Look"])
            for line in ("Header", "Next action", "Reach"):
                assert table[tab][line] == "ok", (tab, line, table[tab][line])
        assert not errors, errors
    finally:
        settle(lab)
        top.destroy()
    print("\nPAGE STANDARD")
    for tab, row in table.items():
        print(f"{tab}: " + " | ".join(f"{line}: {result}" for line, result in row.items()))
