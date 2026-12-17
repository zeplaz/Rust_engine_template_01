"""P0 — StudioTask bus enqueue / status round-trip (no Blender required)."""

from __future__ import annotations

import json

from rust_engine_mcp import studio_task
from rust_engine_mcp.schemas import validate_studio_task


def test_enqueue_and_status_round_trip(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_task, "studio_tasks_dir", lambda: tmp_path)
    task = studio_task.enqueue(
        kind="geometry",
        seed=7,
        payload_path="tools/mcp/schemas/examples/wall_steel_1u_lod0_job.json",
        task_id="studio_test_roundtrip",
    )
    assert task["status"] == "queued"
    assert task["seed"] == 7
    loaded = studio_task.read_task("studio_test_roundtrip")
    assert loaded is not None
    validate_studio_task(loaded)
    updated = studio_task.mark_status("studio_test_roundtrip", "done", report_path="debug_runs/x.html")
    assert updated["status"] == "done"
    assert updated["report_path"].endswith("x.html")


def test_example_schema_validates():
    from rust_engine_mcp.paths import schemas_dir

    example = schemas_dir() / "examples" / "studio_task_geometry_v1.json"
    data = json.loads(example.read_text(encoding="utf-8"))
    validate_studio_task(data)


def test_handoff_marker(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_task, "studio_tasks_dir", lambda: tmp_path)
    studio_task.enqueue(kind="open_staging", seed=1, task_id="handoff_1")
    marker = studio_task.blender_handoff_marker("handoff_1")
    assert marker.is_file()
    task = studio_task.read_task("handoff_1")
    assert task is not None
    assert "blender_session" in task


def test_run_queued_massing_export(tmp_path, monkeypatch):
    from rust_engine_mcp.paths import repo_root, schemas_dir

    monkeypatch.setattr(studio_task, "studio_tasks_dir", lambda: tmp_path)
    example = repo_root() / "assets/configs/buildings/examples/massing_preview_pilot_rail_warehouse_v1.json"
    payload = tmp_path / "massing_preview.json"
    payload.write_text(example.read_text(encoding="utf-8"), encoding="utf-8")
    # payload_path relative to repo for resolve_payload
    rel = str(payload)  # absolute OK via resolve
    task = studio_task.enqueue(
        kind="massing_export",
        seed=1,
        payload_path=str(payload),
        task_id="massing_export_test",
    )
    assert task["status"] == "queued"
    done = studio_task.run_queued_massing_export("massing_export_test")
    assert done["status"] == "done", done.get("error")
    assert done.get("report_path")
    report = repo_root() / done["report_path"]
    assert report.is_file()
    html = report.read_text(encoding="utf-8")
    assert "Grammar rule chain" in html or "seed" in html
    assert "Massing columns" in html


def test_handoff_latest_once(tmp_path, monkeypatch):
    import os

    monkeypatch.setattr(studio_task, "studio_tasks_dir", lambda: tmp_path)
    for index, tid in enumerate(("z_old", "a_new"), start=1):
        studio_task.enqueue(kind="open_staging", seed=index, task_id=tid)
        marker = studio_task.blender_handoff_marker(tid)
        os.utime(marker, (index, index))
    assert studio_task.consume_blender_handoff()["task_id"] == "a_new"
    assert studio_task.consume_blender_handoff()["task_id"] == "z_old"
    assert studio_task.consume_blender_handoff() is None


def test_geometry_worker_requires_fresh_output(tmp_path, monkeypatch):
    from types import SimpleNamespace

    from rust_engine_mcp import blender_runner as runner
    from rust_engine_mcp.paths import schemas_dir

    monkeypatch.setattr(studio_task, "studio_tasks_dir", lambda: tmp_path)
    for name in ("jobs_root", "art_pipeline_log_dir", "repo_root"):
        monkeypatch.setattr(runner, name, lambda: tmp_path)
    monkeypatch.setattr(runner, "blender_exe", lambda: "mock-blender")
    path = schemas_dir() / "examples" / "wall_steel_1u_lod0_job.json"
    job = json.loads(path.read_text(encoding="utf-8"))
    output = tmp_path / job["output"]["glb"]
    output.parent.mkdir(parents=True)
    output.write_bytes(b"stale")
    studio_task.enqueue(kind="geometry", seed=42, task_id="worker", payload_path=str(path))

    def fake_run(cmd, **kwargs):
        assert "--background" in cmd and "--python-exit-code" in cmd
        if scenario == "launch":
            raise FileNotFoundError("Blender missing")
        if scenario == "fresh":
            output.write_bytes(b"fresh output")
        return SimpleNamespace(returncode=0, stdout="", stderr="")

    monkeypatch.setattr(runner.subprocess, "run", fake_run)
    for scenario in ("stale", "launch", "fresh"):
        result = studio_task.run_queued_geometry("worker")
        expected = "done" if scenario == "fresh" else "failed"
        assert result["status"] == expected
        assert runner.read_status(job["job_id"])["status"] == expected
        assert studio_task.read_task("worker")["status"] == expected
