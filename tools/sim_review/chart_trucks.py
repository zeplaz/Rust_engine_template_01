"""Chart road trucks over sim ticks from the debug-only `truck_track` dump series: where each truck is
drawn, how fast it actually moves (drawn position delta per sim second), its order-sim phase and
leg progress, and whether it stands on a bridge (`road_graph.bridges`). Counts only, no verdicts.

    python tools/sim_review/chart_trucks.py --dump D.json --out DIR --tag T [--trucks 1,2]

Writes `<tag>_trucks.png`.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
import numpy as np  # noqa: E402
from chart_out import charts_dir, savefig  # noqa: E402  (charts/<domain>/, kept in git)

_REPO = Path(__file__).resolve().parents[2]
TILE_M = 16.0
BLUE, ORANGE, AQUA, YELLOW, MAGENTA, GREEN, VIOLET, RED = (
    "#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647")
PHASE_COLOR = {"idle": "#c8c8c8", "to pickup": BLUE, "loading": YELLOW, "hauling": GREEN, "unloading": ORANGE}


def seg_dist(p: np.ndarray, a: np.ndarray, b: np.ndarray) -> np.ndarray:
    ab = b - a
    t = np.clip(((p - a) @ ab) / max(ab @ ab, 1e-9), 0, 1)
    return np.linalg.norm(p - (a + t[:, None] * ab), axis=1)


LEGEND_IN = 0.7  # inches kept for the legend rows


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--dump", type=Path, default=_REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--out", type=Path, default=charts_dir("logistics"))
    ap.add_argument("--tag", default="run")
    ap.add_argument("--trucks", default="", help="comma-separated vehicle ids (default: all tracked)")
    a = ap.parse_args()
    d = json.loads(a.dump.read_text(encoding="utf-8"))
    tt = d.get("truck_track") or {}
    bridges = (d.get("road_graph") or {}).get("bridges") or []
    stuck_book = d.get("truck_stuck") or {}
    events = stuck_book.get("events") or []  # [tick, vehicle, rung]
    rung_color = {"replan": YELLOW, "reseat": ORANGE, "recall": RED}
    trucks = tt.get("trucks") or {}
    ids = [t for t in a.trucks.split(",") if t] or sorted(trucks, key=int)
    ids = [i for i in ids if i in trucks]
    if not ids:
        print("no truck_track samples")
        return
    fig, axes = plt.subplots(len(ids), 1, figsize=(14, 2.6 * len(ids)), sharex=True, squeeze=False)
    for ax, vid in zip(axes[:, 0], ids):
        rows = trucks[vid]
        tick = np.array([r[0] for r in rows], dtype=float)
        pos = np.array([[r[1], r[2]] for r in rows], dtype=float)
        draw_f = np.array([r[3] for r in rows], dtype=float)
        order_f = np.array([r[4] for r in rows], dtype=float)
        phase = [r[8] for r in rows]
        dt = np.diff(tick)
        step_m = np.linalg.norm(np.diff(pos, axis=0), axis=1) * TILE_M
        kmh = np.where(dt > 0, step_m / np.maximum(dt, 1e-9) * 3.6, 0.0)
        on_bridge = np.zeros(len(rows), dtype=bool)
        for b in bridges:
            on_bridge |= seg_dist(pos, np.array(b["a"], float), np.array(b["b"], float)) < 1.5
        # Phase bands along the bottom.
        for i in range(len(rows) - 1):
            ax.axvspan(tick[i], tick[i + 1], ymin=0, ymax=.06, color=PHASE_COLOR.get(phase[i], "#888"), lw=0)
            if on_bridge[i]:
                ax.axvspan(tick[i], tick[i + 1], ymin=.06, ymax=1, color=MAGENTA, alpha=.12, lw=0)
        ax.plot(tick[1:], kmh, color="#191919", lw=1, label="actual km/h (drawn position)")
        for t, v, r in events:
            if str(v) == vid:
                ax.axvline(t, color=rung_color.get(r, RED), lw=1.5)
                ax.text(t, max(kmh.max(initial=1.0), 1.0) * .9, r, fontsize=7, rotation=90, va="top", ha="right")
        ax.set_ylabel(f"truck #{vid}\nkm/h")
        ax2 = ax.twinx()
        ax2.plot(tick, order_f, color=BLUE, lw=1.5, label="order leg progress")
        ax2.plot(tick, draw_f, color=ORANGE, lw=1, ls="--", label="drawn progress")
        ax2.set_ylim(-0.05, 1.05)
        ax2.set_ylabel("leg fraction")
        stuck = (kmh < 0.5) & on_bridge[1:]
        ax.set_title(f"truck #{vid}: {int(stuck.sum())} samples still on a bridge "
                     f"(of {int(on_bridge.sum())} on a bridge); last pos ({pos[-1][0]:.1f}, {pos[-1][1]:.1f}) "
                     f"phase {phase[-1]}", fontsize=9, loc="left")
        ax.spines[["top"]].set_visible(False)
    h1, l1 = axes[0, 0].get_legend_handles_labels()
    h2, l2 = axes[0, 0].get_figure().axes[-1].get_legend_handles_labels()
    from matplotlib.patches import Patch
    extra = [Patch(color=c, label=p) for p, c in PHASE_COLOR.items()] + [Patch(color=MAGENTA, alpha=.3, label="on a bridge")]
    extra += [Patch(color=c, label=f"watchdog {r}") for r, c in rung_color.items()]
    fig.legend(h1 + h2 + extra, l1 + l2 + [e.get_label() for e in extra], loc="upper center", ncol=7, fontsize=8)
    axes[-1, 0].set_xlabel("sim tick (1 tick = 1 sim s)")
    # Room for the legend is a fixed height, not a share of a page that grows with every truck.
    fig.tight_layout(rect=(0, 0, 1, 1 - LEGEND_IN / fig.get_figheight()))
    a.out.mkdir(parents=True, exist_ok=True)
    p = a.out / f"{a.tag}_trucks.png"
    savefig(fig, p, close=False, dpi=100)
    print("wrote", p)
    if events:
        # Stuck-truck watchdog: every rung taken, per truck over sim time.
        vids = sorted({int(v) for _, v, _ in events})
        fig2, (b1, b2) = plt.subplots(1, 2, figsize=(14, max(3.0, .35 * len(vids) + 1.5)),
                                      gridspec_kw={"width_ratios": [3, 1]})
        for t, v, r in events:
            b1.plot([t], [vids.index(int(v))], "o", ms=8, color=rung_color.get(r, RED))
        b1.set_yticks(range(len(vids)), [f"truck #{v}" for v in vids])
        b1.invert_yaxis()
        b1.set_xlabel("sim tick (1 tick = 1 sim s)")
        b1.set_title(f"{a.tag}: stuck-truck watchdog rungs ({len(events)} events)", fontsize=10, loc="left")
        b1.grid(axis="x", color="#e5e5e5")
        names = ["replans", "reseats", "reseat_failed", "recalls"]
        vals = [stuck_book.get(n) or 0 for n in names]
        b2.barh(names, vals, color=[YELLOW, ORANGE, "#999999", RED])
        for i, v in enumerate(vals):
            b2.text(v, i, f" {v}", va="center", fontsize=9)
        b2.invert_yaxis()
        b2.set_title("totals", fontsize=10)
        for ax in (b1, b2):
            ax.spines[["top", "right"]].set_visible(False)
        b1.legend(handles=[Patch(color=c, label=r) for r, c in rung_color.items()], fontsize=8, loc="lower right")
        fig2.tight_layout()
        p2 = a.out / f"{a.tag}_stuck.png"
        savefig(fig2, p2, close=False, dpi=100)
        print("wrote", p2)
    print(f"watchdog: replans {stuck_book.get('replans')} reseats {stuck_book.get('reseats')} "
          f"recalls {stuck_book.get('recalls')} reseat_failed {stuck_book.get('reseat_failed')} "
          f"watching {stuck_book.get('watching')}")
    for vid in ids:
        rows = trucks[vid]
        last = rows[-1]
        print(f"truck {vid}: last tick {last[0]} pos ({last[1]:.1f},{last[2]:.1f}) phase {last[8]} "
              f"order_f {last[4]:.2f} draw_f {last[3]:.2f} route_m {last[6]:.0f}")


if __name__ == "__main__":
    main()
