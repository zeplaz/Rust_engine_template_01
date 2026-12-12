"""Chart the `ecology_flood` dump section: stand-state maps before / during / after a flood and
stand counts over time (live, flooded-alive, drowned, dead, swept).

    python tools/sim_review/ecology_flood_chart.py [dump.json] [--out DIR]

Default dump: debug_runs/sim_review/dump_77.json (DamFlood seed); default out:
debug_runs/sim_review/ecology_flood/. Data only, no verdicts.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
import numpy as np  # noqa: E402
from matplotlib.colors import ListedColormap  # noqa: E402
from matplotlib.patches import Patch  # noqa: E402
from chart_out import charts_dir, savefig  # noqa: E402  (charts/<domain>/, kept in git)

REPO = Path(__file__).resolve().parents[2]
CODES = [".", "l", "f", "w", "d", "s", "b"]
LABELS = {
    ".": "no stand",
    "l": "live",
    "f": "flooded (alive)",
    "w": "drowned (submerged dead)",
    "d": "dead, exposed",
    "s": "swept / cleared",
    "b": "burnt / regrowth",
}
COLORS = {
    ".": "#ece8df",
    "l": "#3f8f4a",
    "f": "#5aa9d6",
    "w": "#27408b",
    "d": "#8b5a2b",
    "s": "#d9b44a",
    "b": "#222222",
}
SERIES = [("live", "l"), ("flooded", "f"), ("drowned", "w"), ("dead", "d"), ("swept", "s")]


def grid(snap: dict) -> np.ndarray:
    rows = snap["rows_north_first"]
    idx = {c: i for i, c in enumerate(CODES)}
    return np.array([[idx.get(ch, 0) for ch in r] for r in rows], dtype=np.int8)


def bbox(grids: list[np.ndarray], pad: int = 6) -> tuple[slice, slice]:
    """Crop to blocks that are ever flooded / drowned / dead / swept, plus a margin."""
    hit = np.zeros_like(grids[0], dtype=bool)
    for g in grids:
        hit |= np.isin(g, [2, 3, 4, 5])
    if not hit.any():
        return slice(None), slice(None)
    ys, xs = np.nonzero(hit)
    y0, y1 = max(0, ys.min() - pad), min(hit.shape[0], ys.max() + pad + 1)
    x0, x1 = max(0, xs.min() - pad), min(hit.shape[1], xs.max() + pad + 1)
    return slice(y0, y1), slice(x0, x1)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("dump", nargs="?", default=str(REPO / "debug_runs/sim_run_dump.json"))
    ap.add_argument("--out", default=str(charts_dir("ecology_flood")))
    ap.add_argument("--tag", default="", help="file name prefix")
    a = ap.parse_args()
    d = json.loads(Path(a.dump).read_text(encoding="utf-8"))
    sec = d.get("ecology_flood")
    if not sec:
        raise SystemExit(f"no ecology_flood section in {a.dump}")
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    tag = f"{a.tag}_" if a.tag else ""
    block = sec["block_tiles"]
    cmap = ListedColormap([COLORS[c] for c in CODES])

    # Stage names per tick from the dam history, if the run has one.
    stage_at = {}
    for r in (d.get("dam_flood_history") or {}).get("rows", []):
        stage_at[r["tick"]] = r.get("stage")

    snaps = [("before (first sample)", sec.get("map_first")),
             ("peak flood", sec.get("map_peak_flood")),
             ("after (latest)", sec.get("map_latest"))]
    snaps = [(t, s) for t, s in snaps if s]
    grids = [grid(s) for _, s in snaps]
    ys, xs = bbox(grids)
    fig, axes = plt.subplots(1, len(snaps), figsize=(5.2 * len(snaps), 5.6), constrained_layout=True)
    axes = np.atleast_1d(axes)
    h = len(grids[0])
    for ax, (title, s), g in zip(axes, snaps, grids):
        crop = g[ys, xs]
        y0 = ys.start or 0
        x0 = xs.start or 0
        # Extent in tiles; rows are north-first, so the top edge is the highest tile y.
        top = (h - y0) * block
        ext = [x0 * block, (x0 + crop.shape[1]) * block, top - crop.shape[0] * block, top]
        ax.imshow(crop, cmap=cmap, vmin=0, vmax=len(CODES) - 1, interpolation="nearest", extent=ext)
        st = stage_at.get(s["tick"])
        days = s["eco_s"] / 86400.0
        ax.set_title(f"{title}\ntick {s['tick']}, eco {days:.1f} d" + (f", {st}" if st else ""), fontsize=10)
        ax.set_xlabel("tile x")
        ax.set_ylabel("tile y")
    fig.legend(handles=[Patch(color=COLORS[c], label=LABELS[c]) for c in CODES],
               loc="lower center", ncol=7, fontsize=8, bbox_to_anchor=(0.5, -0.06))
    fig.suptitle(f"Stand state under flood ({block}x{block}-tile blocks, majority state)")
    p1 = out / f"{tag}ecology_flood_maps.png"
    savefig(fig, p1, close=False, dpi=110, bbox_inches="tight")
    plt.close(fig)

    hist = sec.get("maps_history") or []
    if hist:
        hg = [grid(s) for s in hist]
        hy, hx = bbox(hg)
        n = len(hist)
        cols = min(6, n)
        rws = (n + cols - 1) // cols
        fig, axes = plt.subplots(rws, cols, figsize=(2.8 * cols, 2.9 * rws), constrained_layout=True, squeeze=False)
        for k, ax in enumerate(axes.flat):
            ax.axis("off")
            if k >= n:
                continue
            ax.imshow(hg[k][hy, hx], cmap=cmap, vmin=0, vmax=len(CODES) - 1, interpolation="nearest")
            ax.set_title(f"t{hist[k]['tick']} {hist[k]['eco_s'] / 86400.0:.1f} d", fontsize=8)
        fig.suptitle("Stand-state history (cropped to the flood area)")
        savefig(fig, out / f"{tag}ecology_flood_history.png", close=False, dpi=100, bbox_inches="tight")
        plt.close(fig)

    rows = sec["rows"]
    t = np.array([r["tick"] for r in rows])
    eco_d = np.array([r["eco_s"] for r in rows]) / 86400.0
    fig, (ax1, ax2) = plt.subplots(2, 1, figsize=(10, 7), sharex=True, constrained_layout=True)
    for key, c in SERIES[1:]:
        ax1.plot(t, [r[key] for r in rows], color=COLORS[c], lw=2, label=LABELS[c])
    ax1.set_ylabel("cells")
    ax1.set_title("Flood-affected stands per dump sample")
    ax1.legend(fontsize=8, loc="upper left")
    ax1.grid(alpha=0.3)
    ax1b = ax1.twinx()
    ax1b.plot(t, eco_d, color="#888888", lw=1, ls="--")
    ax1b.set_ylabel("ecology time (days, dashed)")
    ax2.plot(t, [r["live"] for r in rows], color=COLORS["l"], lw=2, label=LABELS["l"])
    ax2.set_ylabel("live cells")
    ax2.set_xlabel("sim tick")
    ax2.grid(alpha=0.3)
    last = None
    for tk, st in sorted(stage_at.items()):
        if st != last and st:
            for ax in (ax1, ax2):
                ax.axvline(tk, color="#aaaaaa", lw=0.8)
            ax2.annotate(st, (tk, ax2.get_ylim()[1]), fontsize=7, rotation=90, va="top")
            last = st
    p2 = out / f"{tag}ecology_flood_counts.png"
    savefig(fig, p2, close=False, dpi=110, bbox_inches="tight")
    plt.close(fig)
    peak_w = max((r["drowned"] for r in rows), default=0)
    print(json.dumps({
        "samples": len(rows),
        "peak_flooded": max((r["flooded"] for r in rows), default=0),
        "peak_drowned": peak_w,
        "last": rows[-1] if rows else None,
        "charts": [str(p1), str(p2)],
    }, indent=1))


if __name__ == "__main__":
    main()
