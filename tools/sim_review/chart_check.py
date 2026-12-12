"""Review-round step 1: list layout verdicts of charts already written (from their sidecar JSON).

Every chart saved through `chart_out.savefig` / `save` writes `<name>.json` next to `<name>.png`
with `layout.ok` and `layout.issues` (text on text, legend / panel text over points, axes on axes,
text cut off). This prints them, newest run folder first, so a review starts with "does anything
overlap?" before "does the chart answer the question?".

    python tools/sim_review/chart_check.py                       # newest run folder per domain
    python tools/sim_review/chart_check.py charts/power          # every run folder under a path
    python tools/sim_review/chart_check.py charts/power/2026-12-11_1430_dam_77 --json

Exit code 1 when any chart listed has layout issues (or no sidecar: saved before the check existed).
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from chart_out import CHARTS, REPO


def newest_runs() -> list[Path]:
    out = []
    for dom in sorted(p for p in CHARTS.iterdir() if p.is_dir()):
        runs = sorted((p for p in dom.iterdir() if p.is_dir() and (p / "run.json").exists()), reverse=True)
        if runs:
            out.append(runs[0])
    return out


def verdicts(folder: Path) -> list[dict]:
    rows = []
    for png in sorted(folder.rglob("*.png")):
        side = png.with_suffix(".json")
        try:
            lay = json.loads(side.read_text(encoding="utf-8")).get("layout") or {}
        except (OSError, ValueError):
            lay = None
        rows.append({
            "chart": str(png.relative_to(REPO)).replace("\\", "/"),
            "ok": bool(lay and lay.get("ok")),
            "issues": (lay or {}).get("issues", ["no sidecar: re-render through chart_out.savefig"]),
        })
    return rows


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("paths", nargs="*", type=Path)
    ap.add_argument("--json", action="store_true", help="one JSON object per chart")
    a = ap.parse_args()
    folders = [p.resolve() for p in a.paths] or newest_runs()
    rows = [r for f in folders for r in verdicts(f)]
    bad = [r for r in rows if not r["ok"]]
    for r in rows:
        if a.json:
            print(json.dumps(r, ensure_ascii=False))
            continue
        print(("ok    " if r["ok"] else "FIX   ") + r["chart"])
        for msg in r["issues"][:10]:
            print("        " + msg)
        if len(r["issues"]) > 10:
            print(f"        ... {len(r['issues']) - 10} more")
    if not a.json:
        print(f"\n{len(rows) - len(bad)}/{len(rows)} charts clean")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
