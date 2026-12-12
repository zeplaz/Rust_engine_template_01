"""Water lab analysis: per-cell matrices, per-river hydraulics checks, cell maps.

Reads `debug_runs/water_lab/<label>/` written by the `water_lab_record` test
(`src/scenario/water_lab/recorder.rs`) and writes `<label>/report/`:

- `report.md`            per-river metrics + health checks (what looks unrealistic and why)
- `derived.npz`          per-frame matrices: depth, speed, dh/dt, d2h/dt2, du/dt (float16)
- `maps_*.png`           depth / speed / dh-dt cell maps at key moments
- `series_<river>.png`   reservoir volume, wet cells, section discharge over time

usage: python tools/sim_review/water_lab.py [label]      (default: latest)
       python tools/sim_review/water_lab.py --game [label]
           compare the in-game cell maps (`debug_runs/water_lab/game/*.cells.f32`, written with
           every still of `--test waterlab` capture runs) against headless run <label> at the same
           sim time: stamp fidelity (game bed vs authored bed), wet channel fraction, depth per
           river -> `debug_runs/water_lab/game/report/`
"""
from __future__ import annotations

import json
import math
import sys
from pathlib import Path

import numpy as np

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from chart_out import keep_dir, savefig  # noqa: E402  (charts/water_lab/<label>/)

G = 9.81
WET_M = 0.05
REPO = Path(__file__).resolve().parents[2]


def load(label: str):
    root = REPO / "debug_runs" / "water_lab" / label
    meta = json.loads((root / "meta.json").read_text(encoding="utf-8"))
    side = meta["side"]
    n = side * side
    t = np.array(meta["frames"]["t"], dtype=np.float64)
    raw = np.fromfile(root / "frames.f16", dtype="<f2").reshape(len(t), 3, side, side).astype(np.float32)
    beds = np.fromfile(root / "beds.f32", dtype="<f4").reshape(-1, side, side)
    cells = np.fromfile(root / "cells.u8", dtype=np.uint8).reshape(2, side, side)
    along = np.array(meta["along"], dtype=np.float32).reshape(side, side)
    return root, meta, t, raw, beds, cells, along


def bed_at(meta, beds, t_s):
    times = meta["beds"]["t"]
    k = max(i for i, bt in enumerate(times) if bt <= t_s + 1e-6)
    return beds[k]


def course_dir(course, s):
    walked = 0.0
    for a, b in zip(course, course[1:]):
        a, b = np.array(a), np.array(b)
        seg = np.linalg.norm(b - a)
        if walked + seg >= s or b is course[-1]:
            return (b - a) / max(seg, 1e-6)
        walked += seg
    a, b = np.array(course[-2]), np.array(course[-1])
    return (b - a) / max(np.linalg.norm(b - a), 1e-6)


def main(label: str = "latest") -> None:
    root, meta, t, raw, beds, cells, along = load(label)
    out = root / "report"
    out.mkdir(exist_ok=True)
    dx = meta["dx_m"]
    side = meta["side"]
    river_id, role = cells[0], cells[1]
    depth, qx, qy = raw[:, 0], raw[:, 1], raw[:, 2]
    qmag = np.hypot(qx, qy)
    with np.errstate(divide="ignore", invalid="ignore"):
        speed = np.where(depth > WET_M, qmag / (np.maximum(depth, WET_M) * dx), 0.0)
    # Time derivatives on the (uneven) frame times: central differences.
    dhdt = np.gradient(depth, t, axis=0)
    d2hdt2 = np.gradient(dhdt, t, axis=0)
    dudt = np.gradient(speed, t, axis=0)
    np.savez_compressed(
        out / "derived.npz",
        t=t, depth=depth.astype(np.float16), speed=speed.astype(np.float16),
        dhdt=dhdt.astype(np.float16), d2hdt2=d2hdt2.astype(np.float16), dudt=dudt.astype(np.float16),
        qx=qx.astype(np.float16), qy=qy.astype(np.float16), river=river_id, role=role,
    )

    lines = [f"# Water lab `{label}`", "",
             f"{side}x{side} cells of {dx:.0f} m, {len(t)} frames over {t[-1]/3600:.2f} h, solver dt {meta['dt_s']} s, "
             f"wall {meta['wall_s']:.0f} s, mass error {meta['mass_error_frac']:.2e}", ""]
    flags: list[str] = []

    # ---- health over the whole map ----
    if not np.isfinite(raw).all():
        flags.append("non-finite values in depth / flux")
    if (depth < -1e-3).any():
        flags.append(f"negative depth (min {depth.min():.3f} m)")
    wall_wet = ((role == 0)[None] & (depth > WET_M)).sum(axis=(1, 2))
    if wall_wet.max() > 0:
        flags.append(f"water on wall cells (up to {int(wall_wet.max())} cells) — lanes leak or walls overtop")
    # Checkerboard: second difference sign alternation of the water *surface* (depth steps at
    # every bank, the surface does not) in wet interior cells (x direction).
    h = depth[-1]
    eta = h + bed_at(meta, beds, t[-1])
    lap = eta[:, 1:-1] - 0.5 * (eta[:, :-2] + eta[:, 2:])
    wet_in = (h[:, 1:-1] > 0.5) & (h[:, :-2] > 0.5) & (h[:, 2:] > 0.5)
    alt = (np.sign(lap[:, 1:]) * np.sign(lap[:, :-1]) < 0) & wet_in[:, 1:] & wet_in[:, :-1] & (np.abs(lap[:, 1:]) > 0.05)
    cb = alt.sum() / max(wet_in.sum(), 1)
    lines.append(f"checkerboard index (final frame, surface |2nd diff| > 5 cm alternating): {cb:.3f}")
    if cb > 0.05:
        flags.append(f"checkerboard ripple in {cb:.1%} of wet cells")

    # ---- per river ----
    def strip(ri, s, half=0.5):
        return (river_id == ri) & (np.abs(along - s) <= half) & (role != 0)

    def section_q(fr, ri, r, s, w=None):
        # Exact discharge through the cut at arc length s: sum the solver's face fluxes over every
        # cell face the cut crosses (qx = east face of a cell, qy = north face; + = east / north),
        # signed so flow toward larger arc length counts positive. Works on any course shape.
        mine = (river_id == ri) & (role != 0)
        a = np.where(mine, along, np.nan)
        tot = 0.0
        # east faces: cell [z, x] -> [z, x+1]
        a0, a1 = a[:, :-1], a[:, 1:]
        down = (a0 < s) & (a1 >= s)
        up = (a0 >= s) & (a1 < s)
        tot += float(qx[fr][:, :-1][down].sum() - qx[fr][:, :-1][up].sum())
        # north faces: cell [z, x] -> [z+1, x]
        a0, a1 = a[:-1, :], a[1:, :]
        down = (a0 < s) & (a1 >= s)
        up = (a0 >= s) & (a1 < s)
        tot += float(qy[fr][:-1, :][down].sum() - qy[fr][:-1, :][up].sum())
        return tot

    lines += ["", "| river | inflow m3/s | normal h m | steady h m (ratio) | Fr | section Q 25/50/75 % of (inflow - storage above) | notes |",
              "|---|---|---|---|---|---|---|"]
    events = meta["events"]
    for ri, r in enumerate(meta["rivers"]):
        name, q_in, hn, L = r["name"], r["inflow_m3s"], r["normal_depth_m"], r["length_cells"]
        b = r["barrier"]
        steady_t = (b["place_s"] - 60) if b else t[-1]
        fr = int(np.searchsorted(t, steady_t, side="right") - 1)
        ch = (river_id == ri) & (role == 1)
        # Steady reach: the middle 60 % (away from source and mouth).
        mid = ch & (along > 0.2 * L) & (along < 0.8 * L)
        hs = float(depth[fr][mid].mean())
        us = float(speed[fr][mid].mean())
        froude = us / math.sqrt(G * max(hs, 1e-3))
        # Mass balance per section: discharge through it vs inflow minus what the reach above is
        # still storing (a reach that is filling passes less; that is not a solver leak).
        mine_all = (river_id == ri) & (role != 0)
        def stored_above(s):
            return float(dhdt[fr][mine_all & (along < s)].sum() * dx * dx)
        qs, still = [], 0.0
        for f in (0.25, 0.5, 0.75):
            st = stored_above(f * L)
            qs.append(section_q(fr, ri, r, f * L) / max(q_in - st, 1e-3))
            still = max(still, st / q_in)
        notes = []
        if still > 0.05:
            notes.append(f"still filling ({still:.0%} of inflow stored)")
        # Natural ground (pools, riffles, narrows, rough bed) runs deeper than the ideal prismatic
        # normal depth: flag only a large departure.
        if abs(hs / hn - 1) > 0.4:
            notes.append(f"depth {hs/hn:.2f}x normal")
        if any(abs(x - 1) > 0.15 for x in qs):
            notes.append("discharge not conserved along the reach")
        if froude > 1.0:
            notes.append("supercritical")
        lines.append(f"| {name} | {q_in:.0f} | {hn:.2f} | {hs:.2f} ({hs/hn:.2f}) | {froude:.2f} | "
                     f"{' / '.join(f'{x:.2f}' for x in qs)} | {'; '.join(notes)} |")
        for nt in [n for n in notes if not n.startswith("still filling")]:
            flags.append(f"{name}: {nt} (steady, t={t[fr]:.0f} s)")

        # Time series for the river.
        up = mid_up = None
        series = {"t_h": t / 3600}
        if b:
            s_b = b["at"] * L
            up = (river_id == ri) & (role != 0) & (along < s_b - 2)
            dn = (river_id == ri) & (role != 0) & (along > s_b + 2)
            series["up_volume_Mm3"] = (depth[:, up].sum(axis=1) * dx * dx / 1e6)
            series["down_wet_cells"] = (depth[:, dn] > WET_M).sum(axis=1)
            series["Q_below_barrier"] = np.array([section_q(k, ri, r, min(s_b + 6, L - 2)) for k in range(len(t))])
        else:
            series["Q_mid"] = np.array([section_q(k, ri, r, 0.5 * L) for k in range(len(t))])
        series["wet_cells"] = ((river_id == ri)[None] & (depth > WET_M)).sum(axis=(1, 2))

        if b:
            place, breach = b["place_s"], b["breach_s"]
            k0 = int(np.searchsorted(t, place))
            # Fill: storage rate over the first 30 min after placing vs inflow.
            k1 = int(np.searchsorted(t, place + 1800))
            if k1 < len(t):
                rate = (series["up_volume_Mm3"][k1] - series["up_volume_Mm3"][k0]) * 1e6 / (t[k1] - t[k0])
                lines.append(f"- **{name}**: barrier {b['height_m']:.0f} m at {b['at']:.0%}; first 30 min stores "
                             f"{rate:.0f} m3/s of {q_in:.0f} ({rate/q_in:.0%})")
                if rate > 1.05 * q_in:
                    flags.append(f"{name}: reservoir gains faster than the inflow ({rate:.0f} > {q_in:.0f} m3/s)")
            # Overtop: first time the discharge over the crest (the barrier section) > 10 % inflow.
            series["Q_over_crest"] = np.array([section_q(k, ri, r, s_b) for k in range(len(t))])
            after = np.where((t > place + 30) & (series["Q_over_crest"] > 0.1 * q_in))[0]
            end = int(np.searchsorted(t, breach)) if breach else len(t)
            pre = [k for k in after if k < end]
            if pre:
                lines.append(f"  - overtops from t={t[pre[0]]:.0f} s ({(t[pre[0]]-place)/60:.0f} min after placing)")
            # Pool flatness just before breach / end.
            kp = end - 1
            pool = up & (depth[kp] > 1.0) & (along > s_b - 40)
            if pool.any():
                surf = (bed_at(meta, beds, t[kp]) + depth[kp])[pool]
                lines.append(f"  - pool surface near the barrier: spread {surf.max()-surf.min():.2f} m over {pool.sum()} cells")
                if surf.max() - surf.min() > 1.0:
                    flags.append(f"{name}: pool near the barrier not level ({surf.max()-surf.min():.2f} m spread)")
            if breach:
                kb = int(np.searchsorted(t, breach))
                peak_k = kb + int(np.argmax(series["Q_below_barrier"][kb:]))
                h0 = float(depth[kb - 1][strip(ri, s_b - 3) & (role == 1)].mean())
                ritter = 2 * math.sqrt(G * max(h0, 1e-3))
                lines.append(f"  - breach t={breach:.0f}: peak {series['Q_below_barrier'][peak_k]:.0f} m3/s at +{t[peak_k]-breach:.0f} s; "
                             f"upstream depth h0 {h0:.1f} m (Ritter front {ritter:.1f} m/s)")
                # Front: first time each downstream section rises > 0.3 m over its pre-breach depth.
                arrivals = []
                for ds in (20, 40, 60):
                    s = s_b + ds
                    if s > L - 2:
                        continue
                    m = strip(ri, s) & (role == 1)
                    base = depth[kb - 1][m].mean()
                    rise = np.where(depth[kb:, m].mean(axis=1) > base + 0.3)[0]
                    if len(rise):
                        arrivals.append((ds, t[kb + rise[0]] - breach))
                if len(arrivals) >= 2:
                    (d1, t1), (d2, t2) = arrivals[0], arrivals[-1]
                    v = (d2 - d1) * dx / max(t2 - t1, 1e-3)
                    lines.append(f"  - front arrivals {', '.join(f'+{d} cells at {a:.0f} s' for d, a in arrivals)}: "
                                 f"{v:.1f} m/s between them ({v/ritter:.2f} of Ritter)")
                    if v > 1.2 * ritter:
                        flags.append(f"{name}: breach front faster than the ideal dam-break ({v:.1f} > {ritter:.1f} m/s)")
                # Recession: time until the upstream volume falls 90 % of the way to its final value.
                v_up = series["up_volume_Mm3"]
                v0, vend = v_up[kb - 1], v_up[-1]
                target = vend + 0.1 * (v0 - vend)
                rec = np.where(v_up[kb:] <= target)[0]
                if len(rec):
                    lines.append(f"  - reservoir drains 90 % in {(t[kb + rec[0]] - breach)/60:.0f} min "
                                 f"({v0:.2f} -> {vend:.2f} Mm3)")
                else:
                    flags.append(f"{name}: reservoir still draining at the end of the run")

        fig, axes = plt.subplots(len(series) - 1, 1, figsize=(8, 2.2 * (len(series) - 1)), sharex=True)
        axes = np.atleast_1d(axes)
        for ax, (k, v) in zip(axes, [(k, v) for k, v in series.items() if k != "t_h"]):
            ax.plot(series["t_h"], v)
            ax.set_ylabel(k, fontsize=8)
            for e in events:
                if e["river"] == ri:
                    ax.axvline(e["t"] / 3600, color="r" if e["kind"] == "breach" else "k", lw=0.8, ls="--")
        axes[-1].set_xlabel("sim hours")
        fig.suptitle(f"{name} (inflow {q_in:.0f} m3/s)")
        fig.tight_layout()
        savefig(fig, out / f"series_{name}.png", close=False, dpi=90)
        plt.close(fig)

    # ---- cell maps at key moments ----
    moments = [("steady", 1700.0)]
    for e in events:
        if e["kind"] == "breach":
            moments += [(f"pre-breach {e['name']}", e["t"] - 30), (f"+2 min {e['name']}", e["t"] + 120),
                        (f"+15 min {e['name']}", e["t"] + 900)]
    moments.append(("end", t[-1]))
    # Ground underlay: hillshade of the bed, so the water reads against the real terrain.
    def hillshade(bed):
        gz, gx = np.gradient(bed, dx)
        az, alt = math.radians(315), math.radians(45)
        slope = np.arctan(np.hypot(gx, gz))
        aspect = np.arctan2(-gx, gz)
        hs = np.sin(alt) * np.cos(slope) + np.cos(alt) * np.sin(slope) * np.cos(az - aspect)
        return np.where(role == 0, np.nan, np.clip(hs, 0, 1))

    with np.errstate(divide="ignore", invalid="ignore"):
        froude = np.where(depth > WET_M, speed / np.sqrt(G * np.maximum(depth, WET_M)), np.nan)
    for what, arr, cmap, vmax in (("depth_m", depth, "Blues", None), ("speed_mps", speed, "magma", 4.0),
                                  ("dhdt_m_per_min", dhdt * 60, "RdBu_r", 0.5),
                                  ("froude", froude, "coolwarm", 2.0),
                                  ("dudt_mps2", dudt, "PuOr_r", 0.02)):
        cols = 4
        rows = math.ceil(len(moments) / cols)
        fig, axes = plt.subplots(rows, cols, figsize=(4 * cols, 4 * rows))
        for ax, (lab, tm) in zip(np.atleast_1d(axes).ravel(), moments):
            k = int(np.clip(np.searchsorted(t, tm), 0, len(t) - 1))
            img = arr[k].copy()
            if what in ("depth_m", "speed_mps"):
                img = np.where(depth[k] > WET_M, img, np.nan)
            elif what in ("dhdt_m_per_min", "dudt_mps2"):
                img = np.where(np.abs(img) > 1e-4, img, np.nan)
            vm = vmax if vmax else np.nanpercentile(img, 99) if np.isfinite(img).any() else 1
            signed = what.startswith(("dhdt", "dudt"))
            kw = dict(vmin=-vm, vmax=vm) if signed else dict(vmin=0, vmax=vm)
            ax.imshow(hillshade(bed_at(meta, beds, t[k])), cmap="Greys_r", origin="lower", vmin=0, vmax=1.2)
            im = ax.imshow(img, cmap=cmap, origin="lower", **kw)
            ax.set_title(f"{lab}\nt={t[k]:.0f} s", fontsize=8)
            ax.set_xticks([]); ax.set_yticks([])
            fig.colorbar(im, ax=ax, fraction=0.046)
        for ax in np.atleast_1d(axes).ravel()[len(moments):]:
            ax.axis("off")
        fig.suptitle(what)
        fig.tight_layout()
        savefig(fig, out / f"maps_{what}.png", close=False, dpi=80)
        plt.close(fig)

    # ---- flood envelopes: per breach, extra depth reached and when the flood arrived ----
    breaches = [e for e in events if e["kind"] == "breach"]
    if breaches:
        fig, axes = plt.subplots(len(breaches), 2, figsize=(9, 4.2 * len(breaches)), squeeze=False)
        for row, e in zip(axes, breaches):
            kb = int(np.searchsorted(t, e["t"]))
            ke = int(np.searchsorted(t, e["t"] + 3600))
            base = depth[kb - 1]
            rise = depth[kb:ke] - base[None]
            extra = rise.max(axis=0)
            hit = rise > 0.3
            first = np.where(hit.any(axis=0), t[kb:ke][hit.argmax(axis=0)] - e["t"], np.nan) / 60
            mine = river_id == e["river"]
            sh = hillshade(beds[-1])
            for ax, img, cmap, title, kw in (
                (row[0], np.where(mine & (extra > 0.05), extra, np.nan), "YlGnBu", "extra depth in 1 h (m)", {}),
                (row[1], np.where(mine, first, np.nan), "viridis_r", "flood arrival (min after breach)", dict(vmin=0, vmax=30)),
            ):
                ax.imshow(sh, cmap="Greys_r", origin="lower", vmin=0, vmax=1.2)
                im = ax.imshow(img, cmap=cmap, origin="lower", **kw)
                ax.set_title(f"{e['name']}: {title}", fontsize=8)
                ax.set_xticks([]); ax.set_yticks([])
                fig.colorbar(im, ax=ax, fraction=0.046)
        fig.tight_layout()
        savefig(fig, out / "maps_flood_envelope.png", close=False, dpi=80)
        plt.close(fig)

    # ---- long profiles: thalweg bed and water surface along each river at key moments ----
    rivers = meta["rivers"]
    cols = 2
    rows = math.ceil(len(rivers) / cols)
    fig, axes = plt.subplots(rows, cols, figsize=(12, 3.2 * rows), squeeze=False)
    for ax, (ri, r) in zip(axes.ravel(), enumerate(rivers)):
        ch = (river_id == ri) & (role == 1)
        bins = np.floor(along[ch]).astype(int)
        nb = bins.max() + 1
        def per_bin(v, fn):
            outv = np.full(nb, np.nan)
            for b in range(nb):
                sel = v[bins == b]
                if sel.size:
                    outv[b] = fn(sel)
            return outv
        xs = np.arange(nb) * dx / 1000
        ax.fill_between(xs, per_bin(beds[0][ch], np.min) - 1, per_bin(beds[0][ch], np.min), color="0.6")
        ax.plot(xs, per_bin(beds[0][ch], np.min), color="0.3", lw=0.8, label="bed")
        mom = [("steady", 1700.0)]
        b = r["barrier"]
        if b:
            mom.append(("barrier +1 h", b["place_s"] + 3600))
            if b["breach_s"]:
                mom += [("pre-breach", b["breach_s"] - 30), ("breach +2 min", b["breach_s"] + 120), ("breach +15 min", b["breach_s"] + 900)]
        mom.append(("end", t[-1]))
        for (lab, tm), c in zip(mom, plt.cm.plasma(np.linspace(0, 0.85, len(mom)))):
            k = int(np.clip(np.searchsorted(t, tm), 0, len(t) - 1))
            eta = (bed_at(meta, beds, t[k]) + depth[k])[ch]
            wet = depth[k][ch] > WET_M
            prof = per_bin(np.where(wet, eta, np.nan), lambda v: np.nanmedian(v) if np.isfinite(v).any() else np.nan)
            ax.plot(xs, prof, color=c, lw=1.1, label=f"{lab} ({t[k]/60:.0f} min)")
        if b:
            ax.axvline(b["at"] * r["length_cells"] * dx / 1000, color="k", ls=":", lw=0.8)
        ax.set_title(f"{r['name']} ({r['inflow_m3s']:.0f} m3/s)", fontsize=9)
        ax.set_xlabel("km from source", fontsize=8)
        ax.set_ylabel("m", fontsize=8)
        ax.legend(fontsize=6, loc="upper right")
    for ax in axes.ravel()[len(rivers):]:
        ax.axis("off")
    fig.tight_layout()
    savefig(fig, out / "profiles.png", close=False, dpi=80)
    plt.close(fig)

    lines += ["", "## Flags", ""] + ([f"- {f}" for f in flags] or ["- none"])
    (out / "report.md").write_text("\n".join(lines), encoding="utf-8")
    print("\n".join(lines))
    kept = keep_dir(out, "water_lab", label)
    print(f"\nwrote {out}; kept {len(kept)} files in charts/water_lab/{label}")


NL = chr(10)
ROLE_NAMES = ["wall", "channel", "floodplain", "barrier"]


def game_compare(label: str) -> None:
    """In-game cell maps vs the headless run: does the game hold the same water on the same bed?"""
    root, meta, t, raw, beds, cells, along = load(label)
    river_id, role = cells[0], cells[1]
    gdir = REPO / "debug_runs" / "water_lab" / "game"
    out = gdir / "report"
    out.mkdir(parents=True, exist_ok=True)
    stills = sorted(gdir.glob("*.cells.json"))
    if not stills:
        sys.exit(f"no cell maps in {gdir} (run playcheck --scene waterlab)")
    lines = [f"# Water lab in game vs headless `{label}`", ""]
    flags: list[str] = []
    for sj in stills:
        gm = json.loads(sj.read_text(encoding="utf-8"))
        side = gm["side"]
        lay = np.fromfile(sj.with_suffix("").with_suffix(".cells.f32"), dtype="<f4").reshape(len(gm["layers"]), side, side)
        L = dict(zip(gm["layers"], lay))
        k = int(np.clip(np.searchsorted(t, gm["t"]), 0, len(t) - 1))
        h_head = raw[k, 0]
        bed_head = bed_at(meta, beds, t[k]) + gm["lift_m"]
        stem = sj.name.replace(".cells.json", "")
        lines += [f"## {stem} (game t={gm['t']:.0f} s, headless frame t={t[k]:.0f} s)", "",
                  f"inflow {gm['inflow_m3s']:.0f} m3/s, {len(gm['sources'])} sources, mass {gm['mass_m3']/1e6:.2f} Mm3 "
                  f"(headless {meta['frames']['mass_m3'][k]/1e6:.2f} Mm3)", ""]
        # Stamp fidelity: the solver's bed vs the bed the lab meant (and vs headless incl. barriers).
        err = L["bed_m"] - bed_head
        lines.append("| role | cells | bed err mean m | bed err min / max m |")
        lines.append("|---|---|---|---|")
        for ro, nm in enumerate(ROLE_NAMES):
            m = role == ro
            if m.any():
                e = err[m]
                lines.append(f"| {nm} | {m.sum()} | {e.mean():+.2f} | {e.min():+.2f} / {e.max():+.2f} |")
                if ro in (1, 2) and np.abs(e).max() > 0.5:
                    flags.append(f"{stem}: {nm} bed off the authored bed by up to {np.abs(e).max():.1f} m")
        lines += ["", "| river | channel wet game / headless | mean channel depth game / headless m | edge-vs-centre depth game |",
                  "|---|---|---|---|"]
        for ri, r in enumerate(meta["rivers"]):
            ch = (river_id == ri) & (role == 1)
            wet_g = (L["depth_m"][ch] > WET_M).mean()
            wet_h = (h_head[ch] > WET_M).mean()
            dg, dh = L["depth_m"][ch].mean(), h_head[ch].mean()
            fp1 = (river_id == ri) & (role == 2)
            edge = L["depth_m"][fp1].mean()
            lines.append(f"| {r['name']} | {wet_g:.0%} / {wet_h:.0%} | {dg:.2f} / {dh:.2f} | floodplain {edge:.2f} vs channel {dg:.2f} |")
            if wet_g < 0.8 * wet_h:
                flags.append(f"{stem}: {r['name']} channel only {wet_g:.0%} wet in game vs {wet_h:.0%} headless")
            if dh > 0.2 and abs(dg / dh - 1) > 0.3:
                flags.append(f"{stem}: {r['name']} channel depth {dg:.2f} m in game vs {dh:.2f} m headless")
        lines.append("")
        fig, ax = plt.subplots(1, 4, figsize=(18, 4.6))
        vm = max(float(np.percentile(h_head[h_head > WET_M], 99)) if (h_head > WET_M).any() else 1.0, 0.5)
        for a, img, ttl, kw in (
            (ax[0], np.where(L["depth_m"] > WET_M, L["depth_m"], np.nan), "game depth m", dict(cmap="Blues", vmin=0, vmax=vm)),
            (ax[1], np.where(h_head > WET_M, h_head, np.nan), "headless depth m", dict(cmap="Blues", vmin=0, vmax=vm)),
            (ax[2], np.where(role > 0, L["depth_m"] - h_head, np.nan), "game - headless depth m", dict(cmap="RdBu_r", vmin=-2, vmax=2)),
            (ax[3], np.where(role > 0, err, np.nan), "game bed - authored bed m", dict(cmap="PuOr_r", vmin=-5, vmax=5)),
        ):
            a.imshow(np.where(role == 0, 0.0, np.nan), cmap="Greys", origin="lower", vmin=-1, vmax=1)
            im = a.imshow(img, origin="lower", **kw)
            a.set_title(ttl, fontsize=9)
            a.set_xticks([]); a.set_yticks([])
            fig.colorbar(im, ax=a, fraction=0.046)
        fig.suptitle(f"{stem}: game t={gm['t']:.0f} s vs headless {label} t={t[k]:.0f} s")
        fig.tight_layout()
        savefig(fig, out / f"compare_{stem}.png", close=False, dpi=80)
        plt.close(fig)
    lines += ["## Flags", ""] + ([f"- {f}" for f in flags] or ["- none"])
    (out / "report.md").write_text(NL.join(lines), encoding="utf-8")
    print(NL.join(lines))
    kept = keep_dir(out, "water_lab", "game")
    print(NL + f"wrote {out}; kept {len(kept)} files in charts/water_lab/game")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args and args[0] == "--game":
        game_compare(args[1] if len(args) > 1 else "latest")
    else:
        main(args[0] if args else "latest")
