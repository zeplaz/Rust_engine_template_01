"""Production destinations must preserve the authoring form."""
from unittest.mock import Mock

from art_pipeline_suite.app import ArtPipelineSuiteApp
from art_pipeline_suite.design_lab import TOOLS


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
