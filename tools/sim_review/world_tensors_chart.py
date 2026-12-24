"""Chart the world tensors a generation run wrote, one row per world.

Input: debug_runs/world_tensors/seed<seed>_<width>_<ice|noice>/*.npy, written by the `glacial_tensor_sweep`
test or by a game run with WORLD_GEN_TENSORS=1. Output: charts/world_tensors/worlds.png.

    python tools/sim_review/world_tensors_chart.py
"""
from __future__ import annotations

import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "debug_runs" / "world_tensors"
OUT = ROOT / "charts" / "world_tensors" / "worlds.png"
PANELS = [
    ("elevation", "Elevation (m)", "terrain"),
    ("bedrock_hardness", "Bedrock hardness", "cividis"),
    ("glacial_erosion", "Glacial erosion (m)", "magma"),
    ("till_thickness", "Till (m)", "YlOrBr"),
    ("log_discharge", "Discharge, ln(1 + tiles)", "Blues"),
]


def load(world: Path) -> tuple[dict, dict[str, np.ndarray]]:
    meta = json.loads((world / "meta.json").read_text(encoding="utf-8"))
    return meta, {p.stem: np.load(p) for p in world.glob("*.npy")}


def local_mean(a: np.ndarray, r: int) -> np.ndarray:
    """Mean over a (2r+1)² window, edges padded."""
    s = np.pad(np.pad(a.astype(np.float64), r, mode="edge").cumsum(0).cumsum(1), ((1, 0), (1, 0)))
    k = 2 * r + 1
    return (s[k:, k:] - s[:-k, k:] - s[k:, :-k] + s[:-k, :-k]) / (k * k)


def valley_focus(f: dict[str, np.ndarray], before: np.ndarray) -> float:
    """Mean erosion on ground below its surroundings (4 km window before the ice) over that above."""
    relief = before - local_mean(before, 20)
    iced = f["ice_max"] > 5
    low, high = iced & (relief < 0), iced & (relief > 0)
    if not low.any() or not high.any():
        return float("nan")
    return float(f["glacial_erosion"][low].mean() / max(f["glacial_erosion"][high].mean(), 1e-6))


def summary(meta: dict, f: dict[str, np.ndarray]) -> str:
    text = f"lakes {meta['lakes']}, lake tiles {f['lake_mask'].mean():.1%}, "
    text += f"river tiles {f['river_channel'].mean():.1%}, "
    text += f"river sink share {meta['river_sink_fraction']:.3f}"
    if "ice_max" in f:
        text += f", iced {(f['ice_max'] > 5).mean():.0%}, ice max {f['ice_max'].max():.0f} m, "
        text += f"erosion max {f['glacial_erosion'].max():.0f} m, till max {f['till_thickness'].max():.0f} m"
    return text


def main() -> int:
    worlds = sorted(p for p in SOURCE.glob("seed*") if (p / "meta.json").is_file())
    if not worlds:
        print(f"no world tensors in {SOURCE}")
        return 1
    fig, axes = plt.subplots(
        len(worlds), len(PANELS), figsize=(4 * len(PANELS), 4.3 * len(worlds)),
        squeeze=False, layout="constrained",
    )
    for row, world in zip(axes, worlds):
        meta, f = load(world)
        line = f"{world.name}: {summary(meta, f)}"
        before = SOURCE / f"seed{meta['seed']}_{meta['width']}_noice" / "elevation.npy"
        if "ice_max" in f and before.is_file():
            line += f", valley focus {valley_focus(f, np.load(before)):.2f}"
        print(line)
        for ax, (key, label, cmap) in zip(row, PANELS):
            ax.set_xticks([])
            ax.set_yticks([])
            if key not in f:
                ax.set_axis_off()
                continue
            data = f[key] * (meta["elevation_range_m"] if key == "elevation" else 1.0)
            limits = {"vmin": 0, "vmax": meta["elevation_range_m"]} if key == "elevation" else {}
            image = ax.imshow(data, origin="lower", cmap=cmap, interpolation="nearest", **limits)
            fig.colorbar(image, ax=ax, shrink=0.75)
            ax.set_title(f"{world.name}\n{label}", fontsize=10)
            if key == "elevation":
                water = np.zeros((*data.shape, 4))
                water[f["lake_mask"] > 0] = (0.10, 0.35, 0.75, 1)
                water[f["river_channel"] > 0] = (0.0, 0.0, 0.0, 1)
                ax.imshow(water, origin="lower", interpolation="nearest")
    OUT.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(OUT, dpi=100)
    print(OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
