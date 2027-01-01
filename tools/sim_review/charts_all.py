"""Render every review chart a sim dump supports, into `charts/<domain>/<stamp>_<label>/` (kept in git).

    python tools/sim_review/charts_all.py                                  # latest dump, label <scene>_<seed>
    python tools/sim_review/charts_all.py --dump debug_runs/sim_review/dump_1234.json --label seed1234
    python tools/sim_review/charts_all.py --only perf,dam_flood

Domains run only when their dump section is present (others are listed as skipped):
  perf          frame time series + system cost bars (30 fps budget line)    -> charts/perf/
  dam_flood     DamFlood timeline: pool stage, storage, wet cells, stands    -> charts/water/
  logistics     truck legs (chart_legs.py) and truck timelines (chart_trucks.py)
  ecology_flood flooded stand counts / maps (ecology_flood_chart.py)
  power         network blended with each grid's one-line diagram (power_network_chart.py) + night lights
  overview      run timeline: sites, deliveries, produced, battle, fire, frame ms   -> charts/overview/
  network       road edges by v/c, works lines, bridges, corridor link intents   -> charts/network/
  economy       produced by tag, plant states, AI orders per faction             -> charts/economy/
  chain         strike cascade and supply map (chain_charts.py)                -> charts/chain/
  repair        dam cells over time, repair bill and tiles (chart_dam_recovery.py) -> charts/repair/
  trucks_held   trucks held / lost and why they wait (chart_dam_recovery.py)   -> charts/trucks_held/
  rail          string-line graph, block occupancy, yard queue, mode share (chart_rail.py) -> charts/rail/

Prints one JSON line per domain (`{"domain", "status", "charts": [...]}`) so agents and the MCP
tool `sim_review_charts` can read the result. Raw dumps stay in `debug_runs/`.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402

from chart_out import REPO, charts_dir, run_stamp, save  # noqa: E402
from chart_run import KINDS as RUN_KINDS  # noqa: E402

sys.path.insert(0, str(REPO / "tools" / "mcp" / "python"))
from rust_engine_mcp.paths import safe_name  # noqa: E402
from chart_rail import charts as rail_charts  # noqa: E402
from chart_dam_recovery import breach_tick, chart_dam_repair, chart_trucks_held  # noqa: E402
from chart_style import no_data  # noqa: E402

HERE = Path(__file__).resolve().parent
FRAME_BUDGET_MS = 1000.0 / 30.0


def chart_perf(d: dict, label: str) -> list[Path]:
    perf = d.get("perf") or {}
    sys_ms = d.get("system_ms") or {}
    if not perf and not sys_ms:
        raise LookupError("no perf / system_ms section")
    fig, (a1, a2) = plt.subplots(1, 2, figsize=(14, 5), gridspec_kw={"width_ratios": [1.2, 1]})
    avg, mx = perf.get("series_avg_ms") or [], perf.get("series_max_ms") or []
    if avg:
        a1.plot(avg, lw=1.2, label="avg per window")
        if mx:
            a1.plot(mx, lw=0.6, alpha=0.6, label="max per window")
        a1.set_yscale("log")
    a1.axhline(FRAME_BUDGET_MS, color="crimson", ls="--", lw=1, label="30 fps (33.3 ms)")
    a1.set_xlabel("sample window")
    a1.set_ylabel("frame ms")
    a1.set_title(
        f"{perf.get('build', '?')} build: avg {perf.get('avg_ms', 0):.1f} ms, p95 {perf.get('p95_ms', 0):.1f}, "
        f"hitches {perf.get('hitches', 0)}, stalls {perf.get('stalls', 0)}"
    )
    a1.legend(loc="upper right", fontsize=8)
    # Cost per frame (total time / frames), not per call: a system that runs 4 times at 27 ms
    # costs nothing per frame, one that runs every frame at 11 ms is the frame.
    frames = max(int(perf.get("samples") or 0), max((v.get("hits", 0) for v in sys_ms.values() if isinstance(v, dict)), default=0), 1)
    rows = []
    for k, v in sys_ms.items():
        if isinstance(v, dict) and isinstance(v.get("sum_ms"), (int, float)):
            m = v["sum_ms"] / frames
        else:
            m = v.get("avg_ms") if isinstance(v, dict) else v
        if isinstance(m, (int, float)) and m >= 0.01:
            rows.append((m, k))
    rows = sorted(rows)[-18:]
    if rows:
        a2.barh([k for _, k in rows], [m for m, _ in rows], color="steelblue")
        total = sum(m for m, _ in rows)
        p50 = perf.get("p50_ms", 0) or 0
        a2.set_title(f"ms per frame (top {len(rows)}: {total:.1f} of {p50:.1f} p50; rest unattributed)")
        a2.set_xlabel("ms per frame")
        a2.tick_params(axis="y", labelsize=7)
    fig.tight_layout()
    return [save(fig, "perf", "frame_time.png", label)]


def chart_dam_flood(d: dict, label: str) -> list[Path]:
    rows = (d.get("dam_flood_history") or {}).get("rows") or []
    if len(rows) < 2:
        raise LookupError("no dam_flood_history rows")
    t = [r.get("tick", i) for i, r in enumerate(rows)]
    fig, ax = plt.subplots(5, 1, figsize=(12, 13), sharex=True)
    ax[0].plot(t, [r.get("pool_stage_m") for r in rows], label="pool stage m")
    crest = [r.get("crest_m") or None for r in rows]
    if any(crest):
        ax[0].plot(t, crest, ls="--", label="crest m")
    ax[0].set_ylabel("m")
    ax[0].legend(fontsize=8)
    b = [r.get("budget") or {} for r in rows]
    ax[1].plot(t, [x.get("up_volume_m3", 0) / 1e6 for x in b], label="upstream Mm3")
    ax[1].plot(t, [x.get("down_volume_m3", 0) / 1e6 for x in b], label="downstream Mm3")
    ax[1].plot(t, [x.get("mass_m3", 0) / 1e6 for x in b], lw=0.8, label="total Mm3")
    ax[1].set_ylabel("volume Mm3")
    ax[1].legend(fontsize=8)
    ax[2].plot(t, [r.get("inundated") for r in rows], label="inundated cells")
    ax[2].plot(t, [r.get("fp_wet") for r in rows], ls="--", label="floodplain wet cells")
    ax[2].set_ylabel("cells (16 m)")
    ax[3].plot(t, [r.get("live") for r in rows], color="tab:green", label="live stands (left)")
    ax[3].set_ylabel("live stands")
    ax3b = ax[3].twinx()
    ax3b.plot(t, [r.get("drowned") for r in rows], color="tab:purple", label="drowned (right)")
    ax3b.plot(t, [r.get("dead") for r in rows], color="tab:gray", label="dead (right)")
    ax3b.set_ylabel("drowned / dead stands")
    h1, l1 = ax[3].get_legend_handles_labels()
    h2, l2 = ax3b.get_legend_handles_labels()
    ax[3].legend(h1 + h2, l1 + l2, loc="upper left", bbox_to_anchor=(1.07, 1), fontsize=8)
    integrity = [r.get("dam_integrity") for r in rows]
    if any(v is not None for v in integrity):
        ax[4].plot(t, [float("nan") if v is None else v * 100 for v in integrity], label="dam integrity")
        ax[4].set_ylim(0, 105)
    else:
        no_data(ax[4], "no data: dam integrity")
    ax[4].set_ylabel("dam integrity %")
    flow = [r.get("breach_q") for r in rows]
    if not any(flow):
        ax[4].text(0.01, 0.08, "flow through the gap: not recorded (only scripted breaches are)",
                   transform=ax[4].transAxes, fontsize=8)
    else:
        q = ax[4].twinx()
        q.plot(t, flow, color="tab:red", label="breach flow")
        q.set_ylabel("breach m3/s")
    for a in (ax[0], ax[1], ax[2], ax[4]):
        if a.get_legend_handles_labels()[0]:
            a.legend(loc="upper left", bbox_to_anchor=(1.07, 1), fontsize=8)
    ax[4].set_xlabel("sim tick")
    stages = [(t[i], r.get("stage")) for i, r in enumerate(rows) if i == 0 or r.get("stage") != rows[i - 1].get("stage")]
    for x, _ in stages:
        for a in ax:
            a.axvline(x, color="k", lw=0.4, alpha=0.4)
    # Stages can be a few hundred ticks apart: number them on the plot, name them below the title.
    for n, (x, _) in enumerate(stages):
        ax[0].annotate(str(n + 1), (x, 1.02 + 0.09 * (n % 3)), xycoords=("data", "axes fraction"),
                       fontsize=7, ha="center")
    broken = breach_tick(rows)
    repair = d.get("site_repairs")
    if broken is not None:
        for a in ax:
            a.axvline(broken, color="tab:red", lw=1.2, ls=":")
    names = "  ".join(f"{n + 1}={s} ({x})" for n, (x, s) in enumerate(stages))
    state = "no data" if repair is None else f"{repair.get('under_way')} under way, {repair.get('finished')} finished"
    ax[0].set_title(names, fontsize=8, pad=44)
    fig.suptitle("DamFlood timeline: " + (f"breach (red dotted) at tick {broken}" if broken is not None
                 else "no breach sampled") + f"; repair jobs {state} (repair start: no data)")
    fig.tight_layout()
    return [save(fig, "water", "dam_flood_timeline.png", label)]


def run_script(script: str, args: list[str]) -> list[Path]:
    """Run a domain chart script; return the PNGs it reports or wrote into its out folder."""
    r = subprocess.run([sys.executable, str(HERE / script), *args], capture_output=True, text=True, cwd=REPO)
    if r.returncode != 0:
        raise RuntimeError((r.stderr or r.stdout).strip().splitlines()[-1] if (r.stderr or r.stdout) else f"exit {r.returncode}")
    return []


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--dump", type=Path, default=REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--label", default="", help="run name: charts/<domain>/<stamp>_<label>/ (default <scene>_<seed>)")
    ap.add_argument("--only", default="", help="comma-separated domains (default: all)")
    a = ap.parse_args()
    if a.label:
        try:
            safe_name(a.label, label="--label")  # it names the run folder and the chart files
        except ValueError as exc:
            ap.error(str(exc))
    d = json.loads(a.dump.read_text(encoding="utf-8"))
    only = {s.strip() for s in a.only.split(",") if s.strip()}
    dump = str(a.dump)
    label = a.label or f"{d.get('scene') or d.get('stage') or 'run'}_{d.get('seed', 'x')}"
    try:
        safe_name(label, label="scene in the dump")
    except ValueError as exc:
        ap.error(str(exc))
    # One stamp + dump for every script this run spawns, so they share one run folder.
    run_stamp()
    os.environ["CHART_RUN_DUMP"] = str(Path(dump).resolve().relative_to(REPO)) if Path(dump).resolve().is_relative_to(REPO) else dump

    def domain_dir(dom: str) -> Path:
        return charts_dir(dom, label)

    plan = [
        ("perf", ["perf", "system_ms"], lambda: chart_perf(d, label)),
        ("dam_flood", ["dam_flood_history"], lambda: chart_dam_flood(d, label)),
        ("logistics", ["logistics_legs", "truck_track"], lambda: (
            run_script("chart_legs.py", ["--dump", dump, "--out", str(domain_dir("logistics")), "--tag", label])
            if "logistics_legs" in d else [],
            run_script("chart_trucks.py", ["--dump", dump, "--out", str(domain_dir("logistics")), "--tag", label])
            if "truck_track" in d else [],
        ) and []),
        ("ecology_flood", ["ecology_flood"], lambda: run_script(
            "ecology_flood_chart.py", [dump, "--out", str(domain_dir("ecology_flood")), "--tag", f"{label}_"])),
        ("power", ["power_flow", "power_lights", "power_stages", "chain_history"], lambda: (
            run_script("power_frequency_chart.py", [dump, "--label", label, "-o", str(domain_dir("power") / "frequency.png")])
            if any(row.get("grid_islands") for row in (d.get("chain_history") or {}).get("rows", [])) else [],
            run_script("power_network_chart.py", [dump, "--label", label, "-o", str(domain_dir("power") / "power_network.png")])
            if "power_flow" in d else [],
            run_script("power_lights_chart.py", [dump, "-o", str(domain_dir("power") / "power_lights.png")])
            if "power_lights" in d else [],
            run_script("power_town_stages_chart.py", [dump, "--label", "power_town", "-o", str(charts_dir("power", "power_town"))])
            if "power_stages" in d else [],
        ) and []),
        ("chain", ["chain_history", "front_supply"], lambda: (
            run_script("chain_charts.py", ["cascade", dump, "--label", label])
            if "chain_history" in d else [],
            run_script("chain_charts.py", ["supply", dump, "--label", label])
            if "road_graph" in d or "front_supply" in d else [],
        ) and []),
        ("air_defense", ["air_defense"], lambda: run_script("air_defense_chart.py", [dump, "--label", label])),
        ("construction", ["construction_sites"], lambda: run_script("construction_chart.py", [dump, "--label", label])),
    ]
    plan.append(("rail", ["rail_track"], lambda: rail_charts(d, label)))
    plan.append(("repair", ["site_repairs", "dam_flood_history"], lambda: chart_dam_repair(d, label)))
    plan.append(("trucks_held", ["truck_activity", "truck_standing"], lambda: chart_trucks_held(d, label)))
    # Per-tile water layers (sim / 3D / GPU / minimap depth, speed, ground change): rasters live
    # beside the dump in debug_runs/water_layers/, written by the debug dump (FA plan).
    layers_dir = Path(dump).resolve().parent / "water_layers"
    if any(layers_dir.glob("t*")):
        d.setdefault("_water_layers", True)
        plan.append(("water_layers", ["_water_layers"], lambda: run_script(
            "water_layers_chart.py", ["--dir", str(layers_dir), "--label", label])))
    for dom, (sections, kind_fn) in RUN_KINDS.items():
        plan.append((dom, sections, lambda kind_fn=kind_fn: kind_fn(d, label)))
    for dom, sections, fn in plan:
        if only and dom not in only:
            continue
        if not any(s in d for s in sections):
            print(json.dumps({"domain": dom, "status": "skipped", "reason": f"no {'/'.join(sections)} in dump"}))
            continue
        target = charts_dir("water" if dom == "dam_flood" else dom, label)
        before = set(target.glob("*")) if target.exists() else set()
        try:
            made = fn() or []
            after = set(target.glob("*")) if target.exists() else set()
            files = sorted({*map(Path, made), *(after - before)} or after)
            print(json.dumps({"domain": dom, "status": "ok",
                              "charts": [str(p.relative_to(REPO)).replace("\\", "/") for p in files]}))
        except Exception as e:  # one domain failing must not hide the others
            print(json.dumps({"domain": dom, "status": "error", "error": str(e)[:300]}))


if __name__ == "__main__":
    main()
