"""ART-B1 Studio shell: view yaw per workspace, layout regions, refresh, routes and Tk events.

plan_artist_workflow_v2.md · Targeting and rotation (view), Toolboxes and layout,
Quality and refresh checks, Production destinations, Verification and design review.
"""
from __future__ import annotations

from dataclasses import asdict, replace
import json
from types import SimpleNamespace

import pytest

from rust_engine_mcp import study_equipment as se
from rust_engine_mcp.design_study import Study, building_scene
from rust_engine_mcp.surface_rules import generate_maps

from test_study_equipment import equip, open_refinery, settle

tk = pytest.importorskip("tkinter")


@pytest.fixture
def lab():
    try:
        root = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    root.withdraw()
    root.geometry("1600x900")
    from art_pipeline_suite.design_lab import DesignLab

    errors: list[BaseException] = []
    root.report_callback_exception = lambda typ, value, tb: errors.append(value)
    widget = DesignLab(root)
    widget.pack(fill="both", expand=True)
    widget.errors = errors
    widget.editor()
    try:
        yield widget
    finally:
        settle(widget)
        root.destroy()


def show(lab, width=1600, height=900):
    """Map the window off-screen and transparent so geometry, focus and events are real."""
    root = lab.winfo_toplevel()
    root.geometry(f"{width}x{height}+-20000+-20000")
    try:
        root.wm_attributes("-alpha", 0.0)
    except tk.TclError:
        pass
    root.deiconify()
    root.update()
    lab.shell.relayout()
    root.update()


def ev(lab, x, y, num=1, state=0):
    ox, oy, p = lab.plan.grid_box
    return SimpleNamespace(x=ox + x * p + p // 2, y=oy + y * p + p // 2, num=num, state=state)


def start(lab, study, step="Plan"):
    lab.select("Building", step)
    settle(lab)
    lab.commit(study, rebuild=True)
    settle(lab)


def recipe_bytes(study):
    return json.dumps(asdict(study), sort_keys=True, default=list)


# ------------------------------------------------------------------ B1.1–B1.4 view

def test_view_yaw_is_per_workspace_on_every_building_host_and_never_authored(lab):
    from art_pipeline_suite.design_lab import FLOW

    original = recipe_bytes(lab.draft)
    keys = set()
    for i, step in enumerate(FLOW["Building"]):
        lab.select("Building", step)
        settle(lab)
        assert lab.view_controls.winfo_manager() == "place", step
        captions = [w.cget("text") for w in lab.view_controls.winfo_children()]
        assert captions == ["View left", "Reset view", "View right"]
        lab.turn_draft(1 + i % 3)
        settle(lab)
        assert lab.preview_key()[4].view_turns == (1 + i % 3) % 4
        assert lab.visible_key == lab.preview_key()
        keys.add(lab.preview_key())
    # Yaw is per workspace and outside Study: each step remembers its own, nothing authored.
    lab.select("Building", "Plan")
    assert lab.view_angles["Plan"] == 1 and lab.view_angles["Materials"] == 3
    assert recipe_bytes(lab.draft) == original
    assert len({k[4].view_turns for k in keys}) == 3  # yaw is part of the preview cache key
    lab.turn_draft(0)
    assert lab.view_angles["Plan"] == 0
    # Damage preview at a turned view keeps its own yaw and still never enters the design.
    lab.turn_draft(1)
    from art_pipeline_suite.study_damage import STAGES
    lab.damage.set(STAGES[1])
    lab.refresh()
    settle(lab)
    assert lab.preview_state().view_turns == 1 and recipe_bytes(lab.draft) == original
    assert not lab.errors


@pytest.mark.parametrize("turns", range(4))
def test_draft_projection_inverse_maps_pointer_and_swaps_dims(turns):
    from rust_engine_mcp.study_preview import PreviewState

    s = Study(shape="Block", width=7, depth=4, floors=2)
    frame, _ = building_scene(s, generate_maps(s.surface, 256), PreviewState(view_turns=turns))
    view = frame.info["draft_view"]
    heights = s.heights()
    for (x, y), h in heights.items():
        px, py = view.project(x + .5, y + .5, h)
        hit = view.bay_at(px, py, heights)
        # The bay itself, or a taller roof standing in front of it at this yaw.
        assert hit == (x, y) or heights[hit] > h, (hit, (x, y))
    tops = {c for c, h in heights.items() if h == max(heights.values())}
    for x, y in tops:
        assert view.bay_at(*view.project(x + .5, y + .5, heights[x, y]), heights) == (x, y)
    across, deep = view.extent_m()
    assert (across, deep) == ((16, 28) if turns % 2 else (28, 16))
    assert "draft_view" in frame.info and asdict(s) == asdict(Study(shape="Block", width=7, depth=4, floors=2))


def test_comparison_cameras_follow_the_draft_yaw(lab):
    lab.select("Building", "Materials")
    settle(lab)
    lab.pin_current()
    lab.commit(replace(lab.draft, occupancy=(lab.draft.occupancy + 20) % 100))
    settle(lab)
    lab.toggle_compare()
    lab.turn_draft(1)
    settle(lab)
    assert lab.pin_state.view_turns == lab.preview_state().view_turns == 1
    lab.turn_draft(1)
    settle(lab)
    assert lab.pin_state.view_turns == 2
    assert not lab.errors


def test_r_is_labelled_as_piece_rotation_never_camera(lab):
    start(lab, equip(open_refinery(), 3, 7, "fired_heater", 0))
    assert lab.turn_next.cget("text").startswith("Rotate next piece")
    lab.set_brush(se.BRUSH_PREFIX + "fired_heater")
    turns = dict(lab.view_angles)
    lab.rotate_equipment()
    assert lab.status.get().startswith("Rotate next piece") and lab.view_angles == turns
    lab.plan.picked = lab.draft.equipment[0]
    lab.rotate_equipment()
    assert lab.status.get().startswith("Rotate selected piece")
    assert lab.draft.equipment[0][3] == 1 and lab.view_angles == turns


# ------------------------------------------------------------------ B1.5–B1.10 layout

def test_step_shortcuts_top_strip_and_review_action(lab):
    from art_pipeline_suite.design_lab import FLOW

    for i, step in enumerate(FLOW["Building"]):
        lab.step_shortcut(i)
        assert lab.step == step
    assert lab.review_action.cget("text").startswith("Export package")
    lab.step_shortcut(0)
    assert lab.review_action.cget("text").startswith("Review & export")
    assert lab.undo.master is lab.steps.master and lab.redo.master is lab.steps.master
    lab.commit(replace(lab.draft, floors=lab.draft.floors + 1), True)
    assert "Unsaved" in lab.title_var.get()
    lab.review_command()
    assert lab.step == "Review & export"


def test_toolbox_groups_one_open_active_brush_pins_and_last_brush(lab):
    from art_pipeline_suite.studio_shell import TOOL_GROUPS

    lab.select("Building", "Plan")
    settle(lab)
    heads = [w.cget("text") for w in lab.brush_bar.winfo_children() if isinstance(w, tk.Button)]
    titles = [t.split("   ", 1)[1] for t in heads if t[:1] in "+−"]
    assert titles == [*TOOL_GROUPS, "Connectors"]
    assert sum(t.startswith("−") for t in heads) == 1
    assert next(t for t in heads if t.startswith("−")).endswith("Shape and height")  # holds Height
    assert lab.active_brush.cget("text") == "Active · Height   [H]"
    lab.plan.key(SimpleNamespace(keysym="d", state=0))
    assert lab.brush.get() == "Door" and lab.status_line.action.get().startswith("Active · Door")
    lab.pin_brush("Pool")
    assert any(isinstance(w, tk.Frame) and "PINNED" in " ".join(
        c.cget("text") for c in w.winfo_children() if isinstance(c, tk.Label)) for w in lab.brush_bar.winfo_children())
    lab.select("Building", "Lighting")
    lab.select("Building", "Plan")
    assert lab.brush.get() == "Door" and lab.shell.pins["Plan"] == ["Pool"]
    assert not lab.errors


def test_center_modes_keep_independent_zoom_and_shared_selection(lab):
    show(lab)
    start(lab, open_refinery())
    for mode, plan, draft in (("Plan only", "place", ""), ("Draft only", "", "place"), ("Split", "place", "place")):
        lab.shell.set_center(mode)
        assert (lab.plan.winfo_manager(), lab.canvas.winfo_manager()) == (plan, draft), mode
    lab.update()
    p = lab.plan.grid_box[2]
    lab.plan_nav.zoom_by(2.0)
    lab.update()
    assert lab.plan.grid_box[2] >= 2 * p - 1 and lab.draft_nav.zoom == 1.0
    lab.draft_nav.zoom_by(1.25)
    assert lab.plan_nav.zoom == 2.0
    lab.plan_nav.reset()
    lab.update()
    lab.plan.click(ev(lab, 1, 1, state=0x4))
    lab.plan.click(ev(lab, 2, 1, state=0x4))
    assert lab.shell.selection == {(1, 1), (2, 1)} and lab.draft == open_refinery()
    lab.draw()
    assert len(lab.canvas.find_withtag("draft_sel")) == 2
    assert lab.plan.find_withtag("selection")
    # Clicking the draft selects the bay under the pointer in the plan.
    left, top, sx, sy, view = lab.draft_views[-1]
    heights = lab.draft.heights()
    px, py = view.project(3.5, 2.5, heights.get((3, 2), 0))
    lab.pick_draft_bay(SimpleNamespace(x=left + px * sx, y=top + py * sy, state=0))
    assert lab.plan.cursor == (3, 2) and not lab.shell.selection
    assert not lab.errors


def test_inspector_distinguishes_instance_default_and_mixed_selection():
    from art_pipeline_suite.studio_shell import selection_rows

    s = equip(open_refinery(), 3, 7, "fired_heater", 1)
    placed = dict(selection_rows(s, [], s.equipment[0]))
    assert placed["Mode"] == "Placed instance" and "R rotate selected piece" in placed["Actions"]
    assert placed["Footprint"] == "3 × 2 bays · 12 × 8 m"
    default = dict(selection_rows(s, [], None, se.BRUSH_PREFIX + "fired_heater"))
    assert default["Mode"] == "Library default" and "R rotate next piece" in default["Actions"]
    heights = s.heights()
    tall, low = next(c for c in heights if heights[c]), next(c for c in [(0, 9), (1, 9)] if c not in heights)
    mixed = dict(selection_rows(s, [tall, low]))
    assert mixed["Selection"] == "2 bays affected" and mixed["Height"].startswith("mixed · 2 values")
    single = dict(selection_rows(s, [tall]))
    assert "m" in single["Where"] and not single["Height"].startswith("mixed")


def test_status_line_metres_issue_framing_return_and_disabled_reasons(lab):
    show(lab)
    study = Study(shape="Block", width=12, depth=12, floors=1,
                  equipment=((2, 2, "fired_heater", 1),), catalog_id="industrial_fuel_refinery")
    start(lab, study, "Materials")
    issues = lab.status_line.visible()
    piece = next(i for i in issues if i.key.startswith("piece-"))
    assert piece.label().startswith("✖ Error") and "bay 3,3" in piece.label()
    assert lab.status_line.issues_button.cget("text").startswith("✖")
    assert "issue" in lab.review_action.cget("text")
    assert lab.status_line.frame_issue(piece)
    assert lab.step == "Plan" and lab.plan.cursor == (2, 2)
    assert "x 8–12 m" in lab.status_line.where.get()
    assert lab.status_line.back_button.winfo_manager() == "pack"
    lab.status_line.return_to_origin()
    assert lab.step == "Materials" and lab.draft == study
    # Issues persist until resolved: still listed after leaving and returning.
    lab.select("Building", "Lighting")
    assert any(i.key == piece.key for i in lab.status_line.visible())
    # Disabled commands explain themselves on focus and hover.
    lab.history["Building"].clear()
    lab.refresh()
    assert str(lab.undo.cget("state")) == "disabled" and lab.undo.cget("takefocus") in (1, "1")
    lab.undo.focus_force()
    lab.update()
    lab.undo.event_generate("<FocusIn>")
    assert "nothing to undo" in lab.status_line.hint.get()
    assert not lab.errors


# ------------------------------------------------------------------ B1.11–B1.12 responsive

@pytest.mark.parametrize("size", [(1280, 720), (1600, 900)])
def test_layout_collapses_by_logical_size_without_clipping_save(lab, size):
    from art_pipeline_suite.studio_shell import layout_plan

    show(lab, *size)
    lab.select("Building", "Plan")
    settle(lab)
    lab.shell.relayout()
    lab.update()
    plan = layout_plan(lab.shell.logical(lab.winfo_toplevel().winfo_width()))
    assert lab.shell.layout == plan
    assert bool(lab.inspector.winfo_manager()) == plan["inspector"]
    if plan["one_dock"]:
        assert not (lab.dock.winfo_manager() and lab.right.winfo_manager())
        lab.dock_toggle.invoke()  # Show form
        assert lab.right.winfo_manager() and not lab.dock.winfo_manager()
        lab.dock_toggle.invoke()
    root_right = lab.winfo_toplevel().winfo_rootx() + lab.winfo_toplevel().winfo_width()
    for widget in (lab.save_button, lab.next, lab.review_action, lab.context):
        assert widget.winfo_ismapped(), widget
        assert widget.winfo_rootx() + widget.winfo_width() <= root_right + 1, widget
    assert not lab.errors


def test_layout_plan_orders_collapse_and_wide_screens_keep_everything(lab):
    from art_pipeline_suite.studio_shell import layout_plan

    assert layout_plan(2560) == dict(inspector=True, one_dock=False, secondary=True)
    assert layout_plan(1280) == dict(inspector=False, one_dock=True, secondary=True)
    assert layout_plan(900) == dict(inspector=False, one_dock=True, secondary=False)
    show(lab, 1280, 720)
    scale = lab.winfo_fpixels("1i") / 96.0
    lab.shell.relayout(int(2560 * scale), int(1440 * scale))
    assert lab.inspector.winfo_manager() == "pack" and lab.shell.overflowed == ()
    folded = lab.shell.fit_header(500)
    assert folded and folded[0] == "Toolboxes" and lab.more_button.winfo_manager() == "pack"
    assert lab.more_menu.index("end") == len(folded) - 1
    assert lab.save_button.winfo_manager() == "pack"
    lab.shell.relayout(int(900 * scale), int(700 * scale))
    lab.select("Building", "Plan")
    assert lab.shell.effective_center() == "Plan only" and lab.canvas.winfo_manager() == ""


# ------------------------------------------------------------------ B1.13–B1.14 refresh

def test_stale_preview_frames_are_never_accepted(lab):
    from art_pipeline_suite.studio_timing import stale_during_rebuild

    lab.select("Building", "Plan")
    settle(lab)
    result = stale_during_rebuild(lab, delay=0.05)
    assert result["stale_accepted"] == 0 and result["final_current"]
    assert not lab.errors


def test_failed_preview_keeps_last_valid_render_with_error_state(lab, monkeypatch):
    show(lab)
    lab.select("Building", "Plan")
    settle(lab)
    image = lab.current

    def broken(key):
        raise ValueError("kit file unreadable")
    monkeypatch.setattr(lab, "make_preview", broken)
    lab.commit(replace(lab.draft, occupancy=(lab.draft.occupancy + 5) % 100))
    settle(lab)
    assert lab.current is image and "failed" in lab.trace.get()
    badge = lab.canvas.find_withtag("preview_badge")
    assert badge and "last valid render" in lab.canvas.itemcget(badge[0], "text")
    monkeypatch.undo()
    lab.refresh()
    settle(lab)
    assert lab.preview_error is None and not lab.canvas.find_withtag("preview_badge")


def test_pointer_motion_is_coalesced_per_frame(lab):
    show(lab)
    lab.select("Building", "Review & export")
    settle(lab)
    calls = []
    real = lab.inspect_yard
    lab.inspect_yard = lambda e: (calls.append((e.x, e.y)), real(e))[1]
    from art_pipeline_suite.studio_shell import coalesce
    queue = coalesce(lab.canvas, lab.inspect_yard)
    for i in range(20):
        queue(SimpleNamespace(x=100 + i, y=120))
    lab.update()
    assert calls == [(119, 120)]


def test_interaction_cost_harness_records_numbers():
    from art_pipeline_suite.studio_timing import measure

    try:
        result = measure(edits=30)
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    print(json.dumps(result))
    assert result["selection_ms"]["n"] == 30 and result["cold_open_ms"] > 0
    assert result["stale"]["stale_accepted"] == 0


# ------------------------------------------------------------------ B1.15–B1.16 routes and events

def test_every_destination_returns_the_same_draft_step_brush_zoom_selection_and_undo(lab, monkeypatch):
    from art_pipeline_suite.app import ArtPipelineSuiteApp
    from art_pipeline_suite.design_lab import TOOLS
    from art_pipeline_suite.studio_shell import snapshot
    from unittest.mock import Mock

    start(lab, open_refinery())
    lab.set_brush("Workshop")
    lab.paint(1, 1)
    lab.shell.toggle_select((2, 2))
    lab.plan_nav.zoom_by(1.25)
    lab.turn_draft(1)
    lab.vars["width"].set("13")  # dirty, uncommitted lot field
    app = Mock(_tools_ready=True)
    app._lab = lab
    focus = app.focus_get.return_value
    focus.winfo_toplevel.return_value = app
    monkeypatch.setattr(lab.master, "open_tools", lambda lane, panel: ArtPipelineSuiteApp.open_tools(app, lane, panel),
                        raising=False)
    lab.flush(lot=False)
    before = snapshot(lab)
    for title in TOOLS:
        lab.open_production_tool(title)
        assert not lab.winfo_manager(), title  # the draft is hidden, not destroyed
        ArtPipelineSuiteApp._return_to_draft(app)
        assert lab.winfo_manager() == "pack"
        assert snapshot(lab) == before, title
    assert focus.focus_set.call_count == len(TOOLS)
    assert lab.vars["width"].get() == "13"  # typed lot size survives every route
    assert not lab.errors


def test_routes_explain_missing_prerequisites_invalid_forms_and_failures(lab, monkeypatch, tmp_path):
    from art_pipeline_suite import design_lab

    lab.select("Building", "Plan")
    settle(lab)
    original, undo = lab.draft, len(lab.history["Building"])
    # Missing prerequisite: the standalone Studio has no production shell.
    lab.open_production_tool("Edit variants")
    assert "full Artist Studio" in lab.status.get()
    # Invalid form: a half-typed field blocks the route and keeps the draft.
    opened = []
    monkeypatch.setattr(lab.master, "open_tools", lambda *a: opened.append(a), raising=False)
    lab.vars["floors"].set("x")
    lab.open_production_tool("Edit variants")
    assert not opened and "Check your input" in lab.status.get()
    lab.vars["floors"].set(str(original.floors))
    lab.flush()
    lab.open_production_tool("Edit variants")
    assert opened
    # Missing asset and failed import leave draft and undo history alone.
    errors = []
    monkeypatch.setattr(design_lab.messagebox, "showerror", lambda *a, **k: errors.append(a))
    lab.load_path(tmp_path / "missing" / "project.json", "Missing")
    monkeypatch.setattr(design_lab, "catalog_building", lambda row: (_ for _ in ()).throw(ValueError("bad row")))
    monkeypatch.setattr(lab, "confirm_replace", lambda kind: True)
    lab.import_game_building("industrial_fuel_refinery")
    assert len(errors) == 2 and lab.draft == original and len(lab.history["Building"]) == undo
    # Empty library: the page still offers New and Import with no saved projects or game rows.
    monkeypatch.setattr(design_lab, "catalog_choices", lambda: [])
    monkeypatch.setattr(design_lab, "list_projects", lambda: [])
    lab.library()
    texts = [w.cget("text") for w in lab.page.winfo_children()[0].winfo_children() if isinstance(w, tk.Button)]
    assert "Import recipe…" in texts
    lab.editor()
    assert lab.draft == original
    assert not lab.errors


def test_tk_events_focus_missed_click_rapid_drag(lab):
    show(lab)
    start(lab, open_refinery())
    lab.set_brush("Height")
    # Focus: letters typed in a form field never reach plan shortcuts.
    field = next(w for w in lab.lot_fields)
    field.focus_force()
    lab.update()
    field.event_generate("<KeyPress>", keysym="d")
    lab.update()
    assert lab.brush.get() == "Height" and "d" in field.get()
    lab.vars["width"].set(str(lab.draft.width))
    lab.plan.focus_force()
    settle(lab)
    # Missed click: outside the grid leaves the brush armed and the draft unchanged.
    before, past = lab.draft, len(lab.history["Building"])
    ox, oy, p = lab.plan.grid_box
    lab.plan.event_generate("<Button-1>", x=max(1, ox - 6), y=max(1, oy - 6))
    lab.plan.event_generate("<ButtonRelease-1>", x=max(1, ox - 6), y=max(1, oy - 6))
    lab.update()
    assert lab.draft == before and lab.brush.get() == "Height"
    # Rapid drag across open bays: one undo step, each bay once.
    e = ev(lab, 1, 6)
    lab.plan.event_generate("<Motion>", x=e.x, y=e.y)
    lab.plan.event_generate("<Button-1>", x=e.x, y=e.y)
    for x in (2, 3, 4, 3, 2, 5):
        m = ev(lab, x, 6)
        lab.plan.event_generate("<B1-Motion>", x=m.x, y=m.y)
    lab.plan.event_generate("<ButtonRelease-1>", x=m.x, y=m.y)
    settle(lab)
    assert len(lab.history["Building"]) == past + 1
    assert all(lab.draft.heights().get((x, 6)) == 1 for x in range(1, 6))
    assert lab.brush.get() == "Height"
    assert not lab.errors


# ------------------------------------------------------------------ pass A leftovers

def test_resize_keeps_original_shape_name_for_explicit_reuse(lab):
    from rust_engine_mcp.study_plan import resize_lot

    s = Study(shape="Open U", width=9, depth=8)
    grown = resize_lot(s, 11, 8)
    assert grown.shape == "Custom" and grown.shape_name == "Open U"
    assert grown.heights().items() >= s.heights().items()
    start(lab, grown)
    lab.flush()
    assert lab.draft.shape_name == "Open U"


def test_draft_hover_shows_held_at_ground_reason(lab):
    show(lab)
    s = replace(open_refinery(), courtyard="Grass", features=((6, 9, "Vent"),))
    start(lab, s, "Review & export")
    left, top, sx, sy, view = lab.draft_views[-1]
    px, py = view.project(6.5, 9.5, 0)
    text = lab.inspect_yard(SimpleNamespace(x=left + px * sx, y=top + py * sy))
    assert text and "Held at Ground" in text and "bay 7, 10" in text


def test_shift_paint_through_previews_result_and_works_from_keyboard(lab):
    start(lab, equip(open_refinery(), 0, 0, "prop_vent"))
    lab.set_brush("Height")
    lab.plan.cursor = (0, 0)
    lab.plan.key(SimpleNamespace(keysym="Shift_L", state=0))
    info = lab.plan.itemcget("info", "text")
    assert "Shift: through the piece" in info and "LMB" in info
    before = lab.draft
    lab.plan.key(SimpleNamespace(keysym="space", state=0x1))
    settle(lab)
    assert lab.draft.equipment == before.equipment  # the piece was not inspected or moved
    assert lab.draft != before or "refused" in info or "no change" in info
