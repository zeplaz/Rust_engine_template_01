#!/usr/bin/env python3
"""Score a sim_run_dump.json against expected/matrix_v1.json. No green in the dump."""

from __future__ import annotations

import argparse
from html import escape
import json
import math
import statistics
import sys
from pathlib import Path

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


_SPARKS = [
    ("burning", "fire: burning cells"),
    ("burnt", "fire: burnt cells"),
    ("regrowth", "fire: regrowth cells"),
    ("heat_cells", "fire: heat cells"),
    ("sites_operational", "sites operational"),
    ("produced", "units produced (cum)"),
    ("deliveries", "deliveries (cum)"),
    ("engaged", "formations engaged"),
    ("frame_ms", "frame ms"),
]


def _spark(vals: list[float], w: int = 260, h: int = 44) -> str:
    if len(vals) < 2:
        return "<em>no series</em>"
    lo, hi = min(vals), max(vals)
    span = (hi - lo) or 1.0
    pts = " ".join(
        f"{i * w / (len(vals) - 1):.1f},{h - 3 - (v - lo) / span * (h - 6):.1f}" for i, v in enumerate(vals)
    )
    return (
        f"<svg width='{w}' height='{h}' style='background:#1b1b1b'><polyline fill='none' stroke='#7cf' "
        f"stroke-width='1.5' points='{pts}'/></svg> <small>min {lo:.4g} max {hi:.4g} last {vals[-1]:.4g}</small>"
    )


def _frame_spark(avg: list[float], mx: list[float], threshold: float, w: int = 720, h: int = 90) -> str:
    """Frame-time sparkline: per-bin average (line) and max (faint), hitch threshold dashed."""
    if len(avg) < 2:
        return "<em>no frame series</em>"
    top = max(max(mx or avg), threshold or 0.0) * 1.05 or 1.0

    def pts(vals: list[float]) -> str:
        return " ".join(f"{i * w / (len(vals) - 1):.1f},{h - 2 - v / top * (h - 4):.1f}" for i, v in enumerate(vals))

    ty = h - 2 - (threshold / top) * (h - 4) if threshold else None
    thr = (f"<line x1='0' x2='{w}' y1='{ty:.1f}' y2='{ty:.1f}' stroke='#f88' stroke-dasharray='4 3'/>"
           if ty is not None else "")
    return (
        f"<svg width='{w}' height='{h}' style='background:#1b1b1b'>{thr}"
        f"<polyline fill='none' stroke='#456' stroke-width='1' points='{pts(mx)}'/>"
        f"<polyline fill='none' stroke='#7cf' stroke-width='1.5' points='{pts(avg)}'/></svg>"
        f"<br><small>blue = avg per bin, grey = max per bin, red dashed = hitch threshold {threshold:.0f} ms; "
        f"y max {top:.0f} ms</small>"
    )


def _perf_section(perf: dict) -> str:
    if not perf:
        return "<h2>frame time</h2><p><em>no perf section</em></p>"
    def shown(value) -> str:
        if value is None:
            return "unavailable"
        return f"{value:.1f}" if isinstance(value, float) else escape(str(value))

    keys = ("build", "samples", "measured_frames", "dropped_samples", "measured_wall_ms", "avg_ms", "p50_ms", "p95_ms", "p99_ms", "max_ms",
            "hitch_threshold_ms", "hitches", "stalls", "hitches_per_min")
    stats = "".join(
        f"<td>{k}</td>" for k in keys
    )
    vals = "".join(
        f"<td>{shown(perf.get(k))}</td>"
        for k in keys
    )
    hitch_rows = "".join(
        f"<tr><td>{h.get('frame')}</td><td>{h.get('tick')}</td><td>{h.get('dt_ms', 0):.1f}</td>"
        f"<td>{h.get('main_ms', 0):.1f}</td><td>{h.get('outside_main_ms', 0):.1f}</td><td>"
        + ", ".join(f"{s.get('label')} {s.get('ms', 0):.1f}" for s in h.get("scopes") or [])
        + "</td></tr>"
        for h in perf.get("worst_hitches") or []
    ) or "<tr><td colspan='6'><em>no hitches after warm-up</em></td></tr>"
    capture = perf.get("performance_windows") or {}
    window = capture.get("worst_window") or {}
    stall = capture.get("worst_stall") or {}
    stall_frame = stall.get("stall") or {}
    sustained = (f"Frames {shown(window.get('first_frame'))}-{shown(window.get('last_frame'))}, "
                 f"simulation ticks {shown(window.get('first_tick'))}-{shown(window.get('last_tick'))}, "
                 f"{shown(window.get('samples'))} samples; mean {shown(window.get('wall_mean_ms'))} ms; "
                 f"p95 {shown(window.get('wall_p95_ms'))} ms"
                 if window else "unavailable (no completed window)")
    history = (f"Frame {shown(stall_frame.get('frame'))}, simulation tick {shown(stall_frame.get('tick'))}, "
               f"{shown(stall_frame.get('wall_ms'))} ms; {len(stall.get('preceding') or [])} preceding samples"
               if stall_frame else "unavailable (no measured stall)")
    current = capture.get("current_window") or {}
    coverage = (f"{len(capture.get('windows') or [])} retained completed windows; "
                f"current partial window: {shown(current.get('samples'))} samples" if current else
                f"{len(capture.get('windows') or [])} retained completed windows; no partial window") if capture else (
                    "disabled by RUST_ENGINE_PERF_WINDOWS=0" if perf.get("performance_windows_enabled") is False else
                    "unavailable (no window snapshot yet)" if perf.get("performance_windows_enabled") is True else
                    "unavailable (legacy or disabled capture)")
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
    window_table = ("<details><summary>Retained complete windows</summary><table><tr><th>First frame</th>"
                    "<th>Last frame</th><th>First sim tick</th><th>Last sim tick</th><th>Samples</th><th>Missing frame IDs</th>"
                    "<th>Wall total (ms)</th><th>Mean (ms)</th><th>P95 (ms)</th><th>Max (ms)</th></tr>"
                    + window_rows + "</table></details>") if window_rows else ""
    history_rows = "".join(
        "<tr>" + "".join(f"<td>{shown(s.get(k))}</td>" for k in (
            "frame", "tick", "wall_ms", "main_ms", "outside_main_ms", "scope_ms", "scope_labels")) + "</tr>"
        for s in [*(stall.get("preceding") or []), stall_frame]
    ) if stall_frame else ""
    history_table = ("<details><summary>Worst stall: preceding samples and stall (last row)</summary><table>"
                     "<tr><th>Frame</th><th>Sim tick</th><th>Wall interval (ms)</th><th>Main (ms)</th>"
                     "<th>Outside main (ms)</th><th>Overlapping scopes (ms)</th><th>Scope labels</th></tr>"
                     + history_rows + "</table></details>") if history_rows else ""
    phase_rows = "".join(
        f"<tr><td>{label}</td><td>{shown((window.get(key) or {}).get('samples'))}</td>"
        f"<td>{shown((window.get(key) or {}).get('total_ms'))}</td></tr>"
        for key, label in (("main", "Main"), ("outside_main", "Outside main"),
                           ("pre_egui", "Pre-UI"), ("egui", "UI"), ("post_egui", "Post-UI"),
                           ("scopes", "Retained overlapping scopes"))
    ) if window else ""
    phase_table = ("<details><summary>Worst window: timing coverage</summary><table>"
                   "<tr><th>Phase or scope</th><th>Valid samples</th><th>Total (ms)</th></tr>"
                   + phase_rows + "</table></details>") if phase_rows else ""
    return (
        "<h2>frame time</h2><table><tr>" + stats + "</tr><tr>" + vals + "</tr></table>"
        + _frame_spark(perf.get("series_avg_ms") or [], perf.get("series_max_ms") or [],
                       float(perf.get("hitch_threshold_ms") or 0))
        + f"<p><b>Worst 300-frame window:</b> {sustained}<br><b>Worst stall history:</b> {history}<br>"
        + f"<b>Window retention:</b> {coverage}</p>" + window_table + phase_table + history_table
        + "<h3>worst hitches</h3><table><tr><th>frame</th><th>tick</th><th>dt ms</th><th>main ms</th>"
        "<th>outside main ms</th><th>top PerfScopes (ms)</th></tr>" + hitch_rows + "</table>"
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
    headers = (
        "<tr><th>quadrant</th><th>fire heat</th><th>burning veg</th><th>sites</th>"
        "<th>lake∩river</th><th>wetland</th><th>rain01 @ center</th></tr>"
    )
    rows = []
    for key in cols:
        block = q.get(key) or {}
        rain = block.get("rain_at_center") or {}
        lake_att = block.get("lake_river_attached", "")
        if key == "se":
            wetland = block.get("wetland_near_water", block.get("wetland_cells"))
        else:
            wetland = block.get("wetland_cells")
        rows.append(
            f"<tr><td>{key.upper()}</td>"
            f"<td>{block.get('fire_heat_cells')}</td>"
            f"<td>{block.get('veg_burning_cells')}</td>"
            f"<td>{block.get('sites')}</td>"
            f"<td>{lake_att if key == 'sw' else '—'}</td>"
            f"<td>{wetland}</td>"
            f"<td>{rain.get('rain01')}</td></tr>"
        )
    nw_fire = (q.get("nw") or {}).get("fire_heat_cells")
    out = (
        "<h2>PlayQuad quadrant story (PQ-R3 report)</h2>"
        "<p>Rain at quadrant centre vs NW fire — emergent interaction, not pass/fail.</p>"
        "<table>" + headers + "".join(rows) + "</table>"
        f"<p>NW fire heat cells: <b>{nw_fire}</b> · global wetland: {q.get('global_wetland_cells')} · "
        f"SE wetland near water: {q.get('se_wetland_near_water')}</p>"
    )
    return out


def _kv(title: str, d: dict | None) -> str:
    if not isinstance(d, dict):
        return ""
    rows = "".join(
        f"<tr><td>{k}</td><td>{json.dumps(v) if isinstance(v, (dict, list)) else v}</td></tr>"
        for k, v in d.items()
    )
    return f"<div class='sec'><h3>{title}</h3><table>{rows}</table></div>"


def _sections(dump: dict | None) -> str:
    if not dump:
        return ""
    out = ["<h2>sections</h2><div class='grid'>"]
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
    ):
        out.append(_kv(title, dump.get(key)))
    ai = dump.get("ai") or {}
    ai_rows = "".join(
        f"<tr><td>slot {slot}</td><td>{f.get('decisions')}</td><td>{f.get('orders_logistics')}</td>"
        f"<td>{f.get('orders_deployment')}</td><td>{f.get('orders_build')}</td><td>{f.get('last_goal')}</td></tr>"
        for slot, f in (ai.get("factions") or {}).items()
    )
    out.append(
        "<div class='sec'><h3>AI factions</h3><table><tr><th>slot</th><th>decisions</th><th>logistics</th>"
        f"<th>deployment</th><th>build</th><th>last goal</th></tr>{ai_rows}</table></div>"
    )
    out.append("</div>")
    out.append(_quadrants_story(dump))
    out.append(_perf_section(dump.get("perf") or {}))
    out.append("<h2>time series</h2><table>")
    hist = dump.get("history") or []
    for key, title in _SPARKS:
        out.append(f"<tr><td>{title}</td><td>{_spark([float(h.get(key) or 0) for h in hist])}</td></tr>")
    out.append("</table>")
    return "".join(out)


# CQ-75: this module owns the *play* review dashboard. APS / studio HTML uses
# tools/studio_dash/render_report.py (+ rust_engine_mcp.studio_html write helper).


def _html(result: dict, dump: dict | None = None) -> str:
    rows = []
    for r in result.get("rows") or []:
        cls = r.get("status", "")
        rows.append(
            "<tr class='{cls}'><td>{id}</td><td>{st}</td><td>{act}</td><td>{exp}</td><td>{note}</td></tr>".format(
                cls=cls,
                id=r.get("id"),
                st=r.get("status"),
                act=r.get("actual"),
                exp=r.get("expect"),
                note=r.get("note"),
            )
        )
    payload = json.dumps(result, indent=2)
    sections = _sections(dump)
    return f"""<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>sim review {result.get('run_id') or ''}</title>
<style>
body {{ font: 14px/1.4 sans-serif; margin: 24px; background: #111; color: #eee; }}
h1 {{ font-size: 20px; }}
.pass {{ color: #8d8; }} .fail {{ color: #f88; }} .skip {{ color: #aaa; }}
table {{ border-collapse: collapse; width: 100%; }}
td, th {{ border-bottom: 1px solid #333; padding: 6px 8px; text-align: left; vertical-align: top; }}
tr.fail {{ background: #2a1111; }} tr.pass {{ background: #112211; }}
.grid {{ display: flex; flex-wrap: wrap; gap: 16px; }} .sec {{ min-width: 320px; }} .sec table {{ width: auto; }}
h3 {{ margin: 8px 0 4px; font-size: 15px; }}
pre {{ background: #1b1b1b; padding: 12px; overflow: auto; }}
</style></head><body>
<h1>Sim review — {result.get('status')} · {result.get('summary')}</h1>
<p>run {result.get('run_id')} · build {result.get('build')} · tick {result.get('tick')} · seed {result.get('seed')}</p>
<p>Dump is counts only. This table is the verdict. Fixture <code>*_live.json</code> files are not a run.</p>
<table><thead><tr><th>id</th><th>status</th><th>actual</th><th>expect</th><th>note</th></tr></thead>
<tbody>
{''.join(rows)}
</tbody></table>
{sections}
<h2>raw</h2><pre>{payload}</pre>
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
    args = p.parse_args(argv)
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
    (out / "dashboard.html").write_text(_html(result, dump), encoding="utf-8")
    print(result["summary"])
    for row in result["rows"]:
        detail = row["note"] if row["status"] == "skip" else row.get("actual")
        print(f"  {row['status']:4}  {row['id']:28}  {detail}")
    print(f"wrote {out / 'dashboard.html'}")
    return 0 if result["status"] == "pass" else 1


if __name__ == "__main__":
    raise SystemExit(main())
