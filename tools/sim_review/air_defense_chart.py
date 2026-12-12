"""Air defence coverage + engagement chart from the debug dump's `air_defense` section
(`src/dev/sim_run_dump_air_defense.rs`). Counts only, no verdicts.

    python tools/sim_review/air_defense_chart.py [DUMP] [--label L] [--placement good|bad]

Left: terrain, radar rings (dashed), launcher envelopes (filled, min range hollow), live tracks
by class, logged leak positions by reason, per-site readiness callout.
Right: leak / skip reasons (worst first), per-site saturation (peak channels, lowest magazine),
kill rate per threat class against the `expected/ad_bands_v1.json` band.
Writes charts/air_defense/<label>/air_defense.png.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib.pyplot as plt
from matplotlib.lines import Line2D
from matplotlib.patches import Circle, Patch

from chart_out import save, savefig
from chart_style import (AMBER, BLUE, CYAN, GREEN, INK, INK2, LABEL_PAD, RED, SLATE, TEAL, header,
                         map_and_bars, no_data, ranked_barh, ratio_colour, style_bars, style_map, world_inset)

REPO = Path(__file__).resolve().parents[2]
BANDS = REPO / "tools/sim_review/expected/ad_bands_v1.json"

KIND_COLOUR = {"sam_short": TEAL, "sam_medium": BLUE, "abm": "#6b46c1"}
CLASS_COLOUR = {"CruiseSubsonic": AMBER, "CruiseSupersonic": "#d69e2e", "SrbmBallistic": RED,
                "QuasiBallistic": "#9b2c2c", "HypersonicGlide": "#805ad5", "DroneOneway": SLATE}
REASON_COLOUR = {"NoSite": SLATE, "WeaponsHold": SLATE, "OutOfEnvelope": RED, "ChannelsFull": RED,
                 "NoRounds": RED, "KinematicMiss": AMBER, "FuzePk": AMBER, "ImpactLeak": RED}


def kind_colour(kind: str) -> str:
    for k, c in KIND_COLOUR.items():
        if k.lower() in kind.lower():
            return c
    return CYAN


def draw_terrain(ax, d: dict) -> tuple[float, float, float, float] | None:
    field = ((d.get("logistics_legs") or {}).get("field") or {}).get("overview")
    if not field:
        return None
    from chart_legs import draw_field
    draw_field(ax, field)
    s = field["stride"]
    x0, z0 = field["origin"]
    return (x0, x0 + field["width"] * s, z0, z0 + field["height"] * s)


def draw_map(ax, ad: dict, world) -> None:
    pts = []
    for r in ad.get("radars", []):
        x, z = r["tile"]
        pts.append((x, z))
        ax.add_patch(Circle((x, z), r["range_tiles"], fill=False, ls="--", lw=1.0,
                            ec=INK2 if r.get("powered") else SLATE, alpha=0.8, zorder=3))
        ax.plot([x], [z], "^", ms=7, mfc="white", mec=INK, zorder=6)
    tm = ad.get("tile_metres", 16.0)
    for s in ad.get("launchers", []):
        x, z = s["tile"]
        pts.append((x, z))
        c = SLATE if s.get("weapons_hold") or not s.get("powered") else kind_colour(s["kind"])
        ax.add_patch(Circle((x, z), s["max_range_tiles"], fc=c, ec=c, alpha=0.10, lw=1.2, zorder=2))
        ax.add_patch(Circle((x, z), s["max_range_tiles"], fill=False, ec=c, lw=1.2, zorder=3))
        ax.add_patch(Circle((x, z), s["min_range_m"] / tm, fill=False, ec=c, lw=0.8, ls=":", zorder=3))
        ax.plot([x], [z], "s", ms=8, mfc=c, mec=INK, zorder=6)
        state = "HOLD" if s.get("weapons_hold") else ("OFF" if not s.get("powered") else "FREE")
        ax.annotate(f"{s['kind']}: {s['channels_busy']}/{s['channels_total']} ch · "
                    f"{s['rounds']}/{s['magazine_capacity']} rds [{state}]",
                    (x, z), xytext=(8, 8), textcoords="offset points", fontsize=7, color=INK, zorder=9,
                    bbox=dict(fc="white", ec=c, lw=0.8, alpha=0.9, pad=1.5))
    for t in ad.get("tracks", []):
        x, z = t["tile"]
        pts.append((x, z))
        ms = 4 + min(6, t.get("alt_m", 0) / 5000)
        ax.plot([x], [z], "o", ms=ms, mfc=CLASS_COLOUR.get(t["class"], CYAN), mec=INK, mew=0.5, zorder=7)
    for e in ad.get("leak_events_recent", []):
        if not e.get("tile"):
            continue
        x, z = e["tile"]
        pts.append((x, z))
        ax.plot([x], [z], "x", ms=7, mew=1.8, color=REASON_COLOUR.get(e["reason"], RED), zorder=8)
    rings = [(r["tile"], r["range_tiles"]) for r in ad.get("radars", [])]
    rings += [(s["tile"], s["max_range_tiles"]) for s in ad.get("launchers", [])]
    ext = [(x + sx * rad, z + sz * rad) for (x, z), rad in rings for sx in (-1, 1) for sz in (-1, 1)] + pts
    if ext:
        xs, zs = [p[0] for p in ext], [p[1] for p in ext]
        pad = max(6.0, 0.05 * max(max(xs) - min(xs), max(zs) - min(zs)))
        view = [min(xs) - pad, max(xs) + pad, min(zs) - pad, max(zs) + pad]
        if world:
            view = [max(view[0], world[0]), min(view[1], world[1]), max(view[2], world[2]), min(view[3], world[3])]
        ax.set_xlim(view[0], view[1])
        ax.set_ylim(view[2], view[3])
        if world:
            world_inset(ax, world, tuple(view))
    elif world:
        ax.set_xlim(world[0], world[1])
        ax.set_ylim(world[2], world[3])
    style_map(ax)
    ax.legend(handles=[
        Line2D([], [], ls="--", color=INK2, label="radar range"),
        Patch(fc=BLUE, alpha=0.25, ec=BLUE, label="launcher envelope (dotted: min range)"),
        Line2D([], [], marker="s", ls="", mfc=SLATE, mec=INK, label="site on hold / unpowered"),
        Line2D([], [], marker="o", ls="", mfc=AMBER, mec=INK, label="live track (size = altitude)"),
        Line2D([], [], marker="x", ls="", color=RED, mew=1.8, label="leak / miss position"),
    ], loc="upper left", fontsize=7, framealpha=0.9)


def kill_rates(ad: dict) -> dict[str, tuple[int, int]]:
    ix, lk = ad.get("intercepted_by_class") or {}, ad.get("leaked_by_class") or {}
    return {k: (int(ix.get(k, 0)), int(ix.get(k, 0)) + int(lk.get(k, 0))) for k in set(ix) | set(lk)}


def draw_saturation(ax, ad: dict) -> None:
    ax.set_title("site saturation — peak channels / total, lowest magazine / capacity", fontsize=9, loc="left")
    rows = []
    for s in ad.get("launchers", []):
        ch = s["channels_peak"] / max(1, s["channels_total"])
        mag = 1 - s["rounds_min"] / max(1, s["magazine_capacity"])
        x, z = s["tile"]
        rows.append((f"{s['kind']} ({x:.0f},{z:.0f})", ch, mag, s))
    if not rows:
        no_data(ax, "no launchers in dump")
        return
    rows.sort(key=lambda r: max(r[1], r[2]), reverse=True)
    rows = rows[:8][::-1]
    y = range(len(rows))
    ax.barh([i + 0.18 for i in y], [r[1] for r in rows], height=0.34, color=[ratio_colour(r[1]) for r in rows])
    ax.barh([i - 0.18 for i in y], [r[2] for r in rows], height=0.34,
            color=[RED if r[2] >= 1 else (AMBER if r[2] >= 0.75 else SLATE) for r in rows])
    ax.set_yticks(list(y), [r[0] for r in rows])
    ax.set_xlim(0, 1.0 * LABEL_PAD)
    for i, r in enumerate(rows):
        s = r[3]
        ax.text(r[1] + 0.02, i + 0.18, f"ch {s['channels_peak']}/{s['channels_total']}", va="center", fontsize=6)
        ax.text(r[2] + 0.02, i - 0.18, f"rds min {s['rounds_min']}/{s['magazine_capacity']}", va="center", fontsize=6)
    style_bars(ax, "fraction used (top bar channels, bottom bar magazine spent)")


def draw_kill_rate(ax, ad: dict, placement: str) -> None:
    bands = (json.loads(BANDS.read_text(encoding="utf-8")).get("bands") if BANDS.exists() else {}) or {}
    kr = kill_rates(ad)
    ax.set_title(f"kill rate by class vs '{placement}' band", fontsize=9, loc="left")
    if not kr:
        no_data(ax, "no launches recorded")
        return
    rows = sorted(kr.items(), key=lambda kv: (kv[1][0] / kv[1][1]) if kv[1][1] else 1.0)[::-1]
    for i, (cls, (killed, total)) in enumerate(rows):
        rate = killed / total if total else 0.0
        band = (bands.get(cls) or {}).get(placement)
        ok = band is None or band[0] <= rate <= band[1]
        ax.barh(i, rate, color=GREEN if ok else (AMBER if band and rate > band[1] else RED), height=0.6)
        if band:
            ax.plot([band[0], band[0]], [i - 0.4, i + 0.4], ls="--", color=INK, lw=1)
            ax.plot([band[1], band[1]], [i - 0.4, i + 0.4], ls=":", color=INK2, lw=1)
        ax.text(rate + 0.02, i, f"{killed}/{total} ({rate:.0%})", va="center", fontsize=7)
    ax.set_yticks(range(len(rows)), [r[0] for r in rows])
    ax.set_xlim(0, LABEL_PAD)
    style_bars(ax, "intercepted / (intercepted + leaked); dashed = band low, dotted = band high")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", nargs="?", type=Path, default=REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--label", default="latest")
    ap.add_argument("--placement", default="good", choices=["good", "bad"])
    ap.add_argument("-o", "--out", type=Path)
    a = ap.parse_args()
    d = json.loads(a.dump.read_text(encoding="utf-8"))
    ad = d.get("air_defense")
    if not ad:
        raise SystemExit("no air_defense section in dump (rebuild with the dump section, rerun)")
    fig, ax_map, (ax_r, ax_s, ax_k) = map_and_bars(3)
    draw_map(ax_map, ad, draw_terrain(ax_map, d))
    reasons = ad.get("leak_pushed_by_reason") or {}
    ranked_barh(ax_r, list(reasons.items()), "leak / skip reasons (track-steps; impacts are events)",
                fmt=lambda v: f"{v:.0f}", colour=lambda r: REASON_COLOUR.get(r[0], RED), empty="no leaks logged")
    draw_saturation(ax_s, ad)
    draw_kill_rate(ax_k, ad, a.placement)
    kr = kill_rates(ad)
    killed, total = sum(v[0] for v in kr.values()), sum(v[1] for v in kr.values())
    sm = ad.get("summary") or {}
    scene = (d.get("launch") or {}).get("test_scene", a.dump.stem)
    header(fig, f"air defence — {scene} tick {ad.get('tick')}",
           f"{len(ad.get('launchers', []))} launchers, {len(ad.get('radars', []))} radars, "
           f"{sm.get('inbound', 0)} inbound now",
           f"killed {killed}/{total}" + (f" ({killed / total:.0%})" if total else "") +
           f", top reason {max(reasons, key=reasons.get) if reasons else 'none'}")
    out = save(fig, "air_defense", "air_defense.png", a.label) if not a.out else None
    if a.out:
        a.out.parent.mkdir(parents=True, exist_ok=True)
        savefig(fig, a.out, close=False, dpi=110, bbox_inches="tight")
        plt.close(fig)
        out = a.out
    print(json.dumps({"chart": str(out)}))


if __name__ == "__main__":
    main()
