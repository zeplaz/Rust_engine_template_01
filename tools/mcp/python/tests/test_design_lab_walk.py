"""APS-BUB-LOAD / APS-BUB-DMG: walk the real Design lab Tk widgets (no Blender).

Opens the Plan page, picks a game row, steps through every engine damage stage
and checks the labels, the plan canvas and that the preview never enters the design.
"""

from __future__ import annotations

import time

import pytest

tk = pytest.importorskip("tkinter")


@pytest.fixture
def lab():
    try:
        root = tk.Tk()
    except tk.TclError as exc:  # no display
        pytest.skip(f"Tk unavailable: {exc}")
    root.withdraw()
    from art_pipeline_suite.design_lab import DesignLab

    errors: list[BaseException] = []
    root.report_callback_exception = lambda typ, value, tb: errors.append(value)
    widget = DesignLab(root)
    widget.pack(fill="both", expand=True)
    widget.errors = errors
    try:
        yield widget
    finally:
        settle(widget)
        root.destroy()


def settle(lab, seconds: float = 20.0) -> None:
    deadline = time.perf_counter() + seconds
    while lab.running or lab.timer:
        lab.update()
        assert not lab.errors, lab.errors
        assert time.perf_counter() < deadline, lab.trace.get()
        time.sleep(0.01)
    lab.update()


def test_generated_candidate_cancel_then_apply_is_one_undo(lab, monkeypatch):
    from art_pipeline_suite import design_lab

    lab.select("Building", "Plan")
    settle(lab)
    original = lab.draft
    past = len(lab.history["Building"])
    monkeypatch.setattr(design_lab.simpledialog, "askinteger", lambda *args, **kwargs: 12)
    monkeypatch.setattr(design_lab.messagebox, "askyesno", lambda *args, **kwargs: False)
    lab.generate_design()
    assert lab.draft == original
    assert len(lab.history["Building"]) == past

    monkeypatch.setattr(design_lab.messagebox, "askyesno", lambda *args, **kwargs: True)
    lab.generate_design()
    settle(lab)
    assert lab.draft != original
    assert len(lab.history["Building"]) == past + 1
    lab.travel(False)
    assert lab.draft == original


def test_equipment_review_jumps_to_refused_bay_without_editing(lab):
    from rust_engine_mcp.design_study import Study

    lab.select("Building", "Review & export")
    study = Study(shape="Block", width=12, depth=12, floors=1,
                  equipment=((2, 2, "fired_heater", 1),), catalog_id="industrial_fuel_refinery")
    lab.commit(study, True)
    settle(lab)
    section = lab.game_test_section
    row = next(row for row in section.rows if row.get("bay"))
    section.show_bay(row["bay"])
    assert lab.step == "Plan"
    assert lab.plan.cursor == (2, 2)
    assert lab.draft == study


def test_game_row_and_damage_preview_walk(lab) -> None:
    from art_pipeline_suite.study_damage import STAGES

    lab.select("Building", "Plan")
    settle(lab)
    assert lab.step == "Plan"
    assert "catalog_id" not in lab.vars
    assert lab.damage_label.winfo_exists()
    lab.select("Building", "Role & Game Link")
    settle(lab)
    assert lab.power_label.winfo_exists()
    assert "Not linked" in lab.power_label.cget("text")

    original = lab.draft
    lab.role_picker.set("abm_site_v1")
    lab.role_picker.event_generate("<<ComboboxSelected>>")
    assert lab.draft == original
    lab.role_apply.invoke()
    settle(lab)
    assert lab.draft.catalog_id == "abm_site_v1"
    assert lab.draft.heights() == original.heights()
    power = lab.power_label.cget("text")
    assert "4.5 MW" in power and "45%" in power, power

    lab.select("Building", "Plan")
    settle(lab)
    before = lab.draft
    for stage in STAGES:
        lab.damage.set(stage)
        lab.refresh()
        settle(lab)
        text = lab.damage_label.cget("text")
        assert stage.lower() in text.lower(), (stage, text)
        assert stage in lab.plan.itemcget("info", "text") or stage == "Intact"
        assert lab.draft == before, "damage preview must not change the design"
    standing = lab.plan.standing
    heights = lab.draft.heights()
    assert all(standing.get(k, 0) <= n for k, n in heights.items())
    assert sum(standing.values()) < sum(heights.values())

    lab.select("Building", "Review & export")
    settle(lab)
    assert lab.damage.get() == STAGES[-1]
    texts = [
        w.cget("text")
        for w in lab.panel.winfo_children()
        if isinstance(w, tk.Label)
    ]
    assert any("4.5 MW" in t for t in texts), texts
    assert not lab.errors, lab.errors


def test_plan_page_merges_shape_and_details(lab) -> None:
    """Plan owns geometry and the left toolbox. Roles and Materials own their own fields."""
    from art_pipeline_suite.design_lab import BRUSH_ROWS, CONNECT, CONNECTOR_KINDS, FLOW, PLAN_SECTIONS

    assert FLOW["Building"] == ("Plan", "Role & Game Link", "Materials", "Lighting", "Review & export")
    lab.select("Building", "Plan")
    settle(lab)
    brushes = [k for row in BRUSH_ROWS for _, kinds in row for k in kinds]
    connectors = {CONNECT + kind for kind in CONNECTOR_KINDS}
    assert set(lab.palette_buttons) == set(brushes) | connectors
    assert lab.brush_bar.winfo_manager() == "pack"
    assert "width" in lab.vars and {"facade", "catalog_id"}.isdisjoint(lab.vars)
    assert lab.dock.pack_info()["side"] == "left"
    lab.dock_toggle.invoke()
    assert not lab.dock.winfo_manager()
    lab.dock_toggle.invoke()
    assert lab.dock.winfo_manager() == "pack"

    lab.palette_buttons["Workshop"].invoke()
    lab.paint(0, 0)
    lab.palette_buttons["Tank"].invoke()
    lab.paint(1, 0)
    lab.palette_buttons["Height"].invoke()
    lab.paint(2, 0)
    settle(lab)
    assert (0, 0, "Workshop") in lab.draft.zones and (1, 0, "Tank") in lab.draft.features
    legend = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("legend")
                      if lab.plan.type(i) == "text")
    assert "Workshop" in legend and "Tank" in legend and "Entrance" in legend

    # Collapsing a section hides its fields in place: no rebuild, same widgets, same design.
    before = lab.draft
    group, later_group = lab.groups["Shape"], lab.groups["Courtyard"]
    rebuilds = []
    real_rebuild = lab.rebuild
    lab.rebuild = lambda *a, **k: (rebuilds.append(1), real_rebuild(*a, **k))
    lab.toggle_section("Shape")
    settle(lab)
    assert group.winfo_manager() == "" and lab.draft == before
    assert group.head.cget("text").startswith("▶")
    lab.toggle_section("Shape")
    settle(lab)
    assert group.winfo_manager() == "pack" and group.head.cget("text").startswith("▼")
    # Reopened in its own slot, still above the later groups.
    order = lab.panel.pack_slaves()
    assert order.index(group.head) < order.index(group) < order.index(later_group.head)
    assert not rebuilds and lab.groups["Shape"] is group
    lab.rebuild = real_rebuild
    assert set(PLAN_SECTIONS) | {"Lights"} >= lab.open_sections

    lab.select("Building", "Materials")
    settle(lab)
    assert "facade" in lab.vars
    assert lab.brush_bar.winfo_manager() == ""
    assert not lab.errors, lab.errors


def test_tool_routes_and_brush_context(lab, monkeypatch):
    from art_pipeline_suite.design_lab import GROUPS, TOOLS

    lab.editor()
    lab.set_brush("Workshop")
    draft = lab.draft
    opened = []
    monkeypatch.setattr(lab.master, "open_tools", lambda lane, name: opened.append((lane, name)), raising=False)
    for _, _, titles in GROUPS:
        for title in titles:
            lab.open_production_tool(title)
            assert opened[-1] == TOOLS[title]
    assert len(set(opened)) == len(TOOLS) == 15
    lab.select("Building", "Lighting")
    lab.set_brush("Beacon")
    lab.select("Building", "Plan")
    assert lab.brush.get() == "Workshop"
    lab.select("Building", "Lighting")
    assert lab.brush.get() == "Beacon"
    assert lab.draft == draft
    assert not lab.errors


def test_library_imports_a_game_building_for_editing(lab, monkeypatch, tmp_path) -> None:
    """Library: a game catalog row becomes a saved, linked design open on the Plan page."""
    from rust_engine_mcp import studio_projects
    from rust_engine_mcp.design_study import read_project

    monkeypatch.setattr(studio_projects, "repo_root", lambda: tmp_path)
    lab.library()
    settle(lab)
    lab.game_choice.current(lab.game_rows.index("abm_site_v1"))
    lab.import_game_building()
    settle(lab)
    assert lab.step == "Plan" and lab.kind == "Building"
    assert lab.draft.catalog_id == "abm_site_v1"
    assert (lab.draft.width, lab.draft.depth) == (20, 20)
    path = lab.paths["Building"]
    assert path.is_file() and tmp_path in path.parents
    study, kind = read_project(path)
    assert kind == "Building" and study == lab.draft
    assert "Started Terminal ABM site" in lab.status.get()

    lab.library()
    settle(lab)
    assert not lab.errors, lab.errors


def test_lighting_step_paints_and_edits_lights(lab) -> None:
    """Lighting step: light brushes on the plan, a per-light editor, live preview anchors."""
    from art_pipeline_suite.design_lab import LIGHT_BRUSH_ROWS

    lab.select("Building", "Lighting")
    settle(lab)
    assert lab.plan.winfo_manager() == "place", "the plan is shown on the Lighting step"
    assert set(lab.palette_buttons) == {k for row in LIGHT_BRUSH_ROWS for _, kinds in row for k in kinds}
    heights = lab.draft.heights()
    x, y = max(heights, key=lambda p: (p[1], p[0]))
    lab.palette_buttons["Beacon"].invoke()
    lab.paint(x, y)
    lab.palette_buttons["Sign"].invoke()
    lab.paint(x, y)
    settle(lab)
    assert [r[2] for r in lab.draft.lights] == ["Beacon", "Sign"]
    assert lab.light_sel == 1 and lab.light_list.size() == 2
    lab.set_light(3, "#7cff6b")
    lab.set_light(4, "Pulse")
    lab.set_light(5, 250)
    lab.set_light(6, 40)
    settle(lab)
    assert lab.draft.lights[1][3:7] == ("#7cff6b", "Pulse", 250, 40)
    assert "2.5 Hz" in lab.light_list.get(1)
    assert {"light", "sign"} <= {a["kind"] for a in lab.anchors}
    # Select brush picks a light on the plan; undo restores the previous light.
    lab.palette_buttons["Select"].invoke()
    lab.paint(x, y)
    settle(lab)
    assert lab.light_sel == 0
    lab.travel(False)
    settle(lab)
    assert lab.draft.lights[1][6] == 0
    assert not lab.errors, lab.errors


def test_preview_state_never_enters_the_design(lab) -> None:
    from rust_engine_mcp.study_preview import OPERATING_NAMES

    lab.select("Building", "Materials")
    settle(lab)
    assert lab.state_bar.winfo_manager() == "pack", "preview state shows on every Building step"
    before = lab.draft
    seen = set()
    for name in OPERATING_NAMES:
        lab.operating.set(name)
        lab.refresh()
        settle(lab)
        assert name in lab.state_note.cget("text")
        seen.add(lab.current.tobytes())
    lab.damage.set("Scarred")
    lab.damage_changed()
    settle(lab)
    assert any(f < 0.999 for _, f in lab.visible_key[4].tile_fracs), "a placement that breaks a tile"
    offset = lab.damage_offset
    lab.next_placement()
    settle(lab)
    assert lab.damage_offset != offset
    assert lab.draft == before
    lab.select("Texture")
    settle(lab)
    assert lab.state_bar.winfo_manager() == ""
    assert not lab.errors, lab.errors


def test_view_only_actions_do_not_rebuild_or_rerender(lab) -> None:
    """Picking, painting and removing lights, pinning and plan zoom touch only what they change."""
    from dataclasses import replace

    lab.editor()
    lab.select("Building", "Lighting")
    settle(lab)
    counts = {"rebuild": 0, "render": 0}
    real_rebuild, real_render = lab.rebuild, lab.make_preview
    lab.rebuild = lambda *a, **k: (counts.__setitem__("rebuild", counts["rebuild"] + 1), real_rebuild(*a, **k))[1]
    lab.make_preview = lambda *a, **k: (counts.__setitem__("render", counts["render"] + 1), real_render(*a, **k))[1]
    heights = lab.draft.heights()
    cells = sorted(heights)[:3]

    # Painting and removing lights refreshes only the Lights group (the render follows the design).
    lab.brush.set("Roof lamp")
    lab.paint(*cells[0])
    lab.brush.set("Beacon")
    lab.paint(*cells[1])
    settle(lab)
    assert len(lab.draft.lights) == 2 and lab.light_list.size() == 2
    lab.paint(*cells[1], remove=True)
    settle(lab)
    assert len(lab.draft.lights) == 1 and lab.light_list.size() == 1
    assert counts["rebuild"] == 0

    # Select brush: highlight and edit, no rebuild and no new render.
    lab.brush.set("Beacon")
    lab.paint(*cells[1])
    settle(lab)
    renders = counts["render"]
    lab.light_sel = None
    lab.set_brush("Select")
    lab.paint(*cells[0])
    settle(lab)
    assert lab.light_sel == 0 and lab.light_list.curselection() == (0,)
    assert counts["rebuild"] == 0 and counts["render"] == renders

    # Pin and expand plan: the image on screen is reused.
    lab.pin_current()
    lab.expand_plan()
    lab.expand_plan()
    settle(lab)
    assert counts["render"] == renders

    # A real rebuild on the same page (undo) keeps the panel's scroll position.
    lab.rebuild = real_rebuild
    lab.scroll._canvas.yview_moveto(0.5)
    lab.update()
    at = lab.scroll._canvas.canvasy(0)
    assert at > 0
    lab.commit(replace(lab.draft, occupancy=(lab.draft.occupancy + 10) % 100), True)
    settle(lab)
    assert lab.scroll._canvas.canvasy(0) == pytest.approx(at, abs=4)
    assert not lab.errors, lab.errors


def test_light_edits_touch_only_the_overlay_one_bay_and_the_control(lab) -> None:
    """Colour, rhythm, aim and swivel edits: no render, no rebuild, no full plan redraw."""
    lab.editor()
    lab.select("Building", "Lighting")
    settle(lab)
    cells = sorted(lab.draft.heights())
    lab.brush.set("Floodlight")
    lab.paint(*cells[0])
    lab.brush.set("Roof lamp")
    lab.paint(*cells[4])
    settle(lab)
    lab.light_list.selection_clear(0, "end")
    lab.light_list.selection_set(0)
    lab.pick_light()
    settle(lab)
    counts = {"rebuild": 0, "render": 0, "plan": 0, "editor": 0}

    def count(name, fn):
        def wrapped(*a, **k):
            counts[name] += 1
            return fn(*a, **k)
        return wrapped
    lab.rebuild = count("rebuild", lab.rebuild)
    lab.make_preview = count("render", lab.make_preview)
    lab.plan.update_plan = count("plan", lab.plan.update_plan)
    lab.fill_light_editor = count("editor", lab.fill_light_editor)
    chip, dial = lab.light_widgets["chip"], lab.light_widgets["dial"]
    other = set(lab.plan.find_withtag(f"lights_{cells[4][0]}_{cells[4][1]}"))
    before_items = set(lab.plan.find_all()) - set(lab.plan.find_withtag("lights"))

    lab.set_light(3, "#ff0000")
    lab.set_light(4, "Pulse")
    lab.set_light(5, 250)
    lab.set_light(9, "Sweep")
    lab.set_light(8, 90)
    settle(lab)
    row = lab.draft.lights[0]
    assert (row[3], row[4], row[5], row[9], row[8]) == ("#ff0000", "Pulse", 250, "Sweep", 90)
    assert counts == {"rebuild": 0, "render": 0, "plan": 0, "editor": 0}, counts
    # Same editor widgets, updated in place.
    assert lab.light_widgets["chip"] is chip and lab.light_widgets["dial"] is dial
    assert chip.cget("bg") == "#ff0000" and str(lab.light_widgets["arc"].cget("state")) == "normal"
    # Only the edited bay's light dots were redrawn; the rest of the plan is untouched.
    assert set(lab.plan.find_withtag(f"lights_{cells[4][0]}_{cells[4][1]}")) == other
    assert before_items <= set(lab.plan.find_all())
    edited = lab.plan.find_withtag(f"lights_{cells[0][0]}_{cells[0][1]}")
    assert any(lab.plan.itemcget(i, "fill") == "#ff0000" for i in edited)
    # The preview overlay carries the new row; the cached building image was reused.
    assert any(a.get("light") == row for a in lab.anchors)
    assert lab.visible_key[0] == lab.draft
    # Undo still restores the edit.
    lab.travel(False)
    settle(lab)
    assert lab.draft.lights[0][8] != 90
    assert not lab.errors, lab.errors


@pytest.mark.parametrize("partial", [False, True])
def test_review_page_tests_the_design_in_game_and_redraws_only_its_section(lab, monkeypatch, tmp_path, partial) -> None:
    """Review & export · Test in game: engine coverage rows, a (stubbed) game run, section-only redraw."""
    from art_pipeline_suite import game_test_panel as panel
    from rust_engine_mcp import game_test as gt
    lab.editor()
    lab.select("Building", "Review & export")
    settle(lab)
    section = lab.game_test_section
    assert section.frame.winfo_exists()
    assert any(r["name"] == "Height" for r in section.rows)
    monkeypatch.setattr(gt, "run_dir", lambda name: tmp_path/"run")
    monkeypatch.setattr(panel, "_run_game", lambda folder, build: "ok")
    findings = [dict(status=gt.READS, name="Height", detail="all columns")]
    if partial:
        findings.append(dict(status=gt.PARTLY, name="Process equipment", detail="1 refused"))
    monkeypatch.setattr(gt, "read_run", lambda folder, expected, log: dict(findings=findings, capture=None))
    rebuilds = []
    lab.rebuild = lambda *a, **k: rebuilds.append(1)
    section.run()
    end = time.time()+10
    while lab.game_runs.get("Building") is None and time.time() < end:
        lab.update()
        time.sleep(0.02)
    assert lab.game_runs["Building"]["run"]["findings"][0]["name"] == "Height"
    folder = lab.game_runs["Building"]["folder"]
    assert folder.parent == tmp_path/"run"
    assert (folder/"report.md").is_file()
    assert (folder/"massing_preview.json").is_file()
    assert (folder/"studio_plot.json").is_file()
    assert rebuilds == [] and lab.game_test_job is None
    assert lab.game_test_section is section and section.frame.winfo_exists()
    # A clean run is reported as clean findings, never as "passed" (run success != game parity).
    if partial:
        assert "1 partly" in lab.status.get()
    else:
        assert "all findings read clean" in lab.status.get()


def test_generate_and_publish_refinery(lab, monkeypatch, tmp_path):
    """GEN-STREET: apply the candidate and publish it without moving any piece."""
    from art_pipeline_suite import design_lab
    from rust_engine_mcp import studio_projects, studio_promote

    monkeypatch.setattr(studio_projects, "projects_root", lambda: tmp_path / "projects")
    monkeypatch.setattr(studio_promote, "STUDIO_PACKAGES", str(tmp_path / "packages"))
    monkeypatch.setattr(design_lab.simpledialog, "askinteger", lambda *a, **kw: 1)
    monkeypatch.setattr(design_lab.messagebox, "askyesno", lambda *a, **kw: True)
    monkeypatch.setattr(design_lab.messagebox, "showerror", lambda title, msg, **kw: pytest.fail(msg))
    lab.select("Building", "Plan")
    settle(lab)
    role = "industrial_fuel_refinery"
    blank = design_lab.Study(catalog_id=role, width=16, depth=12)
    path = studio_projects.new_project("Building", "Street check", blank)
    lab.activate("Building", blank, path, "Street check")
    settle(lab)
    lab.generate_design()
    settle(lab)
    candidate = lab.draft
    assert candidate != blank and candidate.equipment
    assert lab.save_kind("Building", name="Street check")
    lab.publish_design(mode="variant", variant="street_check")
    assert lab.draft == candidate
    package = tmp_path / "packages" / (role + ".street_check")
    assert (package / "library.json").is_file()
    assert (package / "rev_1" / "building_bays.json").is_file()
    assert not lab.errors
