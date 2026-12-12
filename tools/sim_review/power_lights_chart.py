"""Chart the `power_lights` section of a sim dump: every lamp the voxel view derives, by state.

Buildings: footprint box + a large dot at the roof lamp. Street lamps: small dots along roads;
entrance lamps: small diamonds. Colour = state: yellow powered, red unpowered, dark red short
(island short of supply), grey dark (no grid in reach). Power lines from the `power` section
are drawn underneath when present, so a dead lamp can be traced to the cut.

    python tools/sim_review/power_lights_chart.py debug_runs/sim_run_dump.json -o lights.png

Accepts a full dump (reads `power_lights` / `sections.power_lights`).
"""
from __future__ import annotations

import argparse
import json
from collections import Counter
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from matplotlib.lines import Line2D  # noqa: E402
from matplotlib.patches import Rectangle  # noqa: E402
from chart_out import charts_dir, savefig  # noqa: E402  (charts/<domain>/, kept in git)

STATE_COLOUR = {
    "powered": "#e3b505",
    "unpowered": "#d62728",
    "short": "#8b1a1a",
    "dark": "#555555",
}
LINE = "#7a8aa0"


def section(data: dict, key: str) -> dict | None:
    for probe in (data, data.get("sections", {})):
        if isinstance(probe, dict) and isinstance(probe.get(key), dict):
            return probe[key]
    return None


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("dump", type=Path)
    ap.add_argument("-o", "--out", type=Path, default=charts_dir("power") / "power_lights.png")
    ap.add_argument("--title", default=None)
    a = ap.parse_args()
    data = json.loads(a.dump.read_text(encoding="utf-8"))
    lights = section(data, "power_lights")
    if lights is None:
        raise SystemExit(f"{a.dump}: no power_lights section (RUST_ENGINE_SIM_DUMP=1 debug build)")
    power = section(data, "power") or {}

    fig, ax = plt.subplots(figsize=(12.5, 10), dpi=120)
    ax.set_facecolor("#f4f4f2")
    for ax_, az, bx, bz, _v in power.get("edges_ax_az_bx_bz_v", []):
        ax.plot([ax_, bx], [az, bz], color=LINE, lw=1.0, zorder=1)

    counts: Counter[str] = Counter()
    streets = lights.get("street_x_z_state_kind", [])
    for kind, marker, size in (("street", "o", 9), ("entrance", "D", 16)):
        for state, colour in STATE_COLOUR.items():
            pts = [(x, z) for x, z, s, k in streets if k == kind and s == state]
            if pts:
                counts[f"{kind} {state}"] += len(pts)
                xs, zs = zip(*pts)
                ax.scatter(xs, zs, s=size, marker=marker, c=colour, edgecolors="none", zorder=3)

    for x, z, state, box in lights.get("buildings_x_z_state_box_m", []):
        colour = STATE_COLOUR.get(state, "#000000")
        counts[f"building {state}"] += 1
        ax.add_patch(
            Rectangle((box[0], box[1]), box[2] - box[0], box[3] - box[1],
                      facecolor=colour, alpha=0.18, edgecolor=colour, lw=0.8, zorder=2)
        )
        ax.scatter([x], [z], s=60, c=colour, edgecolors="#222222", linewidths=0.6, zorder=4)

    ax.set_aspect("equal")
    ax.autoscale_view()
    ax.set_xlabel("world x (m)")
    ax.set_ylabel("world z (m)")
    s = lights.get("settings", {})
    ax.set_title(
        a.title
        or f"Power lights by state — street spacing {s.get('spacing_m', '?'):.0f} m, "
        f"roads {'on' if s.get('enabled') else 'off'}, entrances {'on' if s.get('at_entrances') else 'off'}",
        loc="left",
    )
    handles = [
        Line2D([], [], marker="o", ls="", color=STATE_COLOUR[st], markeredgecolor="#222222", markersize=8,
               label=f"{st}")
        for st in STATE_COLOUR
    ]
    handles += [
        Line2D([], [], marker="o", ls="", color="#999999", markersize=8, markeredgecolor="#222222", label="building lamp"),
        Line2D([], [], marker="o", ls="", color="#999999", markersize=3, label="street lamp"),
        Line2D([], [], marker="D", ls="", color="#999999", markersize=4, label="entrance lamp"),
        Line2D([], [], color=LINE, label="power line"),
    ]
    # Legend and counts sit in a column right of the map: never on top of lamps.
    ax.legend(handles=handles, loc="upper left", bbox_to_anchor=(1.02, 1.0), frameon=False, fontsize=8,
              borderaxespad=0.0)
    summary = "\n".join(f"{k}: {v}" for k, v in sorted(counts.items())) or "no lamps"
    ax.text(1.02, 0.0, summary, transform=ax.transAxes, fontsize=8, va="bottom", ha="left",
            family="monospace", color="#333333")
    savefig(fig, a.out, bbox_inches="tight", facts={"lamps": dict(sorted(counts.items())), "settings": s})
    print(f"wrote {a.out}  ({sum(counts.values())} lamps: {dict(counts)})")


if __name__ == "__main__":
    main()
