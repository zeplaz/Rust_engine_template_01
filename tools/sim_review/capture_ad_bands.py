#!/usr/bin/env python3
"""AD-9: run 3-seed good + bad DamFlood AD placements and score against ad_bands_v1.

Does not invent bands — wraps playcheck + score_ad_bands. Prefer batching with
other parallel playtests (board §5.0b); this is the documented capture path.

    python tools/sim_review/capture_ad_bands.py
    python tools/sim_review/capture_ad_bands.py --no-build --placement good
    python tools/sim_review/capture_ad_bands.py --seeds 3 --dry-run
"""
from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

_REPO = Path(__file__).resolve().parents[2]
_PLAYCHECK = Path(__file__).resolve().parent / "playcheck.py"
_SCORE = Path(__file__).resolve().parent / "score_ad_bands.py"
_OUT = _REPO / "debug_runs" / "sim_review"

SCENARIOS = {
    "good": "assets/scenarios/tests/dam_flood_ad_good.scenario.ron",
    "bad": "assets/scenarios/tests/dam_flood_ad_bad.scenario.ron",
}


def _run(cmd: list[str], dry: bool) -> int:
    print("+", " ".join(cmd))
    if dry:
        return 0
    return subprocess.call(cmd, cwd=_REPO)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--seeds", type=int, default=3, help="playcheck --seeds (prefer 3)")
    ap.add_argument(
        "--placement",
        choices=("good", "bad", "both"),
        default="both",
        help="which placement(s) to capture",
    )
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--dry-run", action="store_true", help="print commands only")
    ap.add_argument("--frame", type=int, default=600)
    ap.add_argument("--ticks", type=int, default=800)
    ap.add_argument("--min-secs", type=int, default=60)
    a = ap.parse_args()

    placements = ("good", "bad") if a.placement == "both" else (a.placement,)
    rc = 0
    for place in placements:
        scenario = SCENARIOS[place]
        cmd = [
            sys.executable,
            str(_PLAYCHECK),
            "--scene",
            "dam",
            "--scenario",
            scenario,
            "--seeds",
            str(max(1, a.seeds)),
            "--frame",
            str(a.frame),
            "--ticks",
            str(a.ticks),
            "--min-secs",
            str(a.min_secs),
            "--view",
            "voxel",
        ]
        if a.no_build:
            cmd.append("--no-build")
        code = _run(cmd, a.dry_run)
        if code != 0:
            rc = code
            print(f"playcheck {place} exited {code}", file=sys.stderr)
            continue
        # playcheck already invokes score_ad_bands when scenario matches; re-score
        # the kept multi dumps so operators can re-run this step alone.
        score_cmd = [
            sys.executable,
            str(_SCORE),
            "--placement",
            place,
            "--multi",
            str(_OUT),
        ]
        code = _run(score_cmd, a.dry_run)
        if code != 0:
            rc = code
    return rc


if __name__ == "__main__":
    sys.exit(main())
