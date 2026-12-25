"""Run-level chart kinds (PLAN-REVIEW-CHARTS-v1 backlog): overview timeline, transport network, economy + AI.

Called by `charts_all.py` (domains `overview`, `network`, `economy`); each function takes the dump and a
label and returns the saved paths. Usable alone:

    python tools/sim_review/chart_run.py [dump] [--label L]
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from matplotlib.collections import LineCollection  # noqa: E402
from matplotlib.lines import Line2D  # noqa: E402

from chart_out import REPO, save  # noqa: E402

FRAME_BUDGET_MS = 1000.0 / 30.0


def chart_overview(d: dict, label: str) -> list[Path]:
    """`history` rows over sim ticks: growth (sites, produced, deliveries), battle, fire, frame time."""
    rows = d.get("history") or []
    if len(rows) < 2:
        raise LookupError("no history rows")
    t = [r.get("tick", i) for i, r in enumerate(rows)]

    def col(k):
        return [r.get(k, 0) or 0 for r in rows]

    fig, ax = plt.subplots(4, 1, figsize=(12, 10), sharex=True)
    ax[0].plot(t, col("sites_operational"), label="sites operational")
    ax0b = ax[0].twinx()
    ax0b.plot(t, col("deliveries"), color="tab:orange", label="deliveries (cum.)")
    ax[0].set_title("Deployment and growth")
    ax[0].legend(loc="upper left", fontsize=8)
    ax0b.legend(loc="lower right", fontsize=8)
    ax[1].plot(t, col("produced"), color="tab:green", label="produced units (cum.)")
    ax[1].set_title("Economy output")
    ax[1].legend(fontsize=8)
    ax[2].plot(t, col("engaged"), color="tab:red", label="engaged formations")
    ax[2].plot(t, col("burning"), color="darkorange", label="burning cells")
    ax[2].plot(t, col("burnt"), color="gray", label="burnt cells")
    ax[2].plot(t, col("regrowth"), color="olive", label="regrowth")
    ax[2].set_title("Battle and fire")
    ax[2].legend(fontsize=8, ncol=4)
    ax[3].plot(t, col("frame_ms"), label="frame ms")
    ax[3].axhline(FRAME_BUDGET_MS, color="crimson", ls="--", lw=1, label="30 fps")
    ax[3].set_yscale("log")
    ax[3].set_xlabel("sim tick")
    ax[3].legend(fontsize=8)
    fig.suptitle(f"Run overview ({len(rows)} samples, tick {t[0]}–{t[-1]})")
    fig.tight_layout()
    return [save(fig, "overview", "run_overview.png", label)]


def chart_network(d: dict, label: str) -> list[Path]:
    """Road graph edges coloured by v/c, works lines, bridges, corridor link intents (connected / open / failed)."""
    rg = d.get("road_graph") or {}
    edges = rg.get("edge_rows") or []
    links = (d.get("corridor_links") or {}).get("rows") or []
    if not edges and not links:
        raise LookupError("no road_graph.edge_rows / corridor_links.rows")
    vc = {b.get("edge"): b.get("vc", 0) for b in (d.get("road_flow") or {}).get("busiest") or []}
    fig, (a1, a2) = plt.subplots(1, 2, figsize=(15, 7), gridspec_kw={"width_ratios": [1.6, 1]})

    segs, cols, widths = [], [], []
    cmap = plt.get_cmap("plasma")
    vmax = max([1.0, *vc.values()])
    for e in edges:
        (x0, y0), (x1, y1) = e.get("tail", [0, 0]), e.get("head", [0, 0])
        segs.append([(x0, y0), (x1, y1)])
        if e.get("closed"):
            cols.append("red")
            widths.append(2.5)
        elif e.get("id") in vc:
            cols.append(cmap(min(vc[e["id"]] / vmax, 1.0)))
            widths.append(3.0)
        else:
            cols.append("0.6" if e.get("profile", "").startswith("road") else "saddlebrown")
            widths.append(1.2)
    if segs:
        a1.add_collection(LineCollection(segs, colors=cols, linewidths=widths))
    for ln in rg.get("line_rows") or []:
        nodes = ln.get("nodes") or []
        if len(nodes) > 1 and ln.get("works_open"):
            xs, ys = zip(*nodes)
            a1.plot(xs, ys, ls=":", lw=1, color="teal", alpha=0.7)
    for b in rg.get("bridges") or []:
        (x0, y0), (x1, y1) = b["a"], b["b"]
        bad = b.get("fallen") or b.get("overtopped")
        a1.plot([x0, x1], [y0, y1], lw=4, color="red" if bad else "royalblue", alpha=0.6)
    phase_col = {"connected": "green", "failed": "red"}
    for r in links:
        (x0, y0), (x1, y1) = r.get("from", [0, 0]), r.get("to", [0, 0])
        c = phase_col.get(r.get("phase"), "orange")
        a1.annotate("", (x1, y1), (x0, y0), arrowprops=dict(arrowstyle="->", color=c, lw=0.8, alpha=0.8))
        for g in r.get("gaps") or []:
            if isinstance(g, (list, tuple)) and len(g) >= 2:
                a1.plot(g[0], g[1], "x", color="red", ms=5)
    a1.autoscale()
    a1.set_aspect("equal")
    a1.invert_yaxis()
    a1.set_xlabel("tile x (16 m)")
    a1.set_ylabel("tile z (16 m)")
    a1.legend(handles=[Line2D([], [], color=c, lw=w, ls=s, label=n) for c, w, s, n in (
        ("0.6", 1.2, "-", "road"), ("saddlebrown", 1.2, "-", "other line"), ("red", 2.5, "-", "closed edge"),
        ("teal", 1, ":", "works open"), ("royalblue", 4, "-", "bridge standing"), ("red", 4, "-", "bridge down / under water"),
        ("green", 1, "-", "link connected"), ("orange", 1, "-", "link open"), ("red", 1, "-", "link failed"))],
        loc="upper center", bbox_to_anchor=(0.5, -0.09), ncol=5, fontsize=8)
    a1.set_title(f"Which links carry traffic? {len(edges)} edges, {len(links)} link intents "
                 f"(colour scale: v/c of the busiest edges at dump time)", fontsize=9)
    if vc:
        sm = plt.cm.ScalarMappable(cmap=cmap, norm=plt.Normalize(0, vmax))
        fig.colorbar(sm, ax=a1, fraction=0.03, label="v/c at dump time")

    phases = {}
    for r in links:
        phases[r.get("phase", "?")] = phases.get(r.get("phase", "?"), 0) + 1
    rf = d.get("road_flow") or {}
    rail = d.get("rail") or {}
    bars = {
        **{f"links {k}": v for k, v in sorted(phases.items())},
        "edges with traffic": rf.get("edges_with_traffic", 0),
        "junction edges": rf.get("junction_edges", 0),
        "closed edges": int(rg.get("closed_edges", 0) or 0),
        "works lines open": int(rg.get("lines_works_open", 0) or 0),
        "trains": rail.get("trains", 0),
        "hauls by rail": rail.get("hauls_by_rail", 0),
        "reverted to road": rail.get("reverted_to_road", 0),
    }
    a2.barh(list(bars), list(bars.values()), color="slategray")
    peak, mul = rf.get("peak_vc"), rf.get("peak_time_mul")
    a2.set_title("run peak v/c " + ("no data" if peak is None else f"{float(peak):.2f}")
                 + ", peak travel time " + ("no data" if mul is None else f"x{float(mul):.2f}"), fontsize=9)
    for y, v in enumerate(bars.values()):
        a2.text(v, y, f" {v}", va="center", fontsize=8)
    a2.margins(x=0.1)
    a2.set_xlabel("count")
    a2.tick_params(axis="y", labelsize=8)
    fig.tight_layout()
    return [save(fig, "network", "network_map.png", label)]


def chart_economy(d: dict, label: str) -> list[Path]:
    """Produced by tag, plant states, storage fill, AI orders per faction."""
    eco, ai = d.get("economy") or {}, d.get("ai") or {}
    if not eco and not ai:
        raise LookupError("no economy / ai section")
    fig, ax = plt.subplots(1, 3, figsize=(16, 5))
    prod = eco.get("produced_by_tag") or {}
    if prod:
        k = sorted(prod, key=prod.get)
        ax[0].barh(k, [prod[x] for x in k], color="tab:green")
    ax[0].set_title(f"produced by tag (total {eco.get('produced_total', 0):.0f})", fontsize=9)
    states = {"operational": eco.get("plants_operational", 0), "idle": eco.get("plants_idle", 0),
              "starved": eco.get("plants_starved", 0)}
    ax[1].bar(list(states), list(states.values()), color=["tab:green", "0.6", "tab:red"])
    fill = eco.get("storage_fill")
    ax[1].set_title(f"plants ({eco.get('plants_total', 0)}), depot stock {eco.get('depot_stock_units', 0)}, "
                    f"storage fill {fill if fill is None else round(float(fill), 2)}", fontsize=9)
    fac = ai.get("factions") or {}
    kinds = ["orders_build", "orders_deployment", "orders_logistics"]
    names = sorted(fac)
    left = [0] * len(names)
    for kind in kinds:
        vals = [fac[n].get(kind, 0) for n in names]
        ax[2].barh([f"faction {n} ({fac[n].get('last_goal', '?')})" for n in names], vals, left=left,
                   label=kind.replace("orders_", ""))
        left = [a + b for a, b in zip(left, vals)]
    ax[2].legend(fontsize=8)
    ax[2].set_title(f"AI orders per faction: {ai.get('total_decisions', 0)} decisions, "
                    f"{ai.get('goal_switches', 0)} goal switches", fontsize=9)
    fig.tight_layout()
    return [save(fig, "economy", "economy_ai.png", label)]


KINDS = {
    "overview": (["history"], chart_overview),
    "network": (["road_graph", "corridor_links"], chart_network),
    "economy": (["economy", "ai"], chart_economy),
}


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", nargs="?", type=Path, default=REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--label", default="latest")
    a = ap.parse_args()
    d = json.loads(a.dump.read_text(encoding="utf-8"))
    for name, (_, fn) in KINDS.items():
        try:
            print(name, [str(p) for p in fn(d, a.label)])
        except LookupError as e:
            print(name, "skipped:", e)


if __name__ == "__main__":
    main()
