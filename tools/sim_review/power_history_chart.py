"""Islanding and generation across the run, from `chain_history` rows.

The power-flow section is one snapshot. This chart is the situation: how many islands
were live, how much of demand was served, when protection tripped, and which plant
types were dispatched.

    python tools/sim_review/power_history_chart.py debug_runs/sim_run_dump.json --label visual_1234
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402

from chart_out import charts_dir, savefig  # noqa: E402
from power_flow_chart import SOURCE_COLOURS  # noqa: E402


def _rows(data: dict) -> list[dict]:
    block = data.get("chain_history") or data.get("sections", {}).get("chain_history") or {}
    rows = block.get("rows") if isinstance(block, dict) else None
    return [r for r in (rows or []) if isinstance(r, dict) and "tick" in r]


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", type=Path)
    ap.add_argument("--label", default="")
    ap.add_argument("-o", "--out", type=Path, default=None)
    a = ap.parse_args()
    data = json.loads(a.dump.read_text(encoding="utf-8"))
    rows = _rows(data)
    if not rows:
        raise SystemExit(f"{a.dump}: no chain_history rows")
    label = a.label or a.dump.stem
    out = a.out or (charts_dir("power", label) / "power_history.png")

    ticks = [r["tick"] / 60.0 for r in rows]
    def series(key: str) -> list[float]:
        return [float(r.get(key) or 0.0) for r in rows]

    kinds: list[str] = []
    for r in rows:
        for k in (r.get("dispatched_by_type_mw") or {}):
            if k not in kinds:
                kinds.append(k)

    fig, axes = plt.subplots(2, 2, figsize=(14, 7), sharex=True)
    ax = axes[0][0]
    ax.plot(ticks, series("mw_demand"), color="#a0aec0", lw=1.4, label="demand")
    ax.fill_between(ticks, series("mw_served"), color="#2f855a", alpha=0.7, label="served")
    ax.plot(ticks, series("shed_mw"), color="#c53030", lw=1.0, label="shed")
    ax.set_ylabel("MW")
    if max(series("mw_demand") + series("mw_served") + series("shed_mw") + [0.0]) < 1.0:
        ax.set_ylim(0, 1)
    ax.set_title("generation: served against demand")
    ax.legend(fontsize=7, frameon=False)
    ax.grid(True, lw=0.3, alpha=0.4)

    ax = axes[0][1]
    ax.plot(ticks, series("islands"), color="#a0aec0", lw=1.2, label="islands")
    ax.plot(ticks, series("islands_live"), color="#2b6cb0", lw=1.6, label="live (have a plant)")
    ax.plot(ticks, series("loads_dark"), color="#c05621", lw=1.0, label="dark loads")
    ax.set_ylabel("count")
    ax.set_title("islanding")
    ax.legend(fontsize=7, frameon=False)
    ax.grid(True, lw=0.3, alpha=0.4)

    ax = axes[1][0]
    ax.plot(ticks, series("trips"), color="#742a2a", lw=1.4, label="trips (cumulative)")
    ax.plot(ticks, series("overloaded_links"), color="#dd6b20", lw=1.2, label="overloaded lines")
    ax.set_ylabel("count")
    ax.set_xlabel("sim minutes")
    ax.set_title("protection")
    ax.legend(fontsize=7, frameon=False)
    ax.grid(True, lw=0.3, alpha=0.4)

    ax = axes[1][1]
    if kinds:
        bottom = [0.0] * len(rows)
        for kind in kinds:
            vals = [float((r.get("dispatched_by_type_mw") or {}).get(kind) or 0.0) for r in rows]
            ax.fill_between(ticks, bottom, [b + v for b, v in zip(bottom, vals)],
                            color=SOURCE_COLOURS.get(kind, "#718096"), label=kind, alpha=0.9)
            bottom = [b + v for b, v in zip(bottom, vals)]
        ax.legend(fontsize=7, frameon=False, ncol=2)
    else:
        ax.plot(ticks, series("mw_dispatched"), color="#2d3748", lw=1.4, label="dispatched")
        ax.legend(fontsize=7, frameon=False)
    ax.set_ylabel("MW")
    ax.set_xlabel("sim minutes")
    if not kinds and max(series("mw_dispatched") + [0.0]) < 1.0:
        ax.set_ylim(0, 1)
    ax.set_title("dispatch by plant type")
    ax.grid(True, lw=0.3, alpha=0.4)

    fig.suptitle(f"power over time — {label}", fontsize=12)
    fig.tight_layout()
    out.parent.mkdir(parents=True, exist_ok=True)
    savefig(fig, out, close=False, dpi=120)
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
