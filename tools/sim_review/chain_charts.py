"""Cross-domain chain charts (PLAN-REVIEW-CHARTS-v1, X2 and X3).

The chain is power -> production -> logistics on roads -> front supply -> combat. These charts read
several dump sections and join them on tick (chain_history rows) or on tiles (16 m).

  cascade  X2 strike cascade timeline. Lanes share one time axis: power served / islands, grid damage,
           plants, deliveries, roads, front supply. Strikes and repairs are vertical lines; a box gives
           "felt after" and "recovered after" per strike. Lanes with no data in the run say so.
               python tools/sim_review/chain_charts.py cascade <cascade_timeline.json | sim_run_dump.json> \
                   [--label NAME] [-o charts/chain/<label>/cascade.png]
           Bench input: RUST_ENGINE_POWER_GRID_OUT=<dir> cargo test --lib sample_grid_strike_cascade

  supply   X3 supply map. Roads by v/c, planned truck legs, depots and sites coloured by stock cover
           (minutes of on-hand stock at the current draw), power buildings by attachment, front lines,
           formations coloured by supply, front supply points by coverage. Right: stock cover per site,
           formation supply per side, busiest roads.
               python tools/sim_review/chain_charts.py supply <sim_run_dump.json> [--label NAME]

Charts save under charts/chain/<label>/ (chart_out).
"""
from __future__ import annotations

import argparse
import json
import re
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from matplotlib.lines import Line2D  # noqa: E402
from matplotlib.patches import Patch  # noqa: E402

from chart_out import charts_dir, save, savefig, spread_texts  # noqa: E402

TILE_M = 16.0
SIM_S_PER_TICK = 1.0
SLOT_COLOURS = ["#2b6cb0", "#c53030", "#2f855a", "#805ad5", "#d69e2e", "#319795"]
STRIKE = "#c53030"
REPAIR = "#2f855a"
NO_DATA = "#a0aec0"


def load(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def section(d: dict, key: str):
    for probe in (d, d.get("sections", {})):
        if isinstance(probe, dict) and key in probe and probe[key] is not None:
            return probe[key]
    return None


# ---------------------------------------------------------------- cascade (X2)

def series(rows: list[dict], key: str):
    pts = [(r["tick"], r[key]) for r in rows if key in r and r[key] is not None]
    return ([p[0] / 60.0 * SIM_S_PER_TICK for p in pts], [p[1] for p in pts]) if pts else ([], [])


def has(rows, *keys) -> bool:
    return any(k in r for r in rows for k in keys)


def detect_events(rows: list[dict]) -> list[dict]:
    """Strikes / repairs from the rows when the input carries no event list (game dumps)."""
    out, prev_ko, prev_debris = [], 0.0, 0.0
    for r in rows:
        ko = r.get("nodes_knocked_out")
        if ko is not None:
            if ko > prev_ko:
                out.append({"tick": r["tick"], "kind": "strike", "label": f"+{ko - prev_ko:.0f} yard(s) out"})
            elif ko < prev_ko:
                out.append({"tick": r["tick"], "kind": "repair", "label": f"{prev_ko - ko:.0f} yard(s) back"})
            prev_ko = ko
        db = r.get("debris_blocked_tiles")
        if db is not None:
            if db > prev_debris + 0.5:
                out.append({"tick": r["tick"], "kind": "strike", "label": f"+{db - prev_debris:.0f} tiles blocked"})
            prev_debris = db
    return out


def felt_and_recovered(rows: list[dict], events: list[dict]) -> list[str]:
    """Per strike: ticks until served MW / plants / deliveries / front supply react, and until served
    MW is back to 95 % of its pre-strike level."""
    lines = []
    strikes = [e for e in events if e["kind"] == "strike"]
    for i, ev in enumerate(strikes):
        t0 = ev["tick"]
        t_next = strikes[i + 1]["tick"] if i + 1 < len(strikes) else 10**12
        before = [r for r in rows if r["tick"] < t0]
        after = [r for r in rows if t0 <= r["tick"]]
        if not before or not after:
            continue
        ref = before[-1]
        parts = []

        def first(pred):
            hit = next((r for r in after if r["tick"] < t_next and pred(r)), None)
            return None if hit is None else hit["tick"] - t0

        for key, name, drop in (("mw_served", "power", True), ("plants_operational", "plants", True),
                                ("front_mean_supply", "front supply", True), ("demands_starving", "starving demands", False)):
            if key not in ref:
                continue
            base = ref[key]
            if drop:
                dt = first(lambda r, k=key, b=base: k in r and r[k] < b * 0.97 - 1e-9)
            else:
                dt = first(lambda r, k=key, b=base: k in r and r[k] > b)
            parts.append(f"{name} {'—' if dt is None else f'+{dt} s'}")
        if "mw_served" in ref and ref["mw_served"] > 0:
            rec = next((r for r in after if r["tick"] > t0 and r.get("mw_served", 0) >= 0.95 * ref["mw_served"]
                        and any(rr.get("mw_served", ref["mw_served"]) < 0.95 * ref["mw_served"]
                                for rr in after if t0 <= rr["tick"] < r["tick"])), None)
            parts.append("power back " + ("not in run" if rec is None else f"+{rec['tick'] - t0} s"))
        lines.append(f"t={t0} s  {ev['label']}:  felt  " + ", ".join(parts))
    return lines


def lane_no_data(ax, why: str) -> None:
    ax.text(0.5, 0.5, f"no data in this run — {why}", transform=ax.transAxes, ha="center", va="center",
            color=NO_DATA, fontsize=9, style="italic")
    ax.set_yticks([])


def chart_cascade(path: Path, label: str, out: Path | None) -> Path:
    d = load(path)
    hist = section(d, "chain_history") or {}
    rows = hist.get("rows", [])
    if not rows:
        raise SystemExit(f"{path}: no chain_history rows")
    events = d.get("events") or detect_events(rows)
    scene = d.get("scene") or (d.get("launch") or {}).get("test_scene") or path.stem

    lanes = ["power", "grid", "plants", "logistics", "roads", "front"]
    lane_keys = {"power": ("mw_served",), "grid": ("nodes_knocked_out", "loads_dark", "debris_blocked_tiles"),
                 "plants": ("plants_operational",), "logistics": ("deliveries",), "roads": ("road_max_vc",),
                 "front": ("front_mean_supply", "territory")}
    ratios = [1.0 if has(rows, *lane_keys[l]) else 0.3 for l in lanes]
    if not any(r.get("mw_demand", 0) > 0 or r.get("mw_supply", 0) > 0 for r in rows):
        ratios[0] = 0.3
    fig, axes = plt.subplots(len(lanes), 1, figsize=(15, 2.3 * sum(ratios) + 1.6), sharex=True,
                             gridspec_kw={"height_ratios": ratios})
    ax = dict(zip(lanes, axes))

    # Power: supply / demand / served + islands.
    a = ax["power"]
    grid_live = any(r.get("mw_demand", 0) > 0 or r.get("mw_supply", 0) > 0 for r in rows)
    if has(rows, "mw_served") and grid_live:
        for key, col, ls, name in (("mw_supply", "#718096", ":", "available"), ("mw_demand", "black", "--", "demand"),
                                   ("mw_served", "#2f855a", "-", "served")):
            x, y = series(rows, key)
            a.plot(x, y, color=col, ls=ls, lw=2 if key == "mw_served" else 1.2, label=f"MW {name}")
        x, y = series(rows, "mw_served")
        a.fill_between(x, y, color="#2f855a", alpha=0.12)
        a2 = a.twinx()
        for key, col, name in (("islands", "#a0aec0", "islands"), ("islands_live", "#3182ce", "live islands")):
            x, y = series(rows, key)
            a2.step(x, y, where="post", color=col, lw=1.2, label=name)
        a2.set_ylabel("islands", fontsize=8)
        a2.legend(loc="lower right", fontsize=7, frameon=False)
        a.legend(loc="lower left", fontsize=7, frameon=False, ncol=3)
        a.set_ylabel("MW")
    else:
        lane_no_data(a, "no live power grid in this world (no plants or loads on power lines)")
    a.set_title("power: served vs demand, islands", fontsize=9, loc="left")

    # Grid damage.
    a = ax["grid"]
    if has(rows, "nodes_knocked_out", "loads_dark", "debris_blocked_tiles"):
        for key, col, name in (("nodes_knocked_out", STRIKE, "yards knocked out"), ("loads_dark", "#dd6b20", "loads dark"),
                               ("debris_blocked_tiles", "#975a16", "road tiles blocked by debris")):
            x, y = series(rows, key)
            if x:
                a.step(x, y, where="post", color=col, lw=1.6, label=name)
        a.legend(loc="upper left", fontsize=7, frameon=False, ncol=3)
        a.set_ylabel("count")
    else:
        lane_no_data(a, "no grid / ground damage sections")
    a.set_title("damage: struck yards, dark loads, blocked roads", fontsize=9, loc="left")

    # Plants.
    a = ax["plants"]
    if has(rows, "plants_operational"):
        xs, _ = series(rows, "plants_operational")
        stack = []
        for key in ("plants_operational", "plants_idle", "plants_starved"):
            _, y = series(rows, key)
            stack.append(y if len(y) == len(xs) else [0] * len(xs))
        a.stackplot(xs, *stack, colors=["#38a169", "#cbd5e0", "#e53e3e"], labels=["operational", "idle", "starved"], alpha=0.85)
        x, y = series(rows, "plants_unpowered")
        if x:
            a.plot(x, y, color="black", ls="--", lw=1.2, label="not on a live grid")
        a.legend(loc="upper left", fontsize=7, frameon=False, ncol=4)
        a.set_ylabel("plants")
    else:
        lane_no_data(a, "bench has no economy (power + repair systems only)")
    a.set_title("production: plant states", fontsize=9, loc="left")

    # Logistics: deliveries per minute (from the cumulative count), busy trucks, starving demands.
    a = ax["logistics"]
    if has(rows, "deliveries"):
        x, y = series(rows, "deliveries")
        rate = [0.0] + [max(0.0, (y[i] - y[i - 1]) / max(x[i] - x[i - 1], 1e-6)) for i in range(1, len(y))]
        a.plot(x, rate, color="#2b6cb0", lw=1.5, label="deliveries / min")
        a2 = a.twinx()
        for key, col, name in (("vehicles_busy", "#718096", "trucks busy"), ("demands_starving", STRIKE, "demands starving")):
            xx, yy = series(rows, key)
            if xx:
                a2.step(xx, yy, where="post", color=col, lw=1.1, label=name)
        a2.legend(loc="upper right", fontsize=7, frameon=False)
        a.legend(loc="upper left", fontsize=7, frameon=False)
        a.set_ylabel("per min")
    else:
        lane_no_data(a, "bench has no logistics")
    a.set_title("logistics: delivery rate, fleet, starving demands", fontsize=9, loc="left")

    # Roads.
    a = ax["roads"]
    if has(rows, "road_max_vc"):
        x, y = series(rows, "road_max_vc")
        a.plot(x, y, color="#dd6b20", lw=1.5, label="max v/c")
        a.axhline(1.0, color="black", lw=0.6, ls=":")
        a2 = a.twinx()
        xx, yy = series(rows, "road_edges_busy")
        a2.step(xx, yy, where="post", color="#a0aec0", lw=1.1, label="edges with traffic")
        a2.legend(loc="upper right", fontsize=7, frameon=False)
        a.legend(loc="upper left", fontsize=7, frameon=False)
        a.set_ylabel("v/c")
    else:
        lane_no_data(a, "bench has no road traffic")
    a.set_title("roads: congestion (v/c 1 = at capacity)", fontsize=9, loc="left")

    # Front.
    a = ax["front"]
    if has(rows, "front_mean_supply", "territory"):
        x, y = series(rows, "front_mean_supply")
        if x:
            a.plot(x, y, color="#2f855a", lw=1.8, label="mean formation supply")
            a.set_ylim(0, 1.05)
        a.set_ylabel("supply 0..1")
        a2 = a.twinx()
        slots = sorted({s for r in rows for s in (r.get("territory") or {})})
        for s in slots:
            pts = [(r["tick"] / 60.0, r["territory"][s]) for r in rows if s in (r.get("territory") or {})]
            a2.plot([p[0] for p in pts], [p[1] for p in pts], color=SLOT_COLOURS[int(s) % len(SLOT_COLOURS)],
                    lw=1, ls="--", label=f"territory slot {s}")
        pts = [(r["tick"] / 60.0, r["formations_short"] / r["formations"]) for r in rows
               if r.get("formations") and "formations_short" in r]
        if pts:
            a.step([p[0] for p in pts], [p[1] for p in pts], where="post", color=STRIKE, lw=1.3,
                   label="share of formations short of supply")
        a2.legend(loc="upper right", fontsize=7, frameon=False, ncol=2)
        a.legend(loc="upper left", fontsize=7, frameon=False)
    else:
        lane_no_data(a, "bench has no front")
    a.set_title("front: formation supply, territory", fontsize=9, loc="left")
    axes[-1].set_xlabel("sim time (min)")

    for e in events:
        col = STRIKE if e["kind"] == "strike" else REPAIR
        for a in axes:
            a.axvline(e["tick"] / 60.0, color=col, lw=1.2, ls="-" if e["kind"] == "strike" else "--", alpha=0.8)
        axes[0].annotate(e["label"], (e["tick"] / 60.0, 1.0), xycoords=("data", "axes fraction"),
                         xytext=(3, -2), textcoords="offset points", fontsize=7, color=col, va="top", rotation=0)
    for a in axes:
        a.grid(True, lw=0.3, alpha=0.4)

    notes = felt_and_recovered(rows, events)
    fig.suptitle(f"strike cascade — {scene} ({label})", fontsize=11, y=0.995)
    if notes:
        fig.text(0.01, 0.955, "\n".join(notes), fontsize=7.5, family="monospace", va="top",
                 bbox=dict(boxstyle="round", fc="#fffaf0", ec="#dd6b20", lw=0.6))
    fig.tight_layout(rect=(0, 0, 1, 0.955 - 0.018 * len(notes)))
    if out:
        out.parent.mkdir(parents=True, exist_ok=True)
        savefig(fig, out, close=False, dpi=110, bbox_inches="tight")
        plt.close(fig)
        return out
    return save(fig, "chain", "cascade.png", label=label)


# ---------------------------------------------------------------- supply map (X3)

DEMAND_RE = re.compile(r"owner (\d+) (\w+) site (\d+) (\w+) draw (\d+)/min on_hand (\d+)")


def demand_cover(logistics: dict) -> dict[int, list[tuple[str, float, int, int]]]:
    """site id -> [(cargo, minutes of cover, draw/min, on hand)] from the draw demand rows."""
    out: dict[int, list] = {}
    for row in logistics.get("draw_demand_rows", []) or []:
        m = DEMAND_RE.search(row)
        if not m:
            continue
        _owner, _kind, site, cargo, draw, on_hand = m.groups()
        draw, on_hand = int(draw), int(on_hand)
        cover = on_hand / draw if draw > 0 else float("inf")
        out.setdefault(int(site), []).append((cargo, cover, draw, on_hand))
    return out


def cover_colour(minutes: float) -> str:
    if minutes < 2:
        return "#c53030"
    if minutes < 10:
        return "#dd6b20"
    if minutes < 30:
        return "#d69e2e"
    return "#38a169"


def supply_colour(s: float):
    return plt.get_cmap("RdYlGn")(max(0.0, min(1.0, s)))


MINI_CARGO = ["Concrete", "Steel", "Diesel"]
MINI_CAP_MIN = 30.0        # depot bars saturate at this many minutes of stock
CALLOUT_TILES = 3.0        # front supply points closer than this share one callout
GRID_NEAR_TILES = 3.0      # an endpoint is "on" a power building within this distance
OFF_GRID = "#dd6b20"


def pct(v) -> str:
    return "—" if v is None else f"{v:.0%}"


def draw_demand_totals(logistics: dict) -> dict[str, int]:
    """Units per minute drawn per cargo, summed over every consumer (depot cover denominator)."""
    tot: dict[str, int] = {}
    for row in logistics.get("draw_demand_rows", []) or []:
        m = DEMAND_RE.search(row)
        if m:
            tot[m.group(4)] = tot.get(m.group(4), 0) + int(m.group(5))
    return tot


def draw_depot_glyphs(ax, legs: dict, logi: dict, power: dict, pflow: dict) -> None:
    """Depot inventory mini-bars (minutes of stock at total draw) and an amber ring on any endpoint
    whose nearby power loads (power_flow.loads, island None = off grid) are all off the grid."""
    totals = draw_demand_totals(logi)
    for row in logi.get("site_stock", []) or []:
        if row.get("role") != "depot" or not row.get("tile"):
            continue
        x, z = row["tile"]
        stock = {c: n for c, n in row.get("stock", []) or []}
        for i, cargo in enumerate(MINI_CARGO):
            n, draw = stock.get(cargo, 0), totals.get(cargo, 0)
            mins = n / draw if draw > 0 else MINI_CAP_MIN
            h = 3.0 * min(mins, MINI_CAP_MIN) / MINI_CAP_MIN
            x0 = x + 1.2 + i * 0.9
            ax.add_patch(plt.Rectangle((x0, z - 0.6), 0.7, max(h, 0.12), zorder=8,
                                       color=cover_colour(mins) if draw > 0 else "#a0aec0", ec="black", lw=0.4))
            ax.text(x0 + 0.35, z - 1.1, cargo[0], ha="center", va="top", fontsize=5, zorder=8)
        ax.annotate(f"{row.get('name', '')}: " + " / ".join(
            f"{c[0]} {stock.get(c, 0)}" for c in MINI_CARGO), (x, z), xytext=(-4, -18), textcoords="offset points",
            fontsize=5.5, zorder=9, color="#1a202c")
    # Loads carry every powered consumer with its position and island (None = not on any grid).
    centres = [(l["x"] / TILE_M, l["z"] / TILE_M, l.get("island") is not None and not l.get("shed"))
               for l in pflow.get("loads", []) or []]
    for b in power.get("buildings", []) or []:
        box = b.get("box_m")
        if box:
            centres.append(((box[0] + box[2]) / 2 / TILE_M, (box[1] + box[3]) / 2 / TILE_M, bool(b.get("connected"))))
    if not centres:
        return
    for s in legs.get("sites", []) or []:
        if s.get("role") not in ("depot", "plant", "construction"):
            continue
        x, z = s["tile"]
        near = [c for cx, cz, c in centres if ((cx - x) ** 2 + (cz - z) ** 2) ** 0.5 <= GRID_NEAR_TILES]
        if near and not any(near):
            ax.add_patch(plt.Circle((x, z), 1.9, fill=False, ec=OFF_GRID, lw=1.6, ls="--", zorder=9))
            ax.annotate("off grid", (x, z), xytext=(-8, 10), textcoords="offset points", fontsize=6,
                        color=OFF_GRID, zorder=9)


FRONT_SITE_RE = re.compile(r"Front (\d+) / slot (\d+)")


def front_callout_points(front: dict, legs: dict) -> list[dict]:
    """Supply points plus the front-site endpoints ("Front T / slot S"), one entry per (theater, side).
    Coverage comes from the supply point with the same (theater, side); a site with none shows '—'."""
    cov = {(p["theater"], p["side"]): p for p in front.get("supply_points", []) or []}
    out = list(front.get("supply_points", []) or [])
    seen = set(cov)
    for s in legs.get("sites", []) or []:
        m = FRONT_SITE_RE.search(s.get("name", ""))
        if s.get("role") != "front" or not m:
            continue
        key = (int(m.group(1)), int(m.group(2)))
        if key in seen:
            continue
        seen.add(key)
        out.append({"x_m": s["tile"][0] * TILE_M, "z_m": s["tile"][1] * TILE_M,
                    "theater": key[0], "side": key[1], "coverage": None})
    return out


def grouped_front_callouts(ax, points: list[dict]) -> None:
    """Front supply points within CALLOUT_TILES of each other share one box, one line per theater."""
    groups: list[list] = []
    for p in points:
        x, z = p["x_m"] / TILE_M, p["z_m"] / TILE_M
        for g in groups:
            if any(((x - gx) ** 2 + (z - gz) ** 2) ** 0.5 <= CALLOUT_TILES for gx, gz, _ in g):
                g.append((x, z, p))
                break
        else:
            groups.append([(x, z, p)])
    for g in groups:
        ax_x = sum(x for x, _, _ in g) / len(g)
        ax_z = sum(z for _, z, _ in g) / len(g)
        by_theater: dict = {}
        for _, _, p in g:
            by_theater.setdefault(p["theater"], []).append(p)
        lines = []
        for th in sorted(by_theater, key=str):
            parts = " · ".join(f"side {p['side']} [{pct(p.get('coverage'))}]"
                               for p in sorted(by_theater[th], key=lambda q: str(q["side"])))
            lines.append(f"front {th}: {parts}")
        ax.annotate("\n".join(lines), (ax_x, ax_z), xytext=(14, -14), textcoords="offset points", fontsize=6.5,
                    zorder=10, bbox=dict(fc="white", ec="#4a5568", lw=0.6, alpha=0.92, pad=2),
                    arrowprops=dict(arrowstyle="-", color="#4a5568", lw=0.6))


def chart_supply(path: Path, label: str, out: Path | None) -> Path:
    d = load(path)
    graph = section(d, "road_graph") or {}
    flow = section(d, "road_flow") or {}
    legs = section(d, "logistics_legs") or {}
    logi = section(d, "logistics") or {}
    power = section(d, "power") or {}
    front = section(d, "front_supply") or {}
    combat = section(d, "combat") or {}
    tick = d.get("tick", legs.get("tick", 0))

    fig = plt.figure(figsize=(18, 10.5))
    gs = fig.add_gridspec(3, 2, width_ratios=[2.6, 1], hspace=0.45, wspace=0.34)
    ax = fig.add_subplot(gs[:, 0])
    ax_cover = fig.add_subplot(gs[0, 1])
    ax_front = fig.add_subplot(gs[1, 1])
    ax_road = fig.add_subplot(gs[2, 1])

    # Roads by v/c (busiest list), others thin grey; closed red.
    vc = {b["edge"]: b for b in flow.get("busiest", []) or []}
    max_vc = max([b["vc"] for b in vc.values()] + [1.0])
    for e in graph.get("edge_rows", []) or []:
        (hx, hz), (tx, tz) = e["head"], e["tail"]
        b = vc.get(e["id"])
        if e.get("closed"):
            ax.plot([hx, tx], [hz, tz], color="#e53e3e", lw=2.5, zorder=3)
        elif b:
            col = plt.get_cmap("YlOrRd")(min(1.0, b["vc"] / max(2.0, max_vc)))
            ax.plot([hx, tx], [hz, tz], color=col, lw=1.5 + 3.5 * min(b["vc"], 3.0) / 3.0, zorder=3,
                    solid_capstyle="round")
            ax.annotate(f"{b['vc']:.1f}", ((hx + tx) / 2, (hz + tz) / 2), fontsize=6, zorder=6, ha="center")
        else:
            ax.plot([hx, tx], [hz, tz], color="#4a5568", lw=0.9, zorder=2)
    for br in graph.get("bridges", []) or []:
        pts = br.get("points") if isinstance(br, dict) else None
        if pts:
            ax.plot([p[0] for p in pts], [p[1] for p in pts], color="#ed64a6", lw=3, zorder=3)

    # Planned truck legs.
    for r in legs.get("rows", []) or []:
        route = r.get("route") or [r.get("from_tile"), r.get("to_tile")]
        if not route or None in route:
            continue
        xs, zs = [p[0] for p in route], [p[1] for p in route]
        if r.get("reachable", True):
            ax.plot(xs, zs, color="#38b2ac", lw=0.8, alpha=0.6, zorder=2)
        else:
            ax.plot(xs, zs, color="#e53e3e", lw=1.2, ls="--", zorder=4)

    # Sites by stock cover.
    cover = demand_cover(logi)
    roles = {"depot": ("s", 13), "construction": ("o", 8), "front": ("^", 12), "plant": ("D", 9)}
    for s in legs.get("sites", []) or []:
        x, z = s["tile"]
        mk, ms = roles.get(s.get("role", ""), ("o", 7))
        c = cover.get(s["id"])
        col = cover_colour(min(cv for _, cv, _, _ in c)) if c else "#e2e8f0"
        ax.plot(x, z, mk, ms=ms, color=col, mec=SLOT_COLOURS[s.get("owner", 0) % len(SLOT_COLOURS)], mew=1.6, zorder=7)
        if s.get("role") == "depot":
            ax.annotate(s["name"], (x, z), xytext=(6, 6), textcoords="offset points", fontsize=7, zorder=8)

    # Power buildings (metres -> tiles).
    for b in power.get("buildings", []) or []:
        bx0, bz0, bx1, bz1 = (v / TILE_M for v in b.get("box_m", [b["x"], b["z"], b["x"], b["z"]]))
        ax.add_patch(plt.Rectangle((bx0, bz0), bx1 - bx0, bz1 - bz0, fill=False, lw=1.4, zorder=5,
                                   ec="#d69e2e" if b.get("connected") else "#718096", ls="-" if b.get("connected") else ":"))

    pflow = section(d, "power_flow") or {}
    on_grid = sum(1 for l in pflow.get("loads", []) or [] if l.get("island") is not None and not l.get("shed"))
    draw_depot_glyphs(ax, legs, logi, power, pflow)

    # Front lines, formations, supply points.
    for pl in front.get("polylines_tile_corners", []) or []:
        pts = pl["points"]
        ax.plot([p[0] for p in pts], [p[1] for p in pts], color="black", lw=2.2, zorder=6)
        ax.plot([p[0] for p in pts], [p[1] for p in pts], color="#fefcbf", lw=0.8, zorder=6)
    frows = front.get("formation_rows_slot_kind_tx_tz_supply_strength_engaged", []) or []
    for slot, kind, tx, tz, sup, strength, engaged in frows:
        ax.scatter(tx + 0.5, tz + 0.5, s=30 + 90 * strength, color=supply_colour(sup), zorder=9,
                   edgecolors=SLOT_COLOURS[slot % len(SLOT_COLOURS)], linewidths=2.2 if engaged else 1.0,
                   marker="*" if engaged else "o")
    for p in front.get("supply_points", []) or []:
        cov = p.get("coverage")
        ax.plot(p["x_m"] / TILE_M, p["z_m"] / TILE_M, "^", ms=14, zorder=9,
                color=supply_colour(cov if cov is not None else 0.0), mec="black", mew=1.2)
    grouped_front_callouts(ax, front_callout_points(front, legs))

    pts = [p for e in graph.get("edge_rows", []) or [] for p in (e["head"], e["tail"])]
    pts += [s["tile"] for s in legs.get("sites", []) or []]
    pts += [(r[2], r[3]) for r in frows]
    pts += [(p["x_m"] / TILE_M, p["z_m"] / TILE_M) for p in front.get("supply_points", []) or []]
    if pts:
        xs, zs = [p[0] for p in pts], [p[1] for p in pts]
        pad = max(4.0, 0.06 * max(max(xs) - min(xs), max(zs) - min(zs)))
        ax.set_xlim(min(xs) - pad, max(xs) + pad)
        ax.set_ylim(min(zs) - pad, max(zs) + pad)
    ax.set_aspect("equal")
    ax.set_xlabel("tile x (16 m)")
    ax.set_ylabel("tile z (16 m)")
    ax.grid(True, lw=0.3, alpha=0.4)
    starving = logi.get("starving_demands", 0)
    ms_ = front.get("mean_supply")
    ax.set_title(
        f"supply map @ tick {tick}: {len(frows)} formations, mean supply {'—' if ms_ is None else f'{ms_:.2f}'}, "
        f"{front.get('formations_short', 0)} short; {starving} starving demand(s); peak v/c {flow.get('peak_vc', 0):.1f}; "
        f"power loads {on_grid}/{len(pflow.get('loads', []) or [])} on grid",
        fontsize=9)
    handles = [
        Line2D([], [], color=plt.get_cmap("YlOrRd")(0.8), lw=4, label="road, colour/width = v/c"),
        Line2D([], [], color="#4a5568", lw=1, label="road (quiet)"),
        Line2D([], [], color="#e53e3e", lw=2.5, label="closed edge"),
        Line2D([], [], color="#38b2ac", lw=1, label="planned truck leg"),
        Line2D([], [], color="#e53e3e", lw=1.2, ls="--", label="unreachable leg"),
        Line2D([], [], marker="s", ls="", color="#e2e8f0", mec="black", ms=10, label="depot"),
        Line2D([], [], marker="o", ls="", color="#e2e8f0", mec="black", label="site"),
        Line2D([], [], marker="^", ls="", color=supply_colour(0.5), mec="black", ms=10, label="front supply point (coverage)"),
        Line2D([], [], marker="o", ls="", color=supply_colour(0.9), mec="black", label="formation (fill = supply)"),
        Line2D([], [], marker="*", ls="", color=supply_colour(0.2), mec="black", ms=11, label="engaged formation"),
        Line2D([], [], color="black", lw=2.2, label="front line"),
        Patch(fill=False, ec="#d69e2e", label="power bldg on grid"),
        Patch(fill=False, ec="#718096", ls=":", label="power bldg off grid"),
        Patch(fill=False, ec=OFF_GRID, ls="--", label="endpoint off the power grid"),
        Patch(fc="#38a169", label="depot bar: stock cover (min at total draw; cap 30)"),
    ] + [Line2D([], [], marker="o", ls="", color=c, label=f"site cover {t}") for t, c in
         (("< 2 min", "#c53030"), ("< 10 min", "#dd6b20"), ("< 30 min", "#d69e2e"), ("≥ 30 min", "#38a169"))]
    ax.legend(handles=handles, loc="upper left", fontsize=6.5, ncol=2, framealpha=0.85)

    # Stock cover per site (worst cargo first).
    rows = sorted(((sid, cargo, cv, draw, oh) for sid, lst in cover.items() for cargo, cv, draw, oh in lst),
                  key=lambda r: r[2])[:18]
    if rows:
        y = range(len(rows))
        ax_cover.barh(list(y), [max(min(r[2], 60), 0.015) for r in rows], color=[cover_colour(r[2]) for r in rows])
        ax_cover.set_yticks(list(y))
        ax_cover.set_yticklabels([f"site {r[0]} {r[1]} ({r[4]}/{r[3]} per min)" for r in rows], fontsize=6.5)
        ax_cover.invert_yaxis()
        ax_cover.set_xlim(0, max(1.0, min(60.0, max(r[2] for r in rows if r[2] != float("inf")) * 1.15)
                                 if any(r[2] != float("inf") for r in rows) else 1.0))
        for i, r in enumerate(rows):
            ax_cover.annotate(f"{r[2]:.1f} min", (min(r[2], 60), i), xytext=(3, 0), textcoords="offset points",
                              fontsize=6, va="center")
        ax_cover.set_xlabel("minutes of stock at current draw (capped 60)")
    else:
        lane_no_data(ax_cover, "no draw demands")
    ax_cover.set_title("stock cover, worst first", fontsize=9, loc="left")

    # Formation supply per side.
    if frows:
        slots = sorted({r[0] for r in frows})
        data = [[r[4] for r in frows if r[0] == s] for s in slots]
        bp = ax_front.boxplot(data, orientation="horizontal", patch_artist=True, widths=0.5)
        for patch, s in zip(bp["boxes"], slots):
            patch.set_facecolor(SLOT_COLOURS[s % len(SLOT_COLOURS)])
            patch.set_alpha(0.5)
        for i, s in enumerate(slots):
            ax_front.scatter(data[i], [i + 1] * len(data[i]), s=12, color="black", zorder=3)
        ax_front.set_yticks(range(1, len(slots) + 1))
        ax_front.set_yticklabels([f"slot {s} (n={len(data[i])})" for i, s in enumerate(slots)], fontsize=7)
        ax_front.axvline(front.get("short_below", 0.5), color=STRIKE, ls=":", lw=1)
        ax_front.set_xlim(0, 1.05)
        ax_front.set_xlabel("formation supply (0..1); red line = short")
    else:
        lane_no_data(ax_front, f"no front_supply section ({combat.get('formations', 0)} formations counted)")
    ax_front.set_title("front: formation supply per side", fontsize=9, loc="left")

    # Busiest roads.
    busiest = sorted(vc.values(), key=lambda b: -b["vc"])[:12]
    if busiest:
        y = range(len(busiest))
        ax_road.barh(list(y), [b["veh_h"] for b in busiest], color="#dd6b20", alpha=0.8, label="veh/h")
        ax_road.barh(list(y), [b["cap_veh_h"] for b in busiest], fill=False, ec="black", lw=0.8, label="capacity")
        ax_road.set_yticks(list(y))
        ax_road.set_yticklabels([f"edge {b['edge']} v/c {b['vc']:.2f}" for b in busiest], fontsize=6.5)
        ax_road.invert_yaxis()
        ax_road.legend(fontsize=7, frameon=False, loc="lower right")
        ax_road.set_xlabel("vehicles per hour")
    else:
        lane_no_data(ax_road, "no road traffic")
    ax_road.set_title("busiest roads vs capacity", fontsize=9, loc="left")

    fig.suptitle(f"supply chain map — {(d.get('launch') or {}).get('test_scene', path.stem)} seed {d.get('seed', '?')} ({label})",
                 fontsize=11)
    # The one-letter cargo tags belong under their bars; everything else makes room.
    tags = [t for t in ax.texts if len(t.get_text()) == 1]
    spread_texts(fig, [t for t in ax.texts if len(t.get_text()) > 1], fixed=tags)
    if out:
        out.parent.mkdir(parents=True, exist_ok=True)
        savefig(fig, out, close=False, dpi=110, bbox_inches="tight")
        plt.close(fig)
        return out
    return save(fig, "chain", "supply_map.png", label=label)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("kind", choices=["cascade", "supply"])
    ap.add_argument("file", type=Path)
    ap.add_argument("--label", default="latest")
    ap.add_argument("-o", "--out", type=Path, default=None)
    a = ap.parse_args()
    fn = chart_cascade if a.kind == "cascade" else chart_supply
    print(fn(a.file, a.label, a.out))


if __name__ == "__main__":
    main()
