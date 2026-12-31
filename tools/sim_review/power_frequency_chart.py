"""Plot frequency and available reserve at dump samples, following node anchors across island renumbering."""

import argparse
import json
import math
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt

from chart_out import savefig
from power_history_chart import _rows


def traces(rows):
    """Missing islands break lines. Offline samples stay visible as crosses at the baseline."""
    samples = [{s["anchor_node"]: s for s in r.get("grid_islands", [])} for r in rows]
    keys = sorted({key for sample in samples for key in sample})
    result = {}
    for key in keys:
        series = [sample.get(key, {}) for sample in samples]
        hz = [s.get("frequency_hz", math.nan) for s in series]
        reserve = [s.get("reserve_mw", math.nan) for s in series]
        last = next(s for s in reversed(series) if s)
        result[key] = (last["id"], hz, reserve)
    return result


def draw(rows, label, path):
    ticks = [r["tick"] for r in rows]
    curves = traces(rows)
    if not curves:
        raise ValueError("No recorded grid frequency samples")
    # Keep each page legible even after a network fragments.
    keys = sorted(curves, key=lambda k: -max(abs(h - 50) for h in curves[k][1] if math.isfinite(h)))
    for start in range(0, len(keys), 6):
        page = keys[start:start + 6]
        fig, (freq, headroom) = plt.subplots(2, 1, sharex=True, figsize=(12, 6.4))
        fig.subplots_adjust(left=.09, right=.75, top=.82, bottom=.12, hspace=.28)
        fig.suptitle(f"Grid frequency and reserve   /   {label}", x=.09, y=.97, ha="left", weight="bold")
        fig.text(.09, .90, "Each point is a dump sample. Crosses mark power loss. Gaps mean no sample for that node.")
        freq.axhline(50, color="#536879", lw=1, ls="--")
        freq.axhline(49.5, color="#bd5624", lw=1, ls=":")
        freq.text(1.02, .16, "50 Hz   nominal\n49.5 Hz   low warning", transform=freq.transAxes, fontsize=9)
        for key in page:
            island, hz, reserve = curves[key]
            online = [v if v > 0 else math.nan for v in hz]
            line, = freq.plot(ticks, online, ".-", ms=4, lw=1.6, label=f"Grid {island}  /  node {key}")
            off = [t for t, v in zip(ticks, hz) if v == 0]
            freq.scatter(off, [.05] * len(off), marker="x", color=line.get_color(), transform=freq.get_xaxis_transform())
            headroom.plot(ticks, reserve, ".-", ms=4, lw=1.6, color=line.get_color())
        freq.legend(loc="upper left", bbox_to_anchor=(1.01, 1), frameon=False, fontsize=8, title="Last grid ID  /  anchor")
        freq.set_ylabel("Frequency (Hz)")
        headroom.set_ylabel("Available reserve (MW)")
        headroom.set_ylim(bottom=0, top=max(1, headroom.get_ylim()[1]))
        headroom.set_xlabel("Simulation tick")
        for ax in (freq, headroom):
            ax.grid(axis="y", alpha=.25)
            ax.spines[["top", "right"]].set_visible(False)
        output = path if not start else path.with_name(f"{path.stem}_{start // 6 + 1}.png")
        output.parent.mkdir(parents=True, exist_ok=True)
        savefig(fig, output, dpi=120, facts={"anchors": page, "samples": len(ticks)})
        print(f"wrote {output}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dump", type=Path)
    parser.add_argument("--label")
    parser.add_argument("-o", "--out", type=Path, required=True)
    args = parser.parse_args()
    draw(_rows(json.loads(args.dump.read_text(encoding="utf-8"))), args.label or args.dump.stem, args.out)
