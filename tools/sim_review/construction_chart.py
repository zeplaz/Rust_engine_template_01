"""Construction funnel + queue chart from the debug dump's `construction_sites` section
(`src/dev/sim_run_dump_construction.rs`), joined with `logistics_legs` for supply routes.
Counts only, no verdicts.

    python tools/sim_review/construction_chart.py [DUMP] [--label L]

Left: terrain, sites by phase (hollow amber = waiting materials with the delivered fraction as a
ring, teal = building, red edge = damaged, green = operational), leader lines from each
supplying site (green reachable, red dashed unreachable).
Right: sim ticks per phase per unfinished site (blocker tag), material fulfilment heatmap for the
most stalled sites, funnel counts.
Writes charts/construction/<label>/construction.png.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np
from matplotlib.lines import Line2D
from matplotlib.patches import Rectangle, Wedge

from chart_out import save, savefig
from chart_style import AMBER, GREEN, INK, LABEL_PAD, RED, SLATE, TEAL, header, no_data, style_bars, style_map

REPO = Path(__file__).resolve().parents[2]

WAITING = {"Planned", "Surveying", "Clearing", "Foundation"}
BUILDING = {"UnderConstruction", "Provisioning"}
DONE = {"Operational"}
HURT = {"Damaged", "Offline", "Abandoned"}
PHASE_COLOUR = {"Planned": SLATE, "Surveying": "#a0aec0", "Clearing": "#d69e2e", "Foundation": AMBER,
                "UnderConstruction": TEAL, "Provisioning": "#38b2ac", "Operational": GREEN,
                "Damaged": RED, "Offline": "#9b2c2c", "Abandoned": "#4a5568"}
MATERIALS = ["Concrete", "Steel", "Diesel", "Machinery"]


def delivered_ratio(s: dict) -> float:
    rs = [min(1.0, m["delivered"] / m["required"]) for m in s.get("materials", []) if m["required"] > 0]
    return min(rs) if rs else 1.0


def inbound_legs(legs: dict, site_id) -> list[dict]:
    return [r for r in legs.get("rows", []) if site_id is not None and r.get("to") == site_id]


def blocker(s: dict, legs: dict) -> str:
    if s["phase"] in DONE:
        return "done"
    if s["phase"] in HURT:
        return "damaged"
    inb = inbound_legs(legs, s.get("site_id"))
    short = delivered_ratio(s) < 1.0
    if short and inb and not any(r["reachable"] for r in inb):
        return "no route"
    if short and s.get("site_id") is not None and not inb:
        return "no supplier"
    if short:
        return "materials"
    return "building"


BLOCKER_COLOUR = {"no route": RED, "no supplier": RED, "materials": AMBER, "building": GREEN,
                  "damaged": RED, "done": GREEN}


def draw_terrain(ax, d: dict):
    field = ((d.get("logistics_legs") or {}).get("field") or {}).get("overview")
    if not field:
        return
    from chart_legs import draw_field
    draw_field(ax, field)


def draw_map(ax, sites: list[dict], legs: dict) -> None:
    pos = {s["id"]: s["tile"] for s in legs.get("sites", [])}
    pts = []
    for s in sites:
        if not s.get("tile"):
            continue
        x, z = s["tile"]
        pts.append((x, z))
        for r in inbound_legs(legs, s.get("site_id")):
            src = r.get("from_tile") or pos.get(r["from"])
            if not src:
                continue
            ok = r["reachable"]
            ax.plot([src[0], x], [src[1], z], color=GREEN if ok else RED, lw=0.9 if ok else 1.3,
                    ls="-" if ok else "--", alpha=0.75, zorder=3)
            pts.append(tuple(src))
        half = max(1.5, np.sqrt(s.get("footprint_tiles", 4)) / 2)
        ph = s["phase"]
        if ph in WAITING:
            ax.add_patch(Rectangle((x - half, z - half), 2 * half, 2 * half, fill=False, ec=AMBER, lw=1.8, zorder=5))
            frac = delivered_ratio(s)
            ax.add_patch(Wedge((x, z), half * 0.8, 90 - 360 * frac, 90, fc=AMBER, alpha=0.7, zorder=6))
        else:
            fc = TEAL if ph in BUILDING else (GREEN if ph in DONE else "white")
            ec = RED if (ph in HURT or (s.get("damage_stage") not in (None, "Intact"))) else INK
            ax.add_patch(Rectangle((x - half, z - half), 2 * half, 2 * half, fc=fc, ec=ec, lw=1.8, zorder=5))
        if ph not in DONE:
            prog = s.get("progress")
            tag = f"{s['construction_id']} {s['archetype']}"
            tag += f" {prog:.0%}" if prog is not None and ph in BUILDING else f" mat {delivered_ratio(s):.0%}"
            if s.get("damage_stage") not in (None, "Intact"):
                tag += f" [{s['damage_stage']}]"
            ax.annotate(tag, (x, z), xytext=(6, 6), textcoords="offset points", fontsize=6.5, zorder=8,
                        bbox=dict(fc="white", ec="none", alpha=0.8, pad=1))
    if pts:
        xs, zs = [p[0] for p in pts], [p[1] for p in pts]
        pad = max(8.0, 0.08 * max(max(xs) - min(xs), max(zs) - min(zs)))
        ax.set_xlim(min(xs) - pad, max(xs) + pad)
        ax.set_ylim(min(zs) - pad, max(zs) + pad)
    style_map(ax)
    ax.legend(handles=[
        Line2D([], [], marker="s", ls="", mfc="none", mec=AMBER, mew=1.8, ms=10, label="waiting (wedge = materials in)"),
        Line2D([], [], marker="s", ls="", mfc=TEAL, mec=INK, ms=10, label="building"),
        Line2D([], [], marker="s", ls="", mfc=GREEN, mec=INK, ms=10, label="operational"),
        Line2D([], [], marker="s", ls="", mfc="white", mec=RED, mew=1.8, ms=10, label="damaged"),
        Line2D([], [], color=GREEN, lw=1, label="supply leg reachable"),
        Line2D([], [], color=RED, lw=1.3, ls="--", label="supply leg unreachable"),
    ], loc="upper left", fontsize=7, framealpha=0.9)


def draw_phase_time(ax, sites: list[dict], legs: dict) -> None:
    ax.set_title("sim ticks per phase, unfinished sites (longest first) — tag = blocker", fontsize=9, loc="left")
    rows = [s for s in sites if s["phase"] not in DONE]
    if not rows:
        no_data(ax, "every site operational")
        return
    rows.sort(key=lambda s: sum((s.get("ticks_by_phase") or {}).values()), reverse=True)
    rows = rows[:10][::-1]
    top = max(sum((s.get("ticks_by_phase") or {}).values()) for s in rows) or 1
    for i, s in enumerate(rows):
        left = 0
        for ph, t in (s.get("ticks_by_phase") or {}).items():
            ax.barh(i, t, left=left, color=PHASE_COLOUR.get(ph, SLATE), height=0.6, ec="white", lw=0.4)
            left += t
        b = blocker(s, legs)
        ax.text(left + top * 0.015, i, f"{left} [{b}]", va="center", fontsize=6.5, color=BLOCKER_COLOUR.get(b, INK))
    ax.set_yticks(range(len(rows)), [f"{s['construction_id']} {s['archetype']}" for s in rows])
    ax.set_xlim(0, top * LABEL_PAD)
    style_bars(ax, "sim ticks (segment colour = phase)")
    seen = sorted({ph for s in rows for ph in (s.get("ticks_by_phase") or {})}, key=list(PHASE_COLOUR).index)
    ax.legend(handles=[Rectangle((0, 0), 1, 1, color=PHASE_COLOUR[p]) for p in seen], labels=seen,
              fontsize=6, ncol=min(4, len(seen)) or 1, loc="lower right", frameon=False)


def draw_material_heat(ax, sites: list[dict]) -> None:
    ax.set_title("materials delivered / required, most stalled sites", fontsize=9, loc="left")
    rows = [s for s in sites if s["phase"] not in DONE and s.get("materials")]
    if not rows:
        no_data(ax, "no open material bills")
        return
    rows.sort(key=delivered_ratio)
    rows = rows[:8]
    grid = np.full((len(rows), len(MATERIALS)), np.nan)
    for i, s in enumerate(rows):
        for m in s["materials"]:
            if m["cargo"] in MATERIALS and m["required"] > 0:
                grid[i, MATERIALS.index(m["cargo"])] = min(1.0, m["delivered"] / m["required"])
    ax.imshow(np.ma.masked_invalid(grid), cmap="RdYlGn", vmin=0, vmax=1, aspect="auto")
    for i in range(grid.shape[0]):
        for j in range(grid.shape[1]):
            v = grid[i, j]
            ax.text(j, i, "—" if np.isnan(v) else f"{v:.0%}", ha="center", va="center", fontsize=7, color=INK)
    ax.set_xticks(range(len(MATERIALS)), MATERIALS, fontsize=7)
    ax.set_yticks(range(len(rows)), [f"{s['construction_id']} {s['archetype']}" for s in rows], fontsize=7)


def draw_funnel(ax, sites: list[dict]) -> None:
    ax.set_title("funnel", fontsize=9, loc="left")
    stages = [("waiting", WAITING, AMBER), ("building", BUILDING, TEAL), ("operational", DONE, GREEN),
              ("damaged / offline", HURT, RED)]
    vals = [sum(1 for s in sites if s["phase"] in ph) for _, ph, _ in stages]
    ax.barh([n for n, _, _ in stages][::-1], vals[::-1], color=[c for *_, c in stages][::-1], height=0.6)
    top = max(vals) or 1
    ax.set_xlim(0, top * LABEL_PAD)
    for y, v in enumerate(vals[::-1]):
        ax.text(v + top * 0.015, y, str(v), va="center", fontsize=7)
    style_bars(ax, "sites")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", nargs="?", type=Path, default=REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--label", default="latest")
    ap.add_argument("-o", "--out", type=Path)
    a = ap.parse_args()
    d = json.loads(a.dump.read_text(encoding="utf-8"))
    cs = d.get("construction_sites")
    if not cs:
        raise SystemExit("no construction_sites section in dump (rebuild with the dump section, rerun)")
    sites, legs = cs.get("sites", []), d.get("logistics_legs") or {}
    fig = plt.figure(figsize=(17, 9.5))
    gs = fig.add_gridspec(3, 2, width_ratios=[0.54, 0.46], height_ratios=[1.2, 1.0, 0.55], wspace=0.28, hspace=0.55)
    ax_map = fig.add_subplot(gs[:, 0])
    draw_terrain(ax_map, d)
    draw_map(ax_map, sites, legs)
    draw_phase_time(fig.add_subplot(gs[0, 1]), sites, legs)
    draw_material_heat(fig.add_subplot(gs[1, 1]), sites)
    draw_funnel(fig.add_subplot(gs[2, 1]), sites)
    blockers = [blocker(s, legs) for s in sites if s["phase"] not in DONE]
    scene = (d.get("launch") or {}).get("test_scene", a.dump.stem)
    open_n = len(blockers)
    worst = max(set(blockers), key=blockers.count) if blockers else "none"
    header(fig, f"construction — {scene} tick {cs.get('tick')}",
           f"{len(sites)} sites, {sum(s['phase'] in DONE for s in sites)} operational, {open_n} open",
           f"no route {blockers.count('no route')}, short materials {blockers.count('materials')}, top blocker {worst}")
    if a.out:
        a.out.parent.mkdir(parents=True, exist_ok=True)
        savefig(fig, a.out, close=False, dpi=110, bbox_inches="tight")
        plt.close(fig)
        out = a.out
    else:
        out = save(fig, "construction", "construction.png", a.label)
    print(json.dumps({"chart": str(out)}))


if __name__ == "__main__":
    main()
