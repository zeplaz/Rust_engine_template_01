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


def test_game_row_and_damage_preview_walk(lab) -> None:
    from art_pipeline_suite.study_damage import STAGES

    lab.select("Building", "Plan")
    settle(lab)
    assert lab.step == "Plan"
    assert lab.power_label.winfo_exists() and lab.damage_label.winfo_exists()
    assert "Not linked" in lab.power_label.cget("text")

    lab.vars["catalog_id"].set("abm_site_v1")
    lab.flush()
    settle(lab)
    assert lab.draft.catalog_id == "abm_site_v1"
    power = lab.power_label.cget("text")
    assert "4.5 MW" in power and "45%" in power, power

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
    """One Plan page: brush bar over the plan, collapsible sections, readable cells."""
    from art_pipeline_suite.design_lab import BRUSH_ROWS, FLOW, PLAN_SECTIONS

    assert FLOW["Building"] == ("Plan", "Materials", "Lighting", "Review & export")
    lab.select("Building", "Plan")
    settle(lab)
    brushes = [k for row in BRUSH_ROWS for _, kinds in row for k in kinds]
    assert set(lab.palette_buttons) == set(brushes)
    assert lab.brush_bar.winfo_manager() == "pack"
    assert {"width", "facade", "catalog_id"} <= set(lab.vars)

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

    # Collapsing a section hides its fields and keeps the design.
    before = lab.draft
    lab.toggle_section("Shape")
    settle(lab)
    assert lab.groups["Shape"].winfo_manager() == "" and lab.draft == before
    lab.toggle_section("Shape")
    settle(lab)
    assert lab.groups["Shape"].winfo_manager() == "pack"
    assert set(PLAN_SECTIONS) | {"Lights"} >= lab.open_sections

    lab.select("Building", "Materials")
    settle(lab)
    assert lab.brush_bar.winfo_manager() == ""
    assert not lab.errors, lab.errors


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
    assert "Imported Terminal ABM site" in lab.status.get()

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
