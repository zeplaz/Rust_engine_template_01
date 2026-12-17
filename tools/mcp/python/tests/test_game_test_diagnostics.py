import json

from rust_engine_mcp import game_test as gt


def test_environment_preserves_log_filters_and_enables_plot(tmp_path):
    env = gt.environment(tmp_path, {"RUST_LOG": "bevy=warn,foo=debug"})
    assert env["RUST_LOG"] == "bevy=warn,foo=debug,studio_plot=info"
    assert gt.environment(tmp_path, env)["RUST_LOG"] == env["RUST_LOG"]


def test_plot_diagnostics_reads_power_and_strike_lines():
    text = (
        "2026-12-17T00:00:00Z INFO studio_plot: slot served: PowerLightState=On\n"
        "2026-12-17T00:00:00Z INFO studio_plot: slot brownout: PowerLightState=Short\n"
        "2026-12-17T00:00:00Z INFO studio_plot: strike warhead=medium slot 5 (brownout) "
        "origin=(1, 2) centre=(3.0, 4.0) m radius=40 m\n"
    )
    assert gt.plot_diagnostics(text) == {
        "power": {"served": "On", "brownout": "Short"},
        "strike": {"warhead": "medium", "slot": 5, "label": "brownout", "radius_m": 40.0},
    }


def test_requested_strike_without_log_is_not_success(tmp_path, monkeypatch):
    folder = tmp_path / "run"
    folder.mkdir()
    (folder / "studio_plot.json").write_text(json.dumps({"strike": {"warhead": "medium"}}))
    monkeypatch.setattr(gt, "repo_root", lambda: tmp_path)
    result = gt.read_run(folder, {"started": 9999999999, "columns": 0, "floors_max": 0}, "")
    strike = next(f for f in result["findings"] if f["name"] == "Strike")
    assert strike["status"] == gt.NOT_IN_DUMP
    assert "unknown" in strike["detail"]
