"""Chart truck legs from a sim dump: where trucks can and cannot drive, and how often failing
legs are re-planned. Reads the debug-only `logistics_legs` + `road_graph` sections (see
`src/dev/sim_run_dump_legs.rs`) and, for the retry timeline, the run log's
`logistics::legs ... unreachable` lines.

    python tools/sim_review/chart_legs.py                       # sim_run_dump.json + playcheck_run.log
    python tools/sim_review/chart_legs.py --dump D.json --log L.log --out DIR --tag before

Writes `<tag>_legs_map.png` (whole map), `<tag>_legs_detail.png` (round the failing legs) and
`<tag>_legs_retries.png` (re-plans of unreachable legs over sim time). Counts only, no verdicts.
"""
from __future__ import annotations

import argparse
import json
import re
from collections import Counter, defaultdict
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
import numpy as np  # noqa: E402
from matplotlib.colors import ListedColormap  # noqa: E402
from matplotlib.lines import Line2D  # noqa: E402
from matplotlib.patches import Patch  # noqa: E402
from chart_out import charts_dir, savefig, spread_texts  # noqa: E402  (charts/<domain>/, kept in git)
from chart_style import world_inset  # noqa: E402

_REPO = Path(__file__).resolve().parents[2]
BLUE, ORANGE, AQUA, YELLOW, MAGENTA, GREEN, VIOLET, RED = (
    "#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647")
INK, INK2 = "#191919", "#666666"
LAND_WALL, WATER_WALL = "#4d6b3c", "#5b8fd6"

_LEG = re.compile(r"leg (\d+)->(\d+) unreachable(?: \(try (\d+), tick (\d+)\))?")
_TS = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:(\d\d):(\d\d)(?:\.\d+)?)")


def decode(r: dict) -> np.ndarray:
    raw = bytes.fromhex(r["data"])
    return np.frombuffer(raw, dtype=np.uint8).reshape(r["height"], r["width"])


def field_rgb(codes: np.ndarray) -> np.ndarray:
    """Land wall / water wall / speed (light = fast) as RGB."""
    rgb = np.zeros(codes.shape + (3,), dtype=float)
    speed = np.clip((codes.astype(float) - 2) / 100.0, 0, 1)
    grey = 0.55 + 0.42 * speed
    for c in range(3):
        rgb[..., c] = grey
    rgb[codes == 0] = matplotlib.colors.to_rgb(LAND_WALL)
    rgb[codes == 1] = matplotlib.colors.to_rgb(WATER_WALL)
    return rgb


def draw_field(ax, r: dict) -> None:
    codes = decode(r)
    s = r["stride"]
    x0, y0 = r["origin"]
    ax.imshow(field_rgb(codes), origin="lower", interpolation="nearest",
              extent=(x0, x0 + r["width"] * s, y0, y0 + r["height"] * s))


def draw_network(ax, graph: dict) -> None:
    for e in graph.get("edge_rows", []):
        if not e.get("head") or not e.get("tail"):
            continue
        (hx, hz), (tx, tz) = e["head"], e["tail"]
        rail = "rail" in (e.get("profile") or "")
        color = RED if e.get("closed") else (VIOLET if rail else INK)
        ax.plot([hx + .5, tx + .5], [hz + .5, tz + .5], color=color, lw=2, solid_capstyle="round", zorder=3)
    for ln in graph.get("line_rows", []):
        if not ln.get("works_open"):
            continue
        n = np.array(ln["nodes"], dtype=float) + .5
        ax.plot(n[:, 0], n[:, 1], color=ORANGE, lw=2, ls=(0, (3, 2)), zorder=4)
    for b in graph.get("bridges", []):
        ax.plot([b["a"][0], b["b"][0]], [b["a"][1], b["b"][1]], color=MAGENTA, lw=4, zorder=5)


FAIL_TAG = {"from_land_wall": "FROM_WALL", "from_water_wall": "FROM_WATER", "to_land_wall": "TO_WALL",
            "to_water_wall": "TO_WATER", "disconnected": "NO_PATH", "no_field": "?"}
SLOWEST_LEGS = 3


def _speed_at(field: dict | None, x: float, z: float) -> int | None:
    """Raster code at a tile (2+ = speed), None outside the raster."""
    if not field:
        return None
    s = field["stride"]
    i, j = int((z - field["origin"][1]) // s), int((x - field["origin"][0]) // s)
    if not (0 <= i < field["height"] and 0 <= j < field["width"]):
        return None
    return int(field["data"][2 * (i * field["width"] + j):2 * (i * field["width"] + j) + 2], 16)


def draw_slowest(ax, legs: dict, field: dict | None, bounds) -> list:
    """Distance / time halfway along the part in view of the slowest legs; slowest sampled tile in amber."""
    texts = []
    rows = [r for r in legs.get("rows", []) if r["reachable"] and r.get("time_s_12mps") and len(r["route"]) >= 2]
    for r in sorted(rows, key=lambda r: -r["time_s_12mps"])[:SLOWEST_LEGS]:
        p = np.array(r["route"])
        dist_t = float(np.sum(np.hypot(*np.diff(p, axis=0).T)))
        x0, x1, z0, z1 = bounds
        shown = p[(p[:, 0] >= x0) & (p[:, 0] <= x1) & (p[:, 1] >= z0) & (p[:, 1] <= z1)]
        if not len(shown):
            continue
        mid = shown[len(shown) // 2]
        texts.append(ax.text(
            mid[0], mid[1], f"{r['from']}→{r['to']}: {dist_t * 16 / 1000:.1f} km / {r['time_s_12mps'] / 60:.1f} min",
            fontsize=6.5, color=INK, zorder=9, bbox=dict(fc="#fefcbf", ec=YELLOW, lw=.6, pad=1)))
        codes = [(c, pt) for pt in p if (c := _speed_at(field, pt[0], pt[1])) is not None and c >= 2]
        if codes:
            _, (sx, sz) = min(codes, key=lambda cp: cp[0])
            ax.plot([sx], [sz], "D", ms=8, mfc=ORANGE, mec=INK, mew=.8, zorder=9)
    return texts


def draw_legs(ax, legs: dict, label_sites: bool, bounds=None) -> list:
    texts = []
    for r in legs.get("rows", []):
        if r["reachable"] and len(r["route"]) >= 2:
            p = np.array(r["route"])
            ax.plot(p[:, 0], p[:, 1], color=AQUA, lw=1.2, alpha=.8, zorder=6)
    for r in legs.get("rows", []):
        if r["reachable"]:
            continue
        (fx, fz), (tx, tz) = r["from_tile"], r["to_tile"]
        ax.annotate("", xy=(tx, tz), xytext=(fx, fz), zorder=7,
                    arrowprops=dict(arrowstyle="-|>", color=RED, lw=1.6, ls="--"))
        ax.plot([tx], [tz], "o", ms=8, mfc="white", mec=RED, mew=2, zorder=8)
        hint = FAIL_TAG.get(r.get("fail_hint") or "", "")
        texts.append(ax.text(
            tx + 1.5, tz + 1.5, f"{r['from']}→{r['to']} ×{r['failed_plans']}" + (f" [{hint}]" if hint else ""),
            fontsize=7, color=INK, zorder=9, bbox=dict(fc="white", ec="none", alpha=.75, pad=1), clip_on=True))
    for s in legs.get("sites", []):
        x, z = s["tile"]
        if bounds and not (bounds[0] <= x <= bounds[1] and bounds[2] <= z <= bounds[3]):
            continue
        ax.plot([x], [z], "s", ms=6, mfc=YELLOW, mec=INK, mew=.8, zorder=8)
        if label_sites:
            texts.append(ax.text(x + 1, z - 3, f"{s['id']} {s['role']}", fontsize=6, color=INK2, zorder=9))
    return texts


def legend(ax) -> None:
    ax.legend(handles=[
        Patch(color=LAND_WALL, label="wall (land: forest / slope)"),
        Patch(color=WATER_WALL, label="wall (water deeper than ford)"),
        Line2D([], [], color=INK, lw=2, label="road edge (router)"),
        Line2D([], [], color=VIOLET, lw=2, label="rail edge"),
        Line2D([], [], color=RED, lw=2, label="closed edge"),
        Line2D([], [], color=ORANGE, lw=2, ls="--", label="line with open works"),
        Line2D([], [], color=MAGENTA, lw=4, label="bridge"),
        Line2D([], [], color=AQUA, lw=1.2, label="planned leg route"),
        Line2D([], [], color=RED, lw=1.6, ls="--", label="unreachable leg (×failed plans [end-tile hint])"),
        Line2D([], [], marker="D", ls="", mfc=ORANGE, mec=INK, label="slowest tile on a slowest leg"),
        Line2D([], [], marker="s", ls="", mfc=YELLOW, mec=INK, label="order site"),
    ], loc="upper left", bbox_to_anchor=(1.01, 1), fontsize=7, framealpha=.9)


def chart_maps(dump: dict, out: Path, tag: str) -> list[Path]:
    legs, graph = dump.get("logistics_legs") or {}, dump.get("road_graph") or {}
    field = legs.get("field") or {}
    title = (f"{tag}: truck legs at tick {legs.get('tick')} — {legs.get('reachable', 0)} reachable, "
             f"{legs.get('unreachable', 0)} unreachable, {legs.get('plans_unreachable', 0)} failed plans total")
    paths = []
    for kind in ("overview", "detail"):
        r = field.get(kind)
        if not r:
            continue
        fig, ax = plt.subplots(figsize=(11, 11))
        draw_field(ax, r)
        draw_network(ax, graph)
        s = r["stride"]
        b = (r["origin"][0], r["origin"][0] + r["width"] * s, r["origin"][1], r["origin"][1] + r["height"] * s)
        texts = draw_legs(ax, legs, label_sites=kind == "detail", bounds=b)
        texts += draw_slowest(ax, legs, field.get("detail") or field.get("overview"), b)
        ax.set_xlim(b[0], b[1])
        ax.set_ylim(b[2], b[3])
        if kind == "detail" and field.get("overview"):
            o = field["overview"]
            world = (o["origin"][0], o["origin"][0] + o["width"] * o["stride"],
                     o["origin"][1], o["origin"][1] + o["height"] * o["stride"])
            world_inset(ax, world, b)
        ax.set_xlabel("tile x (16 m)")
        ax.set_ylabel("tile z (16 m)")
        ax.set_title(title + ("" if kind == "overview" else " (detail)"), fontsize=10)
        legend(ax)
        p = out / f"{tag}_legs_{'map' if kind == 'overview' else 'detail'}.png"
        fig.tight_layout()
        spread_texts(fig, texts)
        savefig(fig, p, close=False, dpi=110)
        plt.close(fig)
        paths.append(p)
    return paths


def chart_retries(dump: dict, log: Path | None, out: Path, tag: str) -> Path | None:
    events: list[tuple[float, str]] = []  # (x, pair)
    x_is_tick = False
    if log and log.exists():
        t_first = None
        for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
            m = _LEG.search(line)
            if not m or "logistics::legs" not in line:
                continue
            pair = f"{m.group(1)}→{m.group(2)}"
            if m.group(4):
                x_is_tick = True
                events.append((float(m.group(4)), pair))
                continue
            ts = _TS.search(line)
            if ts:
                import datetime as dt
                t = dt.datetime.fromisoformat(ts.group(1)).timestamp()
                t_first = t if t_first is None else t_first
                events.append((t - t_first, pair))
    hist = (dump.get("logistics_legs") or {}).get("failed_plans_hist") or {}
    fig, (a1, a2) = plt.subplots(1, 2, figsize=(14, 5.5), gridspec_kw={"width_ratios": [3, 1]})
    if events:
        counts = Counter(p for _, p in events)
        order = [p for p, _ in counts.most_common(12)]
        by = defaultdict(list)
        for x, p in events:
            if p in order:
                by[p].append(x)
        for i, p in enumerate(order):
            a1.plot(by[p], [i] * len(by[p]), "|", ms=12, mew=2, color=RED if counts[p] > 3 else ORANGE)
            a1.text(1.005, i, f"{counts[p]}", transform=a1.get_yaxis_transform(), fontsize=8, va="center", color=INK)
        a1.set_yticks(range(len(order)), order)
        a1.invert_yaxis()
        a1.set_xlabel("sim tick" if x_is_tick else "wall-clock seconds since first failure")
        a1.set_title(f"{tag}: unreachable plans per leg ({len(events)} total log lines)", fontsize=10)
        a1.grid(axis="x", color="#e5e5e5")
    else:
        a1.text(.5, .5, "no unreachable-leg log lines", ha="center", va="center", transform=a1.transAxes)
        a1.set_title(f"{tag}: unreachable plans per leg (0)", fontsize=10)
    if hist:
        ks = sorted(hist, key=int)
        a2.bar(ks, [hist[k] for k in ks], color=BLUE, width=.6)
        a2.set_xlabel("failed plans in a row")
        a2.set_ylabel("unreachable legs in book")
    a2.set_title("at dump time", fontsize=10)
    for a in (a1, a2):
        a.spines[["top", "right"]].set_visible(False)
    fig.tight_layout()
    p = out / f"{tag}_legs_retries.png"
    savefig(fig, p, close=False, dpi=110)
    plt.close(fig)
    return p


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--dump", type=Path, default=_REPO / "debug_runs/sim_run_dump.json")
    ap.add_argument("--log", type=Path, default=_REPO / "debug_runs/sim_review/playcheck_run.log")
    ap.add_argument("--out", type=Path, default=charts_dir("logistics"))
    ap.add_argument("--tag", default="run")
    a = ap.parse_args()
    dump = json.loads(a.dump.read_text(encoding="utf-8"))
    a.out.mkdir(parents=True, exist_ok=True)
    paths = chart_maps(dump, a.out, a.tag)
    p = chart_retries(dump, a.log, a.out, a.tag)
    legs = dump.get("logistics_legs") or {}
    print(f"legs={legs.get('legs')} reachable={legs.get('reachable')} unreachable={legs.get('unreachable')} "
          f"plans_unreachable={legs.get('plans_unreachable')} hist={legs.get('failed_plans_hist')}")
    for r in legs.get("rows", []):
        if not r["reachable"]:
            print(f"  unreachable {r['from']}->{r['to']} from {r['from_tile']} to {r['to_tile']} x{r['failed_plans']}")
    for q in [*paths, p]:
        print("wrote", q)


if __name__ == "__main__":
    main()
