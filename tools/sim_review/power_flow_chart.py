"""Chart the `power_flow` dump section: line MW, islands, plants by source type, load service.

One row per input (a stage / run). Left: map in metres — line width = MW carried, line colour =
island (grey = dead island, no plant), plants = filled markers coloured by source type and sized
by available MW, loads = squares coloured by served share (green 100 % .. red 0 %), struck
transformer/substation nodes = red X. Right: per island, stacked available MW by source type
with demand (black tick) and served MW (hatched). A second figure compares stages: available vs
dispatched MW by source type, and served vs demand.

    python tools/sim_review/power_flow_chart.py debug_runs/sim_review/power_grid/grid_*.json \
        -o debug_runs/sim_review/power_grid/flows.png

Accepts files with `power_flow` (+ optional `power`) at the top level or under `sections`, or a
full `sim_run_dump.json`.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from matplotlib.lines import Line2D  # noqa: E402
from chart_out import charts_dir, savefig  # noqa: E402  (charts/<domain>/, kept in git)

SOURCE_COLOURS = {
    "Coal": "#4a5568", "Hydro": "#2b6cb0", "Solar": "#d69e2e", "Nuclear": "#805ad5",
    "Gas": "#dd6b20", "Wind": "#38b2ac", "Oil": "#742a2a", "Geothermal": "#c05621",
    "Biomass": "#2f855a",
}
VOLTAGE_COLOURS = {"Low": "#38a169", "Medium": "#d69e2e", "High": "#6b46c1"}
ISLAND_COLOURS = ["#3182ce", "#d53f8c", "#38a169", "#d69e2e", "#805ad5", "#e53e3e", "#319795", "#975a16"]
DEAD = "#cbd5e0"


def section(data: dict, key: str):
    for probe in (data, data.get("sections", {})):
        if isinstance(probe, dict) and isinstance(probe.get(key), dict):
            return probe[key]
    return None


def served_colour(ratio: float) -> tuple:
    r = max(0.0, min(1.0, ratio))
    return (0.85 * (1 - r) + 0.15 * r, 0.25 * (1 - r) + 0.6 * r, 0.25 * (1 - r) + 0.3 * r)


def island_colour(flow: dict, island) -> str:
    live = {i["id"] for i in flow.get("islands", []) if i.get("plants", 0) > 0}
    if island is None or island not in live:
        return DEAD
    order = sorted(live)
    return ISLAND_COLOURS[order.index(island) % len(ISLAND_COLOURS)]


def _voltage(link: list) -> str:
    return link[6] if len(link) > 6 and isinstance(link[6], str) else ""


def _rating(link: list) -> float:
    if len(link) > 7 and isinstance(link[7], (int, float)) and link[7] > 0:
        return float(link[7])
    return 1.0


def _node_kind(key: str) -> str:
    if key.startswith("plant_") or key.startswith("pwr_plant"):
        return "plant"
    if key.startswith("sub_"):
        return "sub"
    if key.startswith("xfmr_"):
        return "xfmr"
    return ""


def draw_map(ax, flow: dict, power: dict | None, title: str) -> None:
    links = flow.get("links_ax_az_bx_bz_mw_island_v_rating") or flow.get("links_ax_az_bx_bz_mw_island_v", [])
    xs: list[float] = []
    zs: list[float] = []
    for link in links:
        ax_, az, bx, bz, mw = link[0], link[1], link[2], link[3], link[4]
        xs += [ax_, bx]
        zs += [az, bz]
        rating = _rating(link)
        load = max(0.0, float(mw)) / rating
        col = VOLTAGE_COLOURS.get(_voltage(link), DEAD)
        ax.plot([ax_, bx], [az, bz], color=col, lw=0.7 + 6.0 * min(load, 1.5),
                alpha=0.95 if mw > 0 else 0.45, solid_capstyle="round", zorder=2)
        if load >= 0.5:
            ax.annotate(f"{load:.0%}", ((ax_ + bx) / 2, (az + bz) / 2), fontsize=6, color="#1a202c",
                        ha="center", va="bottom", zorder=6)
    for ld in flow.get("loads", []):
        ratio = ld["served_mw"] / ld["demand_mw"] if ld["demand_mw"] > 0 else 0.0
        ax.plot(ld["x"], ld["z"], "s", ms=11, color=served_colour(ratio), mec="black", mew=0.6, zorder=4)
        ax.annotate(f"{ld['demand_mw']:.0f}", (ld["x"], ld["z"]), fontsize=6, ha="center",
                    va="center", color="white", zorder=5)
    max_p = max([p["available_mw"] for p in flow.get("plants", [])] + [1.0])
    for p in flow.get("plants", []):
        col = SOURCE_COLOURS.get(p["type"], "#718096")
        ax.plot(p["x"], p["z"], "o", ms=7 + 14 * (p["available_mw"] / max_p) ** 0.5, color=col,
                mec="black", mew=0.6, zorder=5)
        ax.annotate(p["type"], (p["x"], p["z"]), xytext=(0, 11), textcoords="offset points",
                    fontsize=6, ha="center", zorder=6)
        xs.append(p["x"])
        zs.append(p["z"])
    for ld in flow.get("loads", []):
        xs.append(ld["x"])
        zs.append(ld["z"])
    for node in flow.get("nodes_key_x_z_island") or []:
        key, x, z = str(node[0]), node[1], node[2]
        xs.append(x)
        zs.append(z)
        kind = _node_kind(key)
        if kind == "sub":
            ax.plot(x, z, "s", ms=8, color="#2b6cb0", mec="black", mew=0.5, zorder=6)
        elif kind == "xfmr":
            ax.plot(x, z, "D", ms=7, color="#805ad5", mec="black", mew=0.5, zorder=6)
        elif kind == "plant":
            ax.plot(x, z, "o", ms=9, mfc="none", mec="#1a202c", mew=1.3, zorder=6)
    if power:
        nodes = power.get("nodes_key_x_z_powered_out", [])
        for key, x, z, _powered, out in nodes:
            xs.append(x)
            zs.append(z)
            if out:
                ax.plot(x, z, "x", ms=13, mew=2.5, color="#c53030", zorder=7)
        for b in power.get("buildings") or []:
            xs.append(b.get("x", 0.0))
            zs.append(b.get("z", 0.0))
    ax.set_aspect("equal")
    ax.set_xlabel("x (m)")
    ax.set_ylabel("z (m)")
    if xs:
        x0, x1 = min(xs), max(xs)
        z0, z1 = min(zs), max(zs)
        if x1 - x0 < 800:
            mid = (x0 + x1) / 2
            x0, x1 = mid - 400, mid + 400
        if z1 - z0 < 800:
            mid = (z0 + z1) / 2
            z0, z1 = mid - 400, mid + 400
        ax.set_xlim(x0 - 200, x1 + 200)
        ax.set_ylim(z0 - 200, z1 + 200)
    else:
        ax.set_xlim(-400, 400)
        ax.set_ylim(-400, 400)
        ax.text(0.5, 0.5, "no committed lines", transform=ax.transAxes, ha="center", va="center", fontsize=11)
    live = sum(1 for i in flow.get("islands", []) if i.get("plants", 0) > 0)
    headline = "no committed lines" if not links else (
        f"served {flow.get('served_mw', 0):.0f} / {flow.get('demand_mw', 0):.0f} MW, "
        f"{live} live island(s), {flow.get('island_count', 0)} total, "
        f"{flow.get('tripped', 0)} tripped"
    )
    ax.set_title(f"{title}: {headline}", fontsize=9)
    ax.grid(True, lw=0.3, alpha=0.4)


def draw_islands(ax, flow: dict) -> None:
    islands = [i for i in flow.get("islands", []) if i.get("plants", 0) or i.get("loads", 0)]
    islands.sort(key=lambda i: (-(sum(i["supply_mw"].values()) + i["demand_mw"]), i["id"]))
    for x, isl in enumerate(islands):
        bottom = 0.0
        for kind, mw in sorted(isl["supply_mw"].items()):
            ax.bar(x, mw, bottom=bottom, color=SOURCE_COLOURS.get(kind, "#718096"), width=0.6)
            bottom += mw
        ax.bar(x + 0.32, isl["served_mw"], width=0.22, color="none", edgecolor="#2f855a", hatch="///")
        ax.plot([x - 0.35, x + 0.45], [isl["demand_mw"]] * 2, color="black", lw=2)
    ax.set_xticks(range(len(islands)))
    ax.set_xticklabels([f"#{i['id']}\n{'live' if i['plants'] else 'dead'}" for i in islands], fontsize=7)
    ax.set_ylabel("MW")
    ax.set_title("islands: available by source | hatched = served | bar = demand", fontsize=8)
    ax.grid(True, axis="y", lw=0.3, alpha=0.5)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+", type=Path)
    ap.add_argument("--labels", nargs="*")
    ap.add_argument("-o", "--out", type=Path, default=charts_dir("power") / "grid_flows.png")
    a = ap.parse_args()
    runs = []
    for i, f in enumerate(a.files):
        data = json.loads(f.read_text(encoding="utf-8"))
        flow = section(data, "power_flow")
        if not flow or not flow.get("present", True):
            raise SystemExit(f"{f}: no power_flow section")
        label = (a.labels[i] if a.labels and i < len(a.labels) else data.get("stage") or f.stem)
        runs.append((label, flow, section(data, "power")))

    fig, axes = plt.subplots(len(runs), 2, figsize=(16, 4.6 * len(runs)),
                             gridspec_kw={"width_ratios": [3.2, 1]}, squeeze=False)
    for row, (label, flow, power) in zip(axes, runs):
        draw_map(row[0], flow, power, label)
        draw_islands(row[1], flow)
    handles = [Line2D([], [], color=c, lw=2, label=f"{k} voltage") for k, c in VOLTAGE_COLOURS.items()]
    handles += [Line2D([], [], marker="s", ls="", color="#2b6cb0", mec="black", label="substation"),
                Line2D([], [], marker="D", ls="", color="#805ad5", mec="black", label="transformer")]
    handles += [Line2D([], [], marker="o", ls="", color=c, mec="black", label=k)
               for k, c in SOURCE_COLOURS.items()
               if any(p["type"] == k for _, fl, _ in runs for p in fl.get("plants", []))]
    handles += [Line2D([], [], marker="x", ls="", color="#c53030", mew=2, label="struck node"),
                Line2D([], [], marker="s", ls="", color=served_colour(1), mec="black", label="load served"),
                Line2D([], [], marker="s", ls="", color=served_colour(0), mec="black", label="load dark")]
    fig.legend(handles=handles, loc="upper center", ncol=len(handles), fontsize=8, frameon=False)
    fig.tight_layout(rect=(0, 0, 1, 0.97))
    a.out.parent.mkdir(parents=True, exist_ok=True)
    savefig(fig, a.out, close=False, dpi=120)
    print(f"wrote {a.out}")

    kinds = sorted({k for _, fl, _ in runs for k in fl.get("supply_by_type_mw", {})})
    fig2, (b1, b2) = plt.subplots(1, 2, figsize=(14, 4.5))
    width = 0.8 / max(1, len(runs))
    for j, (label, flow, _) in enumerate(runs):
        xs = [i + j * width for i in range(len(kinds))]
        avail = [flow.get("supply_by_type_mw", {}).get(k, 0.0) for k in kinds]
        disp = [flow.get("dispatched_by_type_mw", {}).get(k, 0.0) for k in kinds]
        b1.bar(xs, avail, width=width * 0.9, color="none", edgecolor=ISLAND_COLOURS[j % 8], lw=1.2)
        b1.bar(xs, disp, width=width * 0.9, color=ISLAND_COLOURS[j % 8], alpha=0.75, label=label)
        b2.bar(j, flow.get("demand_mw", 0), color="#e2e8f0", edgecolor="black")
        b2.bar(j, flow.get("served_mw", 0), color=ISLAND_COLOURS[j % 8])
    b1.set_xticks([i + 0.4 - width / 2 for i in range(len(kinds))])
    b1.set_xticklabels(kinds)
    b1.set_ylabel("MW")
    b1.set_title("by source type: outline = available, filled = dispatched (to served load)", fontsize=9)
    b1.legend(fontsize=8)
    b2.set_xticks(range(len(runs)))
    b2.set_xticklabels([r[0] for r in runs], fontsize=8, rotation=10)
    b2.set_ylabel("MW")
    b2.set_title("served (filled) vs demand (grey)", fontsize=9)
    for ax in (b1, b2):
        ax.grid(True, axis="y", lw=0.3, alpha=0.5)
    fig2.tight_layout()
    out2 = a.out.with_name(a.out.stem + "_by_source.png")
    savefig(fig2, out2, close=False, dpi=120)
    print(f"wrote {out2}")
    for label, flow, _ in runs:
        live = [i for i in flow.get("islands", []) if i.get("plants")]
        print(f"  {label}: served {flow.get('served_mw', 0):.0f}/{flow.get('demand_mw', 0):.0f} MW, "
              f"islands {flow.get('island_count')} (live {len(live)}), "
              f"dispatched {json.dumps({k: round(v) for k, v in flow.get('dispatched_by_type_mw', {}).items()})}")


if __name__ == "__main__":
    main()
