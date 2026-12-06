"""Rail review charts from the `rail_track` dump section (PLAN-RAIL-v2 RL-10).

    python tools/sim_review/chart_rail.py [dump.json] [--label L]   -> charts/rail/<label>/

1. rail_stringline.png  time–distance (string-line) graph per rail line: every train is a line over
   the route between the two yards; flat stretches are trains standing (in a yard, or held at a
   signal: red dots), crossings show where opposing trains passed.
2. rail_blocks.png      block occupancy heat strip: which block holds a train over time (RL-2 on).
3. rail_yards.png       trains held at each yard's signal over time, and holds by signal / cause.
4. rail_mode_share.png  cargo units in flight by rail vs road, per cargo, over time.
"""

from __future__ import annotations

import argparse
import json
from collections import defaultdict
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402

from chart_out import REPO, save  # noqa: E402


def _cols(rt: dict) -> dict[str, int]:
    return {c: i for i, c in enumerate(rt.get("columns") or [])}


def chart_stringline(rt: dict, label: str) -> list[Path]:
    c = _cols(rt)
    trains = rt.get("trains") or {}
    # Line = unordered yard pair; distance measured from the lower yard id.
    lines: dict[tuple[int, int], dict[str, list]] = defaultdict(lambda: defaultdict(list))
    line_m: dict[tuple[int, int], float] = {}
    at_yard: dict[str, list] = defaultdict(list)
    for tid, rows in trains.items():
        for r in rows:
            a, b, pos, leg = r[c["from"]], r[c["to"]], r[c["pos_m"]], r[c["leg_m"]]
            if a == b or not leg:
                at_yard[tid].append((r[c["tick"]], a))
                continue
            key = (min(a, b), max(a, b))
            d = pos if a == key[0] else leg - pos
            line_m[key] = max(line_m.get(key, 0.0), leg)
            lines[key][tid].append((r[c["tick"]], d / 1000.0, r[c["held"]], r[c["load"]]))
    if not lines:
        raise LookupError("no train ever on a rail leg")
    keys = sorted(lines, key=lambda k: -sum(len(v) for v in lines[k].values()))[:4]
    fig, axes = plt.subplots(len(keys), 1, figsize=(13, 3.6 * len(keys)), squeeze=False)
    cmap = plt.get_cmap("tab10")
    tids = sorted({t for k in keys for t in lines[k]}, key=int)
    for ax, key in zip(axes[:, 0], keys):
        km = line_m[key] / 1000.0
        for tid, pts in lines[key].items():
            col = cmap(tids.index(tid) % 10)
            # Break the line where the train left this line (gap > 3 samples).
            seg: list = []
            step = (rt.get("sample_every_steps") or 5) * 3
            for p in pts + [None]:
                if p is None or (seg and p[0] - seg[-1][0] > step):
                    if seg:
                        ax.plot([q[0] for q in seg], [q[1] for q in seg], color=col, lw=1.4,
                                ls="-" if any(q[3] for q in seg) else "--")
                    seg = []
                if p is not None:
                    seg.append(p)
            held = [p for p in pts if p[2]]
            if held:
                ax.scatter([p[0] for p in held], [p[1] for p in held], s=6, color="crimson", zorder=3)
            ax.plot([], [], color=col, label=f"train {tid}")
        ax.axhline(0, color="k", lw=0.6)
        ax.axhline(km, color="k", lw=0.6)
        ax.set_yticks([0, km], [f"yard {key[0]}", f"yard {key[1]} ({km:.1f} km)"])
        ax.set_ylabel("distance along line km")
        holds = sum(1 for pts in lines[key].values() for p in pts if p[2])
        ax.set_title(f"line yard {key[0]} - yard {key[1]}: {len(lines[key])} trains; solid loaded, dashed empty; "
                     f"red = held at a signal ({holds} samples)", fontsize=9)
        ax.legend(fontsize=7, loc="upper right", ncol=4)
    axes[-1, 0].set_xlabel("sim tick (s)")
    fig.suptitle("Rail time-distance (string-line) graph")
    fig.tight_layout()
    return [save(fig, "rail", "rail_stringline.png", label)]


def chart_blocks(rt: dict, label: str) -> list[Path]:
    rows = [r for r in rt.get("blocks") or [] if r[1]]
    if not rows:
        raise LookupError("no block occupancy (RL-2 signal board not in this dump)")
    blocks = sorted({b for _, occ in rows for b in occ})
    idx = {b: i for i, b in enumerate(blocks)}
    tids = sorted({t for _, occ in rows for t in occ.values()})
    grid = [[float("nan")] * len(rows) for _ in blocks]
    for j, (_, occ) in enumerate(rows):
        for b, t in occ.items():
            grid[idx[b]][j] = tids.index(t)
    ticks = [r[0] for r in rows]
    fig, ax = plt.subplots(figsize=(13, max(3.0, 0.22 * len(blocks) + 1.5)))
    ax.imshow(grid, aspect="auto", interpolation="nearest", cmap="tab20",
              extent=(ticks[0], ticks[-1], len(blocks) - 0.5, -0.5))
    ax.set_yticks(range(len(blocks)), blocks, fontsize=6)
    ax.set_xlabel("sim tick (s)")
    ax.set_title(f"Block occupancy: {len(blocks)} blocks, colour = train ({len(tids)} trains)", fontsize=9)
    fig.tight_layout()
    return [save(fig, "rail", "rail_blocks.png", label)]


def chart_yards(rt: dict, label: str) -> list[Path]:
    q = rt.get("yard_queue") or []
    holds = rt.get("holds") or []
    if not q and not holds:
        raise LookupError("no yard queue / holds")
    fig, (a1, a2) = plt.subplots(1, 2, figsize=(14, 4.5), gridspec_kw={"width_ratios": [1.6, 1]})
    yards = sorted({y for _, m in q for y in m}, key=int)
    t = [r[0] for r in q]
    for y in yards:
        a1.step(t, [r[1].get(y, 0) for r in q], where="post", label=f"yard {y}")
    a1.set_xlabel("sim tick (s)")
    a1.set_ylabel("trains held at the yard signal")
    a1.set_title("Yard queue", fontsize=9)
    if yards:
        a1.legend(fontsize=8)
    rows = sorted(holds, key=lambda h: h["samples"])[-16:]
    if rows:
        causes = sorted({h["cause"] for h in rows})
        cmap = plt.get_cmap("Set2")
        a2.barh([f"{h['at']}" for h in rows], [h["samples"] * (rt.get("sample_every_steps") or 5) for h in rows],
                color=[cmap(causes.index(h["cause"])) for h in rows])
        for i, cause in enumerate(causes):
            a2.barh([], [], color=cmap(i), label=cause)
        a2.legend(fontsize=8)
        a2.tick_params(axis="y", labelsize=7)
    a2.set_xlabel("train-seconds held (sampled)")
    a2.set_title("Holds by signal and cause", fontsize=9)
    fig.tight_layout()
    return [save(fig, "rail", "rail_yards.png", label)]


def chart_mode_share(rt: dict, label: str) -> list[Path]:
    rows = rt.get("mode_share") or []
    cargos = sorted({k for _, m in rows for k in m})
    if not cargos:
        raise LookupError("nothing hauled")
    t = [r[0] for r in rows]
    fig, axes = plt.subplots(len(cargos), 1, figsize=(13, 2.2 * len(cargos) + 0.8), sharex=True, squeeze=False)
    for ax, cg in zip(axes[:, 0], cargos):
        rail = [r[1].get(cg, [0, 0])[0] for r in rows]
        road = [r[1].get(cg, [0, 0])[1] for r in rows]
        ax.stackplot(t, rail, road, labels=["rail", "road"], colors=["#4c72b0", "#c4a35a"], alpha=0.85)
        tot_rail, tot = sum(rail), sum(rail) + sum(road)
        ax.set_title(f"{cg}: rail {100 * tot_rail / max(tot, 1):.0f}% of unit-samples in flight", fontsize=9)
        ax.set_ylabel("units")
        ax.legend(fontsize=7, loc="upper left")
    axes[-1, 0].set_xlabel("sim tick (s)")
    fig.tight_layout()
    return [save(fig, "rail", "rail_mode_share.png", label)]


KINDS = [chart_stringline, chart_blocks, chart_yards, chart_mode_share]


def charts(d: dict, label: str) -> list[Path]:
    rt = d.get("rail_track")
    if not rt:
        raise LookupError("no rail_track section")
    out: list[Path] = []
    for fn in KINDS:
        try:
            out += fn(rt, label)
        except LookupError as e:
            print(f"{fn.__name__}: skipped ({e})")
    if not out:
        raise LookupError("rail_track has no trains, blocks or hauls to chart")
    return out


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", nargs="?", type=Path, default=REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--label", default="latest")
    a = ap.parse_args()
    for p in charts(json.loads(a.dump.read_text(encoding="utf-8")), a.label):
        print(p)


if __name__ == "__main__":
    main()
