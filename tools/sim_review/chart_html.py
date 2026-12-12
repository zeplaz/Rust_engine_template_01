"""Interactive HTML pages for the most complex review charts (Plotly), next to their PNG.

Only for charts on the opt-in list in `src/dev/plan_review_charts_v1.md` (busy maps where fixed
labels cannot fit). The PNG + sidecar JSON stay the reviewed artefact; the page is for exploring:
hover any mark for its numbers, zoom / pan, click legend entries to toggle layers.

Plotly's JS (~4.6 MB) is kept once in `charts/_lib/plotly-<version>.min.js`; pages load it by
relative path, so they work offline and each page holds only its own data. The figure JSON inside
the page is plain data, readable by agents too.

    from chart_html import write_page
    write_page(fig, out_png.with_suffix(".html"), title="dam_77 power network")

Needs `pip install plotly`. Scripts treat a missing plotly as "no page", never as a failure.
"""
from __future__ import annotations

import os
from pathlib import Path

from chart_out import CHARTS, _note_run

LIB = CHARTS / "_lib"

PAGE = """<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<title>{title}</title>
<script src="{lib}"></script>
<style>
 html,body{{margin:0;height:100%;font-family:Segoe UI,Helvetica,Arial,sans-serif;background:#f7fafc;color:#1a202c}}
 header{{padding:8px 16px;font-size:14px;border-bottom:1px solid #e2e8f0;background:#fff}}
 header b{{font-size:15px}} header span{{color:#4a5568;margin-left:14px}}
 #chart{{width:100%;height:calc(100% - 42px)}}
</style></head>
<body>
<header><b>{title}</b><span>{subtitle}</span></header>
<div id="chart"></div>
<script>
const fig = {fig_json};
Plotly.newPlot("chart", fig.data, fig.layout, {{responsive: true, displaylogo: false,
  scrollZoom: true, toImageButtonOptions: {{format: "png", scale: 2}}}});
</script>
</body></html>
"""


def plotly_lib() -> Path:
    """`charts/_lib/plotly-<version>.min.js`, written once per plotly version."""
    import plotly
    from plotly.offline import get_plotlyjs

    p = LIB / f"plotly-{plotly.__version__}.min.js"
    if not p.exists():
        LIB.mkdir(parents=True, exist_ok=True)
        p.write_text(get_plotlyjs(), encoding="utf-8")
    return p


def write_page(fig, out: Path, title: str, subtitle: str = "") -> Path:
    """Write a standalone page for a plotly figure; returns its path."""
    import html

    import plotly.io as pio

    out = Path(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    lib = Path(os.path.relpath(plotly_lib(), out.parent)).as_posix()
    page = PAGE.format(
        title=html.escape(title), subtitle=html.escape(subtitle), lib=lib,
        fig_json=pio.to_json(fig, validate=True, pretty=False),
    )
    out.write_text(page, encoding="utf-8")
    _note_run(out.parent)
    return out
