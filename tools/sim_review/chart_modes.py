"""Transport mode trade-offs from the live tuning: when does each truck kind, or rail, make sense?

Reads truck recipes (`src/economy/logistics/orders/fleet_growth.rs`), load / unload ticks
(`orders/sim.rs` SimConfig) and rail / road numbers (`assets/config/infrastructure/road_tiers.ron`),
then plots against haul distance:
  1. time for one load to arrive (truck direct vs truck -> yard -> train -> yard -> truck)
  2. units per hour one vehicle moves
  3. units per hour per tonne of vehicle build cost (what a faction gets for its steel)
The crossover where rail starts to win is marked. Shipping is not in the game yet.

    python tools/sim_review/chart_modes.py [--label L]     -> charts/logistics_modes/<label>/modes.png
"""

from __future__ import annotations

import argparse
import re

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
import numpy as np  # noqa: E402

from chart_out import REPO, save  # noqa: E402

TILE_M = 16.0
ROAD_DETOUR = 1.25  # intermodal.rs
RAIL_DETOUR = 1.1   # assumed: rail lines run straighter than roads


def _num(text: str, key: str, default: float) -> float:
    m = re.search(rf"\b{key}\s*:\s*([0-9.]+)", text)
    return float(m.group(1)) if m else default


def load_tuning() -> dict:
    fg = (REPO / "src/economy/logistics/orders/fleet_growth.rs").read_text(encoding="utf-8")
    trucks = []
    for m in re.finditer(r"//[ \t]*([^\n]+)\n(?:\s*//[^\n]*\n)*\s*VehicleRecipe\s*\{(.*?)\}", fg, re.S):
        body = m.group(2)
        cap = re.search(r"capacity_units:\s*(\d+)", body)
        spd = re.search(r"speed_mps:\s*([0-9.]+)", body)
        cost = sum(int(n) for n in re.findall(r'\("\w+",\s*(\d+)\)', body))
        mask = re.search(r"CargoClassMask::(\w+)", body)
        if cap and spd:
            trucks.append({"name": re.split(r"[:(—]", m.group(1))[0].strip().rstrip("."), "cap": int(cap.group(1)),
                           "mps": float(spd.group(1)), "cost_t": cost, "mask": mask.group(1) if mask else "?"})
    sim = (REPO / "src/economy/logistics/orders/sim.rs").read_text(encoding="utf-8")
    load = _num(sim, "load_ticks", 10)
    unload = _num(sim, "unload_ticks", 10)
    rt = (REPO / "assets/config/infrastructure/road_tiers.ron").read_text(encoding="utf-8")
    rail_block = rt[rt.find("rail: ("):]
    rail = {
        "kmh": _num(rail_block, "speed_kmh", 80),
        "wagon_cap": _num(rail_block, "wagon_capacity", 50),
        "wagons": _num(rail_block, "build_wagons", 12),
        "reach_tiles": _num(rail_block, "yard_reach_tiles", 10),
        "min_tiles": _num(rail_block, "intermodal_min_tiles", 60),
        "cost_t": _num(rail_block, "build_wagons", 12) * _num(rail_block, "steel_per_wagon", 10)
        + _num(rail_block, "engine_machinery", 30),
        "transfer_s": _num(rail_block, "transfer_s", 0),
    }
    return {"trucks": trucks, "load_s": load, "unload_s": unload, "rail": rail}


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--label", default="latest")
    ap.add_argument("--max-km", type=float, default=20.0)
    a = ap.parse_args()
    t = load_tuning()
    d_km = np.linspace(0.1, a.max_km, 300)
    d_m = d_km * 1000.0
    handle = t["load_s"] + t["unload_s"]
    r = t["rail"]
    wagons = r["wagons"]
    train_cap = wagons * r["wagon_cap"]
    train_handle = handle * (1 + int(wagons) // 4)
    rail_mps = r["kmh"] / 3.6
    reach_m = r["reach_tiles"] * TILE_M
    ref = next((x for x in t["trucks"] if x["mask"] == "FREIGHT"), t["trucks"][0])

    fig, ax = plt.subplots(1, 3, figsize=(18, 5.5))
    for tr in t["trucks"]:
        one_way = d_m * ROAD_DETOUR / tr["mps"]
        arrive = t["load_s"] + one_way + t["unload_s"]
        cycle = 2 * one_way + handle
        per_h = tr["cap"] * 3600 / cycle
        lbl = f"{tr['name']} ({tr['cap']} u, {tr['mps'] * 3.6:.0f} km/h)"
        ax[0].plot(d_km, arrive / 60, label=lbl)
        ax[1].plot(d_km, per_h, label=lbl)
        ax[2].plot(d_km, per_h / max(tr["cost_t"], 1), label=lbl)

    # Rail chain: truck to the yard, transfer, train, transfer, truck from the yard.
    feeder = 2 * (t["load_s"] + reach_m * ROAD_DETOUR / ref["mps"] + t["unload_s"])
    transfer = 2 * r["transfer_s"]
    train_one_way = d_m * RAIL_DETOUR / rail_mps
    rail_arrive = feeder + transfer + train_handle + train_one_way
    rail_cycle = 2 * train_one_way + 2 * train_handle
    rail_per_h = train_cap * 3600 / rail_cycle
    lbl = f"rail {int(wagons)} wagons ({train_cap:.0f} u, {r['kmh']:.0f} km/h) + feeder trucks"
    ax[0].plot(d_km, rail_arrive / 60, "k-", lw=2, label=lbl)
    ax[1].plot(d_km, rail_per_h, "k-", lw=2, label=lbl)
    ax[2].plot(d_km, rail_per_h / r["cost_t"], "k-", lw=2, label=lbl)

    truck_arrive = t["load_s"] + d_m * ROAD_DETOUR / ref["mps"] + t["unload_s"]
    wins = np.nonzero(rail_arrive < truck_arrive)[0]
    min_km = r["min_tiles"] * TILE_M / 1000
    for x in ax:
        x.axvline(min_km, color="gray", ls=":", lw=1)
        x.set_xlabel("haul distance (km, straight line)")
        x.grid(alpha=0.3)
    if len(wins):
        ax[0].axvline(d_km[wins[0]], color="crimson", ls="--", lw=1)
        ax[0].annotate(f"rail faster from {d_km[wins[0]]:.1f} km", (d_km[wins[0]], 0.95),
                       xycoords=("data", "axes fraction"), color="crimson", fontsize=8)
    ax[0].annotate(f"rail allowed from {min_km:.2f} km", (min_km, 0.88), xycoords=("data", "axes fraction"),
                   color="gray", fontsize=8)
    ax[0].set_ylabel("minutes for one load to arrive")
    ax[0].set_title(f"Latency (load {t['load_s']:.0f} s, unload {t['unload_s']:.0f} s, "
                    f"yard transfer {r['transfer_s']:.0f} s)", fontsize=9)
    ax[1].set_ylabel("units / hour per vehicle")
    ax[1].set_yscale("log")
    ax[1].set_title("Throughput of one vehicle", fontsize=9)
    ax[2].set_ylabel("units / hour per tonne of build cost")
    ax[2].set_yscale("log")
    ax[2].set_title("What the steel buys", fontsize=9)
    ax[0].legend(fontsize=7)
    fig.suptitle("Transport modes from live tuning (shipping: not in game yet)")
    fig.tight_layout()
    print(save(fig, "logistics_modes", "modes.png", a.label))


if __name__ == "__main__":
    main()
