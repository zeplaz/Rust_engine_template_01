"""Water layer tile charts: sim vs 3D vs GPU vs minimap, ground cut/fill, dam line, drain over time.

Reads the rasters the debug dump writes every 600 ticks (`debug_runs/water_layers/t<tick>/*.npy`,
see `src/dev/sim_run_dump_water_layers.rs`) and writes into `charts/water_layers/<stamp>_<label>/`:

- `layers_t<tick>.png` — per tile, around the river: depth in the sim, drawn in 3D, in the GPU
  texture, on the minimap; then where each view's wet cells disagree with the sim's; the ground
  cut (scour, slump) / fill (rubble, deposit); the sim's barrier crest above its bed (where the
  water sim still has a wall).
- `drain.png` — over time: wet cells per layer, water volume upstream vs downstream of the dam
  line, cells disagreeing with the sim, ground cut.
- `dam_line.png` — along the dam, per snapshot: bed, the sim's barrier crest, water just upstream
  and downstream, column integrity.

Facts (sidecar JSON) carry the numbers; nothing here is a pass/fail verdict.

    python tools/sim_review/water_layers_chart.py [--dir debug_runs/water_layers] [--label dam_77]
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from chart_out import REPO, save  # noqa: E402

TILE_M = 16.0
LAYERS = ("sim_depth_m", "view3d_depth_m", "gpu_depth_m", "minimap_depth_m")
NAMES = {"sim_depth_m": "sim", "view3d_depth_m": "3D drawn", "gpu_depth_m": "GPU texture", "minimap_depth_m": "minimap"}


def load(snap: Path) -> dict:
    out = {}
    for p in snap.glob("*.npy"):
        out[p.stem] = np.load(p)
    dl = snap / "dam_line.json"
    out["dam_line"] = json.loads(dl.read_text(encoding="utf-8")) if dl.exists() else None
    return out


def to_tiles(a: np.ndarray, shape: tuple[int, int]) -> np.ndarray:
    """Nearest resample of a raster to the tile grid (GPU texels / minimap texels -> tiles)."""
    if a.shape == shape:
        return a
    h, w = shape
    ys = np.minimum((np.arange(h) * a.shape[0]) // h, a.shape[0] - 1)
    xs = np.minimum((np.arange(w) * a.shape[1]) // w, a.shape[1] - 1)
    return a[np.ix_(ys, xs)]


def dam_tiles(d: dict) -> list[tuple[int, int]]:
    dl = d.get("dam_line") or {}
    return [tuple(t["tile"]) for dam in dl.get("dams", []) for t in dam.get("tiles", [])]


def roi(d: dict, margin: int = 10) -> tuple[slice, slice]:
    sim = d["sim_depth_m"]
    mask = np.isfinite(sim)
    for t in dam_tiles(d):
        if 0 <= t[1] < mask.shape[0] and 0 <= t[0] < mask.shape[1]:
            mask[t[1], t[0]] = True
    if "ground_delta_m" in d:
        mask |= np.abs(to_tiles(d["ground_delta_m"], sim.shape)) > 0.5
    ys, xs = np.nonzero(mask)
    if len(ys) == 0:
        return slice(0, sim.shape[0]), slice(0, sim.shape[1])
    return (slice(max(ys.min() - margin, 0), min(ys.max() + margin + 1, sim.shape[0])),
            slice(max(xs.min() - margin, 0), min(xs.max() + margin + 1, sim.shape[1])))


def wet(a: np.ndarray) -> np.ndarray:
    return np.isfinite(a) & (a >= 0.3)


def layers_chart(tick: int, d: dict, label: str | None) -> dict:
    import matplotlib.pyplot as plt
    from matplotlib.colors import ListedColormap

    shape = d["sim_depth_m"].shape
    ry, rx = roi(d)
    ext = (rx.start, rx.stop, ry.start, ry.stop)  # x, y in tiles; y up (north)
    fig, axs = plt.subplots(3, 4, figsize=(19, 15.5), constrained_layout=True)
    vmax = float(np.nanpercentile(d["sim_depth_m"], 98)) if np.isfinite(d["sim_depth_m"]).any() else 1.0
    facts = {"tick": tick}
    dams = dam_tiles(d)
    for k, name in enumerate(LAYERS):
        ax = axs[0, k]
        if name not in d:
            ax.set_title(f"{NAMES[name]}: not written")
            ax.axis("off")
            continue
        a = to_tiles(d[name], shape)[ry, rx]
        im = ax.imshow(a, origin="lower", extent=ext, cmap="Blues", vmin=0, vmax=max(vmax, 1.0), interpolation="nearest")
        n = int(wet(to_tiles(d[name], shape)).sum())
        facts[f"wet_cells_{NAMES[name]}"] = n
        ax.set_title(f"{NAMES[name]} depth (m), wet {n}")
        ax.set_xlabel("tile x")
        if k == 0:
            ax.set_ylabel("tile y (north up)")
        if dams:
            ax.plot([t[0] + 0.5 for t in dams], [t[1] + 0.5 for t in dams], "s", ms=2.5, mfc="none", mec="red", mew=0.6)
        if k == 3:
            fig.colorbar(im, ax=ax, shrink=0.8, label="depth m")
    sim_w = wet(d["sim_depth_m"])
    cmap = ListedColormap(["#f2f2f2", "#9ecae1", "#d62728", "#ff9f1c"])
    for k, name in enumerate(LAYERS[1:]):
        ax = axs[1, k]
        if name not in d:
            ax.axis("off")
            continue
        vw = wet(to_tiles(d[name], shape))
        cat = np.zeros(shape, dtype=np.int8)
        cat[sim_w & vw] = 1
        cat[sim_w & ~vw] = 2
        cat[~sim_w & vw] = 3
        only_sim, only_view = int((sim_w & ~vw).sum()), int((~sim_w & vw).sum())
        facts[f"sim_wet_not_{NAMES[name]}"] = only_sim
        facts[f"{NAMES[name]}_wet_not_sim"] = only_view
        ax.imshow(cat[ry, rx], origin="lower", extent=ext, cmap=cmap, vmin=-0.5, vmax=3.5, interpolation="nearest")
        ax.set_title(f"vs sim: {NAMES[name]} misses {only_sim} (red), extra {only_view} (orange)")
        ax.set_xlabel("tile x")
    ax = axs[1, 3]
    if "ground_delta_m" in d:
        g = to_tiles(d["ground_delta_m"], shape)
        im = ax.imshow(g[ry, rx], origin="lower", extent=ext, cmap="BrBG", vmin=-6, vmax=6, interpolation="nearest")
        fig.colorbar(im, ax=ax, shrink=0.8, label="ground change m (cut < 0, fill > 0)")
        cut = g < -0.25
        facts["ground_cut_cells"] = int(cut.sum())
        facts["ground_cut_max_m"] = float(-g.min())
        facts["ground_fill_cells"] = int((g > 0.25).sum())
        ax.set_title(f"ground: cut {facts['ground_cut_cells']} cells (max {facts['ground_cut_max_m']:.1f} m)")
        if dams:
            ax.plot([t[0] + 0.5 for t in dams], [t[1] + 0.5 for t in dams], "s", ms=2.5, mfc="none", mec="red", mew=0.6)
    else:
        ax.axis("off")
    # Row 3: flow speed (what drives scour and bank erosion) and the ground change at bank scale.
    for ax in axs[2, 2:]:
        ax.axis("off")
    ax = axs[2, 0]
    if "sim_speed_m_s" in d:
        sp = d["sim_speed_m_s"]
        im = ax.imshow(sp[ry, rx], origin="lower", extent=ext, cmap="magma", vmin=0, vmax=8, interpolation="nearest")
        fig.colorbar(im, ax=ax, shrink=0.8, label="flow speed m/s")
        fast = np.nan_to_num(sp) > 3.0
        facts["fast_cells_over_3_m_s"] = int(fast.sum())
        facts["speed_max_m_s"] = float(np.nanmax(sp)) if np.isfinite(sp).any() else 0.0
        ax.set_title(f"flow speed: {facts['fast_cells_over_3_m_s']} cells > 3 m/s (scour), max {facts['speed_max_m_s']:.1f}")
        ax.set_xlabel("tile x")
        ax.set_ylabel("tile y (north up)")
    else:
        ax.set_title("flow speed: not written")
        ax.axis("off")
    ax = axs[2, 1]
    if "ground_delta_m" in d:
        g = to_tiles(d["ground_delta_m"], shape)
        im = ax.imshow(g[ry, rx], origin="lower", extent=ext, cmap="BrBG", vmin=-24, vmax=24, interpolation="nearest")
        fig.colorbar(im, ax=ax, shrink=0.8, label="ground change m (bank scale)")
        facts["ground_cut_over_4m_cells"] = int((g < -4.0).sum())
        ax.set_title(f"ground change, bank scale: {facts['ground_cut_over_4m_cells']} cells cut > 4 m")
        ax.set_xlabel("tile x")
        if dams:
            ax.plot([t[0] + 0.5 for t in dams], [t[1] + 0.5 for t in dams], "s", ms=2.5, mfc="none", mec="red", mew=0.6)
    else:
        ax.axis("off")
    if "sim_barrier_crest_m" in d:
        wall = d["sim_barrier_crest_m"] - d["sim_bed_m"]
        facts["sim_wall_cells"] = int((d["sim_barrier_crest_m"] > 0).sum())
        facts["sim_wall_max_over_bed_m"] = float(np.where(d["sim_barrier_crest_m"] > 0, wall, 0).max())
    # A long thin river strip at true scale is a sliver with its colour bar in the next panel.
    stretched = (ry.stop - ry.start) > 2 * (rx.stop - rx.start)
    if stretched:
        for ax in axs.flat:
            ax.set_aspect("auto")
    for ax in axs.flat:
        ax.title.set_fontsize(10)
    fig.suptitle(f"water layers per tile, tick {tick} (red squares = dam footprint)"
                 + (", east-west stretched" if stretched else ""))
    save(fig, "water_layers", f"layers_t{tick:07d}.png", label=label, facts=facts)
    plt.close(fig)
    return facts


def dam_side_volumes(d: dict) -> tuple[float, float]:
    """Water volume (m3) upstream / downstream of the dam line (split along its downstream axis)."""
    dl = d.get("dam_line") or {}
    sim = np.nan_to_num(d["sim_depth_m"], nan=0.0)
    dams = dl.get("dams", [])
    if not dams:
        return float(sim.sum() * TILE_M * TILE_M), 0.0
    dam = dams[0]
    dx, dy = dam["downstream"]
    tiles = np.array([t["tile"] for t in dam["tiles"]], dtype=float)
    centre = tiles.mean(axis=0) + 0.5
    h, w = sim.shape
    yy, xx = np.mgrid[0:h, 0:w]
    side = (xx + 0.5 - centre[0]) * dx + (yy + 0.5 - centre[1]) * dy
    a = TILE_M * TILE_M
    return float(sim[side < -0.5].sum() * a), float(sim[side > 0.5].sum() * a)


def drain_chart(rows: list[dict], label: str | None) -> None:
    import matplotlib.pyplot as plt

    t = [r["tick"] for r in rows]
    fig, axs = plt.subplots(2, 2, figsize=(14, 8.5), constrained_layout=True)
    ax = axs[0, 0]
    for name in LAYERS:
        key = f"wet_cells_{NAMES[name]}"
        if any(key in r for r in rows):
            ax.plot(t, [r.get(key, np.nan) for r in rows], marker="o", ms=3, label=NAMES[name])
    ax.set_title("wet cells per layer")
    ax.set_xlabel("tick")
    ax.set_ylabel("cells")
    ax.legend(loc="upper left", bbox_to_anchor=(1.01, 1.0), fontsize=8)
    ax = axs[0, 1]
    ax.plot(t, [r["vol_up_m3"] / 1e6 for r in rows], marker="o", ms=3, label="upstream of dam")
    ax.plot(t, [r["vol_down_m3"] / 1e6 for r in rows], marker="o", ms=3, label="downstream")
    ax.set_title("sim water volume (million m3)")
    ax.set_xlabel("tick")
    ax.legend(loc="upper left", bbox_to_anchor=(1.01, 1.0), fontsize=8)
    ax = axs[1, 0]
    for name in LAYERS[1:]:
        k1, k2 = f"sim_wet_not_{NAMES[name]}", f"{NAMES[name]}_wet_not_sim"
        if any(k1 in r for r in rows):
            ax.plot(t, [r.get(k1, np.nan) + r.get(k2, 0) for r in rows], marker="o", ms=3, label=NAMES[name])
    ax.set_title("cells whose wet / dry differs from the sim")
    ax.set_xlabel("tick")
    ax.legend(loc="upper left", bbox_to_anchor=(1.01, 1.0), fontsize=8)
    ax = axs[1, 1]
    ax.plot(t, [r.get("ground_cut_cells", np.nan) for r in rows], marker="o", ms=3, label="cut cells")
    ax2 = ax.twinx()
    ax2.plot(t, [r.get("ground_cut_max_m", np.nan) for r in rows], color="tab:red", marker="s", ms=3, label="max cut m")
    ax.set_title("ground cut (cells, left) and deepest cut (m, right, red)")
    ax.set_xlabel("tick")
    fig.suptitle("drain and erosion over time")
    last = rows[-1]
    save(fig, "water_layers", "drain.png", label=label, facts={
        "ticks": t,
        "vol_up_m3": [r["vol_up_m3"] for r in rows],
        "vol_down_m3": [r["vol_down_m3"] for r in rows],
        "last": {k: v for k, v in last.items() if not isinstance(v, (list, dict))},
    })
    plt.close(fig)


def dam_line_chart(snaps: list[tuple[int, dict]], label: str | None) -> None:
    import matplotlib.pyplot as plt

    with_dam = [(t, d["dam_line"]) for t, d in snaps if d.get("dam_line") and d["dam_line"].get("dams")]
    if not with_dam:
        return
    pick = [with_dam[0], with_dam[len(with_dam) // 2], with_dam[-1]]
    fig, axs = plt.subplots(len(pick), 1, figsize=(13, 3.6 * len(pick)), constrained_layout=True, squeeze=False)
    facts = {}
    for ax, (tick, dl) in zip(axs[:, 0], pick):
        dam = dl["dams"][0]
        dx, dy = dam["downstream"]
        along = 0 if dx == 0 else 1  # dam runs across the flow
        # One value per position across the river: take the front row (most downstream tile).
        best: dict[int, dict] = {}
        for r in dam["tiles"]:
            key = r["tile"][along]
            depth_key = r["tile"][1 - along] * (dy if along == 0 else dx)
            if key not in best or depth_key > best[key]["_k"]:
                best[key] = dict(r, _k=depth_key)
        xs = sorted(best)
        col = lambda k: [best[x].get(k) if best[x].get(k) is not None else np.nan for x in xs]  # noqa: E731
        ax.plot(xs, col("bed_m"), color="saddlebrown", label="bed")
        crest = [c if (c or 0) > 0 else np.nan for c in col("sim_crest_m")]
        ax.plot(xs, crest, color="black", lw=2, label="sim barrier crest")
        ax.plot(xs, col("up_surface_m"), color="tab:blue", label="water just upstream")
        ax.plot(xs, col("down_surface_m"), color="tab:cyan", ls="--", label="water just downstream")
        ax2 = ax.twinx()
        ax2.bar(xs, col("integrity"), color="grey", alpha=0.25, width=0.8)
        ax2.set_ylim(0, 1.05)
        ax2.set_ylabel("column integrity")
        ax.set_title(f"tick {tick}: {dam['damage_stage']}, integrity {dam['integrity_01']:.2f}, "
                     f"breach flow {dam['breach_flow_m3s']:.0f} m3/s")
        ax.set_xlabel("tile across the river")
        ax.set_ylabel("height m")
        ax.legend(loc="upper left", bbox_to_anchor=(1.07, 1.0), fontsize=8)
        walls = [c for c in col("sim_crest_m") if c and c > 0]
        ups = [u for u in col("up_surface_m") if u == u]
        downs = [v for v in col("down_surface_m") if v == v]
        facts[f"t{tick}"] = {
            "wall_cells": len(walls),
            "up_surface_max_m": max(ups) if ups else None,
            "down_surface_max_m": max(downs) if downs else None,
            "head_m": (max(ups) - max(downs)) if ups and downs else None,
            "damage_stage": dam["damage_stage"],
        }
    fig.suptitle("dam line: the water sim's barrier and the water across it")
    save(fig, "water_layers", "dam_line.png", label=label, facts=facts)
    plt.close(fig)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--dir", default=str(REPO / "debug_runs" / "water_layers"))
    ap.add_argument("--label", default=None)
    ap.add_argument("--maps", type=int, default=4, help="layer maps to draw (spread over the run)")
    a = ap.parse_args()
    snaps_dirs = sorted(p for p in Path(a.dir).glob("t*") if p.is_dir())
    if not snaps_dirs:
        print(f"no snapshots in {a.dir}")
        return 1
    snaps = []
    for p in snaps_dirs:
        d = load(p)
        if "sim_depth_m" in d:
            snaps.append((int(p.name[1:]), d))
    import matplotlib

    matplotlib.use("Agg")
    want = {snaps[round(i * (len(snaps) - 1) / max(a.maps - 1, 1))][0] for i in range(min(a.maps, len(snaps)))}
    rows = []
    for tick, d in snaps:
        if tick in want:
            f = layers_chart(tick, d, a.label)
        else:
            # Counts only (no figure) for the time series.
            shape = d["sim_depth_m"].shape
            sim_w = wet(d["sim_depth_m"])
            f = {"tick": tick}
            for name in LAYERS:
                if name in d:
                    vw = wet(to_tiles(d[name], shape))
                    f[f"wet_cells_{NAMES[name]}"] = int(vw.sum())
                    if name != "sim_depth_m":
                        f[f"sim_wet_not_{NAMES[name]}"] = int((sim_w & ~vw).sum())
                        f[f"{NAMES[name]}_wet_not_sim"] = int((~sim_w & vw).sum())
            if "ground_delta_m" in d:
                g = d["ground_delta_m"]
                f["ground_cut_cells"] = int((g < -0.25).sum())
                f["ground_cut_max_m"] = float(-g.min())
        up, down = dam_side_volumes(d)
        f["vol_up_m3"], f["vol_down_m3"] = up, down
        rows.append(f)
        print(json.dumps({k: v for k, v in f.items()}))
    drain_chart(rows, a.label)
    dam_line_chart(snaps, a.label)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
