"""Stage grid for the power town run: one network panel per MarkStage snap.

Reads `power_stages.stages[]` (each a compact `power_flow` value with `stage` / `tick`),
or a directory of per-stage JSON dumps. Writes `charts/power/power_town/stage_grid.png`
plus optional per-stage `p*_network.png`.

    python tools/sim_review/power_town_stages_chart.py debug_runs/sim_run_dump.json
    python tools/sim_review/power_town_stages_chart.py charts/power/power_town/stages/
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402

from chart_out import charts_dir  # noqa: E402
from power_flow_chart import section  # noqa: E402
from power_network_chart import draw  # noqa: E402


def _stages_from_dump(data: dict) -> list[dict]:
    block = section(data, "power_stages") or data.get("power_stages") or {}
    stages = block.get("stages") or []
    out = []
    for i, s in enumerate(stages):
        if not isinstance(s, dict) or not s.get("present", True):
            continue
        name = str(s.get("stage") or f"S{i}")
        out.append({"name": name, "tick": s.get("tick"), "flow": s})
    return out


def _stages_from_dir(path: Path) -> list[dict]:
    files = sorted(path.glob("*.json"))
    out = []
    for f in files:
        data = json.loads(f.read_text(encoding="utf-8"))
        flow = section(data, "power_flow") or data
        if not flow or not flow.get("present", True):
            continue
        out.append({"name": data.get("stage") or f.stem, "tick": data.get("tick"), "flow": flow})
    return out


def draw_stage_grid(stages: list[dict], out: Path, label: str) -> None:
    if not stages:
        raise SystemExit("no power stages to chart")
    n = len(stages)
    cols = min(2, n)
    rows = (n + cols - 1) // cols
    fig, axes = plt.subplots(rows, cols, figsize=(9.2 * cols, 5.6 * rows), squeeze=False)
    for i, st in enumerate(stages):
        ax = axes[i // cols][i % cols]
        flow = st["flow"]
        islands = flow.get("islands") or []
        live = sum(1 for isl in islands if isl.get("plants"))
        served = float(flow.get("served_mw") or 0)
        demand = float(flow.get("demand_mw") or 0)
        xfmrs = sum(1 for y in (flow.get("yards") or []) if y.get("kind") == "xfmr")
        tick = st.get("tick")
        ax.set_axis_off()
        ax.text(
            0.02, 0.92,
            f"{st['name']}" + (f"  @ tick {tick}" if tick is not None else ""),
            transform=ax.transAxes, fontsize=11, fontweight="bold", va="top",
        )
        ax.text(
            0.02, 0.72,
            f"{len(islands)} grid(s), {live} live\n"
            f"served {served:.0f} / {demand:.0f} MW\n"
            f"xfmr {xfmrs}   tripped {flow.get('tripped', 0)}",
            transform=ax.transAxes, fontsize=9, va="top", family="monospace",
        )
        # Tiny map-ish scatter of plants / loads for a glance (full network is per-stage file).
        plants = flow.get("plants") or []
        loads = flow.get("loads") or []
        if plants or loads:
            xs = [float(p["x"]) for p in plants] + [float(ld["x"]) for ld in loads]
            zs = [float(p["z"]) for p in plants] + [float(ld["z"]) for ld in loads]
            inset = ax.inset_axes([0.42, 0.08, 0.55, 0.78])
            # Small markers — dense east-terrace pads used to read as a blue brick.
            if plants:
                inset.scatter([float(p["x"]) for p in plants], [float(p["z"]) for p in plants],
                              c="#2f855a", s=16, marker="o", label="plant", zorder=3, alpha=0.95)
            if loads:
                colours = [
                    "#c53030" if float(ld.get("served_mw") or 0) <= 0 and float(ld.get("demand_mw") or 0) > 0
                    else "#2b6cb0"
                    for ld in loads
                ]
                inset.scatter([float(ld["x"]) for ld in loads], [float(ld["z"]) for ld in loads],
                              c=colours, s=9, marker="s", label="load", zorder=2, alpha=0.85)
            for y in flow.get("yards") or []:
                inset.scatter([float(y["x"])], [float(y["z"])],
                              c="#805ad5" if y.get("kind") == "xfmr" else "#2b6cb0",
                              s=14, marker="D" if y.get("kind") == "xfmr" else "s", zorder=3)
            inset.set_aspect("equal", adjustable="datalim")
            inset.tick_params(labelsize=6)
            inset.set_title("map glance", fontsize=7, loc="left")
            if xs and zs:
                pad = max((max(xs) - min(xs)), (max(zs) - min(zs)), 200.0) * 0.08
                inset.set_xlim(min(xs) - pad, max(xs) + pad)
                inset.set_ylim(min(zs) - pad, max(zs) + pad)
    for j in range(n, rows * cols):
        axes[j // cols][j % cols].set_axis_off()
    fig.suptitle(f"{label} — power town stages", fontsize=13, fontweight="bold")
    out.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(out, dpi=130, bbox_inches="tight")
    plt.close(fig)
    print(f"wrote {out}")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("source", type=Path, help="sim_run_dump.json or a directory of stage JSON files")
    ap.add_argument("--label", default="power_town")
    ap.add_argument("-o", "--out-dir", type=Path, default=None)
    ap.add_argument("--no-per-stage", action="store_true", help="skip individual power_network.png files")
    a = ap.parse_args()
    out_dir = a.out_dir or charts_dir("power", a.label)
    if a.source.is_dir():
        stages = _stages_from_dir(a.source)
    else:
        data = json.loads(a.source.read_text(encoding="utf-8"))
        stages = _stages_from_dump(data)
        if not stages:
            # Single end-of-run dump: still emit one panel from power_flow.
            flow = section(data, "power_flow")
            if flow and flow.get("present", True):
                stages = [{"name": data.get("stage") or "end", "tick": data.get("tick"), "flow": flow}]
    draw_stage_grid(stages, out_dir / "stage_grid.png", a.label)
    if a.no_per_stage:
        return
    for i, st in enumerate(stages):
        slug = "".join(c if c.isalnum() or c in "-_" else "_" for c in str(st["name"])).strip("_") or f"s{i}"
        draw(st["flow"], f"{a.label} · {st['name']}", out_dir / f"{slug}_network.png")


if __name__ == "__main__":
    main()
