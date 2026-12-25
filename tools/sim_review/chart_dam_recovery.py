"""Dam recovery charts: the dam and its repair job over time, and trucks held or lost over time.

Reads `dam_flood_history`, `site_repairs`, `truck_activity`, `truck_standing`, `truck_stuck` and
`logistics` from the debug dump. A value the dump does not carry reads "no data", never zero.
Writes `charts/repair/<run>/dam_repair.png` and `charts/trucks_held/<run>/trucks_held.png`.

    python tools/sim_review/chart_dam_recovery.py [DUMP] [--label L]
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402

from chart_out import REPO, save  # noqa: E402
from chart_style import AMBER, BLUE, GREEN, INK, RED, SLATE, no_data, style_bars  # noqa: E402

FULL = 0.999
BROKEN = 0.5


def column_counts(rows: list[dict]) -> list[tuple[int, int, int, int]]:
    """(tick, whole, hurt, broken) dam cells per history row that lists the dam."""
    out = []
    for r in rows:
        vals = [c[2] for c in r.get("dam_cols") or []]
        if vals:
            whole = sum(v >= FULL for v in vals)
            broken = sum(v < BROKEN for v in vals)
            out.append((r["tick"], whole, len(vals) - whole - broken, broken))
    return out


def breach_tick(rows: list[dict]) -> int | None:
    return next((t for t, _, _, broken in column_counts(rows) if broken), None)


def chart_dam_repair(d: dict, label: str | None) -> list[Path]:
    rows = (d.get("dam_flood_history") or {}).get("rows") or []
    book = d.get("site_repairs")
    if not rows and book is None:
        raise LookupError("no dam_flood_history / site_repairs")
    cols = column_counts(rows)
    jobs = (book or {}).get("rows") or []
    fig, ax = plt.subplots(3, 1, figsize=(12, 10), gridspec_kw={"height_ratios": [1.3, 1, 0.6]})

    a = ax[0]
    a.set_title("Are the dam cells back? Count per state over the run", fontsize=10, loc="left")
    if cols:
        t = [c[0] for c in cols]
        for i, name, colour, ls in ((1, "whole", GREEN, "-"), (2, "hurt", AMBER, "--"), (3, "broken (under 50 %)", RED, "-")):
            a.plot(t, [c[i] for c in cols], color=colour, ls=ls, lw=1.8, label=name)
        b = breach_tick(rows)
        if b is not None:
            a.axvline(b, color=RED, lw=1, ls=":")
            a.set_title(f"Are the dam cells back? Breach first sampled at tick {b}", fontsize=10, loc="left")
        a.set_xlabel("sim tick")
        a.set_ylabel("dam cells (16 m)")
        a.legend(fontsize=8, loc="upper left", bbox_to_anchor=(1.01, 1))
    else:
        no_data(a, "no data: no dam cells in the history")

    a = ax[1]
    bill = [(f"site {j['site_id']}: {m['cargo']}", m["needed"], m["delivered"]) for j in jobs for m in j.get("bill") or []]
    a.set_title("Repair materials at dump time: billed, delivered, used (units; no history in the dump)",
                fontsize=10, loc="left")
    if bill:
        y = range(len(bill))
        a.barh([i - 0.2 for i in y], [b[1] for b in bill], height=0.38, color=SLATE, label="billed")
        a.barh([i + 0.2 for i in y], [b[2] for b in bill], height=0.38, color=BLUE, label="delivered")
        top = max(b[1] for b in bill) or 1
        for i, (_, need, got) in enumerate(bill):
            a.text(need + top * 0.01, i - 0.2, f"{need:,.0f}", va="center", fontsize=7, color=INK)
            a.text(got + top * 0.01, i + 0.2, f"{got:,.0f}   used: no data", va="center", fontsize=7, color=INK)
        a.set_yticks(list(y), [b[0] for b in bill])
        a.set_xlim(0, top * 1.25)
        a.invert_yaxis()
        style_bars(a, "material units")
        a.legend(fontsize=8, loc="upper left", bbox_to_anchor=(1.01, 1))
    else:
        no_data(a, "no data: the dump has no repair bill" if book is None else "no repair job under way")

    a = ax[2]
    a.set_title("Tiles given back by the repair job (tile equivalents)", fontsize=10, loc="left")
    if jobs:
        names = [f"site {j['site_id']}: {j.get('state', '?')}" for j in jobs]
        a.barh(names, [j["planned_tiles"] for j in jobs], color="#e2e8f0", label="planned")
        a.barh(names, [j["restored_tiles"] for j in jobs], color=GREEN, label="restored")
        for i, j in enumerate(jobs):
            a.text(j["planned_tiles"] * 1.01, i, f"{j['restored_tiles']:.0f} of {j['planned_tiles']:.0f}",
                   va="center", fontsize=8)
        a.set_xlim(0, (max(j["planned_tiles"] for j in jobs) or 1) * 1.25)
        a.invert_yaxis()
        style_bars(a, "tiles")
        a.legend(fontsize=8, loc="upper left", bbox_to_anchor=(1.01, 1))
    else:
        no_data(a, "no data" if book is None else "no repair job under way")

    done = "no data" if book is None else book.get("finished")
    fig.suptitle(f"Dam and site repair: jobs under way {len(jobs) if book is not None else 'no data'}, finished {done}", fontsize=11)
    fig.tight_layout()
    return [save(fig, "repair", "dam_repair.png", label, facts={
        "breach_tick": breach_tick(rows), "jobs": len(jobs), "material_used": "no data", "repair_history": "no data"})]


def waiting_reasons(d: dict) -> list[tuple[str, int]]:
    """Order, standing and held reasons at dump time, as labelled counts."""
    out = []
    for owner, s in sorted((d.get("truck_standing") or {}).items()):
        for kind, name in (("open_orders", "order"), ("standing", "truck")):
            for why, n in (s.get(kind) or {}).items():
                if why.startswith(("waiting", "road cut")):
                    out.append((f"side {owner} {name}: {why}", n))
    held: dict[str, int] = {}
    for h in (d.get("truck_stuck") or {}).get("held") or []:
        held[h.get("reason", "?")] = held.get(h.get("reason", "?"), 0) + 1
    out += [(f"truck held on route: {why}", n) for why, n in held.items()]
    return sorted(out, key=lambda r: -r[1])


def chart_trucks_held(d: dict, label: str | None) -> list[Path]:
    act = d.get("truck_activity") or {}
    cols, rows = act.get("columns") or [], act.get("rows") or []
    log = d.get("logistics")
    if not rows and log is None and not d.get("truck_standing"):
        raise LookupError("no truck_activity / truck_standing / logistics")
    lost = (log or {}).get("vehicles_lost_to_flood")
    cargo = (log or {}).get("cargo_lost_to_flood")
    fig, ax = plt.subplots(2, 1, figsize=(12, 8.5), gridspec_kw={"height_ratios": [1.4, 1]})

    a = ax[0]
    a.set_title("What are the trucks doing? (held = stopped on its route)", fontsize=10, loc="left")
    if len(rows) > 1:
        i = {c: n for n, c in enumerate(cols)}
        t = [r[i["tick"]] for r in rows]
        for key, name, colour in (("driving", "driving", GREEN), ("held", "held", RED),
                                  ("loading_or_unloading", "loading / unloading", AMBER),
                                  ("hidden_in_shed", "in shed", SLATE), ("trucks", "all trucks", INK)):
            if key in i:
                a.plot(t, [r[i[key]] for r in rows], lw=2 if key == "held" else 1, color=colour, label=name)
        a.set_xlabel("truck record tick (its own clock, not the water chart's)")
        a.set_ylabel("trucks")
        a.legend(fontsize=8, loc="upper left", bbox_to_anchor=(1.01, 1))
    else:
        no_data(a, "no data: no truck activity history")

    a = ax[1]
    why = waiting_reasons(d)
    a.set_title("Why are they waiting? Counts at dump time (orders and trucks)", fontsize=10, loc="left")
    if why:
        a.barh([w for w, _ in why], [n for _, n in why], color=SLATE, height=0.65)
        for y, (_, n) in enumerate(why):
            a.text(n + 0.05, y, str(n), va="center", fontsize=8)
        a.invert_yaxis()
        style_bars(a, "count")
    else:
        no_data(a, "no data" if not d.get("truck_standing") else "nothing waiting")

    water = sum(n for w, n in why if "water" in w.lower() or "flood" in w.lower())
    fig.suptitle(
        f"Trucks lost to flood: {'no data' if lost is None else lost} "
        f"(cargo {'no data' if cargo is None else cargo}; loss times: no data)  |  "
        f"waiting for water: {water if water else 'no data'}", fontsize=11)
    fig.tight_layout()
    return [save(fig, "trucks_held", "trucks_held.png", label, facts={
        "lost_to_flood": "no data" if lost is None else lost, "waiting_for_water": water or "no data"})]


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", nargs="?", type=Path, default=REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--label", default="latest")
    a = ap.parse_args()
    d = json.loads(a.dump.read_text(encoding="utf-8"))
    for fn in (chart_dam_repair, chart_trucks_held):
        try:
            print(fn.__name__, [str(p) for p in fn(d, a.label)])
        except LookupError as e:
            print(fn.__name__, "skipped:", e)


if __name__ == "__main__":
    main()
