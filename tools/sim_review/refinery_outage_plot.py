#!/usr/bin/env python3
"""Refinery outage on the Studio test plot (`--test studio`), not the big generated world.

    python tools/sim_review/refinery_outage_plot.py          # prepare, print the heavy command + env names
    python tools/sim_review/refinery_outage_plot.py --run    # prepare, run it, print the stage lines

The study carries the twin-hydrocracker refinery (hydrocrackers eq006 and eq007). The plot commits
copies of the linked catalog row; assets/scenarios/tests/refinery_outage_plot.scenario.ron drives them.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

_REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(_REPO / "tools" / "mcp" / "python"))

from rust_engine_mcp import game_test, study_operations  # noqa: E402

NAME = "refinery_outage_plot"
SCENARIO = "assets/scenarios/tests/refinery_outage_plot.scenario.ron"
DUMPS = (_REPO / "debug_runs" / "sim_review" / "sim_run_dump.json", _REPO / "debug_runs" / "sim_run_dump.json")


def prepare_run():
    folder, _expected = game_test.prepare(game_test.refinery_outage_study(), NAME)
    env = game_test.environment(folder, os.environ)
    return folder, env, game_test.command(scenario=SCENARIO)


def print_stages():
    dump = next((p for p in DUMPS if p.is_file()), None)
    if dump is None:
        print("No sim_run_dump.json found")
        return
    for line in study_operations.stage_lines(json.loads(dump.read_text(encoding="utf-8"))):
        print(line)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--run", action="store_true", help="run the heavy command, then print the stage lines")
    ap.add_argument("--build", action="store_true", help="let playcheck build first")
    a = ap.parse_args(argv)
    folder, env, cmd = prepare_run()
    if a.build:
        cmd = game_test.command(True, scenario=SCENARIO)
    names = [k for k in env if k in (game_test.MASSING_ENV, game_test.PLOT_ENV, "VFX_CAPTURE_FOCUS", "RUST_LOG")]
    print("run folder:", folder)
    print("command:", " ".join(cmd))
    print("environment:", ", ".join(names))
    if not a.run:
        return 0
    code = subprocess.run(cmd, cwd=_REPO, env=env).returncode
    print_stages()
    return code


if __name__ == "__main__":
    sys.exit(main())
