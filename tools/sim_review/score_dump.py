#!/usr/bin/env python3
"""Score a sim_run_dump.json against expected/matrix_v1.json. No green in the dump."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
from html import escape
import json
import math
import re
import statistics
import sys
from pathlib import Path

# Windows consoles (cp1252) cannot print "→": replace, never crash a run.
for _stream in (sys.stdout, sys.stderr):
    try:
        _stream.reconfigure(errors="replace")
    except (AttributeError, ValueError):
        pass

_REPO = Path(__file__).resolve().parents[2]
_DEFAULT_DUMP = _REPO / "debug_runs" / "sim_run_dump.json"
_DEFAULT_MATRIX = Path(__file__).resolve().parent / "expected" / "matrix_v1.json"
_OUT_DIR = _REPO / "debug_runs" / "sim_review"


def _get(data: dict, path: str):
    cur = data
    for part in path.split("."):
        if not isinstance(cur, dict) or part not in cur:
            return None
        cur = cur[part]
    return cur


def _num(v) -> float:
    if isinstance(v, bool):
        return float(v)
    if isinstance(v, (int, float)):
        return float(v)
    raise TypeError(v)


def _build(dump: dict) -> str:
    return str(dump.get("build") or ("debug" if dump.get("debug", True) else "release"))


def _skip_reason(row: dict, dump: dict) -> str | None:
    want_build = row.get("when_build")
    if want_build and _build(dump) not in want_build:
        return "scene / build filter"
    want = row.get("when_scene")
    excluded = row.get("unless_scene")
    if not want and not excluded:
        return None
    scene = (dump.get("launch") or {}).get("test_scene") or ""
    if want and scene not in want:
        return "scene / build filter"
    if excluded and scene in excluded:
        return f"not applicable to {scene}"
    return None


def _eval_rule(rule: str, dump: dict) -> tuple[bool, str]:
    counts = dump.get("counts") or {}
    if rule == "green_absent":
        ok = "green" not in dump
        return ok, "green field absent" if ok else "dump carries a green verdict"
    if rule == "veg_not_only_water":
        live = int(counts.get("veg_live_cells") or 0)
        water = int(counts.get("veg_water_cells") or 0)
        open_w = int(counts.get("water_open_cells") or 0)
        ok = live > 0 and (open_w == 0 or live > water * 0.05)
        return ok, f"live={live} veg_water={water} open_water={open_w}"
    if rule == "inst_tracks_heat":
        heat = int(counts.get("fire_heat_cells") or 0)
        inst = int(counts.get("fire_instance_rows") or 0)
        ok = (heat == 0 and inst == 0) or (heat > 0 and inst > 0)
        return ok, f"heat_cells={heat} inst={inst}"
    if rule == "sparks_not_bootstrap":
        sparks = int(counts.get("spark_rows") or 0)
        view = str(dump.get("spark_projection_view") or "")
        if sparks == 0:
            return True, "no sparks this dump"
        ok = view != "overlay_bootstrap"
        return ok, f"spark_rows={sparks} view={view or '(empty)'}"
    ai = dump.get("ai") or {}
    factions = ai.get("factions") or {}
    roster = [str(x) for x in (ai.get("roster_slots") or [])]
    if rule == "ai_roster":
        return len(roster) > 0, f"roster slots={roster}"
    if rule in ("ai_each_decided", "ai_each_issued_order"):
        key = "decisions" if rule == "ai_each_decided" else "orders_total"
        if not roster:
            return False, "no AI roster"
        per = {s: int((factions.get(s) or {}).get(key) or 0) for s in roster}
        return all(v >= 1 for v in per.values()), f"{key} per slot={per}"
    if rule == "ad_counters_consistent":
        # AD-9: when salvos ran, leaked + intercepted must not exceed launched.
        fid = dump.get("fidelity") or {}
        launched = _num((fid.get("ad_launched_total") or {}).get("max") or 0)
        leaked = _num((fid.get("ad_leaked_total") or {}).get("max") or 0)
        intercepted = _num((fid.get("ad_intercepted_total") or {}).get("max") or 0)
        if launched <= 0:
            return True, "no AD launches this dump"
        ok = (leaked + intercepted) <= launched + 1e-6
        return ok, f"launched={launched} leaked={leaked} intercepted={intercepted}"
    if rule == "dam_extended_sites":
        ext = dump.get("dam_flood_extended_sites") or {}
        if not ext.get("active"):
            return True, "extended fixture not active — no extended-site samples"
        resolved = ext.get("resolved") or []
        rejected = ext.get("rejected") or []
        ids = {str(s.get("id")) for s in resolved}
        want = {"upstream_shore", "bank_near_dam", "downstream_crossing", "far_high_ground", "floodplain"}
        ok = len(resolved) == 5 and len(rejected) == 0 and ids == want
        return ok, f"resolved={len(resolved)} rejected={len(rejected)} ids={sorted(ids)}"
    return False, f"unknown rule {rule}"


def _eval_op(op: str, actual, expect) -> bool:
    if op == "eq":
        return actual == expect
    if op == "gt":
        return _num(actual) > _num(expect)
    if op == "gte":
        return _num(actual) >= _num(expect)
    if op == "lt":
        return _num(actual) < _num(expect)
    if op == "lte":
        return _num(actual) <= _num(expect)
    raise ValueError(op)


def score(dump: dict, matrix: dict) -> dict:
    grade = dump.get("proof_grade")
    if grade != "sim_dump" or dump.get("_untrusted") is True:
        return {
            "schema": "sim_review_result_v1",
            "status": "reject",
            "summary": "Not a sim dump (fixture / untrusted live JSON). Run the sim.",
            "pass": 0,
            "fail": 1,
            "skip": 0,
            "rows": [
                {
                    "id": "dump.trusted",
                    "status": "fail",
                    "actual": grade,
                    "expect": "sim_dump",
                    "note": dump.get("_untrusted_reason") or "wrong proof_grade",
                }
            ],
        }
    rows_out = []
    passed = failed = skipped = 0
    for row in matrix.get("rows") or []:
        rid = row.get("id", "?")
        note = row.get("note", "")
        skip_reason = _skip_reason(row, dump)
        if skip_reason:
            skipped += 1
            rows_out.append({"id": rid, "status": "skip", "note": skip_reason})
            continue
        try:
            if "rule" in row:
                ok, detail = _eval_rule(str(row["rule"]), dump)
                actual = detail
                expect = row.get("rule")
            else:
                actual = _get(dump, str(row["path"]))
                expect = row.get("expect")
                if "expect_path" in row:
                    expect = _get(dump, str(row["expect_path"]))
                ok = _eval_op(str(row.get("op", "eq")), actual, expect)
                ref = f" ({row['expect_path']})" if "expect_path" in row else ""
                detail = f"{actual} {row.get('op')} {expect}{ref}"
        except Exception as exc:  # noqa: BLE001 — surface to the matrix
            ok = False
            actual = str(exc)
            expect = row.get("expect", row.get("rule"))
            detail = str(exc)
        status = "pass" if ok else "fail"
        if ok:
            passed += 1
        else:
            failed += 1
        rows_out.append(
            {
                "id": rid,
                "status": status,
                "actual": actual,
                "expect": expect,
                "note": f"{note} {detail}".strip(),
            }
        )
    status = "pass" if failed == 0 else "fail"
    return {
        "schema": "sim_review_result_v1",
        "status": status,
        "summary": f"{passed} pass / {failed} fail / {skipped} skip",
        "pass": passed,
        "fail": failed,
        "skip": skipped,
        "run_id": dump.get("run_id"),
        "build": _build(dump),
        "tick": dump.get("tick"),
        "seed": dump.get("seed"),
        "rows": rows_out,
    }


# --- HTML display only. Nothing below feeds scoring or matrix.json. ---

_SPARKS = [
    ("burning", "fire: burning cells", "cells"),
    ("burnt", "fire: burnt cells", "cells"),
    ("regrowth", "fire: regrowth cells", "cells"),
    ("heat_cells", "fire: heat cells", "cells"),
    ("sites_operational", "sites operational", "sites"),
    ("produced", "units produced (cum)", "units"),
    ("deliveries", "deliveries (cum)", "deliveries"),
    ("engaged", "formations engaged", "formations"),
    ("frame_ms", "frame time", "ms"),
]
_STATS = ("first", "last", "min", "max")


def _unit(path: str, value=None) -> str:
    """Unit implied by a dump key name. Never guesses one for an unnamed fraction."""
    if isinstance(value, (bool, str)) or value is None:
        return ""
    parts = [x for x in path.split(".") if x not in _STATS] or [path]
    key = parts[-1].removesuffix("_cum")
    if parts[0] == "world" and key in ("width", "height"):
        return "cells"
    if key.endswith("_rows"):
        return "rows"
    if key.endswith("_per_min"):
        return "per minute"
    if key.endswith("_mps"):
        return "m/s"
    if key == "ms" or key.endswith("_ms"):
        return "ms"
    if key.endswith(("_secs", "_seconds")):
        return "s"
    if key.endswith("_m"):
        return "m"
    if parts[0] == "frac" or key.endswith(("frac", "fraction", "ratio", "_scale", "01", "_rate")):
        return "ratio"
    if key.endswith(("tick", "_ticks")):
        return "sim ticks"
    if key.endswith("cells"):
        return "cells"
    if key.endswith(("_units", "_units_cum")):
        return "units"
    if key.endswith(("revision", "seed", "_slot")):
        return "(id)"
    return "count" if isinstance(value, int) else "(unit not recorded)"


def _shown(value, unit: str = "") -> str:
    """Escaped cell text. Absent is 'unavailable', never zero."""
    if value is None:
        return "unavailable"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, float):
        value = f"{value + 0.0:.6g}"
    text = escape(str(value))
    return f"{text} {unit}" if unit else text


def _scroll(table: str, label: str, cls: str = "") -> str:
    return f"<div class='scroll {cls}' tabindex='0' role='region' aria-label='{escape(label)}'>{table}</div>"


def _head(*names: str) -> str:
    return "<thead><tr>" + "".join(f"<th scope='col'>{n}</th>" for n in names) + "</tr></thead>"


def _svg(w: int, h: int, label: str, body: str) -> str:
    return (f"<svg viewBox='0 0 {w} {h}' width='100%' height='{h}' preserveAspectRatio='none' role='img' "
            f"aria-label='{escape(label)}' style='max-width:{w}px;background:#1b1b1b'>{body}</svg>")


def _spark(vals: list[float], unit: str = "", label: str = "series", w: int = 260, h: int = 44) -> str:
    if len(vals) < 2:
        return "<em>unavailable (fewer than 2 recorded samples)</em>"
    lo, hi = min(vals), max(vals)
    span = (hi - lo) or 1.0
    pts = " ".join(
        f"{i * w / (len(vals) - 1):.1f},{h - 3 - (v - lo) / span * (h - 6):.1f}" for i, v in enumerate(vals)
    )
    line = (f"<polyline fill='none' stroke='#7cf' stroke-width='1.5' vector-effect='non-scaling-stroke' "
            f"points='{pts}'/>")
    nums = f"min {lo:.4g} {unit}, max {hi:.4g} {unit}, last {vals[-1]:.4g} {unit}"
    return _svg(w, h, f"{label}: {nums}", line) + f"<br><small>{escape(nums)}</small>"


def _frame_spark(avg: list, mx: list, threshold: float | None, w: int = 720, h: int = 90) -> str:
    """Frame-time sparkline: per-bin average (line) and max (faint), hitch threshold dashed."""
    avg = [v for v in avg if v is not None]
    mx = [v for v in mx if v is not None]
    if len(avg) < 2:
        return "<p><em>frame series unavailable</em></p>"
    top = max(max(mx or avg), threshold or 0.0) * 1.05 or 1.0

    def line(vals: list, colour: str, width: str) -> str:
        if len(vals) < 2:
            return ""
        pts = " ".join(f"{i * w / (len(vals) - 1):.1f},{h - 2 - v / top * (h - 4):.1f}" for i, v in enumerate(vals))
        return (f"<polyline fill='none' stroke='{colour}' stroke-width='{width}' "
                f"vector-effect='non-scaling-stroke' points='{pts}'/>")

    ty = h - 2 - (threshold / top) * (h - 4) if threshold else None
    thr = (f"<line x1='0' x2='{w}' y1='{ty:.1f}' y2='{ty:.1f}' stroke='#f88' stroke-dasharray='4 3'/>"
           if ty is not None else "")
    legend = (f"red dashed = hitch threshold {threshold:.0f} ms" if threshold else "hitch threshold unavailable")
    return (
        _svg(w, h, f"Frame time per bin in ms, y axis 0 to {top:.0f} ms; {legend}",
             thr + line(mx, "#89a", "1") + line(avg, "#7cf", "1.5"))
        + f"<br><small>blue = avg per bin, grey = max per bin, {legend}; y axis 0 to {top:.0f} ms</small>"
    )


def _stall_stages(attribution: dict | None) -> str:
    """Measured stage times of the worst stall; whatever no scope timed stays unattributed."""
    if not attribution:
        return "<p>Worst stall stages: unavailable (dump has no stage attribution)</p>"
    cols = [attribution.get("stall") or {}, attribution.get("preceding") or {}]
    by_label = [{s.get("label"): s.get("ms") for s in c.get("stages") or []} for c in cols]

    def cell(value) -> str:
        return "unavailable" if value is None else f"{value:.1f}"

    def row(label: str, values) -> str:
        return f"<tr><th scope='row'>{escape(label)}</th>" + "".join(f"<td>{cell(v)}</td>" for v in values) + "</tr>"

    labels = dict.fromkeys(label for stages in by_label for label in stages)
    rows = row("Wall time", (c.get("wall_ms") for c in cols))
    # A scope absent from a frame was not recorded there, which is not a measured zero.
    rows += "".join(row(str(label), (stages.get(label) for stages in by_label)) for label in labels)
    rows += row("unattributed (at least)", (c.get("unattributed_ms") for c in cols))
    rows += row("GPU gap (not additive)", (c.get("gpu_gap_ms") for c in cols))
    head = _head("Stage", "Stall frame (ms)", f"{cols[1].get('frames', 0)} preceding frames, total (ms)")
    return ("<details open><summary>Worst stall: stage attribution</summary>"
            + _scroll("<table>" + head + rows + "</table>", "Worst stall stage attribution")
            + "<p><small>Stages are measured upd_* scopes. The GPU gap is wall time minus the instrumented "
              "render total: it includes display wait and can cover the same time as the stages.</small></p></details>")


def _perf_section(perf: dict) -> str:
    if not perf:
        return "<h2 id='frame-time'>frame time</h2><p><em>unavailable: no perf section</em></p>"

    def shown(value, unit: str = "") -> str:
        if value is None:
            return "unavailable"
        text = f"{value:.1f}" if isinstance(value, float) else escape(str(value))
        return f"{text} {unit}" if unit else text

    # With no measured frames the engine writes placeholder zeros; they are not measurements.
    unmeasured = perf.get("samples") == 0
    timed = ("avg_ms", "p50_ms", "p95_ms", "p99_ms", "max_ms", "measured_wall_ms")
    counted = ("hitches", "stalls", "hitches_per_min")
    keys = (("build", "build", ""), ("samples", "retained samples", "frames"),
            ("measured_frames", "measured", "frames"), ("dropped_samples", "dropped samples", "frames"),
            ("measured_wall_ms", "measured wall time", "ms"), ("avg_ms", "average", "ms"),
            ("p50_ms", "p50", "ms"), ("p95_ms", "p95", "ms"), ("p99_ms", "p99", "ms"), ("max_ms", "max", "ms"),
            ("hitch_threshold_ms", "hitch threshold", "ms"), ("hitches", "hitches", "frames"),
            ("stalls", "stalls", "frames"), ("hitches_per_min", "hitch rate", "per minute"))

    def stat(key: str, unit: str) -> str:
        if unmeasured and key in timed + counted:
            return "unavailable (no measured frames)"
        if key == "hitch_threshold_ms" and not perf.get(key):
            return "unavailable"
        return shown(perf.get(key), unit)

    stats = "".join(f"<tr><th scope='row'>{label}</th><td>{stat(k, unit)}</td></tr>" for k, label, unit in keys)
    hitch_rows = "".join(
        f"<tr><td>{shown(h.get('frame'))}</td><td>{shown(h.get('tick'))}</td><td>{shown(h.get('dt_ms'), 'ms')}</td>"
        f"<td>{shown(h.get('main_ms'), 'ms')}</td><td>{shown(h.get('outside_main_ms'), 'ms')}</td><td>"
        + (", ".join(f"{escape(str(s.get('label')))} {shown(s.get('ms'), 'ms')}" for s in h.get("scopes") or [])
           or "none retained")
        + "</td></tr>"
        for h in perf.get("worst_hitches") or []
    ) or ("<tr><td colspan='6'><em>"
          + ("unavailable (no measured frames)" if unmeasured or "worst_hitches" not in perf
             else "no hitches after warm-up")
          + "</em></td></tr>")
    capture = perf.get("performance_windows") or {}
    window = capture.get("worst_window") or {}
    stall = capture.get("worst_stall") or {}
    stall_frame = stall.get("stall") or {}
    enabled = perf.get("performance_windows_enabled")
    if capture:
        state = ""
    elif enabled is False:
        state = "off: disabled by RUST_ENGINE_PERF_WINDOWS=0"
    elif enabled is True:
        state = "unavailable (no window snapshot yet)"
    elif "performance_windows_enabled" not in perf:
        state = "unavailable (legacy dump: window capture was not recorded)"
    else:
        state = "unavailable (window run mode not recorded)"
    sustained = (f"Frames {shown(window.get('first_frame'))}-{shown(window.get('last_frame'))}, "
                 f"simulation ticks {shown(window.get('first_tick'))}-{shown(window.get('last_tick'))}, "
                 f"{shown(window.get('samples'))} samples; mean {shown(window.get('wall_mean_ms'), 'ms')}; "
                 f"p95 {shown(window.get('wall_p95_ms'), 'ms')}"
                 if window else state or "unavailable (no completed window)")
    history = (f"Frame {shown(stall_frame.get('frame'))}, simulation tick {shown(stall_frame.get('tick'))}, "
               f"{shown(stall_frame.get('wall_ms'), 'ms')}; {len(stall.get('preceding') or [])} preceding samples"
               if stall_frame else state or "unavailable (no measured stall)")
    current = capture.get("current_window") or {}
    coverage = (f"{len(capture.get('windows') or [])} retained completed windows; "
                f"current partial window: {shown(current.get('samples'))} samples" if current else
                f"{len(capture.get('windows') or [])} retained completed windows; no partial window") if capture else state
    if capture and "accepted_samples" in capture:
        coverage += (f"; {shown(capture.get('accepted_samples'))} accepted samples; "
                     f"{shown(capture.get('rejected_samples'))} invalid wall samples rejected; "
                     f"{shown(capture.get('completed_windows'))} completed windows, "
                     f"{shown(capture.get('evicted_windows'))} evicted")
    window_rows = "".join(
        "<tr>" + "".join(f"<td>{shown(w.get(k))}</td>" for k in (
            "first_frame", "last_frame", "first_tick", "last_tick", "samples", "missing_frames", "wall_total_ms",
            "wall_mean_ms", "wall_p95_ms", "wall_max_ms")) + "</tr>"
        for w in capture.get("windows") or []
    )
    window_table = ("<details><summary>Retained complete windows</summary>" + _scroll(
        "<table>" + _head("First frame", "Last frame", "First sim tick", "Last sim tick", "Samples",
                          "Missing frame IDs", "Wall total (ms)", "Mean (ms)", "P95 (ms)", "Max (ms)")
        + window_rows + "</table>", "Retained complete windows") + "</details>") if window_rows else ""
    history_rows = "".join(
        "<tr>" + "".join(f"<td>{shown(s.get(k))}</td>" for k in (
            "frame", "tick", "wall_ms", "main_ms", "outside_main_ms", "scope_ms", "scope_labels")) + "</tr>"
        for s in [*(stall.get("preceding") or []), stall_frame]
    ) if stall_frame else ""
    history_table = ("<details><summary>Worst stall: preceding samples and stall (last row)</summary>" + _scroll(
        "<table>" + _head("Frame", "Sim tick", "Wall interval (ms)", "Main (ms)", "Outside main (ms)",
                          "Overlapping scopes (ms)", "Scope labels")
        + history_rows + "</table>", "Worst stall history") + "</details>") if history_rows else ""

    stage_table = _stall_stages(stall.get("attribution")) if stall_frame else ""

    def total(key: str) -> str:
        block = window.get(key) or {}
        return "unavailable" if block.get("samples") == 0 else shown(block.get("total_ms"), "ms")

    phase_rows = "".join(
        f"<tr><th scope='row'>{label}</th><td>{shown((window.get(key) or {}).get('samples'))}</td>"
        f"<td>{total(key)}</td></tr>"
        for key, label in (("main", "Main"), ("outside_main", "Outside main"),
                           ("pre_egui", "Pre-UI"), ("egui", "UI"), ("post_egui", "Post-UI"),
                           ("scopes", "Retained overlapping scopes"))
    ) if window else ""
    phase_table = ("<details><summary>Worst window: timing coverage</summary>" + _scroll(
        "<table>" + _head("Phase or scope", "Valid samples", "Total (ms)") + phase_rows + "</table>",
        "Worst window timing coverage") + "</details>") if phase_rows else ""
    return (
        "<h2 id='frame-time'>frame time</h2><table class='kv'>" + stats + "</table>"
        + _frame_spark(perf.get("series_avg_ms") or [], perf.get("series_max_ms") or [],
                       float(perf.get("hitch_threshold_ms") or 0) or None)
        + f"<p><b>Worst 300-frame window:</b> {sustained}<br><b>Worst stall history:</b> {history}<br>"
        + f"<b>Window retention:</b> {coverage}</p>" + window_table + phase_table + stage_table + history_table
        + "<h3>worst hitches</h3>" + _scroll(
            "<table>" + _head("frame", "sim tick", "frame time", "main", "outside main", "top PerfScopes")
            + hitch_rows + "</table>", "Worst hitches") +
        "<p><small>Outside main is a cross-boundary residual, not a direct GPU measurement. "
        "Wall interval is detector-to-detector elapsed time; simulation ticks are a separate clock. "
        "Scope times may overlap and only the bounded per-frame scope table is retained. Run percentiles describe retained samples; hitch rate uses all measured wall time. "
        "Retained window count is not the total number of windows collected. "
        "Grep <code>hitch</code> in the run log for the same frames.</small></p>"
    )


def _quadrants_story(dump: dict | None) -> str:
    if not dump:
        return ""
    q = dump.get("quadrants")
    if not isinstance(q, dict):
        return ""
    cols = ("nw", "ne", "sw", "se")
    headers = _head("quadrant", "fire heat (cells)", "burning veg (cells)", "sites (count)",
                    "lake∩river attached", "wetland (cells)", "rain at centre (ratio 0-1)")
    rows = []
    for key in cols:
        block = q.get(key) or {}
        rain = block.get("rain_at_center") or {}
        lake_att = _shown(block.get("lake_river_attached"))
        if key == "se":
            wetland = block.get("wetland_near_water", block.get("wetland_cells"))
        else:
            wetland = block.get("wetland_cells")
        rows.append(
            f"<tr><th scope='row'>{key.upper()}</th>"
            f"<td>{_shown(block.get('fire_heat_cells'))}</td>"
            f"<td>{_shown(block.get('veg_burning_cells'))}</td>"
            f"<td>{_shown(block.get('sites'))}</td>"
            f"<td>{lake_att if key == 'sw' else '—'}</td>"
            f"<td>{_shown(wetland)}</td>"
            f"<td>{_shown(rain.get('rain01'))}</td></tr>"
        )
    nw_fire = (q.get("nw") or {}).get("fire_heat_cells")
    out = (
        "<h2>PlayQuad quadrant story (PQ-R3 report)</h2>"
        "<p>Rain at quadrant centre vs NW fire — emergent interaction, not pass/fail.</p>"
        + _scroll("<table>" + headers + "".join(rows) + "</table>", "Quadrant counts") +
        f"<p>NW fire heat at the end: <b>{_shown(nw_fire, 'cells')}</b>, most burning at once: "
        f"<b>{_shown((q.get('nw') or {}).get('veg_burning_cells_peak'), 'cells')}</b> · global wetland: "
        f"{_shown(q.get('global_wetland_cells'), 'cells')} · "
        f"SE wetland near water: {_shown(q.get('se_wetland_near_water'), 'cells')}</p>"
    )
    return out


def _value(path: str, v) -> str:
    """One section value in words; large or nested structures stay collapsed."""
    if isinstance(v, dict) and v and set(v) <= set(_STATS):
        unit = next((_unit(path, x) for x in v.values() if isinstance(x, float)), None)
        unit = unit if unit is not None else _unit(path, next(iter(v.values())))
        return ", ".join(f"{k} {_shown(x)}" for k, x in v.items()) + (f" {unit}" if unit else "")
    if isinstance(v, dict) and len(v) <= 8 and all(not isinstance(x, (dict, list)) for x in v.values()):
        return "; ".join(
            f"{escape(str(k))}: {_shown(x, _unit(f'{path}.{k}', x))}" for k, x in v.items()
        ) or "none recorded"
    if isinstance(v, (dict, list)):
        if not v:
            return "none recorded"
        return (f"<details><summary>{len(v)} entries (raw, units as named by keys)</summary>"
                f"<pre>{escape(json.dumps(v, indent=2))}</pre></details>")
    return _shown(v, _unit(path, v))


def _kv(title: str, d: dict | None, key: str = "") -> str:
    if not isinstance(d, dict):
        return f"<div class='sec'><h3>{title}</h3><p><em>unavailable: not in this dump</em></p></div>"
    rows = "".join(
        f"<tr><th scope='row'>{escape(str(k))}</th><td>{_value(f'{key}.{k}', v)}</td></tr>"
        for k, v in d.items()
    )
    return f"<div class='sec'><h3>{title}</h3><table class='kv'>{rows}</table></div>"


def _trucks_section(dump: dict) -> str:
    """Yard bays in use, why trucks stand, and AI yard requests. Counts only."""
    yards, standing, asked = (dump.get(k) for k in ("yard_occupancy", "truck_standing", "ai_lot_requests"))
    out = ["<h2 id='trucks'>trucks and yards</h2>"]
    if yards is None:
        out.append("<p><em>Yards unavailable: not in this dump.</em></p>")
    else:
        cols = ("owner", "bays", "parked", "hidden", "waiting", "parked_max", "hidden_max")
        rows = "".join(
            "<tr>" + "".join(f"<td>{_shown(y.get(c))}</td>" for c in cols) + "</tr>" for y in yards
        ) or f"<tr><td colspan='{len(cols)}'><em>no yard recorded</em></td></tr>"
        out.append(_scroll("<table>" + _head("slot", "bays", "parked", "hidden in shed", "waiting for a bay",
                                             "most parked", "most hidden") + rows + "</table>", "Truck yards"))
    if standing is None:
        out.append("<p><em>Standing trucks unavailable: not in this dump.</em></p>")
    else:
        def counts(d: dict | None) -> str:
            return "; ".join(f"{escape(str(k))}: {_shown(v)}" for k, v in (d or {}).items()) or "none"
        rows = "".join(
            f"<tr><th scope='row'>slot {escape(str(slot))}</th><td>{_shown(f.get('trucks'))}</td>"
            f"<td>{_shown(f.get('waiting_for_bay'))}</td><td>{counts(f.get('standing'))}</td>"
            f"<td>{counts(f.get('open_orders'))}</td></tr>"
            for slot, f in standing.items()
        ) or "<tr><td colspan='5'><em>no truck recorded</em></td></tr>"
        out.append(_scroll("<table>" + _head("slot", "road trucks", "waiting for a bay", "standing, by reason",
                                             "open orders, by status") + rows + "</table>", "Standing trucks"))
    if asked is None:
        out.append("<p><em>AI yard requests unavailable: not in this dump.</em></p>")
    else:
        rows = "".join(
            f"<tr><td>{_shown(r.get('tick'))}</td><td>{_shown(r.get('owner'))}</td>"
            f"<td>{escape(str(r.get('lo')))} to {escape(str(r.get('hi')))}</td></tr>"
            for r in asked.get("rows") or []
        ) or "<tr><td colspan='3'><em>no request recorded</em></td></tr>"
        out.append(f"<p>AI yard requests in total: {_shown(asked.get('total'))}</p>"
                   + _scroll("<table>" + _head("simulation step", "slot", "tiles") + rows + "</table>",
                             "AI yard requests"))
    return "".join(out)


def _sections(dump: dict | None) -> str:
    if not dump:
        return ""
    out = ["<h2 id='sections'>sections</h2><div class='grid'>"]
    for key, title in (
        ("construction", "Construction"),
        ("economy", "Production / economy"),
        ("logistics", "Logistics"),
        ("combat", "Fronts / combat"),
        ("fire", "Fire / ecology (first/last/min/max)"),
        ("atmosphere", "Atmosphere (L0 writers / revision; `stubs` keys are 0 = not wired)"),
        (
            "presentation",
            "Voxel / massing presentation (PCG-06; `massing_*` are column stack counts)",
        ),
        (
            "occupation",
            "Voxel occupation (PCG-06 · ECS-15; `voxel_*` counts only, no *_green)",
        ),
        (
            "minimap_water_peak",
            "Minimap water at the flood peak (sample with the most wet cells; errors in minimap blocks)",
        ),
    ):
        out.append(_kv(title, dump.get(key), key))
    ai = dump.get("ai") or {}
    cols = ("decisions", "orders_logistics", "orders_deployment", "orders_build", "last_goal")
    ai_rows = "".join(
        f"<tr><th scope='row'>slot {escape(str(slot))}</th>"
        + "".join(f"<td>{_shown(f.get(c))}</td>" for c in cols) + "</tr>"
        for slot, f in (ai.get("factions") or {}).items()
    ) or "<tr><td colspan='6'><em>no faction rows recorded</em></td></tr>"
    out.append(
        "<div class='sec'><h3>AI factions</h3>" + _scroll(
            "<table>" + _head("slot", "decisions (count)", "logistics orders (count)",
                              "deployment orders (count)", "build orders (count)", "last goal")
            + ai_rows + "</table>", "AI factions") + "</div>"
    )
    out.append("</div>")
    out.append(_trucks_section(dump))
    out.append(_quadrants_story(dump))
    out.append(_perf_section(dump.get("perf") or {}))
    hist = dump.get("history") or []
    ticks = [h["tick"] for h in hist if h.get("tick") is not None]
    span = f"simulation ticks {ticks[0]} to {ticks[-1]}" if ticks else "tick range unavailable"
    out.append(f"<h2 id='series'>time series</h2><p>{len(hist)} samples, {span}. Missing samples are left out; "
               "points are spaced by sample, not by tick.</p><table class='kv'>")
    for key, title, unit in _SPARKS:
        vals = [float(h[key]) + 0.0 for h in hist if h.get(key) is not None]
        if key == "frame_ms":
            vals = [v for v in vals if v > 0]  # 0 ms = no frame measured yet
        out.append(f"<tr><th scope='row'>{title}</th><td>{_spark(vals, unit, title)}</td></tr>")
    out.append("</table>")
    return "".join(out)


# CQ-75: this module owns the *play* review dashboard. APS / studio HTML uses
# tools/studio_dash/render_report.py (+ rust_engine_mcp.studio_html write helper).


_SCENES = {
    "Weather": "weather", "Fire": "fire", "Atmosphere": "atmosphere", "Visual": "visual",
    "VfxSandbox": "sandbox", "City": "city", "BuildReadability": "buildread", "StudioPlot": "studio",
    "PlayQuad": "playquad", "DamFlood": "dam", "WaterLab": "waterlab", "RoadLab": "roads", "BigMap": "bigmap",
    "HugeMap": "hugemap", "Vfx": "vfx", "SubFx": "subfx",
}
_RULES = {
    # rule: (what a pass requires, unit of the observed numbers, dump inputs it reads)
    "green_absent": ("the dump carries no green verdict field", "", ()),
    "veg_not_only_water": ("live vegetation beyond the water class", "cells",
                           ("counts.veg_live_cells", "counts.veg_water_cells", "counts.water_open_cells")),
    "inst_tracks_heat": ("heat cells and fire instance rows are both zero or both above zero", "cells / rows",
                         ("counts.fire_heat_cells", "counts.fire_instance_rows")),
    "sparks_not_bootstrap": ("sparks are not projected from the bootstrap view", "rows", ("counts.spark_rows",)),
    "ai_roster": ("at least one AI roster slot", "", ("ai.roster_slots",)),
    "ai_each_decided": ("every AI slot made at least 1 decision", "decisions", ("ai.roster_slots",)),
    "ai_each_issued_order": ("every AI slot issued at least 1 order", "orders", ("ai.roster_slots",)),
    "ad_counters_consistent": ("leaked + intercepted is at most launched", "missiles",
                               ("fidelity.ad_launched_total", "fidelity.ad_leaked_total",
                                "fidelity.ad_intercepted_total")),
    "dam_extended_sites": ("all 5 extended sites resolved, none rejected", "sites", ()),
}
_OPS = {"eq": "equal to", "gt": "above", "gte": "at least", "lt": "below", "lte": "at most"}


def _observed(row: dict, spec: dict, dump: dict | None) -> tuple[str, str]:
    """(observed, required) cell text for one scored row, with units."""
    if row.get("status") == "skip":
        return "not scored", "not scored"
    actual, expect = row.get("actual"), row.get("expect")
    rule = spec.get("rule") or (expect if expect in _RULES else None)
    if rule in _RULES:
        text, unit, inputs = _RULES[rule]
        missing = [p for p in inputs if dump is not None and _get(dump, p) is None]
        if missing:
            return "unavailable (dump lacks " + ", ".join(missing) + ")", text
        return escape(str(actual)) + (f" ({unit})" if unit else ""), text
    path = str(spec.get("path") or row.get("id") or "")
    if _unmeasured(path, dump):
        op = _OPS.get(str(spec.get("op", "eq")), "")
        return "unavailable (no measured frames)", f"{op} {_shown(expect, _unit(path, expect))}".strip()
    missing = actual is None or actual == "None"  # "None" = a comparison on an absent value
    number = expect if isinstance(expect, (int, float)) else actual
    unit = _unit(path, number)
    observed = "unavailable" if missing else _shown(actual, _unit(path, actual) and unit)
    op = _OPS.get(str(spec.get("op", "eq")), "") if spec else ""
    return observed, f"{op} {_shown(expect, unit)}".strip()


def _unmeasured(path: str, dump: dict | None) -> bool:
    """With no measured frames the engine writes placeholder zeros for perf values."""
    return (path.startswith("perf.") and path not in ("perf.samples", "perf.build")
            and ((dump or {}).get("perf") or {}).get("samples") == 0)


def _note(row: dict, spec: dict, dump: dict | None) -> str:
    if _unmeasured(str(spec.get("path") or ""), dump):
        return "no measured frames; the scored value is an engine placeholder"
    return escape(re.sub(r"\bNone\b", "unavailable", str(row.get("note") or "")))


def _replay(result: dict, dump: dict | None) -> str:
    """Replay command built only from recorded scene, seed, build, tick and presentation."""
    if result.get("status") == "reject" or not dump:
        return "<p>No replay command: this is not a trusted sim dump.</p>"
    launch = dump.get("launch") or {}
    scene = launch.get("test_scene")
    token = _SCENES.get(scene)
    seed, tick = dump.get("seed"), dump.get("tick")
    generated = (dump.get("flags") or {}).get("world_generated")
    if not token or not isinstance(seed, int) or (seed == 0 and not generated):
        return ("<p>No replay command: the dump does not record a replayable test scene and seed "
                f"(scene {_shown(scene)}, seed {_shown(seed)}).</p>")
    cmd = ["powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py",
           f"--scene {token}", f"--seed {seed}"]
    if isinstance(tick, int):
        cmd.append(f"--ticks {tick}")
    if dump.get("build") == "release":
        cmd.append("--release")
    if launch.get("presentation") == "PixelWorld3D":
        cmd.append("--view voxel")
    note = ("Run from the repository root. Same scene and seed, not a frame-exact replay. The dump does not "
            "record a custom --scenario or environment overrides.")
    if token == "dam" and seed != 77:
        note += f" The dam harness pins seed 77, so seed {seed} needs the original --scenario, which is not recorded."
    return f"<pre class='cmd' tabindex='0'>{escape(' '.join(cmd))}</pre><p><small>{note}</small></p>"


def _failures(result: dict, dump: dict | None, specs: dict) -> str:
    failed = [(i, r) for i, r in enumerate(result.get("rows") or []) if r.get("status") == "fail"]
    launch = (dump or {}).get("launch") or {}
    epoch = (dump or {}).get("written_at_epoch_secs")
    written = (datetime.fromtimestamp(epoch, timezone.utc).strftime("%Y-%m-%d %H:%M:%S UTC")
               if isinstance(epoch, (int, float)) else "unavailable")
    where = (f"<p><b>Where:</b> scene {_shown(launch.get('test_scene'))}, presentation "
             f"{_shown(launch.get('presentation'))}, build {_shown(result.get('build'))}<br>"
             f"<b>When:</b> dump at simulation tick {_shown(result.get('tick'))}, written {written}; "
             f"run {_shown(result.get('run_id'))}, seed {_shown(result.get('seed'))}. "
             "Checks are scored on this dump; it does not record when a check first failed.</p>")
    items = []
    for i, r in failed:
        observed, required = _observed(r, specs.get(r.get("id"), {}), dump)
        items.append(f"<li><a href='#row-{i}'><b>{escape(str(r.get('id')))}</b></a>: observed {observed}; "
                     f"required {required}.<br><small>{_note(r, specs.get(r.get('id'), {}), dump)}</small></li>")
    listing = f"<ul>{''.join(items)}</ul>" if items else "<p>No failed checks in this dump.</p>"
    return f"<h2 id='failures'>What failed ({len(failed)})</h2>{where}{listing}"


def _html(result: dict, dump: dict | None = None, matrix: dict | None = None) -> str:
    specs = {r.get("id"): r for r in (matrix or {}).get("rows") or []}
    rows = []
    for i, r in enumerate(result.get("rows") or []):
        cls = escape(str(r.get("status", "")))
        observed, required = _observed(r, specs.get(r.get("id"), {}), dump)
        cells = (("id", escape(str(r.get("id")))), ("status", cls), ("observed", observed),
                 ("required", required), ("note", _note(r, specs.get(r.get("id"), {}), dump)))
        rows.append(f"<tr id='row-{i}' class='{cls}'>"
                    + "".join(f"<td data-label='{k}'>{v}</td>" for k, v in cells) + "</tr>")
    payload = escape(json.dumps(result, indent=2))
    sections = _sections(dump)
    title = escape(f"sim review {result.get('run_id') or ''}")
    verdicts = _scroll("<table>" + _head("id", "status", "observed", "required", "note")
                       + f"<tbody>{''.join(rows)}</tbody></table>", "All checks", "stack")
    return f"""<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>{title}</title>
<style>
body {{ font: 14px/1.4 sans-serif; margin: 24px; background: #111; color: #eee; overflow-wrap: break-word; }}
h1 {{ font-size: 20px; }}
a {{ color: #9cf; }}
a:focus-visible, summary:focus-visible, [tabindex]:focus-visible {{ outline: 3px solid #fd5; outline-offset: 2px; }}
.pass {{ color: #8d8; }} .fail {{ color: #f88; }} .skip {{ color: #aaa; }}
table {{ border-collapse: collapse; width: 100%; }}
td, th {{ border-bottom: 1px solid #333; padding: 6px 8px; text-align: left; vertical-align: top; }}
tr.fail {{ background: #2a1111; }} tr.pass {{ background: #112211; }}
.scroll {{ overflow-x: auto; }}
.kv {{ table-layout: fixed; }} .kv th {{ width: 45%; }} .kv td, .kv th {{ overflow-wrap: anywhere; }}
.grid {{ display: flex; flex-wrap: wrap; gap: 16px; }} .sec {{ flex: 1 1 320px; min-width: 0; }}
h3 {{ margin: 8px 0 4px; font-size: 15px; }}
pre {{ background: #1b1b1b; padding: 12px; overflow: auto; max-width: 100%; box-sizing: border-box; }}
pre.cmd {{ white-space: pre-wrap; }}
@media (max-width: 600px) {{
  body {{ margin: 12px; }}
  td, th {{ padding: 4px; }}
  .stack thead {{ position: absolute; left: -9999px; }}
  .stack table, .stack tbody, .stack tr, .stack td {{ display: block; }}
  .stack tr {{ border-bottom: 2px solid #555; padding: 4px 0; }}
  .stack td {{ border: 0; overflow-wrap: anywhere; }}
  .stack td::before {{ content: attr(data-label) ": "; font-weight: bold; }}
}}
</style></head><body>
<h1>Sim review — {escape(str(result.get('status')))} · {escape(str(result.get('summary')))}</h1>
<p>Dump is counts only. These checks are the verdict. Fixture <code>*_live.json</code> files are not a run.</p>
{_failures(result, dump, specs)}
<h2 id="replay">How to replay</h2>
{_replay(result, dump)}
<h2 id="checks">All checks</h2>
{verdicts}
{sections}
<h2 id="raw">raw</h2><details><summary>Raw result JSON</summary><pre>{payload}</pre></details>
</body></html>
"""


def _as_float(v) -> float | None:
    if isinstance(v, bool):
        return float(v)
    if isinstance(v, (int, float)):
        return float(v)
    if isinstance(v, str):
        try:
            return float(v.split()[0])
        except (ValueError, IndexError):
            return None
    return None


def score_multi(dumps: list[dict], matrix: dict) -> dict:
    """Aggregate per-metric mean/stdev/min/max/n/stderr across dumps (T6)."""
    per_id: dict[str, list[float]] = {}
    pass_counts: dict[str, int] = {}
    scored_counts: dict[str, int] = {}
    n = len(dumps)
    for dump in dumps:
        result = score(dump, matrix)
        for row in result.get("rows") or []:
            rid = str(row.get("id"))
            if row.get("status") == "skip":
                continue
            scored_counts[rid] = scored_counts.get(rid, 0) + 1
            if row.get("status") == "pass":
                pass_counts[rid] = pass_counts.get(rid, 0) + 1
            val = _as_float(row.get("actual"))
            if val is None:
                continue
            per_id.setdefault(rid, []).append(val)
    metrics = {}
    for rid, vals in sorted(per_id.items()):
        if not vals:
            continue
        mean = statistics.fmean(vals)
        stdev = statistics.stdev(vals) if len(vals) > 1 else 0.0
        stderr = stdev / math.sqrt(len(vals)) if len(vals) > 1 else 0.0
        metrics[rid] = {
            "mean": mean,
            "stdev": stdev,
            "min": min(vals),
            "max": max(vals),
            "n": len(vals),
            "stderr": stderr,
            "pass_rate": pass_counts.get(rid, 0) / scored_counts[rid],
        }
    return {
        "schema": "sim_review_multi_v1",
        "n": n,
        "metrics": metrics,
        "verdict_rule": (
            "a change is real only if |mean_after − mean_before| > 2 × max(stderr_before, stderr_after)"
        ),
    }


def _html_multi(multi: dict) -> str:
    rows = []
    for rid, m in (multi.get("metrics") or {}).items():
        rows.append(
            "<tr><td>{id}</td><td>{mean:.4g} ± {stderr:.4g}</td>"
            "<td>{stdev:.4g}</td><td>{mn:.4g}</td><td>{mx:.4g}</td>"
            "<td>{n}</td><td>{pr:.0%}</td></tr>".format(
                id=rid,
                mean=m["mean"],
                stderr=m["stderr"],
                stdev=m["stdev"],
                mn=m["min"],
                mx=m["max"],
                n=m["n"],
                pr=m["pass_rate"],
            )
        )
    return f"""<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>sim review multi</title>
<style>
body {{ font: 14px/1.4 sans-serif; margin: 24px; background: #111; color: #eee; }}
table {{ border-collapse: collapse; width: 100%; }}
td, th {{ border-bottom: 1px solid #333; padding: 6px 8px; text-align: left; }}
</style></head><body>
<h1>Sim review multi — n={multi.get('n')}</h1>
<p>{multi.get('verdict_rule')}</p>
<table><thead><tr><th>id</th><th>mean ± stderr</th><th>stdev</th><th>min</th><th>max</th><th>n</th><th>pass_rate</th></tr></thead>
<tbody>
{''.join(rows)}
</tbody></table>
</body></html>
"""


def inventory_diff(before: dict, after: dict) -> list[str] | None:
    """DR-3: drone stock keys that differ between two dumps (a save and its reload).

    None when either dump has no inventory section, so absent never reads as equal.
    """
    flat = []
    for dump in (before, after):
        section = dump.get("drone_inventory")
        if not isinstance(section, dict):
            return None
        counts = {f"role {k}": v for k, v in section.get("by_role", {}).items()}
        counts.update({f"catalog {k}": v.get("count") for k, v in section.get("by_catalog", {}).items()})
        flat.append(counts)
    a, b = flat
    return [f"{k}: {a.get(k, 0)} -> {b.get(k, 0)}" for k in sorted(a.keys() | b.keys()) if a.get(k, 0) != b.get(k, 0)]


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description="Score sim_run_dump.json")
    p.add_argument("dump", nargs="?", default=str(_DEFAULT_DUMP))
    p.add_argument("--matrix", default=str(_DEFAULT_MATRIX))
    p.add_argument("--out", default=str(_OUT_DIR))
    p.add_argument(
        "--multi",
        metavar="DIR",
        help="score every dump_*.json / *.json dump in DIR → matrix_multi.json",
    )
    p.add_argument(
        "--compare-inventory",
        metavar="LATER",
        help="compare drone stock of DUMP with a LATER dump (e.g. after reload); no scoring",
    )
    args = p.parse_args(argv)
    if args.compare_inventory:
        before, after = (json.loads(Path(x).read_text(encoding="utf-8"))
                         for x in (args.dump, args.compare_inventory))
        diff = inventory_diff(before, after)
        if diff is None:
            print("drone_inventory missing from a dump", file=sys.stderr)
            return 2
        print("\n".join(diff) if diff else "drone inventory matches")
        return 1 if diff else 0
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    matrix = json.loads(Path(args.matrix).read_text(encoding="utf-8"))

    if args.multi:
        multi_dir = Path(args.multi)
        paths = sorted(multi_dir.glob("dump_*.json"))
        if not paths:
            paths = sorted(
                p for p in multi_dir.glob("*.json")
                if p.name not in ("matrix.json", "matrix_multi.json")
            )
        dumps = []
        for path in paths:
            try:
                dumps.append(json.loads(path.read_text(encoding="utf-8")))
            except (OSError, json.JSONDecodeError) as exc:
                print(f"skip {path}: {exc}", file=sys.stderr)
        if not dumps:
            print(f"no dumps in {multi_dir}", file=sys.stderr)
            return 2
        multi = score_multi(dumps, matrix)
        (out / "matrix_multi.json").write_text(json.dumps(multi, indent=2), encoding="utf-8")
        (out / "dashboard_multi.html").write_text(_html_multi(multi), encoding="utf-8")
        print(multi["verdict_rule"])
        print(f"n={multi['n']} metrics={len(multi['metrics'])}")
        for rid, m in list(multi["metrics"].items())[:30]:
            print(f"  {rid:28}  mean={m['mean']:.4g} ± {m['stderr']:.4g}")
        print(f"wrote {out / 'matrix_multi.json'}")
        return 0

    dump_path = Path(args.dump)
    if not dump_path.is_file():
        print(f"no dump at {dump_path} — run the sim in debug, or release with --features sim_dump "
              "(RUST_ENGINE_SIM_DUMP=1)", file=sys.stderr)
        return 2
    dump = json.loads(dump_path.read_text(encoding="utf-8"))
    result = score(dump, matrix)
    (out / "matrix.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    (out / "dashboard.html").write_text(_html(result, dump, matrix), encoding="utf-8")
    print(result["summary"])
    for row in result["rows"]:
        detail = row["note"] if row["status"] == "skip" else row.get("actual")
        print(f"  {row['status']:4}  {row['id']:28}  {detail}")
    print(f"wrote {out / 'dashboard.html'}")
    return 0 if result["status"] == "pass" else 1


if __name__ == "__main__":
    raise SystemExit(main())
