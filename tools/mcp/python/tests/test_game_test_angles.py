"""Bounded tests for the Studio four-facing comparison action."""
from rust_engine_mcp.design_study import Study

from art_pipeline_suite import game_test_panel as panel


def test_facing_checks_are_serial_and_build_once(monkeypatch, tmp_path):
    calls = []

    def prepare(study, name, **kwargs):
        folder = tmp_path / name
        folder.mkdir()
        calls.append((name, kwargs["quarter_turns"]))
        return folder, {"started": 0, "name": name}

    monkeypatch.setattr(panel.gt, "prepare", prepare)
    monkeypatch.setattr(panel, "_run_game", lambda folder, build: calls.append(("run", build)) or "")
    monkeypatch.setattr(panel.gt, "read_run", lambda folder, expected, log: {
        "findings": [], "capture": None, "clock": "22:00"
    })
    monkeypatch.setattr(panel.gt, "report", lambda *args: "report")
    result = panel.run_facing_checks(Study(), "Test", "Night", 100, True)

    assert [turns for name, turns in calls if name != "run"] == [0, 1, 2, 3]
    assert [build for name, build in calls if name == "run"] == [True, False, False, False]
    assert [shot["label"] for shot in result] == [
        "Night · 100% · facing 0°", "Night · 100% · facing 90°",
        "Night · 100% · facing 180°", "Night · 100% · facing 270°",
    ]


def test_facing_check_stops_after_engine_error(monkeypatch, tmp_path):

    def prepare(study, name, **kwargs):
        folder = tmp_path / name
        folder.mkdir()
        return folder, {"started": 0}

    monkeypatch.setattr(panel.gt, "prepare", prepare)
    monkeypatch.setattr(panel, "_run_game", lambda folder, build: "")
    monkeypatch.setattr(panel.gt, "read_run", lambda folder, expected, log: {
        "findings": [{"status": panel.gt.ERROR}], "capture": None
    })
    monkeypatch.setattr(panel.gt, "report", lambda *args: "report")
    assert len(panel.run_facing_checks(Study(), "Test", "Night", 100, False)) == 1
