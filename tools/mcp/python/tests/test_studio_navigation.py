"""Production destinations must preserve the authoring form."""
from dataclasses import replace
from unittest.mock import Mock

from art_pipeline_suite.app import ArtPipelineSuiteApp
from art_pipeline_suite.design_lab import TOOLS
from rust_engine_mcp.studio_projects import save_project

from test_study_equipment import lab, open_refinery, settle  # noqa: F401  (lab is a fixture)


def test_all_destinations_keep_the_same_form():
    assert len(TOOLS) == len(set(TOOLS.values())) == 15
    for lane, panel in TOOLS.values():
        app = Mock(_tools_ready=True)
        app._lab.section = "Create"
        app._lab.kind = "Building"
        app._lab.step = "Role & Game Link"
        focus = app.focus_get.return_value
        focus.winfo_toplevel.return_value = app
        ArtPipelineSuiteApp.open_tools(app, lane, panel)
        app._go_to.assert_called_once_with(lane, getattr(app, panel)._aps_tab_root)
        ArtPipelineSuiteApp._return_to_draft(app)
        app._lab.editor.assert_not_called()
        app._lab.pack.assert_called_once()
        focus.focus_set.assert_called_once()


def test_missing_panel_leaves_draft_visible():
    app = Mock(_tools_ready=True, catalog=None)
    ArtPipelineSuiteApp.open_tools(app, "buildings", "catalog")
    app._lab.pack_forget.assert_not_called()
    app._lab.status.set.assert_called_once()


def test_reopening_a_design_returns_to_where_the_author_was(lab, tmp_path):
    first, second = tmp_path / "first.json", tmp_path / "second.json"
    study = open_refinery()
    save_project(first, "Building", "first", study)
    lab.activate("Building", study, first, "first")
    settle(lab)
    lab.set_brush("Workshop")
    lab.plan.cursor = (2, 6)
    lab.plan_nav.zoom_by(1.25)
    view = lab.plan_nav.state()

    def where():
        return lab.step, lab.brush.get(), lab.plan.cursor, lab.plan_nav.state()

    lab.load_path(first, "first")  # already open
    settle(lab)
    assert where() == ("Plan", "Workshop", (2, 6), view)

    lab.activate("Building", replace(study), second, "second")
    settle(lab)
    lab.set_brush("Height")
    lab.plan.cursor = (0, 0)
    lab.plan_nav.reset()
    lab.select("Building", "Review & export")
    lab.activate("Building", study, first, "first")
    settle(lab)
    assert where() == ("Plan", "Workshop", (2, 6), view)
    lab.activate("Building", replace(study), second, "second")
    settle(lab)
    assert lab.step == "Review & export"
    assert not lab.errors
