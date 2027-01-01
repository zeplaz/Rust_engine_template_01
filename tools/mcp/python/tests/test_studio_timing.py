"""Studio timing (STU-PERF): every step is timed, compared with a budget and kept out of the repository."""
from __future__ import annotations

import getpass
import json
from pathlib import Path
import subprocess

import pytest

from art_pipeline_suite import studio_timing as timing

tk = pytest.importorskip("tkinter")


def case(bays=8, motion=True, **changes):
    steps = {key: dict(p50=1.0, p95=2.0, max=3.0, n=3) for key in timing.BUDGETS if key.endswith("_ms")}
    steps.pop("game_start_ms")
    return dict(bays=bays, motion=motion, peak_memory_mb=100.0, **steps) | changes


def result_of(rows, step):
    return next(row["result"] for row in rows if row["step"] == step)


def test_a_small_run_times_every_step_and_leaves_no_drafts():
    from rust_engine_mcp import studio_projects

    try:
        tk.Tk().destroy()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    designs = set(studio_projects.projects_root().glob("*/*"))
    result = timing.measure(edits=4, sizes=(8,), motions=(False,))
    row, = result["cases"]
    assert "error" not in row, row
    assert row["pieces"] and row["moving_parts"]
    for step in timing.BUDGETS:
        if step not in ("game_start_ms", "peak_memory_mb"):
            assert row[step]["p50"] > 0 and row[step]["n"] >= 3, step
    assert row["peak_memory_mb"] > 20
    assert {r["step"] for r in result["rows"]} == set(timing.BUDGETS)
    assert result["game_start_ms"] == "not measured" and result["provisional"] is True
    assert set(studio_projects.projects_root().glob("*/*")) == designs
    text = json.dumps(result).lower()
    assert getpass.getuser().lower() not in text and str(Path.home()).lower() not in text


def test_rows_pass_at_the_budget_and_miss_above_it():
    limit = timing.BUDGETS["generate_ms"]["limit"][8]
    at = timing.compare([case(generate_ms=dict(p50=limit, p95=9e9))])
    over = timing.compare([case(generate_ms=dict(p50=limit + 1, p95=limit + 1))])
    assert result_of(at, "generate_ms") == "pass" and result_of(over, "generate_ms") == "miss"
    assert result_of(timing.compare([case(peak_memory_mb=9e9)]), "peak_memory_mb") == "miss"


def test_a_missing_value_or_budget_is_never_a_pass():
    failed = timing.compare([dict(bays=8, motion=True, error="case gave no result")])
    assert {row["result"] for row in failed} == {"not measured"}
    unbudgeted = timing.compare([case(bays=16)], game_start_ms=5000)
    assert {row["result"] for row in unbudgeted} == {"no budget"}


def test_every_default_size_has_every_budget():
    for step, budget in timing.BUDGETS.items():
        if step != "game_start_ms":
            assert set(budget["limit"]) == set(timing.SIZES), step


def test_a_case_that_hangs_or_fails_is_reported_without_local_paths(monkeypatch):
    def hang(command, **_):
        raise subprocess.TimeoutExpired(command, 1)

    monkeypatch.setattr(timing.subprocess, "run", hang)
    assert timing._spawn_case(8, True, 4)["error"].startswith("case took more than")
    monkeypatch.setattr(timing.subprocess, "run", lambda command, **_: subprocess.CompletedProcess(command, 1, ""))
    assert timing._spawn_case(8, True, 4) == dict(bays=8, motion=True, error="case failed with exit code 1")


def test_adding_one_size_keeps_the_others_and_the_provisional_mark():
    def report(cases, provisional, start="not measured"):
        return dict(cases=cases, provisional=provisional, game_start_ms=start, rows=[])

    earlier = report([case(8), case(12, peak_memory_mb=1.0)], True, 4000)
    both = timing.add_to(earlier, report([case(12), case(24)], False))
    assert [(c["bays"], c["peak_memory_mb"]) for c in both["cases"]] == [(8, 100.0), (12, 100.0), (24, 100.0)]
    assert both["provisional"] is True and both["game_start_ms"] == 4000
    assert {row["bays"] for row in both["rows"]} == {8, 12, 24, None}
