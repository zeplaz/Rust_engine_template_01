"""Where review charts go: `<repo>/charts/<domain>/[<label>/]`, kept in git.

Every matplotlib review script saves through here, so charts survive `debug_runs/` cleanup
(git-ignored) and land in one place per domain without a manual copy step. Raw data (dumps,
`.npz`, logs) stays in `debug_runs/`; only the pictures and short reports are kept.

    from chart_out import charts_dir, save, keep
    p = save(fig, "logistics", "dam_legs.png", label="seed1234")   # charts/logistics/seed1234/dam_legs.png
    keep([gif_path], "water_visual")                                # copy a file made elsewhere

Domains in use: water_lab, water_visual, logistics, power, ecology_flood, captures, notes.
"""

from __future__ import annotations

import re
import shutil
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CHARTS = REPO / "charts"
DEFAULT_DPI = 110


def _slug(s: str) -> str:
    return re.sub(r"[^A-Za-z0-9._-]+", "_", s).strip("_") or "run"


def charts_dir(domain: str, label: str | None = None) -> Path:
    """`charts/<domain>[/<label>]`, created."""
    d = CHARTS / _slug(domain)
    if label:
        d = d / _slug(label)
    d.mkdir(parents=True, exist_ok=True)
    return d


def save(fig, domain: str, name: str, label: str | None = None, dpi: int = DEFAULT_DPI, **kw) -> Path:
    """Save a matplotlib figure into the charts folder, close it, return the path."""
    import matplotlib.pyplot as plt

    p = charts_dir(domain, label) / name
    kw.setdefault("bbox_inches", "tight")
    fig.savefig(p, dpi=dpi, **kw)
    plt.close(fig)
    return p


def keep(paths, domain: str, label: str | None = None) -> list[Path]:
    """Copy already-written files (PNG / GIF / report.md) into the charts folder."""
    out = []
    d = charts_dir(domain, label)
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
