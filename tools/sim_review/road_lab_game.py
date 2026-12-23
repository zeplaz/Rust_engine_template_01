"""What went wrong with traffic in a real game run (any scene, made for `--test roads`).

usage: python tools/sim_review/road_lab_game.py [sim_run_dump.json] [--out DIR]

Reads where trucks were drawn (`truck_track`), why trucks are held (`truck_stuck`), the roads the
player's tool accepted (`roads.placements`), planned legs and orders. Writes `road_lab.md` and
`road_lab.png` (every track on the road network, faults marked). Reports faults, not a verdict.
"""
from __future__ import annotations

import argparse
import collections
import json
import math
from pathlib import Path

TILE_M = 16.0
STEP_S = 1.0          # one order-sim step
FASTEST_MPS = 20.0    # no truck in the game is quicker
STILL_STEPS = 120     # standing this long on a trip is a fault
LAKE_ROWS = (204, 211)
MOVING = ("hauling", "to pickup", "driving home")


def on_trip(phase: str) -> bool:
    return any(phase.startswith(p) for p in MOVING)


def same_trip(a: list, b: list) -> bool:
    return on_trip(a[8]) and a[8] == b[8] and b[4] >= a[4] and 0.03 < a[4] and b[3] < 0.95


def hairpins(edges: list) -> list:
    """Road junctions where one stretch leaves less than 40 degrees from another: turning there
    reverses the heading because the road does."""
    ways = collections.defaultdict(list)
    for a, b, _ in edges:
        ways[tuple(a)].append(math.atan2(b[1] - a[1], b[0] - a[0]))
        ways[tuple(b)].append(math.atan2(a[1] - b[1], a[0] - b[0]))
    sharp = lambda p, q: abs((p - q + math.pi) % (2 * math.pi) - math.pi) < math.radians(40)
    return [node for node, hs in ways.items() if any(sharp(p, q) for i, p in enumerate(hs) for q in hs[i + 1:])]


def faults(tracks: dict, corners: list = ()) -> list[dict]:
    """Jumps, freezes and about-turns in the drawn tracks. `corners`: see `hairpins`."""
    out = []
    for vid, rows in tracks.items():
        still_from, heading = None, None
        for a, b in zip(rows, rows[1:]):
            dt = max(b[0] - a[0], 1) * STEP_S
            dx, dz = b[1] - a[1], b[2] - a[2]
            dist = math.hypot(dx, dz) * TILE_M
            parked = not (on_trip(a[8]) and on_trip(b[8]))  # yard bays are a short hop from the gate
            if dist > FASTEST_MPS * dt * 1.5 + (12 if parked else 1) * TILE_M:
                out.append(dict(kind="jump", truck=vid, tick=b[0], x=b[1], z=b[2], m=round(dist), secs=dt))
                heading = None
            if dist < 0.5 and on_trip(a[8]) and on_trip(b[8]):
                still_from = still_from if still_from is not None else a[0]
            else:
                if still_from is not None and a[0] - still_from >= STILL_STEPS:
                    out.append(dict(kind="freeze", truck=vid, tick=still_from, x=a[1], z=a[2], steps=a[0] - still_from))
                still_from = None
            if not same_trip(a, b):
                heading = None  # turning round at a stop is normal
            elif dist >= 2.0:
                now = math.atan2(dz, dx)
                if heading is not None:
                    turn = abs((now - heading + math.pi) % (2 * math.pi) - math.pi)
                    if turn > math.radians(150) and all(math.hypot(a[1] - x, a[2] - z) > 2.0 for x, z in corners):
                        out.append(dict(kind="about-turn", truck=vid, tick=b[0], x=b[1], z=b[2], deg=round(math.degrees(turn))))
                heading = now
        if rows and still_from is not None and rows[-1][0] - still_from >= STILL_STEPS:
            out.append(dict(kind="freeze", truck=vid, tick=still_from, x=rows[-1][1], z=rows[-1][2],
                            steps=rows[-1][0] - still_from))
    return out


def piles(tracks: dict, least: int = 3) -> list[dict]:
    """Trips drawn on the same spot at the same step (worst per spot)."""
    worst = {}
    by_tick = collections.defaultdict(lambda: collections.defaultdict(list))
    for vid, rows in tracks.items():
        for r in rows:
            if on_trip(r[8]):
                by_tick[r[0]][(round(r[1] * 4), round(r[2] * 4))].append(vid)
    for tick, spots in by_tick.items():
        for spot, vids in spots.items():
            if len(vids) >= least and len(vids) > worst.get(spot, {}).get("trucks", 0):
                worst[spot] = dict(kind="pile", tick=tick, x=spot[0] / 4, z=spot[1] / 4, trucks=len(vids))
    return sorted(worst.values(), key=lambda w: -w["trucks"])


def to_segment(p, a, b) -> float:
    ax, az, bx, bz = *a, *b
    d2 = (bx - ax) ** 2 + (bz - az) ** 2
    t = 0.0 if d2 == 0 else max(0.0, min(1.0, ((p[0] - ax) * (bx - ax) + (p[1] - az) * (bz - az)) / d2))
    return math.hypot(p[0] - ax - t * (bx - ax), p[1] - az - t * (bz - az))


def edges_of(dump: dict) -> list:
    return [([e["head"][0] + 0.5, e["head"][1] + 0.5], [e["tail"][0] + 0.5, e["tail"][1] + 0.5], e.get("profile", ""))
            for e in (dump.get("road_graph") or {}).get("edge_rows", [])]


def water_drives(tracks: dict, bridges: list) -> list[dict]:
    """Trucks drawn over the lab's lake away from every bridge."""
    out, seen = [], set()
    for vid, rows in tracks.items():
        for r in rows:
            if LAKE_ROWS[0] + 0.5 < r[2] < LAKE_ROWS[1] - 0.5 and vid not in seen:
                if all(to_segment((r[1], r[2]), b["a"], b["b"]) > 1.0 for b in bridges):
                    seen.add(vid)
                    out.append(dict(kind="in water", truck=vid, tick=r[0], x=r[1], z=r[2]))
    return out


def report(dump: dict) -> tuple[str, list[dict]]:
    tracks = (dump.get("truck_track") or {}).get("trucks", {})
    stuck, roads = dump.get("truck_stuck") or {}, dump.get("roads") or {}
    bridges = (dump.get("road_graph") or {}).get("bridges", [])
    lab = (dump.get("world") or {}).get("width") == 256 or "RoadLab" in json.dumps(dump.get("launch") or {})
    found = faults(tracks, hairpins(edges_of(dump))) + piles(tracks) + (water_drives(tracks, bridges) if lab else [])
    count = collections.Counter(f["kind"] for f in found)
    held = stuck.get("held", [])
    orders = (dump.get("logistics") or {}).get(
        "order_rows_owner_src_sink_cargo_priority_status_trips_vehicles_remaining", [])
    open_works = [w for w in (dump.get("corridor_works") or {}).get("rows", []) if not w.get("closed")]
    legs = [r for r in (dump.get("logistics_legs") or {}).get("rows", []) if not r.get("reachable")]
    refused = [(p["kind"], s) for p in roads.get("placements", []) for s in p["stretches"] if "blocked" in s]
    lines = [f"# Road traffic report · step {dump.get('tick')}", "",
             f"- Trucks followed: {len(tracks)}; roads in the graph: {len(edges_of(dump))}; bridges: {len(bridges)}",
             "- Faults: " + (", ".join(f"{k} {n}" for k, n in count.most_common()) or "none seen"),
             f"- Trucks held now: {len(held)} " + str(dict(collections.Counter(h['reason'] for h in held))),
             f"- Stuck watch: {stuck.get('replans', 0)} new routes asked, {stuck.get('reseats', 0)} put back on route, "
             f"{stuck.get('recalls', 0)} trips given up (truck stays put)",
             f"- Road works not finished: {len(open_works)}; stretches refused by the tool: {len(refused)}",
             "- Orders: " + str(dict(collections.Counter(o[5] for o in orders))),
             f"- Trips with no way through: {[(r['from'], r['to'], r['fail_hint']) for r in legs]}", ""]
    if held:
        lines += ["## Held trucks", ""] + [f"- truck {h['id']} at {h['tile'][0]:.1f}, {h['tile'][1]:.1f}: "
                                         f"{h['reason']} on {h.get('span')}" for h in held[:30]] + [""]
    if refused:
        lines += ["## Refused stretches", ""] + [f"- {k}: {s}" for k, s in refused] + [""]
    for kind, _ in count.most_common():
        rows = [f for f in found if f["kind"] == kind]
        lines += [f"## {kind.capitalize()} ({len(rows)})", ""]
        lines += ["- " + ", ".join(f"{k} {round(v, 1) if isinstance(v, float) else v}" for k, v in f.items() if k != "kind")
                  for f in rows[:25]] + [""]
    return "\n".join(lines), found


def draw(dump: dict, found: list[dict], path: Path) -> None:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    fig, ax = plt.subplots(figsize=(11, 11))
    for a, b, profile in edges_of(dump):
        wide = {"road_motorway": 5, "road_concrete": 3.5, "road_paved": 3}.get(profile, 2)
        ax.plot([a[0], b[0]], [a[1], b[1]], color="#b9b4aa", lw=wide, zorder=1)
    for rows in (dump.get("truck_track") or {}).get("trucks", {}).values():
        ax.plot([r[1] for r in rows], [r[2] for r in rows], color="#2f6f9f", lw=0.6, alpha=0.6, zorder=2)
    marks = {"jump": ("x", "#c62828"), "freeze": ("s", "#6a1b9a"), "about-turn": ("^", "#ef6c00"),
             "pile": ("o", "#00695c"), "in water": ("D", "#0277bd")}
    for kind, (m, c) in marks.items():
        pts = [f for f in found if f["kind"] == kind]
        if pts:
            ax.scatter([p["x"] for p in pts], [p["z"] for p in pts], marker=m, c=c, s=36, zorder=3,
                       label=f"{kind} ({len(pts)})")
    ax.invert_yaxis()
    ax.set_aspect("equal")
    ax.set_xlabel("tile x (16 m)")
    ax.set_ylabel("tile z (16 m)")
    ax.set_title(f"Truck tracks and faults, step {dump.get('tick')}")
    if ax.get_legend_handles_labels()[0]:
        ax.legend(loc="upper left", bbox_to_anchor=(1.0, 1.0))
    fig.savefig(path, dpi=130, bbox_inches="tight")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", nargs="?", default="debug_runs/sim_run_dump.json")
    ap.add_argument("--out", default="debug_runs/road_lab/report")
    a = ap.parse_args()
    dump = json.loads(Path(a.dump).read_text(encoding="utf-8"))
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    text, found = report(dump)
    (out / "road_lab.md").write_text(text, encoding="utf-8")
    draw(dump, found, out / "road_lab.png")
    print(text)


if __name__ == "__main__":
    main()
