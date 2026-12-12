"""Chart the `power` section of a sim dump: line nodes, edges and power-attached buildings.

Buildings are drawn as their footprint box (1 m cells), blue when `UtilityConnection.connected`,
orange when not; a dot at the site centre. Graph nodes: filled when powered (reachable from a
plant), hollow when not; squares for plant/sub/xfmr role nodes. Edges are the power lines.

    python tools/sim_review/power_graph_chart.py debug_runs/sim_run_dump.json -o out.png
    python tools/sim_review/power_graph_chart.py before.json after.json --labels before after -o cmp.png

Accepts a full dump (reads `sections.power` / `power`) or a bare power section JSON.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from matplotlib.patches import Rectangle  # noqa: E402
from chart_out import charts_dir, savefig  # noqa: E402  (charts/<domain>/, kept in git)

CONNECTED = "#2b6cb0"
UNCONNECTED = "#dd6b20"
POWERED = "#2f855a"
UNPOWERED = "#a0aec0"
EDGE = {"High": "#553c9a", "Medium": "#4a5568", "Low": "#718096"}
ROLE_PREFIXES = ("plant", "sub", "xfmr")


def load_power(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8"))
    for probe in (data, data.get("sections", {})):
        if isinstance(probe, dict) and isinstance(probe.get("power"), dict):
            return probe["power"]
    if "buildings" in data and ("nodes_key_x_z_powered_out" in data or "nodes_key_x_z_powered" in data):
        return data
    raise SystemExit(f"{path}: no power section (run with RUST_ENGINE_SIM_DUMP=1 on a build with dump_power)")


def draw(ax, power: dict, title: str, focus: bool) -> None:
    xs, zs = [], []
    for ax_, az, bx, bz, v in power.get("edges_ax_az_bx_bz_v", []):
        ax.plot([ax_, bx], [az, bz], color=EDGE.get(v, "#4a5568"), lw=1.4, zorder=2)
        xs += [ax_, bx]
        zs += [az, bz]
    for b in power.get("buildings", []):
        x0, z0, x1, z1 = b["box_m"]
        col = CONNECTED if b["connected"] else UNCONNECTED
        ax.add_patch(Rectangle((x0, z0), x1 - x0, z1 - z0, fill=True, alpha=0.18, color=col, zorder=1))
        ax.add_patch(Rectangle((x0, z0), x1 - x0, z1 - z0, fill=False, lw=1.2, edgecolor=col, zorder=3))
        ax.plot(b["x"], b["z"], "o", ms=3, color=col, zorder=4)
        if b.get("attach_nodes", 0) and focus:
            ax.annotate(str(b["attach_nodes"]), (x1, z1), fontsize=6, color=col)
        xs += [x0, x1]
        zs += [z0, z1]
    nodes = power.get("nodes_key_x_z_powered_out") or power.get("nodes_key_x_z_powered", [])
    for key, x, z, powered, *rest in nodes:
        role = key.split("_", 1)[0] in ROLE_PREFIXES
        col = POWERED if powered else UNPOWERED
        ax.plot(x, z, "s" if role else "o", ms=6 if role else 4,
                mfc=col if powered else "white", mec=col, mew=1.2, zorder=5)
        xs.append(x)
        zs.append(z)
    if xs:
        pad = 4.0
        ax.set_xlim(min(xs) - pad, max(xs) + pad)
        ax.set_ylim(min(zs) - pad, max(zs) + pad)
    ax.set_aspect("equal")
    ax.set_xlabel("x (m)")
    ax.set_ylabel("z (m)")
    nb = power.get("building_count", 0)
    ax.set_title(
        f"{title}\nbuildings {nb}: connected {power.get('buildings_connected', 0)}, "
        f"on a node {power.get('buildings_attached', 0)} | nodes {power.get('node_count', 0)} "
        f"(powered {power.get('powered_node_count', 0)}), lines {power.get('edge_count', 0)}",
        fontsize=9,
    )
    ax.grid(True, lw=0.3, alpha=0.5)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dumps", nargs="+", type=Path)
    ap.add_argument("--labels", nargs="*")
    ap.add_argument("--title", default="power graph")
    ap.add_argument("-o", "--out", type=Path, default=charts_dir("power") / "power_graph.png")
    a = ap.parse_args()
    labels = a.labels or [p.stem for p in a.dumps]
    powers = [load_power(p) for p in a.dumps]
    focus = all(p.get("building_count", 0) <= 60 for p in powers)
    fig, axes = plt.subplots(1, len(powers), figsize=(7 * len(powers), 6.5), squeeze=False)
    for ax, power, label in zip(axes[0], powers, labels):
        draw(ax, power, label, focus)
    fig.suptitle(a.title + "  (blue box = building connected, orange = not; filled node = powered)", fontsize=10)
    fig.tight_layout()
    a.out.parent.mkdir(parents=True, exist_ok=True)
    savefig(fig, a.out, close=False, dpi=130)
    print(f"wrote {a.out}")
    for label, p in zip(labels, powers):
        print(f"  {label}: buildings={p.get('building_count')} connected={p.get('buildings_connected')} "
              f"attached={p.get('buildings_attached')} nodes={p.get('node_count')} "
              f"powered={p.get('powered_node_count')} lines={p.get('edge_count')}")


if __name__ == "__main__":
    main()
