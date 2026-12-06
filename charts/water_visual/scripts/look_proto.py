"""Numpy port of the water look (old vs new) rendered as animated GIFs from real lab cell maps.

usage: python look_proto.py <cells.json> x0 y0 w h [--ppt 6] [--frames 24] [--out name]
Top-down render of tiles [x0, x0+w) x [y0, y0+h); left = OLD look, right = NEW look.
"""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image

DEPTH_SCALE_M = 96.0
FLOW_SPEED_SCALE = 4.0
G = 9.81


def load(js):
    meta = json.loads(Path(js).read_text())
    side = meta["side"]
    raw = np.fromfile(Path(js).with_suffix("").with_suffix(".cells.f32"), dtype="<f4")
    lay = raw.reshape(len(meta["layers"]), side, side)
    get = {n: lay[i] for i, n in enumerate(meta["layers"])}
    return meta, get


def pack(depth, qx, qy, dx, foam_mode):
    wet = depth >= 0.05
    d01 = np.sqrt(np.clip(depth / DEPTH_SCALE_M, 0, 1))
    cell = np.maximum(depth * dx, 1e-3)
    vx = np.clip(qx / cell / FLOW_SPEED_SCALE, -1, 1)
    vy = np.clip(qy / cell / FLOW_SPEED_SCALE, -1, 1)
    sp = np.sqrt(vx * vx + vy * vy)
    if foam_mode == "old":
        foam = np.clip(sp * 1.35, 0, 1)
    else:
        v = sp * FLOW_SPEED_SCALE
        fr = v / np.sqrt(G * np.maximum(depth, 0.05))
        foam = np.clip(smooth(0.8, 1.8, fr) + smooth(3.0, 6.0, v) * 0.5, 0, 1)
    q = lambda a: np.round(a * 255) / 255
    return wet, q(np.where(wet, d01, 0)), q(np.where(wet, vx * 0.5 + 0.5, 0.5)), q(np.where(wet, vy * 0.5 + 0.5, 0.5)), q(np.where(wet, foam, 0))


def smooth(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0, 1)
    return t * t * (3 - 2 * t)


def fract(x):
    return x - np.floor(x)


def hash2(px, py):
    qx = fract(px * 0.1031)
    qy = fract(py * 0.1030)
    s = qx * qy + qy * qx + (qx + qy) * 33.33  # dot(q, q.yx + 33.33)
    qx = qx + s
    qy = qy + s
    return fract((qx + qy) * qx)


def noise(px, py):
    ix, iy = np.floor(px), np.floor(py)
    fx, fy = px - ix, py - iy
    ux, uy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
    a = hash2(ix, iy); b = hash2(ix + 1, iy); c = hash2(ix, iy + 1); d = hash2(ix + 1, iy + 1)
    return (a * (1 - ux) + b * ux) * (1 - uy) + (c * (1 - ux) + d * ux) * uy


def layer(px, py):
    return noise(px, py) * 0.65 + noise(px * 2.3 + 17.1, py * 2.3 + 5.3) * 0.35


def bilinear(a, u, v):
    h, w = a.shape
    u = np.clip(u - 0.5, 0, w - 1); v = np.clip(v - 0.5, 0, h - 1)
    x0 = np.floor(u).astype(int); y0 = np.floor(v).astype(int)
    x1 = np.minimum(x0 + 1, w - 1); y1 = np.minimum(y0 + 1, h - 1)
    fx = u - x0; fy = v - y0
    return a[y0, x0] * (1 - fx) * (1 - fy) + a[y0, x1] * fx * (1 - fy) + a[y1, x0] * (1 - fx) * fy + a[y1, x1] * fx * fy


OLD = dict(deep=(0.040, 0.140, 0.360), mid=(0.090, 0.270, 0.560), shallow=(0.090, 0.300, 0.600),
           foam=(0.86, 0.92, 0.97), cycle=2.4, tps=1.2, freq=1.7, streak=0, fleck=(0.60, 0.80), fleck_k=0.45,
           lum=(0.15, 0.35), bump=0.12)
NEW = dict(deep=(0.020, 0.085, 0.200), mid=(0.040, 0.165, 0.320), shallow=(0.075, 0.260, 0.380),
           foam=(0.88, 0.93, 0.96), cycle=2.4, tps=1.2, freq=1.7, streak=5, fleck=(0.56, 0.74), fleck_k=0.75,
           lum=(0.10, 0.30), bump=0.14, slick=0.35)


def flow_ripple(L, px, py, fx, fy, t):
    ph0 = fract(t / L["cycle"]); ph1 = fract(t / L["cycle"] + 0.5)
    k = L["tps"] * L["cycle"]
    f = L["freq"]

    def one(ox, oy):
        a = layer((px + ox - fx * k * ph0) * f, (py + oy - fy * k * ph0) * f)
        b = layer((px + ox - fx * k * ph1) * f + 37.0, (py + oy - fy * k * ph1) * f + 11.0)
        return b + (a - b) * (1 - abs(1 - 2 * ph0))

    if not L["streak"]:
        return one(0, 0)
    # Streaks: average taps back along the flow (motion blur of the pattern along the current).
    n = L["streak"]
    acc = 0
    for i in range(n):
        s = (i / (n - 1) - 0.5) * 2.6
        acc = acc + one(-fx * s, -fy * s)
    r = acc / n
    # Re-stretch contrast lost by averaging (only along the blur, where speed > 0).
    sp = np.sqrt(fx * fx + fy * fy)
    gain = 1 + 1.2 * np.clip(sp * 2.5, 0, 1)
    return np.clip(0.5 + (r - 0.5) * gain, 0, 1)


def tint(L, d01, sp, foam01, rip):
    c = lambda k: np.array(L[k])[None, None, :]
    m1 = smooth(0.05, 0.35, d01)[..., None]
    col = c("shallow") * (1 - m1) + c("mid") * m1
    m2 = smooth(0.35, 0.6, d01)[..., None]
    col = col * (1 - m2) + c("deep") * m2
    motion = np.clip(sp * 2.5, 0, 1)
    col = col * (1 + (rip - 0.5) * (L["lum"][0] + L["lum"][1] * motion))[..., None]
    fw = smooth(0.45, 0.9, foam01) if L is OLD else smooth(0.1, 0.8, foam01)
    fleck = smooth(L["fleck"][0], L["fleck"][1], rip)
    k = np.clip(fw * fleck * L["fleck_k"], 0, 0.35 if L is OLD else 0.8)[..., None]
    col = col * (1 - k) + c("foam") * k
    alpha = 0.62 + smooth(0.02, 0.2, d01) * 0.30 + (fw * fleck)[...] * (0.08 if L is OLD else 0.25)
    return col, np.clip(alpha, 0, 0.94)


def render(L, mode, get, dx, x0, y0, w, h, ppt, t):
    wet, R, Gc, Bc, A = pack(get["depth_m"], get["qx_m3s"], get["qy_m3s"], dx, mode)
    ys, xs = np.mgrid[0:h * ppt, 0:w * ppt]
    px = x0 + (xs + 0.5) / ppt
    py = y0 + (ys + 0.5) / ppt
    tx = np.floor(px).astype(int); ty = np.floor(py).astype(int)
    own = wet[ty, tx]
    d01 = bilinear(R, px, py)
    fx = (bilinear(Gc, px, py) - 0.5) * 2; fy = (bilinear(Bc, px, py) - 0.5) * 2
    foam = bilinear(A, px, py)
    sp = np.sqrt(fx * fx + fy * fy)
    rip = flow_ripple(L, px, py, fx, fy, t)
    col, alpha = tint(L, d01, sp, foam, rip)
    if L.get("slick"):
        sl = flow_ripple(dict(L, freq=L["slick"], streak=0, cycle=L["cycle"] * 3), px, py, fx, fy, t)
        col = col * (1 + (sl - 0.5) * 0.22)[..., None]
    e = 0.15
    gx = (flow_ripple(L, px + e, py, fx, fy, t) - rip) / e
    gy = (flow_ripple(L, px, py + e, fx, fy, t) - rip) / e
    bump = L["bump"] * (0.3 + np.clip(sp * 2.5, 0, 1))
    nx, ny, nz = -gx * bump, np.ones_like(gx), gy * bump
    nl = np.sqrt(nx * nx + ny * ny + nz * nz)
    sun = np.array([-0.45, 0.75, 0.48]); sun = sun / np.linalg.norm(sun)
    ndl = np.clip((nx * sun[0] + ny * sun[1] + nz * sun[2]) / nl, 0, 1)
    # Half-vector spec for a camera looking down-ish from the south.
    view = np.array([0.0, 0.8, 0.6]); hv = sun + view; hv /= np.linalg.norm(hv)
    ndh = np.clip((nx * hv[0] + ny * hv[1] + nz * hv[2]) / nl, 0, 1)
    spec = 0.15 * ndh ** 40
    lit = col * (0.35 + 0.85 * ndl)[..., None] + spec[..., None]
    # Bed under the water: sandy-brown, grass on dry tiles.
    bed = np.where(own[..., None], np.array([0.62, 0.55, 0.38]), np.array([0.30, 0.52, 0.22]))
    out = np.where(own[..., None], lit * alpha[..., None] + bed * (1 - alpha[..., None]), bed)
    return (np.clip(out, 0, 1) ** (1 / 2.2) * 255).astype(np.uint8)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cells")
    ap.add_argument("x0", type=int); ap.add_argument("y0", type=int)
    ap.add_argument("w", type=int); ap.add_argument("h", type=int)
    ap.add_argument("--ppt", type=int, default=6)
    ap.add_argument("--frames", type=int, default=24)
    ap.add_argument("--fps", type=float, default=10)
    ap.add_argument("--out", default="look")
    a = ap.parse_args()
    meta, get = load(a.cells)
    dx = meta["dx_m"]
    frames = []
    for i in range(a.frames):
        t = i / a.fps
        old = render(OLD, "old", get, dx, a.x0, a.y0, a.w, a.h, a.ppt, t)
        new = render(NEW, "new", get, dx, a.x0, a.y0, a.w, a.h, a.ppt, t)
        gap = np.full((old.shape[0], 6, 3), 255, np.uint8)
        frames.append(Image.fromarray(np.concatenate([old, gap, new], axis=1)[::-1]))
    out = Path(__file__).with_name(f"{a.out}.gif")
    frames[0].save(out, save_all=True, append_images=frames[1:], duration=int(1000 / a.fps), loop=0)
    frames[0].save(out.with_suffix(".png"))
    # Stats: how much of the wet area foams.
    for mode in ("old", "new"):
        wet, R, Gc, Bc, A = pack(get["depth_m"], get["qx_m3s"], get["qy_m3s"], dx, mode)
        print(mode, "foam>0.5 share of wet:", float((A[wet] > 0.5).mean()))
    print(out)


if __name__ == "__main__":
    main()
