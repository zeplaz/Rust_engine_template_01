"""Stage grid for the power town run: one network panel per MarkStage snap.

Reads `power_stages.stages[]` (each a compact `power_flow` value with `stage` / `tick`),
or a directory of per-stage JSON dumps. Writes `charts/power/power_town/stage_grid.png`
plus optional per-stage `p*_network.png` / `*_roster.png`.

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
from matplotlib.collections import LineCollection  # noqa: E402

from chart_out import charts_dir, savefig  # noqa: E402
from power_flow_chart import VOLTAGE_COLOURS, section  # noqa: E402
from power_network_chart import (  # noqa: E402
    VOLT_SHORT,
    _links,
    _rating,
    _voltage,
    draw,
)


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


def _draw_stage_map(ax, flow: dict) -> None:
    """Real HV/MV skeleton + every plant/load/yard — not a sparse scatter."""
    segs: list = []
    colours: list = []
    widths: list = []
    xs: list[float] = []
    zs: list[float] = []
    for link in _links(flow):
        volt = _voltage(link)
        mw = float(link[4])
        # Draw HV/MV always; LV only when carrying so the map stays readable.
        if volt == "Low" and mw <= 0:
            continue
        x0, z0, x1, z1 = float(link[0]), float(link[1]), float(link[2]), float(link[3])
        segs.append([(x0, z0), (x1, z1)])
        colours.append(VOLTAGE_COLOURS.get(volt, "#a0aec0"))
        rating = _rating(link)
        load = mw / rating if rating else 0.0
        base = {"High": 2.4, "Medium": 1.6, "Low": 0.7}.get(volt, 1.0)
        widths.append(base * (1.35 if load > 0.8 else 1.0) if mw > 0 else max(0.5, base * 0.45))
        xs.extend([x0, x1])
        zs.extend([z0, z1])
    if segs:
        ax.add_collection(LineCollection(segs, colors=colours, linewidths=widths, alpha=0.85, zorder=1))

    plants = flow.get("plants") or []
    loads = flow.get("loads") or []
    yards = flow.get("yards") or []
    if plants:
        px = [float(p["x"]) for p in plants]
        pz = [float(p["z"]) for p in plants]
        ax.scatter(px, pz, c="#2f855a", s=42, marker="o", zorder=4, edgecolors="white", linewidths=0.5)
        xs.extend(px)
        zs.extend(pz)
        for p in plants:
            ax.annotate(
                f"{p.get('type') or 'P'[:1]} {float(p.get('dispatched_mw') or 0):.0f}",
                (float(p["x"]), float(p["z"])),
                textcoords="offset points", xytext=(0, 6),
                ha="center", fontsize=6.2, color="#22543d", fontweight="bold", zorder=5,
            )
    if loads:
        colours = [
            "#c53030" if float(ld.get("served_mw") or 0) <= 0 and float(ld.get("demand_mw") or 0) > 0
            else ("#dd6b20" if ld.get("shed") else "#2b6cb0")
            for ld in loads
        ]
        lx = [float(ld["x"]) for ld in loads]
        lz = [float(ld["z"]) for ld in loads]
        ax.scatter(lx, lz, c=colours, s=18, marker="s", zorder=3, alpha=0.9)
        xs.extend(lx)
        zs.extend(lz)
    for y in yards:
        kind = y.get("kind") or "yard"
        ax.scatter(
            [float(y["x"])], [float(y["z"])],
            c="#805ad5" if kind == "xfmr" else "#3182ce",
            s=28 if kind == "xfmr" else 20,
            marker="D" if kind == "xfmr" else "s",
            zorder=4, edgecolors="white", linewidths=0.4,
        )
        xs.append(float(y["x"]))
        zs.append(float(y["z"]))

    ax.set_aspect("equal", adjustable="datalim")
    ax.tick_params(labelsize=6)
    if xs and zs:
        pad = max((max(xs) - min(xs)), (max(zs) - min(zs)), 200.0) * 0.08
        ax.set_xlim(min(xs) - pad, max(xs) + pad)
        ax.set_ylim(min(zs) - pad, max(zs) + pad)
    ax.set_facecolor("#f7fafc")


def _stage_kpi_lines(flow: dict) -> list[str]:
    islands = flow.get("islands") or []
    live = sum(1 for isl in islands if isl.get("plants"))
    served = float(flow.get("served_mw") or 0)
    demand = float(flow.get("demand_mw") or 0)
    shed = float(flow.get("shed_mw") or 0)
    plants = flow.get("plants") or []
    loads = flow.get("loads") or []
    yards = flow.get("yards") or []
    xfmrs = sum(1 for y in yards if y.get("kind") == "xfmr")
    dark = sum(
        1 for ld in loads
        if float(ld.get("demand_mw") or 0) > 0 and float(ld.get("served_mw") or 0) <= 0
    )
    hv = mv = lv = 0
    for link in _links(flow):
        volt = _voltage(link)
        if float(link[4]) <= 0:
            continue
        if volt == "High":
            hv += 1
        elif volt == "Medium":
            mv += 1
        else:
            lv += 1
    mix = {}
    for p in plants:
        t = str(p.get("type") or "plant")
        mix[t] = mix.get(t, 0.0) + float(p.get("dispatched_mw") or 0)
    mix_s = "  ".join(f"{k} {v:.0f}" for k, v in sorted(mix.items())) or "—"
    return [
        f"{len(islands)} grid(s) · {live} live",
        f"served {served:.0f}/{demand:.0f} MW",
        f"shed {shed:.0f}   dark loads {dark}/{len(loads)}",
        f"plants {len(plants)}  yards {len(yards)}  xfmr {xfmrs}",
        f"live lines HV {hv}  MV {mv}  LV {lv}",
        f"trip {flow.get('tripped', 0)}  sw-open {flow.get('switches_open', 0)}",
        f"dispatch {mix_s}",
    ]


def draw_stage_grid(stages: list[dict], out: Path, label: str) -> None:
    if not stages:
        raise SystemExit("no power stages to chart")
    n = len(stages)
    cols = min(2, n)
    rows = (n + cols - 1) // cols
    fig, axes = plt.subplots(rows, cols, figsize=(11.0 * cols, 7.2 * rows), squeeze=False)
    for i, st in enumerate(stages):
        ax = axes[i // cols][i % cols]
        flow = st["flow"]
        tick = st.get("tick")
        ax.set_axis_off()
        ax.text(
            0.02, 0.97,
            f"{st['name']}" + (f"  @ tick {tick}" if tick is not None else ""),
            transform=ax.transAxes, fontsize=12, fontweight="bold", va="top",
        )
        kpi = "\n".join(_stage_kpi_lines(flow))
        ax.text(
            0.02, 0.88, kpi,
            transform=ax.transAxes, fontsize=8.2, va="top", family="monospace",
            color="#2d3748", linespacing=1.35,
        )
        # Voltage legend chips
        ax.text(
            0.02, 0.02,
            "  ".join(f"{VOLT_SHORT[v]}={v[0]}" for v in ("High", "Medium", "Low")),
            transform=ax.transAxes, fontsize=7, color="#718096",
        )
        inset = ax.inset_axes([0.34, 0.06, 0.64, 0.86])
        _draw_stage_map(inset, flow)
        inset.set_title("HV/MV skeleton + loads", fontsize=7.5, loc="left", pad=2)
    for j in range(n, rows * cols):
        axes[j // cols][j % cols].set_axis_off()
    fig.suptitle(f"{label} — power town stages (detail map)", fontsize=13, fontweight="bold")
    out.parent.mkdir(parents=True, exist_ok=True)
    savefig(fig, out, close=False, dpi=140, bbox_inches="tight")
    plt.close(fig)
    print(f"wrote {out}")


def draw_event_strip(stages: list[dict], out: Path, label: str) -> None:
    """Island count + switch-open timeline — split/merge readable at a glance."""
    if not stages:
        return
    names = [str(s["name"]) for s in stages]
    islands = [int((s["flow"].get("island_count") or len(s["flow"].get("islands") or []))) for s in stages]
    live = [
        int(s["flow"].get("live_islands") or sum(1 for i in (s["flow"].get("islands") or []) if i.get("plants")))
        for s in stages
    ]
    sw_open = [int(s["flow"].get("switches_open") or 0) for s in stages]
    served = [float(s["flow"].get("served_mw") or 0) for s in stages]
    demand = [float(s["flow"].get("demand_mw") or 0) for s in stages]
    shed = [float(s["flow"].get("shed_mw") or 0) for s in stages]
    dark = [
        sum(
            1 for ld in (s["flow"].get("loads") or [])
            if float(ld.get("demand_mw") or 0) > 0 and float(ld.get("served_mw") or 0) <= 0
        )
        for s in stages
    ]

    fig, (ax0, ax1, ax2) = plt.subplots(
        3, 1, figsize=(13.0, 8.2), sharex=True,
        gridspec_kw={"height_ratios": [2.0, 1.4, 1.2]},
    )
    x = list(range(len(names)))
    ax0.step(x, islands, where="mid", color="#2b6cb0", lw=2.4, label="islands")
    ax0.step(x, live, where="mid", color="#2f855a", lw=2.0, ls="--", label="live")
    ax0.fill_between(x, islands, step="mid", alpha=0.12, color="#2b6cb0")
    for i in range(1, len(islands)):
        if islands[i] > islands[i - 1]:
            ax0.annotate("split", (i, islands[i]), textcoords="offset points", xytext=(0, 8),
                         ha="center", fontsize=8, color="#c53030", fontweight="bold")
        elif islands[i] < islands[i - 1]:
            ax0.annotate("merge", (i, islands[i]), textcoords="offset points", xytext=(0, 8),
                         ha="center", fontsize=8, color="#2f855a", fontweight="bold")
    # Stage dumps that carry power_events: mark strikes even when island count is flat.
    for i, st in enumerate(stages):
        kinds = {str(e.get("kind") or "") for e in (st["flow"].get("power_events") or [])}
        if "strike" in kinds:
            y = islands[i] if i < len(islands) else 1
            ax0.annotate("strike", (i, y), textcoords="offset points", xytext=(0, -14),
                         ha="center", fontsize=8, color="#744210", fontweight="bold")
    ax0.set_ylabel("grids")
    ax0.set_ylim(0, max(islands + live + [1]) + 1.2)
    ax0.legend(loc="upper left", fontsize=8)
    ax0.set_title(f"{label} — island split / merge", fontsize=11, fontweight="bold", loc="left")
    ax0.grid(True, lw=0.3, alpha=0.4)

    ax1.bar(x, served, color="#38a169", alpha=0.75, width=0.55, label="served MW")
    ax1.plot(x, demand, color="#2b6cb0", lw=2.0, marker="o", ms=5, label="demand MW")
    if any(shed):
        ax1.bar(x, shed, bottom=served, color="#c53030", alpha=0.55, width=0.55, label="shed MW")
    ax1.set_ylabel("MW")
    ax1.legend(loc="upper left", fontsize=8)
    ax1.grid(True, lw=0.3, alpha=0.4)

    ax2.bar(x, sw_open, color="#c53030", alpha=0.7, width=0.4, label="switches open")
    ax2.plot(x, dark, color="#dd6b20", lw=2.0, marker="s", ms=5, label="dark loads")
    ax2.set_ylabel("count")
    ax2.set_xticks(x, names, rotation=15, ha="right", fontsize=8)
    ax2.legend(loc="upper left", fontsize=8)
    ax2.grid(True, lw=0.3, alpha=0.4)

    # Prefer operator-readable kinds; drop bootstrap "islands 0 → N" noise if still present.
    def _keep(e: dict) -> bool:
        kind = str(e.get("kind") or "")
        detail = str(e.get("detail") or "")
        if kind in ("split", "merge") and "islands 0 →" in detail:
            return False
        return kind in ("split", "merge", "strike", "trip", "reclose", "switch_open", "switch_close", "switch_no")

    last_events = [e for e in (stages[-1]["flow"].get("power_events") or []) if _keep(e)][:10]
    if last_events:
        lines = " · ".join(f"{e.get('kind')}:{e.get('detail')}" for e in reversed(last_events))
        fig.text(0.02, 0.01, f"recent events: {lines}", fontsize=7.2, color="#4a5568")

    out.parent.mkdir(parents=True, exist_ok=True)
    savefig(fig, out, close=False, dpi=140, bbox_inches="tight")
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
    draw_event_strip(stages, out_dir / "event_strip.png", a.label)
    if a.no_per_stage:
        return
    for i, st in enumerate(stages):
        slug = "".join(c if c.isalnum() or c in "-_" else "_" for c in str(st["name"])).strip("_") or f"s{i}"
        draw(st["flow"], f"{a.label} · {st['name']}", out_dir / f"{slug}_network.png")


if __name__ == "__main__":
    main()
