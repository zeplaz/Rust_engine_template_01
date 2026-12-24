"""Where review charts go, and the layout check every chart passes through on save.

Folders: `<repo>/charts/<domain>/<YYYY-MM-DD_HHMM>_<label>/`, kept in git. One stamp per chart run:
`charts_all.py` / `playcheck.py` set `CHART_RUN_STAMP` so every script of one run lands in the same
folder; a script run alone stamps itself when it starts. Each run folder gets a `run.json`
(stamp, label, dump, git commit) so a folder says which run it came from.

Every chart is saved with `savefig(fig, path)` (or `save(fig, domain, name, label)`), which:

1. **Checks the layout first**: text boxes overlapping other text, legends / panel text covering
   plotted points, axes overlapping other axes, text cut off at the figure edge (`layout_issues`).
2. Writes the PNG.
3. Writes a sidecar `<name>.json` next to it: the layout verdict plus what is on the chart
   (titles, axis labels and ranges, legend entries, text on the chart) and any `facts` the caller
   passes (headline numbers). Agents read the sidecar; people look at the PNG.

Issues are printed as `LAYOUT <file>: ...` lines; `CHART_STRICT=1` turns them into an error.
`python tools/sim_review/chart_check.py [folder]` lists the verdicts of charts already written.

    from chart_out import charts_dir, save, savefig, keep
    p = save(fig, "logistics", "dam_legs.png", label="dam_77")   # charts/logistics/2026-12-11_1430_dam_77/dam_legs.png
    savefig(fig, out_path, dpi=140, facts={"served_mw": 101})
    keep([gif_path], "water_visual")                              # copy a file made elsewhere
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

# Windows consoles (cp1252) cannot print chart text like "−" or "→": replace, never crash a run.
for _stream in (sys.stdout, sys.stderr):
    try:
        _stream.reconfigure(errors="replace")
    except (AttributeError, ValueError):
        pass

REPO = Path(__file__).resolve().parents[2]
CHARTS = REPO / "charts"
DEFAULT_DPI = 110
STAMP_ENV = "CHART_RUN_STAMP"
STAMP_FMT = "%Y-%m-%d_%H%M"


def _slug(s: str) -> str:
    return re.sub(r"[^A-Za-z0-9._-]+", "_", s).strip("_") or "run"


def run_stamp() -> str:
    """This chart run's stamp: `CHART_RUN_STAMP`, else fixed at first use in this process."""
    if not os.environ.get(STAMP_ENV):
        os.environ[STAMP_ENV] = time.strftime(STAMP_FMT)
    return os.environ[STAMP_ENV]


def run_folder(label: str | None) -> str:
    """`<stamp>_<label>`; a label that already starts with a stamp is kept as is."""
    lab = _slug(label or "adhoc")
    if re.match(r"^\d{4}-\d{2}-\d{2}_\d{4}_", lab):
        return lab
    return f"{run_stamp()}_{lab}"


def charts_dir(domain: str, label: str | None = None) -> Path:
    """`charts/<domain>/<stamp>_<label>`. Created on save, not here (argparse defaults call this)."""
    return CHARTS / _slug(domain) / run_folder(label)


def _git_head() -> str:
    try:
        return subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=REPO, capture_output=True,
                              text=True, timeout=10).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def _note_run(folder: Path) -> None:
    """Write `run.json` once per run folder."""
    p = folder / "run.json"
    if p.exists() or not folder.is_relative_to(CHARTS):
        return
    m = re.match(r"^(\d{4}-\d{2}-\d{2}_\d{4})_(.*)$", folder.name)
    info = {
        "stamp": m.group(1) if m else run_stamp(),
        "label": m.group(2) if m else folder.name,
        "domain": folder.parent.name,
        "dump": os.environ.get("CHART_RUN_DUMP", ""),
        "commit": _git_head(),
    }
    p.write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")


# ---------------------------------------------------------------- layout check

# Overlap counts when the shared area is at least this share of the smaller box (and >= MIN_PX px²).
OVERLAP_FRAC = 0.12
MIN_PX = 12.0
MAX_ISSUES_LISTED = 12


def _text_box(t, r):
    """Window box of a visible, non-empty text (its rounded bbox patch when it has one)."""
    if not t.get_visible() or not t.get_text().strip():
        return None
    try:
        patch = t.get_bbox_patch()
        bb = patch.get_window_extent(r) if patch is not None else t.get_window_extent(r)
    except Exception:
        return None
    return bb if bb.width > 0 and bb.height > 0 else None


def _area(bb) -> float:
    return max(0.0, bb.width) * max(0.0, bb.height)


def _shared(a, b) -> float:
    w = min(a.x1, b.x1) - max(a.x0, b.x0)
    h = min(a.y1, b.y1) - max(a.y0, b.y0)
    return w * h if w > 0 and h > 0 else 0.0


def _short(s: str, n: int = 40) -> str:
    s = " ".join(s.split())
    return s if len(s) <= n else s[: n - 1] + "…"


def _all_axes(fig):
    seen, out = set(), []

    def walk(ax):
        if id(ax) in seen:
            return
        seen.add(id(ax))
        out.append(ax)
        for c in getattr(ax, "child_axes", []):
            walk(c)

    for ax in fig.axes:
        walk(ax)
    return out


def _axes_texts(ax, r):
    """(owner, kind, text, box) for every text that belongs to one axes."""
    items = []
    for t in (ax.title, ax._left_title, ax._right_title):
        if (bb := _text_box(t, r)) is not None:
            items.append((ax, "title", t.get_text(), bb))
    for t in (ax.xaxis.label, ax.yaxis.label):
        if (bb := _text_box(t, r)) is not None:
            items.append((ax, "axis label", t.get_text(), bb))
    for t in ax.texts:
        if (bb := _text_box(t, r)) is not None:
            kind = "panel text" if t.get_transform() in (ax.transAxes,) else "label"
            items.append((ax, kind, t.get_text(), bb))
    leg = ax.get_legend()
    if leg is not None and leg.get_visible():
        bb = leg.get_window_extent(r)
        items.append((ax, "legend", "legend", bb))
    return items


def _tick_boxes(ax, r):
    """Tick labels matplotlib actually draws (in view, label on), both sides."""
    out = []
    if not ax.axison:
        return out
    for axis in (ax.xaxis, ax.yaxis):
        if not axis.get_visible():
            continue
        try:
            ticks = axis._update_ticks()  # the ticks the next draw paints
        except Exception:
            ticks = axis.get_major_ticks()
        for tick in ticks:
            for lab in (tick.label1, tick.label2):
                if (bb := _text_box(lab, r)) is not None:
                    out.append((ax, "tick", lab.get_text(), bb))
    return out


def _data_points(ax):
    """Display coords of plotted markers / scatter points in one axes (capped)."""
    import numpy as np

    pts = []
    for ln in ax.get_lines():
        if not ln.get_visible() or ln.get_marker() in (None, "", "None", " ", ","):
            continue
        xy = np.column_stack([np.asarray(ln.get_xdata(), float), np.asarray(ln.get_ydata(), float)])
        if len(xy):
            pts.append(ln.get_transform().transform(xy))
    for c in ax.collections:
        if not c.get_visible() or not hasattr(c, "get_offsets"):
            continue
        offs = np.asarray(c.get_offsets(), float)
        if offs.ndim == 2 and len(offs) and offs.shape[1] == 2:
            pts.append(c.get_offset_transform().transform(offs))
    if not pts:
        return np.empty((0, 2))
    allp = np.concatenate(pts)
    allp = allp[np.isfinite(allp).all(axis=1)]
    # Only points that are drawn inside the axes.
    bb = ax.get_window_extent()
    inside = (allp[:, 0] >= bb.x0) & (allp[:, 0] <= bb.x1) & (allp[:, 1] >= bb.y0) & (allp[:, 1] <= bb.y1)
    return allp[inside][:50000]


def layout_issues(fig, tight: bool = False) -> list[str]:
    """Everything on the figure that overlaps something it should not. Empty list = clean."""
    fig.canvas.draw()
    r = fig.canvas.get_renderer()
    issues: list[str] = []
    axes = _all_axes(fig)

    # Figure-level texts (suptitle, fig.text) and every axes' texts, legends and ticks.
    items = []
    fig_texts = list(fig.texts)
    for extra in (getattr(fig, "_suptitle", None), getattr(fig, "_supxlabel", None), getattr(fig, "_supylabel", None)):
        if extra is not None and all(extra is not t for t in fig_texts):
            fig_texts.append(extra)
    for t in fig_texts:
        if (bb := _text_box(t, r)) is not None:
            items.append((None, "figure text", t.get_text(), bb))
    for ax in axes:
        items += _axes_texts(ax, r)
    ticks = [it for ax in axes for it in _tick_boxes(ax, r)]

    # 1. text on text: titles, labels, callouts, legends and tick labels, all pairs.
    everything = items + ticks
    for i in range(len(everything)):
        a = everything[i]
        for j in range(i + 1, len(everything)):
            b = everything[j]
            s = _shared(a[3], b[3])
            if s >= MIN_PX and s >= OVERLAP_FRAC * min(_area(a[3]), _area(b[3])):
                issues.append(f"text overlap: {a[1]} '{_short(a[2])}' x {b[1]} '{_short(b[2])}'")

    # 2. legends and panel text covering plotted points of their own axes.
    for ax in axes:
        pts = _data_points(ax)
        if not len(pts):
            continue
        for owner, kind, txt, bb in _axes_texts(ax, r):
            if kind not in ("legend", "panel text"):
                continue
            n = int(((pts[:, 0] >= bb.x0) & (pts[:, 0] <= bb.x1) & (pts[:, 1] >= bb.y0) & (pts[:, 1] <= bb.y1)).sum())
            if n:
                issues.append(f"{kind} '{_short(txt)}' covers {n} plotted point(s)")

    # 3. axes on axes (an inset over its own parent is intended).
    boxes = []
    for ax in axes:
        try:
            boxes.append((ax, ax.get_tightbbox(r)))
        except Exception:
            continue
    for i in range(len(boxes)):
        for j in range(i + 1, len(boxes)):
            a, b = boxes[i][0], boxes[j][0]
            if b in getattr(a, "child_axes", []) or a in getattr(b, "child_axes", []):
                continue
            pa, pb = a.get_position().bounds, b.get_position().bounds
            if all(abs(u - v) < 1e-6 for u, v in zip(pa, pb)):
                continue  # twinx / twiny: one panel, two scales
            s = _shared(boxes[i][1], boxes[j][1])
            if s >= OVERLAP_FRAC * min(_area(boxes[i][1]), _area(boxes[j][1])) and s >= MIN_PX * 10:
                issues.append(f"axes overlap: '{_short(a.get_title() or 'axes')}' x '{_short(b.get_title() or 'axes')}'")

    # 4. text cut off at the figure edge (bbox_inches="tight" grows the page instead).
    fb = fig.bbox
    for owner, kind, txt, bb in ([] if tight else items):
        if bb.x0 < fb.x0 - 1 or bb.y0 < fb.y0 - 1 or bb.x1 > fb.x1 + 1 or bb.y1 > fb.y1 + 1:
            issues.append(f"cut off at figure edge: {kind} '{_short(txt)}'")

    # Same pair reported twice (e.g. a text and its patch) -> once.
    return list(dict.fromkeys(issues))


def spread_texts(fig, texts, fixed=(), pad_px: float = 2.0, max_steps: int = 80) -> None:
    """Move texts apart: each one that covers an earlier one steps down or up (nearest free place).

    Call last, once limits and layout are final. Order matters: the first text keeps its place, and
    `fixed` texts never move.
    """
    from matplotlib.transforms import ScaledTranslation

    fig.canvas.draw()
    r = fig.canvas.get_renderer()
    placed: list = [bb for t in fixed if (bb := _text_box(t, r)) is not None]
    for t in texts:
        bb = _text_box(t, r)
        if bb is None:
            continue
        step = bb.height / 4 + 1
        frame = t.axes.get_window_extent(r) if t.axes is not None else fig.bbox

        def free(dy: float) -> bool:
            b = bb.translated(0, dy)
            if dy and not (frame.y0 <= b.y0 and b.y1 <= frame.y1):
                return False
            return all(_shared(b.padded(pad_px), p) == 0 for p in placed)

        dy = next((s * k * step for k in range(max_steps) for s in (-1, 1) if free(s * k * step)), 0.0)
        if dy and hasattr(t, "xyann"):  # an annotation places itself from its offset, not its transform
            points = t.xyann if t.anncoords == "offset points" else (0.0, 0.0)
            t.xyann = (points[0], points[1] + dy * 72 / fig.dpi)
            t.anncoords = "offset points"
        elif dy:
            t.set_transform(t.get_transform() + ScaledTranslation(0, dy / fig.dpi, fig.dpi_scale_trans))
        placed.append(bb.translated(0, dy))


def describe(fig) -> list[dict]:
    """What a reader of the PNG sees, as data: one entry per axes."""
    out = []
    for ax in _all_axes(fig):
        if not ax.get_visible() or not ax.axison and not ax.texts:
            continue
        leg = ax.get_legend()
        entry = {
            "title": " ".join(t for t in (ax.get_title(loc="left"), ax.get_title(), ax.get_title(loc="right")) if t),
            "xlabel": ax.get_xlabel(),
            "ylabel": ax.get_ylabel(),
            "xlim": [round(float(v), 3) for v in ax.get_xlim()] if ax.axison else None,
            "ylim": [round(float(v), 3) for v in ax.get_ylim()] if ax.axison else None,
            "legend": [t.get_text() for t in leg.get_texts()] if leg is not None else [],
            "text": [_short(t.get_text(), 120) for t in ax.texts if t.get_visible() and t.get_text().strip()][:80],
        }
        if ax.axison and ax.yaxis.get_ticklabels():
            cats = [t.get_text() for t in ax.yaxis.get_ticklabels()
                    if t.get_text() and not t.get_text().startswith("$") and not _numeric(t.get_text())]
            if cats:
                entry["categories"] = cats[:40]
        out.append({k: v for k, v in entry.items() if v not in ("", [], None)})
    return out


def _numeric(s: str) -> bool:
    try:
        float(s.replace("−", "-").replace(",", ""))
        return True
    except ValueError:
        return False


def savefig(fig, path, facts: dict | None = None, close: bool = True, **kw) -> Path:
    """Layout check -> PNG -> sidecar JSON. Returns the PNG path."""
    import matplotlib.pyplot as plt

    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    issues = layout_issues(fig, tight=kw.get("bbox_inches") == "tight")
    sup = getattr(fig, "_suptitle", None)
    fig.savefig(path, **kw)
    side = {
        "chart": path.name,
        "title": sup.get_text() if sup is not None else "",
        "layout": {"ok": not issues, "issues": issues},
        "facts": facts or {},
        "axes": describe(fig),
    }
    path.with_suffix(".json").write_text(json.dumps(side, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    _note_run(path.parent)
    if close:
        plt.close(fig)
    try:
        shown = path.relative_to(REPO)
    except ValueError:
        shown = path
    for msg in issues[:MAX_ISSUES_LISTED]:
        print(f"LAYOUT {shown}: {msg}")
    if len(issues) > MAX_ISSUES_LISTED:
        print(f"LAYOUT {shown}: ... {len(issues) - MAX_ISSUES_LISTED} more (see {path.with_suffix('.json').name})")
    if issues and os.environ.get("CHART_STRICT") == "1":
        raise SystemExit(f"{shown}: {len(issues)} layout issue(s)")
    return path


def save(fig, domain: str, name: str, label: str | None = None, dpi: int = DEFAULT_DPI,
         facts: dict | None = None, **kw) -> Path:
    """Save a matplotlib figure into the charts run folder (checked + sidecar), return the path."""
    kw.setdefault("bbox_inches", "tight")
    return savefig(fig, charts_dir(domain, label) / name, facts=facts, dpi=dpi, **kw)


def keep(paths, domain: str, label: str | None = None) -> list[Path]:
    """Copy already-written files (PNG / GIF / report.md) into the charts folder."""
    out = []
    d = charts_dir(domain, label)
    d.mkdir(parents=True, exist_ok=True)
    for src in paths:
        src = Path(src)
        if src.is_file():
            dst = d / src.name
            if src.resolve() != dst.resolve():
                shutil.copy2(src, dst)
            out.append(dst)
    return out


def keep_dir(src_dir, domain: str, label: str | None = None, patterns=("*.png", "*.gif", "*.md")) -> list[Path]:
    """Copy the pictures and reports of a report folder into the charts folder."""
    src_dir = Path(src_dir)
    files = [p for pat in patterns for p in sorted(src_dir.glob(pat))]
    return keep(files, domain, label)
