"""Chart road trucks over ticks from the debug-only `truck_track` dump series: one lane per truck,
coloured by its order phase, with the stuck-truck watchdog rungs on it. Counts only, no verdicts.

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
from matplotlib.lines import Line2D  # noqa: E402
from matplotlib.patches import Patch  # noqa: E402
from chart_out import charts_dir, savefig  # noqa: E402  (charts/<domain>/, kept in git)

_REPO = Path(__file__).resolve().parents[2]
BLUE, ORANGE, YELLOW, GREEN, VIOLET, RED = "#257de0", "#f47230", "#f2a600", "#008a17", "#6a4ce2", "#ec4647"
PHASE_COLOR = {"idle": "#c8c8c8", "to pickup": BLUE, "loading": YELLOW, "hauling": GREEN, "unloading": ORANGE}


GAP_TICKS = 50  # a longer hole after a moving sample is drawn blank


def phase_spans(rows: list) -> list[tuple[str, float, float]]:
    """(phase, first tick, last tick) runs of one truck's samples."""
    out: list[tuple[str, float, float]] = []
    for r in rows:
        tick, phase = r[0], r[8]
        # A parked truck is not sampled again, so idle lasts until the next sample.
        if out and (tick - out[-1][2] <= GAP_TICKS or out[-1][0] == "idle"):
            if out[-1][0] == phase:
                out[-1] = (phase, out[-1][1], tick)
                continue
            out[-1] = (out[-1][0], out[-1][1], tick)
        out.append((phase, tick, tick))
    return out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--dump", type=Path, default=_REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--out", type=Path, default=charts_dir("logistics"))
    ap.add_argument("--tag", default="run")
    ap.add_argument("--trucks", default="", help="comma-separated vehicle ids (default: all tracked)")
    a = ap.parse_args()
    d = json.loads(a.dump.read_text(encoding="utf-8"))
    tt = d.get("truck_track") or {}
    stuck_book = d.get("truck_stuck") or {}
    events = stuck_book.get("events") or []  # [tick, vehicle, rung]
    rung_color = {"replan": "#191919", "reseat": ORANGE, "recall": RED}
    trucks = tt.get("trucks") or {}
    ids = [t for t in a.trucks.split(",") if t] or sorted(trucks, key=int)
    ids = [i for i in ids if i in trucks]
    if not ids:
        print("no truck_track samples")
        return
    fig, ax = plt.subplots(figsize=(14, max(4.0, .24 * len(ids) + 2.0)))
    for y, vid in enumerate(ids):
        for phase, start, end in phase_spans(trucks[vid]):
            ax.broken_barh([(start, max(end - start, 1))], (y - .4, .8), color=PHASE_COLOR.get(phase, VIOLET), lw=0)
    for t, v, r in events:
        if str(v) in ids:
            ax.plot([t], [ids.index(str(v))], "|", ms=9, mew=1.5, color=rung_color.get(r, RED))
    ax.set_yticks(range(len(ids)), [f"truck #{v}" for v in ids], fontsize=7)
    ax.set_ylim(len(ids) - .5, -.5)
    ax.set_xlabel("truck record tick")
    ax.set_title(f"{a.tag}: what each tracked truck did ({len(ids)} trucks; blank = no sample)",
                 fontsize=10, loc="left")
    seen = {p for v in ids for p, _, _ in phase_spans(trucks[v])}
    extra = [Patch(color=PHASE_COLOR.get(p, VIOLET), label=p) for p in list(PHASE_COLOR) + sorted(seen - set(PHASE_COLOR))
             if p in seen]
    rungs = {r for _, v, r in events if str(v) in ids}
    extra += [Line2D([], [], marker="|", ls="", mew=1.5, color=c, label=f"watchdog {r}")
              for r, c in rung_color.items() if r in rungs]
    ax.legend(handles=extra, loc="upper left", bbox_to_anchor=(1.01, 1), fontsize=8)
    fig.tight_layout()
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
        b2.barh(names, vals, color=["#191919", ORANGE, "#999999", RED])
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
