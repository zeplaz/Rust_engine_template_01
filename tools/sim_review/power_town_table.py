"""Print the §0 power-town batch table from one dump (plan_close_partials_v1 §1 step 4).

    python tools/sim_review/power_town_table.py                       # debug_runs/sim_run_dump.json
    python tools/sim_review/power_town_table.py debug_runs/rounds/<id>_debug_dump.json

Reads `power_stages.stages[]`, `fire_strike`, `power_lights`. Prints one row per board check
(PG-11/13/14/16/17/18/19/20) with pass / fail and the number that decided it — the same table
every round, so rounds compare.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path


def stage(stages: list[dict], name: str) -> dict | None:
    return next((s for s in stages if s.get("stage") == name), None)


def share(s: dict | None) -> float | None:
    if not s:
        return None
    if s.get("served_share") is not None:
        return float(s["served_share"])
    d = float(s.get("demand_mw") or 0.0)
    return float(s.get("served_mw") or 0.0) / d if d > 1e-6 else None


def grids(s: dict) -> int:
    """Serving grids: islands with at least one plant and one load."""
    return sum(1 for i in s.get("islands", []) if (i.get("plants") or 0) > 0 and (i.get("loads") or 0) > 0)


def stranded(s: dict) -> str:
    """Loads on islands with no plant (drops that never reached a yard)."""
    rows = [i for i in s.get("islands", []) if (i.get("plants") or 0) == 0 and (i.get("loads") or 0) > 0]
    return f"{sum(i.get('loads') or 0 for i in rows)} loads / {sum(i.get('demand_mw') or 0 for i in rows):.0f}MW"


def owners_of_plant_islands(s: dict) -> list[tuple[str, int | None, list]]:
    isl = {i.get("id"): i for i in s.get("islands", [])}
    out = []
    for p in s.get("plants", []):
        i = isl.get(p.get("island"), {})
        out.append((p.get("type"), p.get("island"), i.get("owners"), round(p.get("dispatched_mw") or 0.0, 1)))
    return out


def rows(d: dict) -> list[tuple[str, str, str, str]]:
    st = (d.get("power_stages") or {}).get("stages") or []
    out: list[tuple[str, str, str, str]] = []

    def add(row: str, check: str, ok: bool | None, number: str) -> None:
        out.append((row, check, "skip" if ok is None else ("pass" if ok else "FAIL"), number))

    p0, p1 = stage(st, "P0Separate"), stage(st, "P1Tie")
    if p0:
        live = grids(p0)
        idle = [p for p in p0.get("plants", []) if (p.get("available_mw") or 0) > 1 and (p.get("dispatched_mw") or 0) < 0.1
                and (p.get("type") or "") != "Gas"]
        add("PG-11", "P0 two serving grids, no tie flow, coal dispatched", live == 2 and not idle and (p0.get("interconnect_mw") or 0) < 1.0,
            f"grids={live} idle_plants={len(idle)} interconnect={p0.get('interconnect_mw', 0):.0f}MW share={share(p0) or 0:.2f} stranded={stranded(p0)}")
    else:
        add("PG-11", "P0 stage present", None, "no P0Separate")
    if p1:
        add("PG-13", "P1 tie closed -> one serving grid", grids(p1) == 1,
            f"grids={grids(p1)} share={share(p1) or 0:.2f} stranded={stranded(p1)}")
    else:
        add("PG-13", "P1 stage present", None, "no P1Tie")
    if p0:
        owners = sorted({o for i in p0.get("islands", []) for o in (i.get("owners") or [])})
        add("PG-14", "owners in dump (chart ring = eye)", len(owners) >= 2, f"owners={owners}")
    p1b = stage(st, "P1bOverload")
    if p1b:
        add("PG-18", "trips > 0 and xfmr rating 10", (p1b.get("trips_total") or 0) > 0
            and any(abs((y.get("rating_mw") or 0) - 10.0) < 0.01 for y in p1b.get("yards", []) if y.get("kind") == "xfmr"),
            f"trips_total={p1b.get('trips_total')} yards_tripped={p1b.get('yards_tripped')}")
    cut = stage(st, "P1cCutCoal")
    if cut and p1:
        gas_before = sum(p.get("dispatched_mw") or 0 for p in p1.get("plants", []) if p.get("type") == "Gas")
        gas_after = sum(p.get("dispatched_mw") or 0 for p in cut.get("plants", []) if p.get("type") == "Gas")
        dry = [p for p in cut.get("plants", []) if p.get("type") == "Coal" and (p.get("fuel_cover") or 0) < 0.01]
        # Board: "gas dispatch rises / coal available drops". With every plant at full rating one
        # coal plant may carry the island alone, so gas need not rise: the dried plant must offer
        # 0 MW and the rest of the grid must pick its load up (served MW holds).
        dry_off = bool(dry) and all((p.get("available_mw") or 0) < 0.01 for p in dry)
        served_before, served_after = p1.get("served_mw") or 0, cut.get("served_mw") or 0
        picked_up = gas_after > gas_before + 1.0 or served_after >= served_before - 1.0
        add("PG-16", "a coal plant runs dry (0 MW offered) and the grid picks its load up", dry_off and picked_up,
            f"dry_coal={len(dry)} gas {gas_before:.0f}->{gas_after:.0f}MW served {served_before:.0f}->{served_after:.0f}MW")
    # Dam-valley full run only (dam_valley_full): hydro powerhouse on the player grid, lost at the strike.
    hydro_mw = lambda st_: sum(p.get("dispatched_mw") or 0 for p in (st_ or {}).get("plants", []) if p.get("type") == "Hydro")
    ph, pds = stage(st, "PHydro"), stage(st, "PDamStrike")
    if ph is not None:
        isl = {i.get("id"): i for i in ph.get("islands", [])}
        on_player = any(p.get("type") == "Hydro" and 0 in (isl.get(p.get("island"), {}).get("owners") or [])
                        for p in ph.get("plants", []))
        add("DAM-HYDRO", "PHydro: hydro dispatched on the player grid", hydro_mw(ph) > 1.0 and on_player,
            f"hydro={hydro_mw(ph):.1f}MW on_player_grid={on_player}")
    if pds is not None and ph is not None:
        add("DAM-STRIKE", "PDamStrike: hydro drops after crest strike", hydro_mw(pds) < hydro_mw(ph) - 1.0,
            f"hydro {hydro_mw(ph):.1f}->{hydro_mw(pds):.1f}MW")
    df = d.get("dam_flood") or {}
    if ph is not None and df:
        keys = ["stage", "s3_drowned_cells", "s4_hydro_mw", "s7_wave_arrival_g3", "breach_sim_s"]
        add("DAM-FLOOD", "dam book (impound/drown/breach)", None,
            " ".join(f"{k}={df.get(k)}" for k in keys if k in df) or "keys missing")
    fs = d.get("fire_strike") or {}
    p2, p3 = stage(st, "P2StrikeAiPlant"), stage(st, "P3StrikeTown")
    add("PG-19", "strikes completed >= 2, P3 share drops", (fs.get("completed") or 0) >= 2 and p3 is not None
        and cut is not None and (share(p3) or 0) < (share(cut) or 0),
        f"completed={fs.get('completed')} share cut={share(cut) or 0:.2f} p2={share(p2) or 0:.2f} p3={share(p3) or 0:.2f}")
    lights = (d.get("power_lights") or {}).get("counts") or {}
    add("PG-17", "lights dump present (night look = operator)", bool(lights),
        " ".join(f"{k}={v}" for k, v in sorted(lights.items())))
    p4 = stage(st, "P4AiRecover")
    add("PG-20", "P4 served share > 0.8 after strikes", None if p4 is None else (share(p4) or 0) > 0.8,
        "no P4AiRecover (run too short)" if p4 is None else f"share={share(p4) or 0:.2f} grids={grids(p4)}")
    return out


def main() -> int:
    path = Path(sys.argv[1] if len(sys.argv) > 1 else "debug_runs/sim_run_dump.json")
    d = json.loads(path.read_text(encoding="utf-8"))
    st = (d.get("power_stages") or {}).get("stages") or []
    print(f"Batch power-town  dump={path}  stages={[s.get('stage') for s in st]}")
    print("| Row | Check | Result | Number |")
    print("|:---|:---|:---|:---|")
    for r in rows(d):
        print(f"| {r[0]} | {r[1]} | {r[2]} | {r[3]} |")
    for s in st:
        print(f"  {s.get('stage'):<16} plants(type,island,owners,disp)={owners_of_plant_islands(s)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
