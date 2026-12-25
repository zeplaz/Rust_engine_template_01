"""ART-B3 production destinations: landing contract on the real panels, toolbox headers, dock framing
and the readability audit.

plan_artist_workflow_v2.md · Production destinations, Quality and refresh checks, Toolboxes and layout.
"""
from __future__ import annotations

from dataclasses import replace

import pytest

from art_pipeline_suite import studio_landing as sl
from art_pipeline_suite.studio_shell import (
    SPACE, contrast_audit, contrast_ratio, off_grid, pan_to_show, sticky_title, studio_palette,
    widget_spacing,
)

from test_study_equipment import open_refinery, settle

tk = pytest.importorskip("tkinter")


# ------------------------------------------------------------------ B1.12 pure audit

def test_contrast_ratio_matches_wcag_reference_values():
    assert round(contrast_ratio("#000000", "#ffffff"), 1) == 21.0
    assert round(contrast_ratio("#777777", "#ffffff"), 2) == 4.48
    assert contrast_ratio("#123456", "#123456") == 1.0


@pytest.mark.parametrize("mode", ["light", "dark"])
def test_studio_palette_pairs_meet_text_and_boundary_minimums(mode):
    palette = studio_palette(mode)
    assert contrast_audit(palette) == []
    # The audit really fails a weak pair: disabled ink on the selected fill is not body text.
    assert contrast_audit(palette, text_pairs=(("DISABLED_INK", "ACTIVE"),), boundary_pairs=()) == [
        ("DISABLED_INK", "ACTIVE", 2.55, 4.5)]
    # Plain card fill on the ground is not a visible control boundary; the edge colour is.
    assert contrast_audit(palette, text_pairs=(), boundary_pairs=(("CARD", "BG"),))
    assert off_grid(SPACE) == [] and off_grid([2, 4, 6, 14]) == [2, 6, 14]


# ------------------------------------------------------------------ B1.7 / B1.8 pure helpers

def test_sticky_title_names_the_section_scrolled_past():
    heads = [(0, "Select"), (80, "Shape and height"), (300, "Use tags")]
    assert sticky_title(heads, 0) is None
    assert sticky_title(heads, 10) == "Select"
    assert sticky_title(heads, 120) == "Shape and height"
    assert sticky_title(heads, 900) == "Use tags"


def test_pan_to_show_brings_selected_bay_inside_canvas():
    box = (-200, 40, 50)  # zoomed plan pushed left
    assert pan_to_show(box, [(1, 1)], (400, 400)) == (SPACE[2] - (-150), 0)
    assert pan_to_show((10, 30, 20), [(2, 2)], (400, 400)) == (0, 0)
    dx, dy = pan_to_show((0, 0, 40), [(9, 9)], (200, 200))
    assert 0 + 9*40 + dx >= SPACE[2] and 0 + 10*40 + dx <= 200 - SPACE[2]
    assert pan_to_show(box, [], (400, 400)) == (0, 0)


def test_kernel_terms_filter_and_change_list():
    ctx = sl.LandingContext(title="Edit variants", group=sl.KITS, asset="Fuel refinery copy",
                            catalog_id="industrial_fuel_refinery", family="refinery")
    words = sl.terms(ctx)
    assert words[0] == "refinery" and "industrial" not in words and "fuel" in words
    rows, note = sl.filter_rows(["fuel_tank_a", "house_b", "refinery_tower"], words, str)
    assert rows == ["fuel_tank_a", "refinery_tower"] and "2 of 3" in note
    rows, note = sl.filter_rows(["house_b"], words, str)
    assert rows == ["house_b"] and "showing all 1" in note
    assert sl.filter_rows([], words, str) == ([], "Library is empty")
    assert sl.filter_rows(["a"], [], str)[1].startswith("Draft has no catalog row")
    assert sl.change_list({"a": 1, "b": [1, 2]}, {"a": 2, "b": [1, 3], "c": 0}) == [
        "changed a", "changed b[1]", "added c"]
    applied = sl.LandingResult("Edit variants", "apply", {"copy_of": "X", "changes": ["changed a"]})
    assert "copy of X" in applied.describe()
    assert "draft unchanged" in sl.LandingResult("Edit massing", "cancel").describe()


# ------------------------------------------------------------------ real panels behind every destination

@pytest.fixture
def studio(aps_app, monkeypatch):
    """The shared headless suite with a Studio draft open: routes land on the real production panels."""
    errors: list[BaseException] = []
    monkeypatch.setattr(aps_app, "report_callback_exception", lambda typ, value, tb: errors.append(value))
    aps_app._open_design_lab()
    lab = aps_app._lab
    lab.errors = errors
    try:
        yield aps_app, lab
    finally:
        aps_app._draft_origin = None
        aps_app._landing = None
        try:
            settle(lab)
        finally:
            # Keep one Studio for the session (destroying it strands its pending callbacks);
            # hand the window back to the production tools as the other suites expect.
            lab.pack_forget()
            aps_app._tools.pack(fill="both", expand=True)
            aps_app.update_idletasks()


def open_route(app, lab, title):
    from art_pipeline_suite.design_lab import TOOLS

    lab.open_production_tool(title)
    attr = TOOLS[title][1]
    bar = app._landing_bars[attr]
    assert app._landing and app._landing[0] == attr, title
    assert bar.winfo_manager() == "pack", title
    return getattr(app, attr), bar, app._landing[4]


def start_refinery(lab):
    lab.select("Building", "Plan")
    settle(lab)
    lab.commit(open_refinery(), rebuild=True)
    settle(lab)


def test_every_destination_lands_with_draft_context_and_returns(studio):
    from art_pipeline_suite.design_lab import TOOLS
    from art_pipeline_suite.studio_shell import snapshot

    app, lab = studio
    start_refinery(lab)
    lab.shell.toggle_select((2, 2))
    lab.plan_nav.zoom_by(1.25)
    lab.vars["width"].set("13")  # dirty, uncommitted lot field
    lab.flush(lot=False)
    before = snapshot(lab)
    actions = ("back", "cancel", "apply")
    for i, title in enumerate(TOOLS):
        panel, bar, landing = open_route(app, lab, title)
        text = bar.text.get()
        assert "From " in text and "revision" in text and landing.scope in text, title
        assert "unsaved changes kept" in text, title  # dirty form carried, not saved
        for reason in landing.unavailable:
            assert f"Unavailable · {reason}" in text, title
        if landing.apply_reason:
            assert str(bar.apply.cget("state")) == "disabled", title
            bar.apply.event_generate("<FocusIn>")
            assert bar.reason.get() == landing.apply_reason, title
        action = actions[i % 3]
        if action == "apply" and not landing.apply_reason:
            action = "back"  # Something is still selected there, so Apply would rightly change the draft.
        app._return_to_draft(action)
        result = app.landing_result
        assert result.title == title and result.action in ("apply", "back", "cancel"), title
        if action == "cancel":
            assert result.action == "cancel" and result.value is None
        assert lab.winfo_manager() == "pack" and not app._tools.winfo_manager(), title
        assert app._draft_origin is None and bar.winfo_manager() == "", title
        assert snapshot(lab) == before, title  # same draft, step, brush, zoom, selection, undo
        assert lab.status.get() == result.describe(), title
    assert lab.vars["width"].get() == "13"
    assert not lab.errors


def test_kits_filter_by_asset_and_apply_to_a_copy(studio, monkeypatch, tmp_path):
    from module_viewer.model_store import ModuleRecord

    app, lab = studio
    start_refinery(lab)
    rows = [ModuleRecord(module_id=m, job_id="j", glb_path=tmp_path / f"{m}.glb", module_dir=tmp_path,
                         index_row={"category": c, "batch_id": "b"}, manifest=None, sidecar_path=None,
                         sidecar={})
            for m, c in (("house_wall_a", "wall"), ("refinery_tower_a", "process"), ("fuel_tank_b", "process"))]
    from art_pipeline_suite import catalog

    monkeypatch.setattr(catalog, "list_modules", lambda **_k: list(rows))
    panel, bar, landing = open_route(app, lab, "Browse building kits")
    assert [r.module_id for r in panel._records] == ["refinery_tower_a", "fuel_tank_b"]
    assert "2 of 3 match" in bar.text.get() and "family" in landing.scope
    panel._select_record(panel._records[1])
    app._return_to_draft("apply")
    value = app.landing_result.value
    assert app.landing_result.action == "apply"
    assert value["copy_of"] and value["module_id"] == "fuel_tank_b"
    assert value["changes"] == ["use kit module fuel_tank_b"]
    assert len(panel._records) == 3  # the filter ends with the landing
    # Cancel restores the selection the kit browser had before.
    panel._select_record(panel._records[0])
    open_route(app, lab, "Browse building kits")
    panel._select_record(panel._records[1])
    app._return_to_draft("cancel")
    assert app.state.selected_module_id == "house_wall_a"
    # Empty library: explained inline and Apply disabled.
    monkeypatch.setattr(catalog, "list_modules", lambda **_k: [])
    _panel, bar, landing = open_route(app, lab, "Browse building kits")
    assert "Kit library is empty" in bar.text.get() and str(bar.apply.cget("state")) == "disabled"
    app._return_to_draft("back")
    assert not lab.errors


def test_variants_copy_change_list_and_cancel_restores(studio):
    app, lab = studio
    start_refinery(lab)
    panel = app.variants
    if not panel._data:
        panel.on_load_example()
    if not panel._data:
        pytest.skip("no example variant set on disk")
    panel, bar, _landing = open_route(app, lab, "Edit variants")
    original = sl.snapshot_copy(panel._data)
    idx = panel._display_indices[0]
    panel._data["variants"][idx]["tags"] = ["landing-test"]
    app._return_to_draft("apply")
    value = app.landing_result.value
    assert any("tags" in c for c in value["changes"])
    assert value["variant_set"]["variants"][idx]["tags"] == ["landing-test"]
    open_route(app, lab, "Edit variants")
    panel._data["variants"][idx]["tags"] = ["discard"]
    app._return_to_draft("cancel")
    assert panel._data["variants"][idx]["tags"] == ["landing-test"]
    panel._data = original
    app.state.variant_set_data = original
    assert not lab.errors


def test_materials_keep_surface_and_channel_and_return_reference(studio):
    app, lab = studio
    start_refinery(lab)
    lab.channel.set("Normal")
    panel, bar, landing = open_route(app, lab, "Browse material profiles")
    assert "bay" in landing.scope and "channel Normal" in landing.scope
    assert any("Normal map preview is Studio-only" in u for u in landing.unavailable)
    assert panel.preview_modes._mode_var.get() == "wall_strip"
    entries = panel.library._entries
    if not entries:
        assert str(bar.apply.cget("state")) == "disabled"
        app._return_to_draft("back")
        return
    panel.highlight_profile(entries[0].profile_id)
    app._return_to_draft("apply")
    value = app.landing_result.value
    assert value == {"material_ref": entries[0].profile_id, "surface": value["surface"], "channel": "Normal"}
    assert "bay" in value["surface"]
    # Cancel puts the profile preview mode back.
    panel.preview_modes._mode_var.set("sphere")
    open_route(app, lab, "Browse material profiles")
    app._return_to_draft("cancel")
    assert panel.preview_modes._mode_var.get() == "sphere" and app.landing_result.value is None
    lab.channel.set("Lit")
    assert not lab.errors


def test_layout_tools_label_units_losses_and_never_replace_the_plan(studio):
    app, lab = studio
    start_refinery(lab)
    w, d = lab.draft.width, lab.draft.depth
    _panel, bar, landing = open_route(app, lab, "Edit massing")
    text = bar.text.get()
    assert f"{w} × {d} bays (4 m) = {w*4} × {d*4} m" in text
    assert "tile columns × floors" in text and f"{w*d - 9} of {w*d} bays" in text
    assert "never loads from or replaces the authored plan" in text
    assert str(bar.apply.cget("state")) == "disabled"
    massing = app.voxel_massing
    massing._cells[0].delete(0, "end")
    massing._cells[0].insert(0, "4")
    app._return_to_draft("cancel")
    assert massing._cells[0].get() == "1"
    _panel, bar, landing = open_route(app, lab, "Edit parameter frames")
    assert "ordinal" in bar.text.get() and "Conversion losses" in bar.text.get()
    assert lab.draft.width == w and lab.draft.depth == d
    app._return_to_draft("back")
    assert not lab.errors


def test_landscape_routes_stay_in_landscape_context(studio):
    app, lab = studio
    start_refinery(lab)
    for title in ("Build landscapes", "Landscape rules", "Landscape states", "Pack landscape atlas"):
        _panel, bar, landing = open_route(app, lab, title)
        text = bar.text.get()
        assert app.state.art_domain == "landscape", title
        assert landing.scope.startswith("Landscape"), title
        for fact in ("Preset:", "Validation:", "State comparison:", "Output:"):
            assert fact in text, (title, fact)
        app._return_to_draft("back")
    presets = app.landscape_presets
    if presets._preset_ids:
        before = app.state.selected_landscape_preset_id
        open_route(app, lab, "Build landscapes")
        presets._select_preset(presets._preset_ids[0])
        app._return_to_draft("apply")
        assert app.landing_result.value["landscape_preset"] == presets._preset_ids[0]
        open_route(app, lab, "Build landscapes")
        presets._select_preset(presets._preset_ids[-1])
        app._return_to_draft("cancel")
        assert app.state.selected_landscape_preset_id == presets._preset_ids[0]
        app.state.selected_landscape_preset_id = before
    assert not lab.errors


def test_vehicle_routes_preserve_vehicle_sheet_and_metadata(studio):
    app, lab = studio
    families = app.vehicle_families
    before = app.state.selected_vehicle_family_id
    _panel, bar, landing = open_route(app, lab, "Browse vehicle families")
    assert "stay independent" in bar.text.get()
    if families._families:
        fid = families._families[0]["family_id"]
        families._tree.selection_set(fid)
        families._on_tree_select()
        app._return_to_draft("apply")
        assert app.landing_result.value == {"vehicle_family": fid}
        _panel, bar, landing = open_route(app, lab, "Inspect vehicle sheets")
        assert fid in landing.scope and "Sheet frame" in bar.text.get() and "Metadata" in bar.text.get()
        assert app.state.selected_vehicle_family_id == fid  # the selection survives the route
        app._return_to_draft("back")
    else:
        app._return_to_draft("back")
    # A missing vehicle is explained and the previous selection is kept on Cancel.
    lab.selected_vehicle = "no_such_vehicle"
    _panel, bar, landing = open_route(app, lab, "Inspect vehicle sheets")
    assert "not on disk" in bar.text.get() and str(bar.apply.cget("state")) == "disabled"
    app._return_to_draft("cancel")
    assert app.state.selected_vehicle_family_id != "no_such_vehicle"
    del lab.selected_vehicle
    app.state.selected_vehicle_family_id = before
    assert not lab.errors


def test_delivery_routes_show_revision_output_failure_and_retry(studio):
    from art_pipeline_suite.job_controller import JobRecord, JobResult, JobState

    app, lab = studio
    start_refinery(lab)
    _panel, bar, landing = open_route(app, lab, "Review jobs & handoffs")
    text = bar.text.get()
    assert f"Revision {len(lab.history['Building'])}" in text and "Output:" in text and "Staging:" in text
    app._return_to_draft("back")
    # A failed import job: failure shown, Retry offered and reruns the same request.
    ran = []
    app._last_job = JobRecord("j1", "Import tiles", state=JobState.FAILED,
                              result=JobResult(False, "Import failed: bad PNG"))
    app._last_job_request = ("Import tiles", lambda _c: JobResult(True, "ok"), None)
    real_start = app._start_job
    app._start_job = lambda label, worker, on_done=None: ran.append(label) or "job"
    try:
        _panel, bar, landing = open_route(app, lab, "Pack a building atlas")
        text = bar.text.get()
        assert "Import tiles: failed" in text and "bad PNG" in text and "Retry" in text
        assert bar.retry.winfo_manager() == "pack"
        bar.retry.invoke()
        assert ran == ["Import tiles"]
        app._return_to_draft("back")
    finally:
        app._start_job = real_start
        app._last_job = app._last_job_request = None
    assert not lab.errors


def test_focus_returns_to_the_widget_that_opened_the_route(studio):
    app, lab = studio
    start_refinery(lab)
    target = lab.plan
    app._draft_origin = None
    app.focus_get = lambda: target  # headless roots never own keyboard focus
    try:
        lab.open_production_tool("Edit effects")
        assert app._draft_origin[1] is target
        seen = []
        target.focus_set = lambda: seen.append(True)
        app._return_to_draft("back")
        assert seen == [True]
    finally:
        del app.focus_get
        del target.focus_set


# ------------------------------------------------------------------ B1.7 / B1.8 / B1.12 on the Studio

@pytest.fixture
def lab():
    try:
        root = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    root.geometry("1600x900+-20000+-20000")
    try:
        root.wm_attributes("-alpha", 0.0)
    except tk.TclError:
        pass
    from art_pipeline_suite.design_lab import DesignLab

    errors: list[BaseException] = []
    root.report_callback_exception = lambda typ, value, tb: errors.append(value)
    widget = DesignLab(root)
    widget.pack(fill="both", expand=True)
    widget.errors = errors
    widget.editor()
    root.update()
    try:
        yield widget
    finally:
        settle(widget)
        root.destroy()


def test_toolbox_section_header_stays_reachable_while_scrolling(lab):
    start_refinery(lab)
    lab.shell.relayout()
    canvas = lab.toolbox._canvas
    canvas.configure(height=160)
    lab.update()
    # Open every group so the library is long.
    for _y, title, head in lab.shell.toolbox_headers():
        if head.cget("text").startswith("+"):
            head.invoke()
    lab.update()
    heads = lab.shell.toolbox_headers()
    assert len(heads) >= 3
    canvas.yview_moveto(1.0)
    lab.update()
    title = lab.shell.update_sticky()
    assert title and lab.shell.sticky.winfo_manager() == "place"
    assert title in lab.shell.sticky.cget("text")
    lab.shell.sticky.invoke()
    lab.update()
    head = next(w for _y, t, w in lab.shell.toolbox_headers() if t == title)
    top = canvas.canvasy(0)
    assert lab.brush_bar.winfo_y() + head.winfo_y() >= top - 1
    canvas.yview_moveto(0.0)
    lab.update()
    assert lab.shell.update_sticky() is None and not lab.shell.sticky.winfo_manager()
    assert not lab.errors


def test_selected_bay_stays_visible_when_the_dock_opens(lab):
    start_refinery(lab)
    lab.dock_visible = False
    lab.show_dock()
    lab.update()
    plan = lab.plan
    lab.shell.selection.clear()
    edge = (lab.draft.width - 1, lab.draft.depth // 2)
    lab.shell.toggle_select(edge)
    lab.plan_nav.zoom_by(3.0)
    # Pan so the selected bay sits at the right edge of the wide plan.
    ox, oy, p = plan.grid_box
    w = plan.winfo_width()
    lab.plan_nav.pan = (lab.plan_nav.pan[0] + (w - SPACE[2]) - (ox + (edge[0]+1)*p), lab.plan_nav.pan[1])
    lab.plan_nav.redraw()
    lab.update()
    lab.toggle_dock()  # the brush dock opens and the plan narrows
    lab.update()
    lab.update_idletasks()
    lab.update()
    ox, oy, p = plan.grid_box
    w, h = plan.winfo_width(), plan.winfo_height()
    assert ox + edge[0]*p >= 0 and ox + (edge[0]+1)*p <= w
    assert oy + edge[1]*p >= 0 and oy + (edge[1]+1)*p <= h
    assert not lab.errors


def test_shell_widgets_sit_on_the_4px_grid(lab):
    start_refinery(lab)
    assert off_grid(widget_spacing(lab.inspector)) == []
    assert off_grid(widget_spacing(lab.status_line)) == []


def test_landing_bar_sits_on_the_4px_grid(lab):
    bar = sl.LandingBar(lab, lambda _a: None)
    ctx = sl.LandingContext(title="Edit massing", group=sl.LAYOUT, asset="A")
    bar.show(ctx, sl.Landing(scope="Massing", apply_reason="No"))
    bar.pack()
    lab.update()
    assert off_grid(widget_spacing(bar)) == []
    bar.destroy()
