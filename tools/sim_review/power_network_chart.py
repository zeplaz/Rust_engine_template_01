"""One picture of the electrical networks: the map, and on it each separate grid.

A grid is an island: the plants, yards, lines and loads that still conduct to each other.
Islands come from physical connectedness only — lines never built between two areas, a
strike on a substation, a protection trip, an open switch, or a grid laid out as separate
on purpose. Ownership is a different question; one owner can run several islands and two
owners can share one. Each island is a coloured field on the map. Lines are coloured by voltage, pointed toward the load, and
thickened by loading. Beside the map: a one-line of the real links, the generation bar,
and the two diagnostics the supply map uses — what is unserved, and which lines are
closest to their rating.

    python tools/sim_review/power_network_chart.py debug_runs/sim_run_dump.json --label visual_1234
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
import numpy as np  # noqa: E402
from adjustText import adjust_text  # noqa: E402
from matplotlib.lines import Line2D  # noqa: E402
from matplotlib.patches import (  # noqa: E402
    Circle,
    FancyArrowPatch,
    Patch,
    Polygon,
    Rectangle,
    Wedge,
)
from scipy.spatial import ConvexHull, QhullError  # noqa: E402

from chart_out import charts_dir, savefig  # noqa: E402
from power_flow_chart import (  # noqa: E402
    DEAD,
    ISLAND_COLOURS,
    SOURCE_COLOURS,
    VOLTAGE_COLOURS,
    section,
    served_colour,
)

VOLT_SHORT = {"High": "HV", "Medium": "MV", "Low": "LV"}
SHOW_ISLANDS = 2
# Cap adjustText work — a 1 m A* burst once labelled every cell and OOM'd the raster.
MAX_LINK_LABELS = 18
MAX_ADJUST_LABELS = 40
MAX_YARD_MAP_LABELS = 6
# Right-hand cards: grid 0 with dozens of LV drops used to barcode itself.
MAX_LINE_ROWS = 5
MAX_SCHEMATIC_LOADS = 8
MAX_SCHEMATIC_EDGES = 8
MAX_SCHEMATIC_SUBS = 3
MAX_SCHEMATIC_XFMRS = 3
VOLT_RANK = {"High": 0, "Medium": 1, "Low": 2}


def _links(flow: dict) -> list:
    return (
        flow.get("links_ax_az_bx_bz_mw_island_v_rating")
        or flow.get("links_ax_az_bx_bz_mw_island_v")
        or []
    )


def _voltage(link) -> str:
    return link[6] if len(link) > 6 and isinstance(link[6], str) else ""


def _rating(link) -> float:
    if len(link) > 7 and isinstance(link[7], (int, float)) and float(link[7]) > 0:
        return float(link[7])
    return 1.0


def _kind(key: str) -> str:
    if key.startswith("plant_"):
        return "plant"
    if key.startswith("sub_"):
        return "sub"
    if key.startswith("xfmr_"):
        return "xfmr"
    return "node"


def _island_colour(live_ids: list, island) -> str:
    if island not in live_ids:
        return DEAD
    return ISLAND_COLOURS[live_ids.index(island) % len(ISLAND_COLOURS)]


# PG-14 — faction slot ring on plant/load markers (island fill stays island-coloured).
OWNER_COLOURS = {
    0: "#2b6cb0",  # player
    1: "#c05621",  # AI
    2: "#6b46c1",
    3: "#276749",
}


def _owner_colour(owners) -> str:
    if not owners:
        return "#718096"
    try:
        slot = int(owners[0])
    except (TypeError, ValueError):
        return "#718096"
    return OWNER_COLOURS.get(slot, "#718096")


def _island_owners(islands: list, island_id) -> list:
    for isl in islands:
        if isl.get("id") == island_id:
            return list(isl.get("owners") or [])
    return []


def _nearest(x: float, z: float, nodes: list[dict], tol: float = 80.0) -> dict | None:
    best, dist = None, tol * tol
    for n in nodes:
        d = (n["x"] - x) ** 2 + (n["z"] - z) ** 2
        if d < dist:
            best, dist = n, d
    return best


def _prepare(flow: dict) -> tuple[list[dict], list[dict], list[dict]]:
    nodes = []
    for raw in flow.get("nodes_key_x_z_island") or []:
        key = str(raw[0])
        nodes.append({
            "key": key,
            "x": float(raw[1]),
            "z": float(raw[2]),
            "island": raw[3],
            "kind": _kind(key),
        })
    edges = []
    for idx, link in enumerate(_links(flow)):
        a = _nearest(float(link[0]), float(link[1]), nodes)
        b = _nearest(float(link[2]), float(link[3]), nodes)
        if a is None or b is None or a is b:
            continue
        edges.append({
            "idx": idx,
            "a": a,
            "b": b,
            "mw": float(link[4]),
            "island": link[5] if len(link) > 5 else a["island"],
            "voltage": _voltage(link),
            "rating": _rating(link),
            "x0": float(link[0]),
            "z0": float(link[1]),
            "x1": float(link[2]),
            "z1": float(link[3]),
        })
    islands = [
        i for i in flow.get("islands") or []
        if i.get("plants") or i.get("loads") or i.get("demand_mw")
    ]
    islands.sort(
        key=lambda i: -(sum((i.get("supply_mw") or {}).values()) + float(i.get("demand_mw") or 0))
    )
    return nodes, edges, islands


def _span(xs: list[float], zs: list[float]) -> tuple[float, float, float, float]:
    if not xs:
        return -400.0, 400.0, -400.0, 400.0
    x0, x1, z0, z1 = min(xs), max(xs), min(zs), max(zs)
    if x1 - x0 < 900:
        mid = (x0 + x1) / 2
        x0, x1 = mid - 450, mid + 450
    if z1 - z0 < 900:
        mid = (z0 + z1) / 2
        z0, z1 = mid - 450, mid + 450
    pad = 0.12 * max(x1 - x0, z1 - z0, 1.0)
    return x0 - pad, x1 + pad, z0 - pad, z1 + pad


def _toward_load(flow: dict, x0: float, z0: float, x1: float, z1: float) -> tuple[float, float, float, float]:
    """Point the arrow at the end that sits nearer a load than a plant.

    The dumped edge runs graph-from to graph-to. That order is not the megawatts.
    """

    def sink(x: float, z: float) -> float:
        score = 0.0
        for p in flow.get("plants") or []:
            score -= 900.0 / (math.hypot(float(p["x"]) - x, float(p["z"]) - z) + 40.0)
        for ld in flow.get("loads") or []:
            score += 900.0 / (math.hypot(float(ld["x"]) - x, float(ld["z"]) - z) + 40.0)
        return score

    if sink(x1, z1) >= sink(x0, z0):
        return x0, z0, x1, z1
    return x1, z1, x0, z0


def _end_name(flow: dict, x: float, z: float, short: bool = False, tol: float = 220.0) -> str:
    best, dist = "open end", tol * tol
    for p in flow.get("plants") or []:
        d = (float(p["x"]) - x) ** 2 + (float(p["z"]) - z) ** 2
        if d < dist:
            best, dist = str(p.get("type") or "plant"), d
    for i, ld in enumerate(flow.get("loads") or []):
        d = (float(ld["x"]) - x) ** 2 + (float(ld["z"]) - z) ** 2
        if d < dist:
            best, dist = (f"L{i + 1}" if short else f"load {i + 1}"), d
    for i, y in enumerate(flow.get("yards") or []):
        d = (float(y["x"]) - x) ** 2 + (float(y["z"]) - z) ** 2
        if d < dist:
            kind = y.get("kind") or "yard"
            if kind == "sub":
                best = f"sub{i + 1}" if short else f"substation {i + 1}"
            elif kind == "xfmr":
                best = f"xfmr{i + 1}" if short else f"transformer {i + 1}"
            else:
                best = kind
            dist = d
    for raw in flow.get("nodes_key_x_z_island") or []:
        d = (float(raw[1]) - x) ** 2 + (float(raw[2]) - z) ** 2
        if d < dist:
            key = str(raw[0])
            kind = _kind(key)
            if kind == "sub":
                best = key.replace("sub_", "sub") if short else f"substation {key}"
            elif kind == "xfmr":
                best = key.replace("xfmr_", "xfmr") if short else f"transformer {key}"
            elif kind == "plant":
                best = "plant"
            else:
                # Keep a short pole/bus token so trunks aren't raw xz pairs.
                best = key.split("_")[-1][:10] if short else key[:18]
            dist = d
    return best


def _callout_text(ax, x, z, text, color="#1a202c"):
    return ax.text(
        x, z, text, fontsize=6.4, ha="center", va="center", color=color, zorder=8,
        bbox=dict(boxstyle="round,pad=0.16", fc="white", ec="#cbd5e0", lw=0.4, alpha=0.94),
    )


def _dense_window(flow: dict, nodes: list[dict], aspect: float, cell: float = 450.0,
                  min_points: int = 8) -> tuple[float, float, float, float] | None:
    """(x0, x1, z0, z1) around the busiest `cell` m square of nodes / loads / plants / switches,
    widened to the panel's `aspect` (width / height). None when nothing is crowded."""
    pts = [(float(n["x"]), float(n["z"])) for n in nodes]
    for key in ("loads", "plants", "switches", "yards"):
        pts += [(float(o.get("x") or 0), float(o.get("z") or 0)) for o in flow.get(key) or []]
    if len(pts) < min_points:
        return None
    counts: dict[tuple[int, int], int] = {}
    for x, z in pts:
        k = (int(x // cell), int(z // cell))
        counts[k] = counts.get(k, 0) + 1
    # Score each cell with its neighbours so a cluster on a cell edge still wins.
    best = max(counts, key=lambda k: sum(counts.get((k[0] + i, k[1] + j), 0) for i in (-1, 0, 1) for j in (-1, 0, 1)))
    cx, cz = (best[0] + 0.5) * cell, (best[1] + 0.5) * cell
    near = [(x, z) for x, z in pts if abs(x - cx) <= cell * 1.5 and abs(z - cz) <= cell * 1.5]
    if len(near) < min_points:
        return None
    xs, zs = [p[0] for p in near], [p[1] for p in near]
    x0, x1, z0, z1 = min(xs), max(xs), min(zs), max(zs)
    w, h = max(x1 - x0, 200.0) * 1.25, max(z1 - z0, 200.0) * 1.35
    if w / h < aspect:
        w = h * aspect
    else:
        h = w / aspect
    mx, mz = (x0 + x1) / 2, (z0 + z1) / 2
    return (mx - w / 2, mx + w / 2, mz - h / 2, mz + h / 2)


def _island_points(flow: dict, nodes: list[dict], iid) -> list[tuple[float, float]]:
    pts = [(n["x"], n["z"]) for n in nodes if n["island"] == iid]
    pts += [(float(p["x"]), float(p["z"])) for p in flow.get("plants") or [] if p.get("island") == iid]
    pts += [(float(ld["x"]), float(ld["z"])) for ld in flow.get("loads") or [] if ld.get("island") == iid]
    return pts


def _hull(points: list[tuple[float, float]], pad: float = 78.0) -> list[tuple[float, float]]:
    expanded: list[tuple[float, float]] = []
    for x, z in points:
        expanded.extend([(x - pad, z - pad), (x + pad, z - pad), (x + pad, z + pad), (x - pad, z + pad)])
    arr = np.asarray(expanded, dtype=float)
    try:
        hull = ConvexHull(arr)
        return [tuple(arr[v]) for v in hull.vertices]
    except QhullError:
        xs = [p[0] for p in expanded]
        zs = [p[1] for p in expanded]
        return [(min(xs), min(zs)), (max(xs), min(zs)), (max(xs), max(zs)), (min(xs), max(zs))]


def _draw_island_fields(ax, flow, nodes, islands, live_ids) -> None:
    for isl in islands:
        iid = isl["id"]
        pts = _island_points(flow, nodes, iid)
        if not pts:
            continue
        col = _island_colour(live_ids, iid)
        live = iid in live_ids
        ax.add_patch(Polygon(
            _hull(pts), closed=True, facecolor=col, edgecolor=col,
            alpha=0.16 if live else 0.07, lw=1.35,
            linestyle="-" if live else (0, (4, 3)), zorder=0,
        ))


def _flow_arrow(ax, x0, z0, x1, z1, color, scale: float) -> None:
    ax.add_patch(FancyArrowPatch(
        (x0 + 0.40 * (x1 - x0), z0 + 0.40 * (z1 - z0)),
        (x0 + 0.66 * (x1 - x0), z0 + 0.66 * (z1 - z0)),
        arrowstyle="-|>", mutation_scale=scale, color=color, lw=0.9,
        shrinkA=0, shrinkB=0, zorder=4,
    ))


def _draw_map(ax, flow, power, nodes, islands, live_ids, legend: bool = True,
              quiet_box: tuple[float, float, float, float] | None = None,
              view: tuple[float, float, float, float] | None = None) -> None:
    """`quiet_box` (x0, x1, z0, z1): no callouts inside it (the zoom panel carries them).
    `view`: fixed limits; callouts outside it are skipped."""
    _draw_island_fields(ax, flow, nodes, islands, live_ids)
    labels = []

    def _callout(ax_, x, z, text, color="#1a202c"):
        if quiet_box and quiet_box[0] <= x <= quiet_box[1] and quiet_box[2] <= z <= quiet_box[3]:
            return None
        if view and not (view[0] <= x <= view[1] and view[2] <= z <= view[3]):
            return None
        return _callout_text(ax_, x, z, text, color)

    buildings = (power or {}).get("buildings") or []
    for b in buildings:
        box = b.get("box_m") or []
        if len(box) < 4:
            continue
        x0, z0, x1, z1 = (float(v) for v in box[:4])
        on = bool(b.get("connected"))
        ax.add_patch(Rectangle(
            (x0, z0), x1 - x0, z1 - z0, fill=False, zorder=3,
            ec="#2b6cb0" if on else "#dd6b20", lw=1.15,
            linestyle="-" if on else (0, (2, 2)),
        ))
        # Name only yards / plants / dark buildings — not every housing pad.
        cat = (b.get("catalog") or "").lower()
        notable = (not on) or any(k in cat for k in ("plant", "sub", "xfmr", "transformer", "coal", "gas", "hydro"))
        if notable:
            labels.append(_callout(
                ax, (x0 + x1) / 2, z1,
                b.get("catalog") or ("on grid" if on else "off grid"),
            ))

    link_label_budget = MAX_LINK_LABELS
    for idx, link in enumerate(_links(flow)):
        x0, z0, x1, z1 = (float(link[i]) for i in range(4))
        mw, rating = float(link[4]), _rating(link)
        load = max(0.0, mw) / rating if rating else 0.0
        volt = _voltage(link)
        carrying = mw > 0
        overloaded = load > 1.0
        col = "#c53030" if overloaded else VOLTAGE_COLOURS.get(volt, DEAD)
        ax.plot(
            [x0, x1], [z0, z1], color=col, lw=1.15 + 4.4 * min(load, 1.4),
            alpha=0.95 if carrying else 0.55, linestyle="-" if carrying else (0, (3, 2)),
            solid_capstyle="round", zorder=2,
        )
        mx, mz = (x0 + x1) / 2, (z0 + z1) / 2
        if carrying:
            sx, sz, tx, tz = _toward_load(flow, x0, z0, x1, z1)
            _flow_arrow(ax, sx, sz, tx, tz, col, 10 + min(load, 1.2) * 6)
        else:
            ax.plot(mx, mz, "x", color="#c53030", ms=7, mew=1.3, zorder=5)
        # Label hot / carrying HV only — open MV/LV mush crushed grid 0's east terrace.
        notable = overloaded or (volt == "High" and (carrying or load > 0))
        if volt == "Medium" and (overloaded or load > 0.35):
            notable = True
        if notable and link_label_budget > 0:
            link_label_budget -= 1
            tag = f"{VOLT_SHORT.get(volt, volt)} {mw:.0f}/{rating:.0f} · {load:.0%}"
            if overloaded:
                tag += " OVER"
            elif not carrying:
                tag += " open"
            labels.append(_callout(ax, mx, mz, tag, color="#9b2c2c" if overloaded else "#1a202c"))

    for n in nodes:
        if n["kind"] == "sub":
            ax.plot(n["x"], n["z"], "s", ms=8, color="#2b6cb0", mec="black", mew=0.5, zorder=5)
        elif n["kind"] == "xfmr":
            ax.plot(n["x"], n["z"], "D", ms=7.5, color="#805ad5", mec="black", mew=0.5, zorder=5)

    # Yard callouts from dumped loading — one short tag each, ranked, capped.
    yards = list(flow.get("yards") or [])
    yards.sort(
        key=lambda y: -(
            (float(y.get("mw") or 0) / float(y["rating_mw"]))
            if float(y.get("rating_mw") or 0) else 0.0
        )
    )
    for i, y in enumerate(yards[:MAX_YARD_MAP_LABELS]):
        kind = y.get("kind") or "yard"
        mw = float(y.get("mw") or 0)
        rating = float(y.get("rating_mw") or 0)
        tag = f"{kind} {mw:.0f}/{rating:.0f}" if rating else kind
        labels.append(_callout(ax, float(y["x"]), float(y["z"]) - 40, tag))

    max_p = max([float(p.get("available_mw") or 0) for p in flow.get("plants") or []] + [1.0])
    for p in flow.get("plants") or []:
        avail, disp = float(p.get("available_mw") or 0), float(p.get("dispatched_mw") or 0)
        frac = 0.0 if avail <= 0 else max(0.0, min(1.0, disp / avail))
        r = 9 + 16 * (avail / max_p) ** 0.5
        # Outer ring = faction owner (PG-14); island colour remains the fill cue via wedge/field.
        own = _owner_colour(_island_owners(islands, p.get("island")))
        ax.add_patch(Circle((p["x"], p["z"]), r + 2.2, facecolor="none", edgecolor=own, lw=2.2, zorder=4))
        ax.add_patch(Circle((p["x"], p["z"]), r, facecolor="#edf2f7", edgecolor=_island_colour(live_ids, p.get("island")), lw=1.2, zorder=5))
        if frac > 0:
            ax.add_patch(Wedge(
                (p["x"], p["z"]), r * 0.76, 90, 90 - 360 * frac,
                facecolor=SOURCE_COLOURS.get(p.get("type"), "#718096"), edgecolor="none", zorder=6,
            ))
        labels.append(_callout(ax, p["x"], p["z"] + r + 28, f"{p.get('type', 'plant')} {disp:.0f}/{avail:.0f}"))

    for i, ld in enumerate(flow.get("loads") or []):
        demand, served = float(ld.get("demand_mw") or 0), float(ld.get("served_mw") or 0)
        ratio = served / demand if demand > 0 else 0.0
        own = _owner_colour(_island_owners(islands, ld.get("island")))
        ax.plot(
            ld["x"], ld["z"], "s", ms=8, color=served_colour(ratio), zorder=5,
            mec=own, mew=1.4,
        )
        # Only call out problems — served loads clutter the east terrace into mush.
        if demand > 0 and served <= 0:
            labels.append(_callout(ax, ld["x"], ld["z"] + 28, f"L{i + 1} dark", color="#9b2c2c"))
        elif ld.get("shed"):
            labels.append(_callout(ax, ld["x"], ld["z"] + 28, f"L{i + 1} shed", color="#9b2c2c"))

    # Switch glyphs (PG-13 / R4) — only NO / trip / lock get callouts (avoids map mush).
    for sw in flow.get("switches") or []:
        state = str(sw.get("state") or "")
        x, z = float(sw.get("x") or 0), float(sw.get("z") or 0)
        no = bool(sw.get("normally_open"))
        if state == "Closed" and not no:
            continue
        if state == "Closed" and no:
            ax.plot(x, z, "o", ms=8, mfc="none", mec="#2f855a", mew=1.6, zorder=7)
            labels.append(_callout(ax, x, z + 28, "tie closed", color="#2f855a"))
        elif state == "Tripped":
            ax.plot(x, z, "s", ms=8, color="#c53030", mec="black", mew=0.6, zorder=7)
            labels.append(_callout(ax, x, z + 28, "tripped", color="#c53030"))
        elif state == "LockedOut":
            ax.plot(x, z, "s", ms=8, color="#742a2a", mec="black", mew=0.6, zorder=7)
            labels.append(_callout(ax, x, z + 28, "locked", color="#742a2a"))
        elif no:
            ax.plot(x, z, "D", ms=8, mfc="white", mec="#c53030", mew=1.6, zorder=7)
            labels.append(_callout(ax, x, z + 28, "NO open", color="#c53030"))
        else:
            ax.plot(x, z, "D", ms=6, mfc="white", mec="#c53030", mew=1.2, zorder=7)

    for isl in islands:
        iid = isl["id"]
        pts = _island_points(flow, nodes, iid)
        if not pts:
            continue
        col = _island_colour(live_ids, iid)
        served_i = float(isl.get("served_mw") or 0)
        demand_i = float(isl.get("demand_mw") or 0)
        owners = isl.get("owners") or []
        own = f"  own {','.join(str(o) for o in owners)}" if owners else ""
        top = max(pts, key=lambda q: q[1])
        if view and not (view[0] <= top[0] <= view[1] and view[2] <= top[1] <= view[3]):
            continue
        # A plain text joins the label mover (first in line), so callouts cannot sit on it.
        head = ax.text(
            top[0], top[1] + 90, f"grid {iid}  {served_i:.0f}/{demand_i:.0f} MW{own}",
            fontsize=7.5, fontweight="bold", color="white", ha="center", va="bottom", zorder=9,
            bbox=dict(boxstyle="round,pad=0.2", fc=col, ec="none"),
        )
        labels.insert(0, head)

    xs = [p[0] for isl in islands for p in _island_points(flow, nodes, isl["id"])]
    zs = [p[1] for isl in islands for p in _island_points(flow, nodes, isl["id"])]
    for link in _links(flow):
        xs += [float(link[0]), float(link[2])]
        zs += [float(link[1]), float(link[3])]
    # Plants and loads off every grid (dark, no grid id) still belong on the map: their callouts
    # were being pushed onto the map edge when they sat outside it.
    for o in (flow.get("plants") or []) + (flow.get("loads") or []):
        xs.append(float(o["x"]))
        zs.append(float(o["z"]))
    x0, x1, z0, z1 = view or _span(xs, zs)
    ax.set_xlim(x0, x1)
    ax.set_ylim(z0, z1)
    ax.set_aspect("equal", adjustable="datalim" if view else "box")
    if quiet_box:
        qx0, qx1, qz0, qz1 = quiet_box
        ax.add_patch(Rectangle((qx0, qz0), qx1 - qx0, qz1 - qz0, fill=False, ec="#2d3748",
                               lw=1.0, ls=(0, (4, 3)), zorder=9))
        ax.annotate("labels in zoom below", (qx0, qz0), xytext=(2, -3), textcoords="offset points",
                    va="top", fontsize=6.6, color="#2d3748", zorder=9)
    ax.set_xlabel("x (m)")
    ax.set_ylabel("z (m)")
    ax.grid(True, lw=0.3, alpha=0.35)
    if not _links(flow):
        ax.text(
            0.5, 0.08, "no lines committed — each load is still its own dark grid",
            transform=ax.transAxes, ha="center", fontsize=9, color="#2d3748",
        )
    labels = [t for t in labels if t is not None]
    if labels:
        # Prefer plants/yards; drop excess building/load callouts before adjustText.
        if len(labels) > MAX_ADJUST_LABELS:
            labels = labels[:MAX_ADJUST_LABELS]
        try:
            adjust_text(
                labels, ax=ax,
                arrowprops=dict(arrowstyle="-", color="#a0aec0", lw=0.45),
                expand=(1.35, 1.6),
                force_text=(0.8, 1.1),
                force_static=(0.4, 0.7),
                max_move=(140, 110),
                ensure_inside_axes=True,
                min_arrow_len=5,
                iter_lim=200,
            )
        except Exception:
            pass  # keep raw labels if adjustText OOMs or fails

    handles = [Line2D([], [], color=c, lw=2.4, label=name) for name, c in VOLTAGE_COLOURS.items()]
    handles += [
        Line2D([], [], color="#4a5568", lw=1.6, marker=">", ms=5, label="flow toward the load"),
        Line2D([], [], color="#c53030", lw=1.4, ls="--", marker="x", ms=5, label="open / carrying nothing"),
        Line2D([], [], marker="D", ls="", mfc="white", mec="#c53030", label="switch open / NO"),
        Line2D([], [], marker="o", ls="", mfc="none", mec="#2f855a", label="tie closed"),
        Line2D([], [], marker="o", ls="", color="#718096", label="plant, wedge = dispatched"),
        Line2D([], [], marker="o", ls="", mfc="none", mec=OWNER_COLOURS[0], mew=2, label="owner 0 ring"),
        Line2D([], [], marker="o", ls="", mfc="none", mec=OWNER_COLOURS[1], mew=2, label="owner 1 ring"),
        Line2D([], [], marker="s", ls="", color="#2b6cb0", label="substation"),
        Line2D([], [], marker="D", ls="", color="#805ad5", label="transformer"),
        Line2D([], [], marker="s", ls="", color=served_colour(1), label="load served"),
        Line2D([], [], marker="s", ls="", color=served_colour(0), label="load dark"),
        Patch(facecolor=ISLAND_COLOURS[0], edgecolor=ISLAND_COLOURS[0], alpha=0.35, label="grid field"),
    ]
    if any((power or {}).get("buildings") or []):
        handles += [
            Patch(fill=False, ec="#2b6cb0", label="building on grid"),
            Patch(fill=False, ec="#dd6b20", linestyle=":", label="building off grid"),
        ]
    if not legend:
        return
    # Legend outside the map (right edge of the map column is the gutter): never over a grid.
    ax.legend(
        handles=handles, loc="upper left", bbox_to_anchor=(0.0, -0.075), fontsize=6.4, frameon=True,
        ncol=5, facecolor="white", edgecolor="#cbd5e0", framealpha=0.94, borderpad=0.5,
    )


def _bars(ax, isl, live_ids) -> None:
    supply = isl.get("supply_mw") or {}
    names = sorted(supply)
    col = _island_colour(live_ids, isl["id"])
    demand = float(isl.get("demand_mw") or 0)
    served = float(isl.get("served_mw") or 0)
    shed = float(isl.get("shed_mw") or 0)
    if not names:
        ax.set_axis_off()
        ax.text(0.02, 0.5, "no plant on this grid", fontsize=8, va="center")
        return
    vals = [float(supply[n]) for n in names]
    ax.barh(names, vals, color=[SOURCE_COLOURS.get(n, "#718096") for n in names], height=0.55, zorder=2)
    max_x = max(vals + [demand, served, 1.0])
    ax.set_xlim(0, max_x * 1.48)
    for n, v in zip(names, vals):
        inside = v > max_x * 0.72
        ax.annotate(
            f"{v:.0f} MW available",
            (v, n),
            xytext=(-6, 0) if inside else (5, 0),
            textcoords="offset points",
            va="center", ha="right" if inside else "left",
            fontsize=6.6, color="white" if inside else "#1a202c",
            clip_on=False, zorder=3,
        )
    ax.axvline(demand, color="black", lw=1.15, zorder=4)
    ax.axvline(served, color="#2f855a", lw=1.7, zorder=4)
    ax.set_xlabel("MW", fontsize=7)
    ax.set_title(
        f"demand {demand:.0f}   served {served:.0f}   shed {shed:.0f} MW",
        fontsize=7.4, fontweight="bold", color="#c53030" if shed else col, loc="left",
    )
    ax.grid(True, axis="x", lw=0.3, alpha=0.4)
    ax.tick_params(labelsize=7)


def _rank_link(link) -> tuple:
    mw, rating, volt = float(link[4]), _rating(link), _voltage(link)
    load = mw / rating if rating else 0.0
    # Hot → carrying → HV/MV → loaded. Idle LV is never first.
    return (
        0 if load > 1.0 else 1,
        0 if mw > 0 else 1,
        VOLT_RANK.get(volt, 9),
        -load,
        -mw,
    )


def _line_candidates(flow: dict, iid) -> list:
    """Keep trunks the eye can read — drop idle LV before the row cap."""
    out = []
    for link in _links(flow):
        if len(link) > 5 and link[5] != iid:
            continue
        mw, volt = float(link[4]), _voltage(link)
        if volt == "Low" and mw <= 0:
            continue
        out.append(link)
    out.sort(key=_rank_link)
    return out


def _line_rows(ax, flow, iid) -> None:
    """Three voltage totals — never a wall of node→node barcodes."""
    all_links = [link for link in _links(flow) if len(link) <= 5 or link[5] == iid]
    buckets: dict[str, dict] = {}
    for link in all_links:
        volt = _voltage(link) or "Unknown"
        mw, rating = float(link[4]), _rating(link)
        key = VOLT_SHORT.get(volt, volt[:2] or "?")
        b = buckets.setdefault(key, {
            "volt": volt, "n": 0, "live": 0, "open": 0, "hot": 0, "mw": 0.0,
        })
        b["n"] += 1
        b["mw"] += mw
        load = mw / rating if rating else 0.0
        if load > 1.0:
            b["hot"] += 1
        if mw > 0:
            b["live"] += 1
        else:
            b["open"] += 1

    order = ["HV", "MV", "LV"]
    rows = [buckets[k] for k in order if k in buckets]
    rows += [buckets[k] for k in sorted(buckets) if k not in order]
    ax.set_xlim(0, 1)
    ax.set_ylim(-0.25, max(len(rows), 1) - 0.1)
    ax.set_axis_off()
    if not rows:
        ax.text(0.02, 0.5, "no lines on this grid", fontsize=9, va="center")
        return
    for i, b in enumerate(rows):
        y = len(rows) - 1 - i
        hot = b["hot"] > 0
        ax.plot(
            [0.01, 0.05], [y, y],
            color="#c53030" if hot else VOLTAGE_COLOURS.get(b["volt"], DEAD),
            lw=3.4, solid_capstyle="round",
        )
        tip = f"  · {b['hot']} OVER" if hot else ""
        ax.text(
            0.07, y,
            f"{VOLT_SHORT.get(b['volt'], b['volt'])}   "
            f"{b['live']} live · {b['open']} open · {b['n']} total"
            f"    Σ {b['mw']:.0f} MW{tip}",
            fontsize=9.2, va="center", fontweight="bold",
            color="#9b2c2c" if hot else "#1a202c",
        )


def _yard_rows(flow: dict, nodes: list[dict], iid) -> list[dict]:
    """Prefer dumped yards (with loading); fall back to graph sub/xfmr nodes."""
    dumped = [y for y in (flow.get("yards") or []) if y.get("island") == iid]
    if dumped:
        return [
            {
                "kind": y.get("kind") or "yard",
                "x": float(y["x"]),
                "z": float(y["z"]),
                "mw": float(y.get("mw") or 0),
                "rating_mw": float(y.get("rating_mw") or 0),
            }
            for y in dumped
        ]
    return [
        {"kind": n["kind"], "x": n["x"], "z": n["z"], "mw": 0.0, "rating_mw": 0.0}
        for n in nodes
        if n["island"] == iid and n["kind"] in ("sub", "xfmr")
    ]


def _schematic(ax, flow, nodes, edges, isl, live_ids) -> None:
    """Plant → substation → transformer → load. A stroke is one dumped line."""
    iid = isl["id"]
    col = _island_colour(live_ids, iid)
    plants = [p for p in flow.get("plants") or [] if p.get("island") == iid]
    loads = [ld for ld in flow.get("loads") or [] if ld.get("island") == iid]
    yards = _yard_rows(flow, nodes, iid)
    subs = [y for y in yards if y["kind"] == "sub"]
    xfmrs = [y for y in yards if y["kind"] == "xfmr"]
    other = [y for y in yards if y["kind"] not in ("sub", "xfmr")]
    symbols: list[dict] = []
    cols = {"plant": 0.0, "sub": 1.15, "xfmr": 2.3, "load": 3.45}

    def place(layer: float, index: int, world: tuple[float, float], label: str, draw) -> None:
        y = float(index) * 1.85
        symbols.append({"x": layer, "y": y, "world": world})
        draw(layer, y)
        ax.text(layer, y - 0.38, label, fontsize=8.0, ha="center", va="top", color="#1a202c",
                linespacing=1.15)

    for i, p in enumerate(plants[:3]):
        avail, disp = float(p.get("available_mw") or 0), float(p.get("dispatched_mw") or 0)
        place(cols["plant"], i, (float(p["x"]), float(p["z"])), f"{p.get('type')}\n{disp:.0f}/{avail:.0f}",
              lambda x, y, t=p.get("type"): ax.add_patch(Circle(
                  (x, y), 0.14, facecolor=SOURCE_COLOURS.get(t, "#718096"),
                  edgecolor=col, lw=1.2, zorder=3)))

    def _yard_rank(y: dict) -> tuple:
        rating = float(y.get("rating_mw") or 0)
        mw = float(y.get("mw") or 0)
        return (-(mw / rating if rating else 0), -mw)

    subs_show = sorted(subs + other, key=_yard_rank)[:MAX_SCHEMATIC_SUBS]
    xfmrs_show = sorted(xfmrs, key=_yard_rank)[:MAX_SCHEMATIC_XFMRS]
    for i, n in enumerate(subs_show):
        load = f"\n{n['mw']:.0f}/{n['rating_mw']:.0f}" if n["rating_mw"] else ""
        place(cols["sub"], i, (n["x"], n["z"]), f"sub{i + 1}{load}",
              lambda x, y: ax.plot(x, y, "s", ms=10, color="#2b6cb0", mec="black", zorder=3))
    for i, n in enumerate(xfmrs_show):
        load = f"\n{n['mw']:.0f}/{n['rating_mw']:.0f}" if n["rating_mw"] else ""
        place(cols["xfmr"], i, (n["x"], n["z"]), f"xfmr{i + 1}{load}",
              lambda x, y: ax.plot(x, y, "D", ms=10, color="#805ad5", mec="black", zorder=3))
    loads_sorted = sorted(
        loads,
        key=lambda ld: (
            0 if float(ld.get("demand_mw") or 0) > 0 and float(ld.get("served_mw") or 0) <= 0 else 1,
            0 if ld.get("shed") else 1,
            -float(ld.get("demand_mw") or 0),
        ),
    )
    loads_hidden = max(0, len(loads_sorted) - MAX_SCHEMATIC_LOADS)
    loads_show = loads_sorted[:MAX_SCHEMATIC_LOADS]
    for i, ld in enumerate(loads_show):
        demand, served = float(ld.get("demand_mw") or 0), float(ld.get("served_mw") or 0)
        label = "dark" if demand > 0 and served <= 0 else f"{served:.0f}/{demand:.0f}"
        place(cols["load"], i, (float(ld["x"]), float(ld["z"])), f"L{i + 1}\n{label}",
              lambda x, y, r=(served / demand if demand else 0.0): ax.plot(
                  x, y, "s", ms=9.5, color=served_colour(r), mec=col, mew=1.1, zorder=3))

    def closest(x, z):
        best, dist = None, 1e18
        for s in symbols:
            d = (s["world"][0] - x) ** 2 + (s["world"][1] - z) ** 2
            if d < dist:
                best, dist = s, d
        return best

    island_edges = [
        e for e in edges
        if e["island"] == iid or e["a"]["island"] == iid or e["b"]["island"] == iid
    ]
    # Prefer live trunks; idle LV never enters the one-line.
    island_edges = [
        e for e in island_edges
        if e["mw"] > 0 or e["voltage"] in ("High", "Medium")
    ]
    island_edges.sort(
        key=lambda e: (
            0 if (e["mw"] / e["rating"] if e["rating"] else 0) > 1 else 1,
            0 if e["mw"] > 0 else 1,
            VOLT_RANK.get(e["voltage"], 9),
            -(e["mw"] / e["rating"] if e["rating"] else 0),
        )
    )
    edges_hidden = max(0, len(island_edges) - MAX_SCHEMATIC_EDGES)
    lanes: dict[tuple, int] = {}
    edge_tags: dict[tuple[float, float], list] = {}
    for e in island_edges[:MAX_SCHEMATIC_EDGES]:
        a, b = closest(e["x0"], e["z0"]), closest(e["x1"], e["z1"])
        if a is None or b is None or a is b:
            continue
        if a["x"] > b["x"]:
            a, b = b, a
        key = (round(a["x"], 2), round(b["x"], 2), round(a["y"], 2), round(b["y"], 2))
        slot = lanes.get(key, 0)
        lanes[key] = slot + 1
        load = e["mw"] / e["rating"] if e["rating"] else 0.0
        hot = load > 1.0
        live = e["mw"] > 0
        ecol = "#c53030" if hot else VOLTAGE_COLOURS.get(e["voltage"], DEAD)
        shift = slot * 0.1
        mid = (a["x"] + b["x"]) / 2
        y_bus = a["y"] + shift
        ax.plot(
            [a["x"], mid, mid, b["x"]], [y_bus, y_bus, b["y"], b["y"]],
            color=ecol, lw=1.2 + 2.6 * min(max(load, 0.0), 1.3),
            linestyle="-" if live else (0, (2, 1.4)), solid_capstyle="round", zorder=1,
        )
        if live:
            ax.add_patch(FancyArrowPatch(
                (mid, b["y"]), (b["x"] - 0.12, b["y"]),
                arrowstyle="-|>", mutation_scale=8, color=ecol, lw=0.8, zorder=2,
            ))
        else:
            ax.plot(mid, (y_bus + b["y"]) / 2, "x", color="#c53030", ms=6, mew=1.1, zorder=3)
        if e["voltage"] != "Low" or hot:
            # Collected per spot: two lines leaving the same bus share one tag ("MV 8 + 2").
            spot = (round(mid, 2), round(max(y_bus, b["y"]), 2))
            edge_tags.setdefault(spot, []).append((VOLT_SHORT.get(e["voltage"], ""), e["mw"], hot))

    for (tx, ty), tags in edge_tags.items():
        volt = tags[0][0]
        text = f"{volt} " + " + ".join(f"{mw:.0f}" for _, mw, _ in tags)
        # Left of the riser, so the tag never sits on the vertical bus line.
        ax.text(tx - 0.05, ty + 0.12, text, fontsize=6.6, ha="right",
                color="#9b2c2c" if any(h for _, _, h in tags) else "#1a202c")

    height = max(len(plants[:3]), len(subs_show), len(xfmrs_show), len(loads_show), 1)
    ax.set_xlim(-0.45, 4.05)
    ax.set_ylim(-1.15, height * 1.85 + 0.2)
    ax.set_xticks([cols["plant"], cols["sub"], cols["xfmr"], cols["load"]],
                  ["plant", "sub", "xfmr", "load"], fontsize=7.2)
    ax.set_yticks([])
    served, demand = float(isl.get("served_mw") or 0), float(isl.get("demand_mw") or 0)
    share = served / demand if demand else 0.0
    state = "live" if isl.get("plants") else "no plant"
    extra = []
    if loads_hidden:
        extra.append(f"+{loads_hidden} loads")
    if edges_hidden:
        extra.append(f"+{edges_hidden} lines")
    yards_hidden = max(0, len(subs) + len(other) - len(subs_show)) + max(0, len(xfmrs) - len(xfmrs_show))
    if yards_hidden:
        extra.append(f"+{yards_hidden} yards")
    owners = isl.get("owners") or []
    own = f" · own {','.join(str(o) for o in owners)}" if owners else ""
    title = f"grid {iid} · {state} · {served:.0f}/{demand:.0f} MW ({share:.0%}){own}"
    if extra:
        title += "  (" + ", ".join(extra) + ")"
    ax.set_title(title, fontsize=8.4, fontweight="bold", color=col, loc="left")
    for spine in ax.spines.values():
        spine.set_color(col)
        spine.set_linewidth(1.4)
    ax.tick_params(length=0)


def _bottlenecks_panel(ax, flow: dict) -> None:
    rows = []
    for i, ld in enumerate(flow.get("loads") or []):
        demand = float(ld.get("demand_mw") or 0)
        served = float(ld.get("served_mw") or 0)
        deficit = max(0.0, demand - served)
        if deficit > 0 or ld.get("shed"):
            isl = ld.get("island")
            rows.append((f"L{i + 1}  " + (f"grid {isl}" if isl is not None else "no grid"), deficit,
                         served <= 0 and demand > 0))
    rows.sort(key=lambda r: -r[1])
    ax.set_title("unserved MW", fontsize=8, fontweight="bold", loc="left", color="#1a202c")
    if not rows:
        ax.set_axis_off()
        ax.text(0.02, 0.5, "no load is short", fontsize=8, color="#2f855a", va="center")
        return
    top = rows[:6][::-1]
    labels = [r[0] for r in top]
    vals = [r[1] for r in top]
    ax.barh(labels, vals, color=["#c53030" if r[2] else "#dd6b20" for r in top], height=0.58, zorder=2)
    ceiling = max(vals + [1.0])
    ax.set_xlim(0, ceiling * 1.38)
    for lbl, v, dark in zip(labels, vals, [r[2] for r in top]):
        ax.annotate(
            f"{v:.0f} MW" + (" dark" if dark else " short"),
            (v, lbl), xytext=(3, 0), textcoords="offset points", va="center", fontsize=6.2, clip_on=False,
        )
    ax.tick_params(labelsize=6.5)
    ax.grid(True, axis="x", lw=0.3, alpha=0.4)
    ax.set_xlabel("MW not served", fontsize=6.5)


def _yard_loading_panel(ax, flow: dict) -> None:
    yards = list(flow.get("yards") or [])
    items = []
    for i, y in enumerate(yards):
        mw = float(y.get("mw") or 0)
        rating = float(y.get("rating_mw") or 0)
        ratio = mw / rating if rating else 0.0
        kind = y.get("kind") or "yard"
        items.append((f"{kind}{i + 1}  g{y.get('island', '?')}", ratio, mw, rating))
    items.sort(key=lambda r: -r[1])
    ax.set_title("yard loading", fontsize=8, fontweight="bold", loc="left")
    if not items:
        ax.set_axis_off()
        ax.text(0.02, 0.5, "no yard loading in dump", fontsize=8, va="center")
        return
    top = items[:6][::-1]
    labels = [r[0] for r in top]
    ratios = [r[1] for r in top]
    colors = ["#c53030" if r > 1.0 else ("#dd6b20" if r >= 0.8 else "#805ad5") for r in ratios]
    ax.barh(labels, ratios, color=colors, height=0.58, zorder=2)
    ceiling = max(ratios + [1.0])
    ax.set_xlim(0, ceiling * 1.42)
    ax.axvline(0.8, color="#dd6b20", ls=":", lw=0.8, zorder=1)
    ax.axvline(1.0, color="#c53030", ls="--", lw=0.9, zorder=1)
    for lbl, ratio, mw, rating in zip(labels, ratios, [t[2] for t in top], [t[3] for t in top]):
        ax.annotate(
            f"{ratio:.0%}  {mw:.0f}/{rating:.0f}",
            (ratio, lbl), xytext=(3, 0), textcoords="offset points", va="center", fontsize=5.8, clip_on=False,
        )
    ax.tick_params(labelsize=6.2)
    ax.grid(True, axis="x", lw=0.3, alpha=0.4)
    ax.set_xlabel("MW / rating", fontsize=6.5)


def _line_loading_panel(ax, flow: dict) -> None:
    items = []
    for link in _links(flow):
        mw, rating = float(link[4]), _rating(link)
        ratio = mw / rating if rating else 0.0
        volt = _voltage(link)
        # Skip idle LV — they dominate and crush the panel into "node→node" mush.
        if volt == "Low" and ratio < 0.05:
            continue
        a = _end_name(flow, float(link[0]), float(link[1]), short=True)
        b = _end_name(flow, float(link[2]), float(link[3]), short=True)
        if a in ("node", "open end") and b in ("node", "open end"):
            label = f"{VOLT_SHORT.get(volt, volt)} trunk"
        else:
            label = f"{VOLT_SHORT.get(volt, volt)} {a}→{b}"
        items.append((label, ratio, mw, rating))
    items.sort(key=lambda r: -r[1])
    ax.set_title("line loading", fontsize=8, fontweight="bold", loc="left")
    if not items:
        ax.set_axis_off()
        ax.text(0.02, 0.5, "no loaded trunks", fontsize=8, va="center")
        return
    top = items[:5][::-1]
    labels = [r[0] for r in top]
    ratios = [r[1] for r in top]
    colors = ["#c53030" if r > 1.0 else ("#dd6b20" if r >= 0.8 else "#2b6cb0") for r in ratios]
    ax.barh(labels, ratios, color=colors, height=0.58, zorder=2)
    ceiling = max(ratios + [0.05, 1.0])
    ax.set_xlim(0, ceiling * 1.42)
    ax.axvline(0.8, color="#dd6b20", ls=":", lw=0.8, zorder=1)
    ax.axvline(1.0, color="#c53030", ls="--", lw=0.9, zorder=1)
    for lbl, ratio, mw, rating in zip(labels, ratios, [t[2] for t in top], [t[3] for t in top]):
        ax.annotate(
            f"{ratio:.0%}  {mw:.0f}/{rating:.0f}",
            (ratio, lbl), xytext=(3, 0), textcoords="offset points", va="center", fontsize=6.4, clip_on=False,
        )
    ax.tick_params(labelsize=6.8)
    ax.grid(True, axis="x", lw=0.3, alpha=0.4)
    ax.set_xlabel("MW / rating", fontsize=6.5)


def _pick_primary(islands: list[dict], live_ids: list) -> tuple[dict | None, list[dict]]:
    """Busiest live grid for the overview page; the rest go to the grids page."""
    if not islands:
        return None, []
    ranked = sorted(
        islands,
        key=lambda i: (
            0 if i["id"] in live_ids else 1,
            -(float(i.get("served_mw") or 0) + float(i.get("demand_mw") or 0)),
            -float(i.get("plants") or 0),
            -float(i.get("loads") or 0),
        ),
    )
    return ranked[0], ranked[1:]


def _title_bits(flow: dict, islands: list[dict], live_ids: list) -> str:
    served = float(flow.get("served_mw") or 0)
    demand = float(flow.get("demand_mw") or 0)
    yards = flow.get("yards") or []
    xfmrs = sum(1 for y in yards if y.get("kind") == "xfmr")
    sw_open = int(flow.get("switches_open") or 0)
    interconnect = float(flow.get("interconnect_mw") or 0)
    return (
        f"{len(islands)} grid(s), {len(live_ids)} live    "
        f"served {served:.0f} / {demand:.0f} MW    "
        f"lines {len(_links(flow))}    xfmr {xfmrs}    tripped {flow.get('tripped', 0)}"
        f"    switches open {sw_open}    interconnect {interconnect:.0f} MW"
    )


def _draw_overview(flow: dict, title: str, out: Path, power: dict | None,
                   nodes, edges, islands, live_ids) -> None:
    """Page 1 — map + one spacious primary-grid card. Never share the right column."""
    primary, rest = _pick_primary(islands, live_ids)
    fig = plt.figure(figsize=(22.0, 16.0))
    zoom_rect = [0.03, 0.035, 0.48, 0.25]
    window = _dense_window(flow, nodes, aspect=(zoom_rect[2] * 22.0) / (zoom_rect[3] * 16.0))
    map_ax = fig.add_axes([0.03, 0.42, 0.48, 0.50])
    _draw_map(map_ax, flow, power, nodes, islands, live_ids, quiet_box=window)
    # Zoom on the densest cluster: its callouts live here, not on the overview map.
    if window is not None:
        zoom = fig.add_axes(zoom_rect)
        _draw_map(zoom, flow, power, nodes, islands, live_ids, legend=False, view=window)
        zoom.set_title("zoom: densest cluster (dashed box above)", fontsize=8.5, fontweight="bold", loc="left")
        zoom.tick_params(labelsize=6.5)

    if primary is None:
        ax = fig.add_axes([0.55, 0.40, 0.40, 0.30])
        ax.set_axis_off()
        ax.text(
            0.04, 0.55,
            "No grid yet.\nA plant, a yard and a drop become one grid\nwhen the lines between them conduct.",
            fontsize=11, va="center",
        )
    else:
        # Generous vertical room for the one-line + trunk totals + generation.
        _schematic(
            fig.add_axes([0.545, 0.42, 0.43, 0.48]),
            flow, nodes, edges, primary, live_ids,
        )
        _line_rows(fig.add_axes([0.545, 0.315, 0.43, 0.09]), flow, primary["id"])
        _bars(fig.add_axes([0.545, 0.205, 0.43, 0.085]), primary, live_ids)
        if rest:
            extra = "   ".join(
                f"grid {i['id']}: {float(i.get('served_mw') or 0):.0f}/"
                f"{float(i.get('demand_mw') or 0):.0f} MW"
                for i in rest[:6]
            )
            fig.text(
                0.545, 0.162,
                f"+{len(rest)} more grid(s) on grids page — {extra}",
                fontsize=8.5, color="#2d3748",
            )

    # Tick labels hang left of each panel: leave them a gutter so they never sit on the panel before.
    _bottlenecks_panel(fig.add_axes([0.585, 0.035, 0.10, 0.095]), flow)
    _line_loading_panel(fig.add_axes([0.745, 0.035, 0.085, 0.095]), flow)
    _yard_loading_panel(fig.add_axes([0.89, 0.035, 0.085, 0.095]), flow)

    fig.suptitle(
        f"{title}    {_title_bits(flow, islands, live_ids)}",
        fontsize=11, fontweight="bold", x=0.03, ha="left",
    )
    out.parent.mkdir(parents=True, exist_ok=True)
    savefig(fig, out, close=False, dpi=140)
    plt.close(fig)
    print(f"wrote {out}")


def _draw_grids_page(flow: dict, title: str, out: Path,
                     nodes, edges, islands, live_ids) -> None:
    """Page 2 — every island gets its own full-width band (never stacked into a barcode)."""
    if not islands:
        return
    # Band height in inches grows with the rows the one-line draws (about 0.62" per load row),
    # so a grid with 8 drops never squeezes its labels into each other.
    def rows_of(isl) -> int:
        n_loads = sum(1 for ld in flow.get("loads") or [] if ld.get("island") == isl["id"])
        return max(3, min(n_loads, MAX_SCHEMATIC_LOADS))

    bands = [max(3.6, 0.62 * rows_of(isl) + 1.8) for isl in islands]
    head, foot, gap = 0.9, 0.3, 0.35
    height = head + foot + sum(bands) + gap * (len(bands) - 1)
    fig = plt.figure(figsize=(20.0, height))
    fig.suptitle(
        f"{title} — grids detail    {_title_bits(flow, islands, live_ids)}",
        fontsize=11, fontweight="bold", x=0.03, ha="left", y=1 - 0.35 / height,
    )
    top_in = height - head
    for isl, band in zip(islands, bands):
        y0_in = top_in - band
        def frac(v_in: float) -> float:
            return v_in / height
        # One-line: the band less room for its title above and column labels below.
        _schematic(
            fig.add_axes([0.04, frac(y0_in + 0.45), 0.55, frac(band - 0.85)]),
            flow, nodes, edges, isl, live_ids,
        )
        # Right: trunk totals on top (1.5"), generation bars below (the rest), 0.5" apart.
        bars_h = max(1.2, band - 1.5 - 0.5 - 0.7)
        _line_rows(fig.add_axes([0.63, frac(y0_in + band - 1.6), 0.33, frac(1.4)]), flow, isl["id"])
        _bars(fig.add_axes([0.63, frac(y0_in + 0.55), 0.33, frac(bars_h)]), isl, live_ids)
        top_in = y0_in - gap
    out.parent.mkdir(parents=True, exist_ok=True)
    savefig(fig, out, close=False, dpi=140)
    plt.close(fig)
    print(f"wrote {out}")


_STATUS_ROW_COLOUR = {
    "DARK": "#fed7d7",
    "shed": "#feebc8",
    "rationed": "#fefcbf",
    "OVER": "#fed7d7",
    "hot": "#feebc8",
    "open": "#e2e8f0",
}


def _draw_table(ax, headers: list[str], rows: list[list[str]], title: str,
                col_widths: list[float] | None = None,
                status_col: int | None = None) -> None:
    ax.set_axis_off()
    ax.set_title(title, fontsize=10, fontweight="bold", loc="left", pad=6)
    if not rows:
        ax.text(0.02, 0.5, "(empty)", fontsize=9, color="#718096", va="center")
        return
    table = ax.table(
        cellText=rows,
        colLabels=headers,
        loc="upper left",
        cellLoc="left",
        colWidths=col_widths,
    )
    table.auto_set_font_size(False)
    table.set_fontsize(7.4)
    table.scale(1.0, 1.28)
    for (r, c), cell in table.get_celld().items():
        cell.set_edgecolor("#e2e8f0")
        if r == 0:
            cell.set_facecolor("#edf2f7")
            cell.set_text_props(fontweight="bold")
            continue
        status = rows[r - 1][status_col] if status_col is not None else None
        tint = _STATUS_ROW_COLOUR.get(status or "")
        if tint:
            cell.set_facecolor(tint)
        elif r % 2 == 0:
            cell.set_facecolor("#f7fafc")


def _draw_roster_page(flow: dict, title: str, out: Path, islands: list[dict], live_ids: list) -> None:
    """Page 3 — every load, yard and HV/MV trunk as readable tables (the detail pack)."""
    fig = plt.figure(figsize=(22.0, 16.5))
    fig.suptitle(
        f"{title} — roster detail    {_title_bits(flow, islands, live_ids)}",
        fontsize=11, fontweight="bold", x=0.03, ha="left",
    )

    # --- Island KPI strip ---
    kpi = fig.add_axes([0.03, 0.88, 0.94, 0.08])
    kpi.set_axis_off()
    cards = []
    for isl in islands:
        iid = isl["id"]
        served = float(isl.get("served_mw") or 0)
        demand = float(isl.get("demand_mw") or 0)
        share = served / demand if demand else 0.0
        owners = isl.get("owners") or []
        state = "LIVE" if iid in live_ids else "DEAD"
        supply = isl.get("supply_mw") or {}
        mix = "  ".join(f"{k} {float(v):.0f}" for k, v in sorted(supply.items()))
        cards.append(
            f"grid {iid} [{state}]  {served:.1f}/{demand:.1f} MW ({share:.0%})  "
            f"plants {isl.get('plants', 0)}  loads {isl.get('loads', 0)}  "
            f"shed {float(isl.get('shed_mw') or 0):.1f}  "
            f"own {owners or '—'}  supply {mix or '—'}"
        )
    kpi.text(0.0, 0.55, "\n".join(cards[:6]), fontsize=8.6, family="monospace", va="center",
             transform=kpi.transAxes, color="#1a202c")

    # --- Load roster (all loads, ranked) ---
    loads = list(flow.get("loads") or [])
    loads_sorted = sorted(
        enumerate(loads),
        key=lambda t: (
            0 if float(t[1].get("demand_mw") or 0) > 0 and float(t[1].get("served_mw") or 0) <= 0 else 1,
            0 if t[1].get("shed") else 1,
            -float(t[1].get("demand_mw") or 0),
        ),
    )
    load_rows = []
    for i, ld in loads_sorted:
        dem = float(ld.get("demand_mw") or 0)
        srv = float(ld.get("served_mw") or 0)
        ratio = srv / dem if dem else 0.0
        if dem <= 0 and srv <= 0:
            status = "idle"
        elif srv <= 0:
            status = "DARK"
        elif ld.get("shed"):
            status = "shed"
        elif ratio < 0.99:
            status = "rationed"
        else:
            status = "ok"
        load_rows.append([
            f"L{i + 1}",
            str(ld.get("island", "?")),
            f"{dem:.2f}",
            f"{srv:.2f}",
            f"{ratio:.0%}",
            status,
            f"({float(ld.get('x') or 0):.0f},{float(ld.get('z') or 0):.0f})",
        ])
    n_load_show = min(len(load_rows), 32)
    _draw_table(
        fig.add_axes([0.03, 0.38, 0.46, 0.48]),
        ["load", "grid", "demand", "served", "%", "status", "xz"],
        load_rows[:n_load_show],
        f"loads ({len(loads)} total, showing {n_load_show}"
        + (f", +{len(loads) - n_load_show} more" if len(loads) > n_load_show else "")
        + ") — dark/shed first",
        col_widths=[0.08, 0.08, 0.12, 0.12, 0.08, 0.14, 0.22],
        status_col=5,
    )

    # --- Yard table (hottest first) ---
    yards = list(flow.get("yards") or [])

    def _yard_ratio(y: dict) -> float:
        rating = float(y.get("rating_mw") or 0)
        return float(y.get("mw") or 0) / rating if rating else 0.0

    yard_rows = []
    for orig_i, y in sorted(
        enumerate(yards),
        key=lambda t: (-(1 if _yard_ratio(t[1]) > 1 else 0), -_yard_ratio(t[1])),
    ):
        mw = float(y.get("mw") or 0)
        rating = float(y.get("rating_mw") or 0)
        ratio = _yard_ratio(y)
        state = "OVER" if ratio > 1.0 else ("hot" if ratio >= 0.8 else "ok")
        yard_rows.append([
            f"{y.get('kind') or 'yard'}{orig_i + 1}",
            str(y.get("island", "?")),
            f"{mw:.2f}",
            f"{rating:.0f}",
            f"{ratio:.0%}",
            state,
            f"({float(y.get('x') or 0):.0f},{float(y.get('z') or 0):.0f})",
        ])
    _draw_table(
        fig.add_axes([0.52, 0.62, 0.45, 0.24]),
        ["yard", "grid", "MW", "rating", "%", "state", "xz"],
        yard_rows[:12],
        f"yards ({len(yards)}) — hottest first",
        col_widths=[0.14, 0.08, 0.12, 0.12, 0.08, 0.12, 0.22],
        status_col=5,
    )

    # --- Plant table ---
    plants = list(flow.get("plants") or [])
    plant_rows = []
    for p in sorted(plants, key=lambda p: -float(p.get("dispatched_mw") or 0)):
        avail = float(p.get("available_mw") or 0)
        disp = float(p.get("dispatched_mw") or 0)
        fuel = p.get("fuel_cover")
        plant_rows.append([
            f"{p.get('type') or 'plant'}",
            str(p.get("island", "?")),
            f"{disp:.1f}",
            f"{avail:.1f}",
            f"{(disp / avail if avail else 0):.0%}",
            f"{float(fuel):.0%}" if fuel is not None else "—",
            f"({float(p.get('x') or 0):.0f},{float(p.get('z') or 0):.0f})",
        ])
    _draw_table(
        fig.add_axes([0.52, 0.38, 0.45, 0.22]),
        ["plant", "grid", "disp", "avail", "duty", "fuel", "xz"],
        plant_rows,
        f"plants ({len(plants)}) — duty = dispatched/available",
        col_widths=[0.14, 0.08, 0.12, 0.12, 0.10, 0.10, 0.22],
    )

    # --- HV/MV trunks ---
    trunk_rows = []
    for link in sorted(_links(flow), key=_rank_link):
        volt = _voltage(link)
        if volt == "Low":
            continue
        mw, rating = float(link[4]), _rating(link)
        load = mw / rating if rating else 0.0
        a = _end_name(flow, float(link[0]), float(link[1]), short=True)
        b = _end_name(flow, float(link[2]), float(link[3]), short=True)
        if a in ("node", "open end") and b in ("node", "open end"):
            a = f"({float(link[0]):.0f},{float(link[1]):.0f})"
            b = f"({float(link[2]):.0f},{float(link[3]):.0f})"
        owner = link[8] if len(link) > 8 else "?"
        isl = link[5] if len(link) > 5 else "?"
        trunk_rows.append([
            VOLT_SHORT.get(volt, volt[:2]),
            f"{a} → {b}",
            f"{mw:.1f}",
            f"{rating:.0f}",
            f"{load:.0%}",
            "open" if mw <= 0 else ("OVER" if load > 1 else "live"),
            str(isl),
            str(owner),
        ])
        if len(trunk_rows) >= 18:
            break
    _draw_table(
        fig.add_axes([0.03, 0.04, 0.94, 0.32]),
        ["V", "trunk", "MW", "rating", "%", "state", "grid", "own"],
        trunk_rows,
        f"HV/MV trunks (top {len(trunk_rows)} by hot/live/voltage — LV drops omitted)",
        col_widths=[0.05, 0.42, 0.08, 0.08, 0.07, 0.08, 0.07, 0.07],
        status_col=5,
    )

    out.parent.mkdir(parents=True, exist_ok=True)
    savefig(fig, out, close=False, dpi=140)
    plt.close(fig)
    print(f"wrote {out}")


def draw(flow: dict, title: str, out: Path, power: dict | None = None) -> None:
    """Overview + grids page + roster detail page."""
    nodes, edges, islands = _prepare(flow)
    live_ids = [i["id"] for i in islands if i.get("plants")]
    _draw_overview(flow, title, out, power, nodes, edges, islands, live_ids)
    try:  # interactive page next to the PNG (opt-in chart list; needs plotly)
        from power_network_html import write as write_html

        print(f"wrote {write_html(flow, title, out.with_suffix('.html'), power)}")
    except ImportError:
        pass
    if len(islands) > 1:
        grids_out = out.with_name(out.stem.replace("_network", "") + "_grids.png")
        if grids_out == out:
            grids_out = out.with_name(out.stem + "_grids.png")
        _draw_grids_page(flow, title, grids_out, nodes, edges, islands, live_ids)
    roster_out = out.with_name(out.stem.replace("_network", "") + "_roster.png")
    if roster_out == out:
        roster_out = out.with_name(out.stem + "_roster.png")
    _draw_roster_page(flow, title, roster_out, islands, live_ids)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", type=Path)
    ap.add_argument("--label", default="")
    ap.add_argument("-o", "--out", type=Path, default=None)
    a = ap.parse_args()
    data = json.loads(a.dump.read_text(encoding="utf-8"))
    flow = section(data, "power_flow")
    if not flow or not flow.get("present", True):
        raise SystemExit(f"{a.dump}: no power_flow section")
    label = a.label or data.get("stage") or a.dump.stem
    out = a.out or (charts_dir("power", label) / "power_network.png")
    draw(flow, str(label), out, section(data, "power"))


if __name__ == "__main__":
    main()
