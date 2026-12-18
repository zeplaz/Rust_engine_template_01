"""B2 Tk walk: Role & Game Link workspace, equipment browser/inspector, Materials inspector, Review panels."""
from __future__ import annotations

import time
from dataclasses import replace

import pytest

tk = pytest.importorskip("tkinter")

REFINERY = "industrial_fuel_refinery"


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
        assert time.perf_counter() < deadline
        time.sleep(0.01)
    lab.update()


def refinery_draft(lab):
    from rust_engine_mcp import study_equipment as se
    from rust_engine_mcp.study_plan import catalog_building

    _, base, _ = catalog_building(REFINERY)
    s = replace(base, catalog_id="", edits=tuple((x, y, 0) for y in range(5, base.depth) for x in range(base.width)))
    lab.commit(se.place(s, 3, 7, "cdu_column"))
    settle(lab)


def test_role_workspace_preview_apply_unlink(lab):
    refinery_draft(lab)
    lab.select("Building", "Role & Game Link")
    settle(lab)
    assert lab.role_mini.winfo_exists() and "Not linked" in lab.power_label.cget("text")
    before = lab.draft
    lab.role_picker.set(REFINERY)
    lab.role_picker.event_generate("<<ComboboxSelected>>")
    lab.update()
    assert lab.draft == before, "preview must not write the draft"
    assert lab.role_result["candidate"]["id"] == REFINERY
    assert lab.role_result["missing_stages"]
    lab.role_apply.invoke()
    settle(lab)
    assert lab.draft.catalog_id == REFINERY
    assert replace(lab.draft, catalog_id="") == before
    lab.role_unlink.invoke()
    settle(lab)
    assert lab.draft == before


def test_discrepancy_selection_highlights_then_returns_to_plan(lab):
    refinery_draft(lab)
    # This fixture has equipment beyond its street face, a spatial export error.
    lab.select("Building", "Role & Game Link")
    settle(lab)
    lab.role_picker.set(REFINERY)
    lab.role_picker.event_generate("<<ComboboxSelected>>")
    lab.update()
    issue = next(d for d in lab.role_result["discrepancies"] if d["cells"])
    cells = [tuple(c) for c in issue["cells"]]
    lab.role_select_issue(cells)
    assert lab.role_mini.find_withtag("selected")
    lab.role_select_issue(cells)
    settle(lab)
    assert lab.step == "Plan" and lab.plan.cursor == cells[0]


def test_missing_requirement_opens_filtered_equipment(lab):
    from art_pipeline_suite.role_workspace import open_equipment_for

    refinery_draft(lab)
    lab.commit(replace(lab.draft, catalog_id=REFINERY))
    lab.select("Building", "Role & Game Link")
    settle(lab)
    open_equipment_for(lab, "flare")
    win = lab.equipment_window
    lab.update()
    listing = next(w for w in win.winfo_children()[0].winfo_children() if isinstance(w, tk.Listbox))
    rows = listing.get(0, "end")
    assert rows and all("flare" in r.lower() for r in rows)
    win.destroy()


def test_instance_inspector_opens_by_stable_id(lab):
    from art_pipeline_suite.equipment_library import open_library

    refinery_draft(lab)
    lab.select("Building", "Plan")
    settle(lab)
    win = open_library(lab, 0)
    assert win is not None and "eq001" in win.title()
    win.destroy()


def test_materials_inspector_and_review_panels(lab):
    from art_pipeline_suite.design_lab import CHANNELS, SURFACES
    from art_pipeline_suite.study_material_editor import open_editor

    lab.select("Building", "Materials")
    settle(lab)
    open_editor(lab, SURFACES, CHANNELS)
    assert lab.material_editor.winfo_exists()
    lab.material_editor.destroy()
    lab.select("Building", "Review & export")
    settle(lab)
    assert "enabled" in lab.export_gate
    assert "Projection" in lab.operations_label.cget("text")


def test_accept_landing_copy_is_new_draft_and_reference_only_reports(lab, tmp_path):
    from art_pipeline_suite.studio_landing import LandingResult

    original = lab.draft
    original_path = lab.paths.get("Building")
    past = len(lab.history["Building"])
    lab.accept_landing(LandingResult("Edit an assembly", "back"))
    assert lab.draft == original and "draft unchanged" in lab.status.get()
    lab.accept_landing(LandingResult("Browse building kits", "apply", {"copy_of": "x", "module_id": "m1"}))
    assert lab.draft == original and len(lab.history["Building"]) == past and "returned" in lab.status.get()

    made = []
    lab.new_project_fn = lambda kind, name, study: made.append((kind, name, study)) or tmp_path / "project.json"
    path = lab.accept_landing(LandingResult("Edit an assembly", "apply",
                                            {"copy_of": "x", "assembly": {}, "changes": ["add wing"]}))
    settle(lab)
    assert path == tmp_path / "project.json" and made and made[0][2] == original
    assert len(lab.history["Building"]) == past + 1 and lab.history["Building"][-1] == original
    assert lab.paths["Building"] == path != original_path
    assert lab.landing_copy["changes"] == ["add wing"] and "New draft" in lab.status.get()
