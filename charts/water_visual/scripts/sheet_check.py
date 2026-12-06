"""Old vs new PixelWorld water-sheet rule on real in-game cell maps (water lab `*.cells.f32`).

For every wet tile, sample 4x4 points; a point is a HOLE when the sheet does not draw there or
draws under that tile's voxel column top. Also reports drawn surface - true surface (bed + depth).
Usage: python -I sheet_check.py <cells.json> [more...]  -> PNG next to this script.
"""
import json
import sys
from pathlib import Path

import numpy as np
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

UPM = 1.0 / 16.0          # display units per metre
TERRACE = 0.5             # voxel HEIGHT_STEP (display units) = 8 m
DEPTH_SCALE_M = 96.0
HS = DEPTH_SCALE_M * UPM
LIFT = 0.04
WET_R = 0.02
SUB = 4


def load(js: Path):
    meta = json.loads(js.read_text())
    side = meta["side"]
    raw = np.fromfile(js.with_suffix("").with_suffix(".cells.f32"), dtype="<f4")
    lay = raw.reshape(len(meta["layers"]), side, side)
    get = {n: lay[i] for i, n in enumerate(meta["layers"])}
    return get["bed_m"], get["depth_m"]


def encode(depth):
    r = np.where(depth < 0.05, 0.0, np.sqrt(np.clip(depth / DEPTH_SCALE_M, 0, 1)))
    return np.round(r * 255) / 255


def bilinear(a, u, v):
    """Sample array a[z, x] at continuous texel coords (u=x, v=z), texel centres at integers."""
    h, w = a.shape
    u = np.clip(u, 0, w - 1); v = np.clip(v, 0, h - 1)
    x0 = np.floor(u).astype(int); z0 = np.floor(v).astype(int)
    x1 = np.minimum(x0 + 1, w - 1); z1 = np.minimum(z0 + 1, h - 1)
    fx = u - x0; fz = v - z0
    return (a[z0, x0] * (1 - fx) * (1 - fz) + a[z0, x1] * fx * (1 - fz)
            + a[z1, x0] * (1 - fx) * fz + a[z1, x1] * fx * fz)


def old_vertices(R, col):
    """Old VS on its 2-texel grid: vertex at texel (x, z); dry vertices borrow the highest wet
    surface within 3 texels (8 directions)."""
    h, w = R.shape
    surf = np.where(R >= WET_R, col + R * R * HS + LIFT, -np.inf)
    y = col + R * R * HS + LIFT
    best = np.full_like(R, -np.inf)
    for r in (1, 2, 3):
        for dz in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dx == 0 and dz == 0:
                    continue
                sh = np.full_like(R, -np.inf)
                zs = slice(max(0, dz * r), h + min(0, dz * r)); zd = slice(max(0, -dz * r), h + min(0, -dz * r))
                xs = slice(max(0, dx * r), w + min(0, dx * r)); xd = slice(max(0, -dx * r), w + min(0, -dx * r))
                sh[zd, xd] = surf[zs, xs]
                best = np.maximum(best, sh)
    dry = R < WET_R
    y = np.where(dry, np.where(np.isfinite(best), best, col - 1.0), y)
    return y


FILM = 0.3 * UPM


def new_corners(R, col, exact=None):
    h, w = R.shape
    base = col + R * R * HS if exact is None else np.maximum(exact + R * R * HS, col + FILM)
    surf = np.where(R >= WET_R, base + LIFT, -np.inf)
    pad = np.full((h + 2, w + 2), -np.inf); pad[1:-1, 1:-1] = surf
    # corner (cz, cx) touches texels (cz-1..cz, cx-1..cx)
    c = np.maximum.reduce([pad[0:h + 1, 0:w + 1], pad[1:h + 2, 0:w + 1], pad[0:h + 1, 1:w + 2], pad[1:h + 2, 1:w + 2]])
    return c


def evaluate(bed, depth):
    col = np.round(bed * UPM / TERRACE) * TERRACE          # drawn voxel column top
    R = encode(depth)
    wet = R >= WET_R
    true_surf = (bed + depth) * UPM
    zs, xs = np.nonzero(wet)
    offs = (np.arange(SUB) + 0.5) / SUB
    ox, oz = np.meshgrid(offs, offs)
    px = (xs[:, None] + ox.ravel()[None, :]); pz = (zs[:, None] + oz.ravel()[None, :])
    colp = col[zs, xs][:, None]

    # OLD: world point p reads texel coords u = p (texel centre on tile corner), 2-texel vertex grid.
    vy = old_vertices(R, col)
    g = 2
    gx0 = np.floor(px / g) * g; gz0 = np.floor(pz / g) * g
    fx = (px - gx0) / g; fz = (pz - gz0) / g
    def V(x, z):
        return vy[np.clip(z, 0, R.shape[0] - 1).astype(int), np.clip(x, 0, R.shape[1] - 1).astype(int)]
    old_y = (V(gx0, gz0) * (1 - fx) * (1 - fz) + V(gx0 + g, gz0) * fx * (1 - fz)
             + V(gx0, gz0 + g) * (1 - fx) * fz + V(gx0 + g, gz0 + g) * fx * fz)
    old_draw = bilinear(R, px, pz) >= WET_R
    old_hole = (~old_draw) | (old_y < colp)

    # NEW: tile-aligned quad, corners = max wet surface around them, drawn iff own texel wet.
    c = new_corners(R, col)
    fx = px - xs[:, None]; fz = pz - zs[:, None]
    X0 = xs[:, None]; Z0 = zs[:, None]
    new_y = (c[Z0, X0] * (1 - fx) * (1 - fz) + c[Z0, X0 + 1] * fx * (1 - fz)
             + c[Z0 + 1, X0] * (1 - fx) * fz + c[Z0 + 1, X0 + 1] * fx * fz)
    new_hole = new_y < colp

    # TRUE LEVEL: same corners, texel surface = max(exact + depth, column + film).
    c2 = new_corners(R, col, bed * UPM)
    tl_y = (c2[Z0, X0] * (1 - fx) * (1 - fz) + c2[Z0, X0 + 1] * fx * (1 - fz)
            + c2[Z0 + 1, X0] * (1 - fx) * fz + c2[Z0 + 1, X0 + 1] * fx * fz)
    tl_hole = tl_y < colp

    ts = true_surf[zs, xs][:, None]
    old_err = np.where(old_draw, old_y - ts, np.nan) / UPM
    new_err = (new_y - ts) / UPM
    tl_err = (tl_y - ts) / UPM
    hole_map_old = np.full(R.shape, np.nan); hole_map_old[zs, xs] = old_hole.mean(1)
    hole_map_new = np.full(R.shape, np.nan); hole_map_new[zs, xs] = new_hole.mean(1)
    return dict(wet=wet, depth=depth, old_hole=old_hole.mean(), new_hole=new_hole.mean(),
                old_err=old_err[np.isfinite(old_err)], new_err=new_err.ravel(), tl_err=tl_err.ravel(),
                tl_hole=tl_hole.mean(),
                hmo=hole_map_old, hmn=hole_map_new, n=len(zs))


def main():
    files = [Path(a) for a in sys.argv[1:]]
    rows = []
    fig, axes = plt.subplots(len(files), 4, figsize=(18, 4.4 * len(files)), squeeze=False)
    for ax, js in zip(axes, files):
        bed, depth = load(js)
        r = evaluate(bed, depth)
        rows.append((js.stem, r["n"], r["old_hole"], r["new_hole"], r["tl_hole"],
                     *[np.percentile(np.abs(r[k]), [50, 95]) for k in ("new_err", "tl_err")]))
        ax[0].imshow(np.where(r["wet"], depth, np.nan), origin="lower", cmap="Blues")
        ax[0].set_title(f"{js.stem.split('.')[0]}\nwet cells {r['n']} (depth m)", fontsize=9)
        ax[1].imshow(r["hmo"], origin="lower", cmap="Reds", vmin=0, vmax=1)
        ax[1].set_title(f"OLD sheet: ground showing {100 * r['old_hole']:.1f}% of wet area", fontsize=9)
        ax[2].imshow(r["hmn"], origin="lower", cmap="Reds", vmin=0, vmax=1)
        ax[2].set_title(f"NEW sheet: ground showing {100 * r['new_hole']:.1f}% of wet area", fontsize=9)
        bins = np.linspace(-12, 12, 49)
        ax[3].hist(r["old_err"], bins=bins, alpha=0.6, label="old", density=True)
        ax[3].hist(r["new_err"], bins=bins, alpha=0.6, label="column+depth", density=True)
        ax[3].hist(r["tl_err"], bins=bins, alpha=0.6, label="true level", density=True)
        ax[3].set_xlabel("drawn surface - true water surface (m)")
        ax[3].legend(); ax[3].set_title("surface height error", fontsize=9)
        for a in ax[:3]:
            a.set_xticks([]); a.set_yticks([])
    fig.tight_layout()
    out = Path(__file__).with_name("sheet_check.png")
    fig.savefig(out, dpi=80)
    for r in rows:
        print(f"{r[0][:50]:50s} wet={r[1]:6d} holes old={100*r[2]:5.1f}% col={100*r[3]:5.2f}% true={100*r[4]:5.2f}%"
              f" |err| p50/p95 col={r[5][0]:.2f}/{r[5][1]:.2f} m true={r[6][0]:.2f}/{r[6][1]:.2f} m")
    print(out)


if __name__ == "__main__":
    main()
