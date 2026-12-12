"""Interactive power network page (Plotly): the `power_network.png` overview, explorable.

Map on the left: grid fields, lines by voltage (width = loading, red = over rating, dashed = open),
plants (size = available MW, colour = source, ring = owner), substations / transformers (colour =
loading), loads (served / short / dark), switches by state, buildings (off by default). Hover any
mark for its numbers; every scalar field of the dumped object is listed, so nothing is hidden.
Click legend entries to toggle layers; scroll to zoom. Right column: served vs demand per grid,
unserved loads, line and yard loading (worst first).

    python tools/sim_review/power_network_html.py <dump.json> [-o out.html] [--label L]

`power_network_chart.draw` writes this page next to the PNG when plotly is installed.
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

from matplotlib.colors import to_hex

from chart_html import write_page
from chart_out import charts_dir
from power_flow_chart import SOURCE_COLOURS, VOLTAGE_COLOURS, section, served_colour
from power_network_chart import (
    VOLT_SHORT,
    _end_name,
    _hull,
    _island_colour,
    _island_owners,
    _island_points,
    _links,
    _owner_colour,
    _prepare,
    _rating,
    _title_bits,
    _toward_load,
    _voltage,
)

OVER, HOT, OK_LOAD = "#c53030", "#dd6b20", "#2b6cb0"
SWITCH_STYLE = {  # state label -> (symbol, fill, edge)
    "tie closed": ("circle-open", "#2f855a", "#2f855a"),
    "tripped": ("square", "#c53030", "#1a202c"),
    "locked out": ("square", "#742a2a", "#1a202c"),
    "normally open": ("diamond-open", "#c53030", "#c53030"),
    "open": ("diamond-open", "#e53e3e", "#e53e3e"),
}


def _fmt(v) -> str:
    if isinstance(v, float):
        return f"{v:.1f}" if abs(v) < 1000 else f"{v:.0f}"
    return str(v)


def _hover(head: str, obj: dict, skip=("x", "z")) -> str:
    """Bold headline, then every scalar field of the dumped object (lists shown when short)."""
    rows = [f"<b>{head}</b>"]
    for k, v in obj.items():
        if k in skip:
            continue
        if isinstance(v, (int, float, str, bool)) or (isinstance(v, list) and len(v) <= 6
                                                     and all(not isinstance(i, (list, dict)) for i in v)):
            rows.append(f"{k}: {_fmt(v)}")
    return "<br>".join(rows)


def _ratio_colour(r: float) -> str:
    return OVER if r > 1.0 else (HOT if r >= 0.8 else OK_LOAD)


def _width(load: float) -> float:
    return 1.6 + 5.0 * min(load, 1.4)


def build(flow: dict, title: str, power: dict | None = None):
    import plotly.graph_objects as go
    from plotly.subplots import make_subplots

    nodes, _edges, islands = _prepare(flow)
    live_ids = [i["id"] for i in islands if i.get("plants")]
    fig = make_subplots(
        rows=4, cols=2, column_widths=[0.64, 0.36], horizontal_spacing=0.09, vertical_spacing=0.09,
        specs=[[{"rowspan": 4}, {}], [None, {}], [None, {}], [None, {}]],
        subplot_titles=("", "served vs demand per grid (MW)", "unserved loads (MW)",
                        "line loading (MW / rating)", "substation / transformer loading"),
    )

    # Grid fields.
    for isl in islands:
        pts = _island_points(flow, nodes, isl["id"])
        if not pts:
            continue
        hull = _hull(pts)
        col = _island_colour(live_ids, isl["id"])
        fig.add_trace(go.Scatter(
            x=[p[0] for p in hull] + [hull[0][0]], y=[p[1] for p in hull] + [hull[0][1]],
            fill="toself", fillcolor=col, opacity=0.16, line=dict(color=col, width=1),
            name=f"grid {isl['id']}  {float(isl.get('served_mw') or 0):.0f}/{float(isl.get('demand_mw') or 0):.0f} MW",
            legendgroup="grids", legendgrouptitle_text="grids", hoveron="fills",
            text=_hover(f"grid {isl['id']}", isl), hoverinfo="text",
        ), 1, 1)

    # Buildings (off until clicked: they crowd the map).
    for on, colour, dash in ((True, "#2b6cb0", "solid"), (False, "#dd6b20", "dot")):
        xs, zs = [], []
        for b in (power or {}).get("buildings") or []:
            box = b.get("box_m") or []
            if len(box) < 4 or bool(b.get("connected")) != on:
                continue
            x0, z0, x1, z1 = (float(v) for v in box[:4])
            xs += [x0, x1, x1, x0, x0, None]
            zs += [z0, z0, z1, z1, z0, None]
        if xs:
            fig.add_trace(go.Scatter(x=xs, y=zs, mode="lines", line=dict(color=colour, width=1, dash=dash),
                                     name="buildings on grid" if on else "buildings off grid",
                                     legendgroup="buildings", legendgrouptitle_text="buildings",
                                     hoverinfo="skip", visible="legendonly"), 1, 1)

    # Lines: one trace per (voltage, state, width bucket); invisible midpoints carry the hover.
    buckets: dict[tuple, tuple[list, list]] = {}
    mids = ([], [], [])
    for link in _links(flow):
        x0, z0, x1, z1 = (float(link[i]) for i in range(4))
        mw, rating = float(link[4]), _rating(link)
        load = max(0.0, mw) / rating if rating else 0.0
        volt = _voltage(link) or "?"
        state = "over" if load > 1.0 else ("carrying" if mw > 0 else "open")
        key = (volt, state, round(min(load, 1.4) * 5) / 5)
        xs, zs = buckets.setdefault(key, ([], []))
        xs += [x0, x1, None]
        zs += [z0, z1, None]
        sx, sz, tx, tz = _toward_load(flow, x0, z0, x1, z1) if mw > 0 else (x0, z0, x1, z1)
        a, b = _end_name(flow, sx, sz), _end_name(flow, tx, tz)
        mids[0].append((x0 + x1) / 2)
        mids[1].append((z0 + z1) / 2)
        mids[2].append(
            f"<b>{VOLT_SHORT.get(volt, volt)} line, {state}</b><br>{mw:.1f} / {rating:.0f} MW ({load:.0%})"
            f"<br>{a} {'→' if mw > 0 else '–'} {b}<br>grid {link[5] if len(link) > 5 else '?'}"
            f"<br>length {math.hypot(x1 - x0, z1 - z0):.0f} m"
        )
    shown = set()
    for (volt, state, lb), (xs, zs) in sorted(buckets.items(), key=lambda kv: (kv[0][0], kv[0][1], kv[0][2])):
        name = f"{VOLT_SHORT.get(volt, volt)} {'over rating' if state == 'over' else state}"
        colour = OVER if state == "over" else VOLTAGE_COLOURS.get(volt, "#a0aec0")
        fig.add_trace(go.Scatter(
            x=xs, y=zs, mode="lines", name=name, legendgroup=name, showlegend=name not in shown,
            legendgrouptitle_text="lines" if not shown else None,
            line=dict(color=colour, width=_width(lb) if state != "open" else 1.3,
                      dash="dash" if state == "open" else "solid"),
            opacity=0.95 if state != "open" else 0.6, hoverinfo="skip",
        ), 1, 1)
        shown.add(name)
    if mids[0]:
        fig.add_trace(go.Scatter(x=mids[0], y=mids[1], mode="markers", name="line info (hover)",
                                 marker=dict(size=9, color="rgba(0,0,0,0)"), text=mids[2], hoverinfo="text",
                                 showlegend=False), 1, 1)

    # Substations / transformers from dumped yard loading (fall back to graph nodes).
    yards = flow.get("yards") or []
    for kind, symbol, label in (("sub", "square", "substations"), ("xfmr", "diamond", "transformers")):
        rows = [y for y in yards if (y.get("kind") or "") == kind]
        if rows:
            ratios = [float(y.get("mw") or 0) / float(y["rating_mw"]) if float(y.get("rating_mw") or 0) else 0.0
                      for y in rows]
            fig.add_trace(go.Scatter(
                x=[float(y["x"]) for y in rows], y=[float(y["z"]) for y in rows], mode="markers", name=label,
                legendgroup="yards", legendgrouptitle_text="yards",
                marker=dict(symbol=symbol, size=12, color=[_ratio_colour(r) for r in ratios],
                            line=dict(color="#1a202c", width=1)),
                text=[_hover(f"{label[:-1]} {i + 1}  {r:.0%} loaded", y) for i, (y, r) in enumerate(zip(rows, ratios))],
                hoverinfo="text",
            ), 1, 1)
        else:
            ns = [n for n in nodes if n["kind"] == kind]
            if ns:
                fig.add_trace(go.Scatter(
                    x=[n["x"] for n in ns], y=[n["z"] for n in ns], mode="markers", name=label,
                    legendgroup="yards", legendgrouptitle_text="yards",
                    marker=dict(symbol=symbol, size=11, color="#805ad5", line=dict(color="#1a202c", width=1)),
                    text=[_hover(n["key"], n) for n in ns], hoverinfo="text"), 1, 1)

    # Plants.
    plants = flow.get("plants") or []
    if plants:
        max_p = max([float(p.get("available_mw") or 0) for p in plants] + [1.0])
        hov = []
        for p in plants:
            avail, disp = float(p.get("available_mw") or 0), float(p.get("dispatched_mw") or 0)
            hov.append(_hover(f"{p.get('type', 'plant')} plant  {disp:.0f}/{avail:.0f} MW", p))
        fig.add_trace(go.Scatter(
            x=[float(p["x"]) for p in plants], y=[float(p["z"]) for p in plants], mode="markers+text",
            name="plants", legendgroup="plants", legendgrouptitle_text="plants",
            text=[f"{p.get('type', 'plant')}" for p in plants], textposition="top center",
            textfont=dict(size=10, color="#2d3748"),
            marker=dict(size=[14 + 22 * (float(p.get("available_mw") or 0) / max_p) ** 0.5 for p in plants],
                        color=[SOURCE_COLOURS.get(p.get("type"), "#718096") for p in plants],
                        line=dict(width=3, color=[_owner_colour(_island_owners(islands, p.get("island")))
                                                  for p in plants])),
            hovertext=hov, hoverinfo="text",
        ), 1, 1)

    # Loads: served / short / dark as separate layers.
    groups = {"loads served": [], "loads short": [], "loads dark": []}
    for i, ld in enumerate(flow.get("loads") or []):
        demand, served = float(ld.get("demand_mw") or 0), float(ld.get("served_mw") or 0)
        ratio = served / demand if demand > 0 else 1.0
        g = "loads dark" if demand > 0 and served <= 0 else ("loads short" if ratio < 0.999 or ld.get("shed") else "loads served")
        groups[g].append((i, ld, ratio))
    for g, rows in groups.items():
        if not rows:
            continue
        fig.add_trace(go.Scatter(
            x=[float(ld["x"]) for _, ld, _ in rows], y=[float(ld["z"]) for _, ld, _ in rows], mode="markers",
            name=g, legendgroup="loads", legendgrouptitle_text="loads",
            marker=dict(symbol="square", size=10, color=[to_hex(served_colour(r)) for _, _, r in rows],
                        line=dict(width=2, color=[_owner_colour(_island_owners(islands, ld.get("island")))
                                                  for _, ld, _ in rows])),
            text=[_hover(f"L{i + 1}  {float(ld.get('served_mw') or 0):.1f}/{float(ld.get('demand_mw') or 0):.1f} MW",
                         ld) for i, ld, _ in rows],
            hoverinfo="text",
        ), 1, 1)

    # Switches that are not plain closed.
    sw_groups: dict[str, list] = {}
    for sw in flow.get("switches") or []:
        state, no = str(sw.get("state") or ""), bool(sw.get("normally_open"))
        if state == "Closed" and not no:
            continue
        label = {"Tripped": "tripped", "LockedOut": "locked out"}.get(state) or (
            "tie closed" if state == "Closed" else ("normally open" if no else "open"))
        sw_groups.setdefault(label, []).append(sw)
    for label, rows in sw_groups.items():
        symbol, fill, edge = SWITCH_STYLE[label]
        fig.add_trace(go.Scatter(
            x=[float(s.get("x") or 0) for s in rows], y=[float(s.get("z") or 0) for s in rows], mode="markers",
            name=f"switch {label}", legendgroup="switches", legendgrouptitle_text="switches",
            marker=dict(symbol=symbol, size=11, color=fill, line=dict(color=edge, width=2)),
            text=[_hover(f"switch {label}", s) for s in rows], hoverinfo="text",
        ), 1, 1)

    # Right column ------------------------------------------------------------------------------
    names = [f"grid {i['id']}" for i in islands][::-1]
    for key, colour, label in (("demand_mw", "#a0aec0", "demand"), ("served_mw", "#2f855a", "served")):
        fig.add_trace(go.Bar(
            y=names, x=[float(i.get(key) or 0) for i in islands][::-1], orientation="h", name=label,
            marker_color=colour, showlegend=False, hovertemplate=f"%{{y}} {label} %{{x:.1f}} MW<extra></extra>",
        ), 1, 2)
    fig.update_layout(barmode="group")

    short = []
    for i, ld in enumerate(flow.get("loads") or []):
        deficit = float(ld.get("demand_mw") or 0) - float(ld.get("served_mw") or 0)
        if deficit > 0:
            isl = ld.get("island")
            short.append((f"L{i + 1} " + (f"grid {isl}" if isl is not None else "no grid"), deficit,
                          float(ld.get("served_mw") or 0) <= 0))
    short = sorted(short, key=lambda r: -r[1])[:12][::-1]
    fig.add_trace(go.Bar(
        y=[r[0] for r in short] or ["none"], x=[r[1] for r in short] or [0], orientation="h", showlegend=False,
        marker_color=[OVER if r[2] else HOT for r in short] or ["#2f855a"],
        text=[f"{r[1]:.1f} MW {'dark' if r[2] else 'short'}" for r in short], textposition="outside",
        hovertemplate="%{y}: %{x:.1f} MW not served<extra></extra>",
    ), 2, 2)

    lines = []
    for link in _links(flow):
        mw, rating = float(link[4]), _rating(link)
        if mw <= 0:
            continue
        a = _end_name(flow, float(link[0]), float(link[1]), short=True)
        b = _end_name(flow, float(link[2]), float(link[3]), short=True)
        lines.append((f"{VOLT_SHORT.get(_voltage(link), '?')} {a}→{b}", mw / rating if rating else 0.0, mw, rating))
    lines = sorted(lines, key=lambda r: -r[1])[:12][::-1]
    fig.add_trace(go.Bar(
        y=[f"{r[0]} #{n}" for n, r in enumerate(lines)], x=[r[1] for r in lines], orientation="h",
        showlegend=False, marker_color=[_ratio_colour(r[1]) for r in lines],
        text=[f"{r[1]:.0%}  {r[2]:.0f}/{r[3]:.0f}" for r in lines], textposition="outside",
        hovertemplate="%{y}: %{x:.0%} of rating<extra></extra>",
    ), 3, 2)

    yl = []
    for i, y in enumerate(yards):
        rating = float(y.get("rating_mw") or 0)
        if rating:
            yl.append((f"{y.get('kind') or 'yard'}{i + 1} g{y.get('island', '?')}", float(y.get("mw") or 0) / rating,
                       float(y.get("mw") or 0), rating))
    yl = sorted(yl, key=lambda r: -r[1])[:12][::-1]
    fig.add_trace(go.Bar(
        y=[r[0] for r in yl], x=[r[1] for r in yl], orientation="h", showlegend=False,
        marker_color=[_ratio_colour(r[1]) for r in yl],
        text=[f"{r[1]:.0%}  {r[2]:.0f}/{r[3]:.0f}" for r in yl], textposition="outside",
        hovertemplate="%{y}: %{x:.0%} of rating<extra></extra>",
    ), 4, 2)
    for row in (3, 4):
        fig.add_vline(x=0.8, line=dict(color=HOT, dash="dot", width=1), row=row, col=2)
        fig.add_vline(x=1.0, line=dict(color=OVER, dash="dash", width=1), row=row, col=2)

    fig.update_xaxes(title_text="x (m)", row=1, col=1, showgrid=True, gridcolor="#edf2f7", zeroline=False)
    fig.update_yaxes(title_text="z (m)", row=1, col=1, scaleanchor="x", scaleratio=1, showgrid=True,
                     gridcolor="#edf2f7", zeroline=False)
    # Room right of the longest bar for its value text (never clipped at the panel edge).
    widest = {2: max([r[1] for r in short] + [1.0]), 3: max([r[1] for r in lines] + [1.0]),
              4: max([r[1] for r in yl] + [1.0])}
    for row, top in widest.items():
        fig.update_xaxes(range=[0, top * 1.45], row=row, col=2)
    fig.update_traces(cliponaxis=False, textfont_size=10, selector=dict(type="bar"))
    fig.update_yaxes(automargin=True, tickfont=dict(size=10), col=2)
    fig.update_layout(
        template="plotly_white", hovermode="closest", dragmode="pan",
        legend=dict(groupclick="toggleitem", font=dict(size=11), tracegroupgap=6,
                    x=0.0, y=-0.11, xanchor="left", yanchor="top", orientation="h"),
        margin=dict(l=60, r=40, t=40, b=190), font=dict(family="Segoe UI, Helvetica, Arial", size=12),
        hoverlabel=dict(font_size=12, bgcolor="white"),
    )
    return fig, f"{title}   {_title_bits(flow, islands, live_ids).strip()}"


def write(flow: dict, title: str, out: Path, power: dict | None = None) -> Path:
    fig, headline = build(flow, title, power)
    head, _, rest = headline.partition("   ")
    return write_page(fig, out, title=f"{head} power network", subtitle=" ".join(rest.split()))


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dump", type=Path)
    ap.add_argument("--label", default="")
    ap.add_argument("-o", "--out", type=Path, default=None)
    a = ap.parse_args()
    data = json.loads(a.dump.read_text(encoding="utf-8"))
    flow = section(data, "power_flow")
    if not flow:
        raise SystemExit(f"{a.dump}: no power_flow section")
    label = a.label or data.get("stage") or a.dump.stem
    out = a.out or (charts_dir("power", label) / "power_network.html")
    print(f"wrote {write(flow, str(label), out, section(data, 'power'))}")


if __name__ == "__main__":
    main()
