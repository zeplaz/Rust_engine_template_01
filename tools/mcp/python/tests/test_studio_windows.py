import json
from types import SimpleNamespace

from art_pipeline_suite import voxel_massing_panel as massing
from art_pipeline_suite.state import SuiteState


def test_preset_invalidates_review():
    state = SuiteState(landscape_grammar_saved=True, landscape_states_ready=True,
                       landscape_stamp_registered=True, landscape_catalog_validate_ok=True)
    state.select_landscape_preset("next")
    assert not state.landscape_grammar_saved
    assert not state.landscape_states_ready
    assert not state.landscape_stamp_registered
    assert state.landscape_catalog_validate_ok is None


def test_failed_export_stops_enqueue(monkeypatch):
    from rust_engine_mcp import studio_task
    panel = SimpleNamespace(_pilot=SimpleNamespace(get=lambda: ""), _export=lambda: False)
    monkeypatch.setattr(studio_task, "enqueue", lambda **kw: (_ for _ in ()).throw(AssertionError()))
    massing.VoxelMassingPanel._enqueue(panel)


def test_outside_grid_rejected_before_editor_changes(tmp_path, monkeypatch):
    path = tmp_path/"study.json"
    path.write_text(json.dumps(dict(seed=34, massing_columns=[dict(tile=[2,0], floors=1)])))
    monkeypatch.setattr(massing, "default_massing_path", lambda: path)
    errors = []
    monkeypatch.setattr(massing.messagebox, "showerror", lambda _, text: errors.append(text))
    massing.VoxelMassingPanel._load(SimpleNamespace())
    assert len(errors) == 1


def test_navigate_all_studio_tabs(aps_app):
    count = 0
    for lane in ("buildings", "vehicles", "landscape"):
        nb = getattr(aps_app, "_notebook_" + lane)
        for index, tab in enumerate(nb.tabs()):
            aps_app._go_to(lane, index)
            aps_app.update_idletasks()
            assert aps_app.notebook == nb and nb.select() == tab
            count += 1
    assert count == 15
