"""Shared look for sim_review charts: map on the left, ranked bars (worst first) on the right.

    from chart_style import STATUS, map_and_bars, ranked_barh, header, world_inset

Palette: green healthy / served / engaged, amber degraded / queued / 75-100 % load,
red dark / leaked / unreachable / > 100 %, slate idle / hold / no site.
"""
from __future__ import annotations

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from matplotlib.patches import Rectangle  # noqa: E402

GREEN, AMBER, RED, SLATE = "#2f855a", "#dd6b20", "#c53030", "#718096"
BLUE, TEAL, CYAN = "#2b6cb0", "#319795", "#00b5d8"
INK, INK2, GRID = "#1a202c", "#4a5568", "#e2e8f0"
STATUS = {"good": GREEN, "warn": AMBER, "bad": RED, "idle": SLATE}

# Right-margin factor so value labels at bar tips never clip.
LABEL_PAD = 1.30


def ratio_colour(r: float) -> str:
    """Load ratio (used / capacity): < 0.75 green, 0.75-1 amber, > 1 red."""
    if r > 1.0:
        return RED
    return AMBER if r >= 0.75 else GREEN


def fill_colour(r: float) -> str:
    """Fraction served / fulfilled: >= 0.9 green, >= 0.4 amber, else red."""
    if r >= 0.9:
        return GREEN
    return AMBER if r >= 0.4 else RED


def map_and_bars(n_bars: int, figsize=(17, 9.5), map_frac: float = 0.54):
    """Figure with the map axis (left) and `n_bars` stacked bar axes (right)."""
    fig = plt.figure(figsize=figsize)
    gs = fig.add_gridspec(n_bars, 2, width_ratios=[map_frac, 1 - map_frac], wspace=0.28, hspace=0.55)
    ax_map = fig.add_subplot(gs[:, 0])
    bars = [fig.add_subplot(gs[i, 1]) for i in range(n_bars)]
    return fig, ax_map, bars


def ranked_barh(ax, rows, title: str, fmt=lambda v: f"{v:g}", xlabel: str = "", colour=None,
                worst_first: bool = True, max_rows: int = 10, empty: str = "no data", xmax=None) -> None:
    """Horizontal bars from `(label, value)` rows, worst (largest) at the top, labels at the tips."""
    ax.set_title(title, fontsize=9, loc="left")
    rows = sorted(rows, key=lambda r: r[1], reverse=worst_first)[:max_rows]
    if not rows:
        no_data(ax, empty)
        return
    labels = [r[0] for r in rows][::-1]
    vals = [r[1] for r in rows][::-1]
    cols = [colour(r) if callable(colour) else (colour or SLATE) for r in rows][::-1]
    ax.barh(labels, vals, color=cols, height=0.65)
    top = xmax if xmax is not None else max(vals) or 1.0
    ax.set_xlim(0, top * LABEL_PAD)
    for y, v in enumerate(vals):
        ax.text(v + top * 0.015, y, fmt(v), va="center", fontsize=7, color=INK)
    style_bars(ax, xlabel)


def style_bars(ax, xlabel: str = "") -> None:
    ax.tick_params(labelsize=7)
    ax.set_xlabel(xlabel, fontsize=7)
    ax.grid(axis="x", color=GRID, lw=0.6)
    ax.set_axisbelow(True)
    for s in ("top", "right"):
        ax.spines[s].set_visible(False)


def no_data(ax, why: str) -> None:
    ax.text(0.5, 0.5, why, ha="center", va="center", fontsize=8, color=SLATE, transform=ax.transAxes)
    ax.set_xticks([])
    ax.set_yticks([])


def header(fig, stage: str, counts: str, metric: str = "") -> None:
    """`<stage> — <headline counts> | <key metric>` so thumbnails triage on their own."""
    fig.suptitle(f"{stage} — {counts}" + (f"  |  {metric}" if metric else ""), fontsize=11, y=0.995)


def style_map(ax, xlabel: str = "tile x (16 m)", ylabel: str = "tile z (16 m)") -> None:
    ax.set_aspect("equal")
    ax.set_xlabel(xlabel, fontsize=8)
    ax.set_ylabel(ylabel, fontsize=8)
    ax.tick_params(labelsize=7)


def world_inset(ax, world: tuple[float, float, float, float], view: tuple[float, float, float, float],
                size: float = 0.14) -> None:
    """Small corner box: whole world rectangle with the current view drawn on it."""
    ins = ax.inset_axes([1 - size - 0.01, 0.01, size, size])
    x0, x1, z0, z1 = world
    ins.add_patch(Rectangle((x0, z0), x1 - x0, z1 - z0, fc="#edf2f7", ec=INK2, lw=0.8))
    vx0, vx1, vz0, vz1 = view
    ins.add_patch(Rectangle((vx0, vz0), vx1 - vx0, vz1 - vz0, fc=AMBER, alpha=0.35, ec=RED, lw=1.0))
    ins.set_xlim(x0, x1)
    ins.set_ylim(z0, z1)
    ins.set_aspect("equal")
    ins.set_xticks([])
    ins.set_yticks([])
