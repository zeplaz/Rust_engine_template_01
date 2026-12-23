"""Operations panel model for Review (B2.11): a dated *projection* from role and installed equipment.

This is not a measured simulation tick. Only values with an authoritative model are shown (the
catalogue profile resolved like building_definitions.rs, recipe coverage and placement). Rates need
rated capacity per piece and measured supply, which the Studio does not have: those predictions are
hidden and the missing input is named. A missing sample is ``None`` and is never shown as zero.
"""
from __future__ import annotations

import datetime as _dt

from . import study_equipment as se
from .study_role_link import draft_shares, resolved_profile

HIDDEN = (
    ("Output per tick", "rated capacity per installed piece (kit data has none)"),
    ("Input supply", "measured supply from the economy owner at a common tick"),
    ("Usable power", "grid connection and measured power flow after placement"),
    ("Actual output", "a measured simulation tick for a placed site"),
)


def _cells(study, row):
    piece = se.library()[1].get(row[2])
    return se.cells(piece, row[0], row[1], row[3]) if piece else [(row[0], row[1])]


def stages(study) -> list[dict]:
    """Every recipe stage with status installed / missing / offline / unconnected and its plan cells."""
    recipe = se.recipe_for(study.catalog_id) if study.catalog_id else None
    if not recipe:
        return []
    pieces = se.library()[1]
    bad = {(r["x"], r["y"], r["piece_id"]): r["reason"] for r in se.review(study)}
    kinds_by_row = {row: {p["kind"] for p in pieces.get(row[2], {}).get("ports", [])} for row in study.equipment}
    out = []
    for need, units in (("Required", recipe["required"]), ("Optional", recipe["optional"])):
        for unit in units:
            rows = [r for r in study.equipment if r[2] in unit["pieces"]]
            if not rows:
                if need == "Required":
                    out.append(dict(stage=unit["name"], need=need, status="missing", count=0, cells=[], ports=[],
                                    reason=f"No {unit['name'].replace('_', ' ')} unit installed."))
                continue
            live = [r for r in rows if tuple(r[:3]) not in bad]
            if not live:
                r = rows[0]
                out.append(dict(stage=unit["name"], need=need, status="offline", count=len(rows),
                                cells=_cells(study, r), ports=[], reason=bad[tuple(r[:3])]))
                continue
            loose = []
            for r in live:
                others = set().union(*(k for o, k in kinds_by_row.items() if o != r)) if len(kinds_by_row) > 1 else set()
                for p in pieces.get(r[2], {}).get("ports", []):
                    if p["kind"] not in others:
                        lx, ly = se.rotate_point(pieces[r[2]], p["local_m"][0], p["local_m"][1], r[3])
                        loose.append(dict(kind=p["kind"], bay=(r[0] + int(lx // se.BAY_M), r[1] + int(ly // se.BAY_M))))
            status = "unconnected" if loose else "installed"
            out.append(dict(stage=unit["name"], need=need, status=status, count=len(live),
                            cells=[c for r in live for c in _cells(study, r)], ports=loose,
                            reason=(f"{len(loose)} port(s) without a partner: "
                                    + ", ".join(sorted({p['kind'] for p in loose}))) if loose else ""))
    return out


RANK = dict(missing=0, offline=1, unconnected=2)


def _kit_number(pieces, pid, key, default=0):
    """Kit number for a placed piece; a variant's own value wins over its base piece's."""
    piece = pieces.get(pid, {})
    if key in piece:
        return piece[key]
    return pieces.get(piece.get("studio_variant_of"), {}).get(key, default)


def installed_profile(catalog_id, equipment, invalid=()):
    """Sum parallel units; the slowest required stage limits installed capacity.

    Missing rate data stays unknown; storage volume is not a production rate.
    """
    import math
    recipe = se.recipe_for(catalog_id) if catalog_id else None
    pieces = se.library()[1]
    invalid = set(invalid)
    live = [r for r in equipment if tuple(r[:3]) not in invalid]
    workers = sum(int(_kit_number(pieces, r[2], "workers_required")) for r in live)
    power = round(sum(float(_kit_number(pieces, r[2], "power_draw")) for r in live), 3)
    backup = {}
    for r in live:
        if unit := _kit_number(pieces, r[2], "backup", None):
            backup[unit["fuel"]] = round(backup.get(unit["fuel"], 0) + unit["mw"], 3)
    cost = sum(int(_kit_number(pieces, r[2], "install_cost")) for r in live)
    labour = sum(int(_kit_number(pieces, r[2], "install_labour")) for r in live)
    rates, unknown = [], False
    for stage in (recipe or {}).get("required", []):
        units = [pieces.get(r[2], {}) for r in live if r[2] in stage["pieces"]]
        if not units:
            rates.append(0.0)
            continue
        values = [_kit_number(pieces, r[2], "rated_capacity_per_tick", None)
                  for r in live if r[2] in stage["pieces"]]
        if any(not isinstance(v, (int, float)) or isinstance(v, bool)
               or not math.isfinite(v) or v < 0 for v in values):
            unknown = True
        else:
            rates.append(sum(values))
    capacity = 0.0 if 0.0 in rates else None if unknown or not rates else min(rates)
    return dict(installed_capacity_per_tick=capacity, equipment_workers=workers,
                equipment_power=power, equipment_cost=cost, equipment_labour=labour,
                equipment_backup=backup)


def bottlenecks(study) -> list[dict]:
    """Constraints ordered by severity; each carries plan cells (machine, port or access route)."""
    from .study_plan import entrance_review

    out = [dict(stage=s["stage"], kind=s["status"], reason=s["reason"],
                cells=[p["bay"] for p in s["ports"]] if s["status"] == "unconnected" else s["cells"],
                need=s["need"])
           for s in stages(study) if s["status"] in RANK]
    out.sort(key=lambda b: (b["need"] != "Required", RANK[b["kind"]], b["stage"]))
    for x, y in entrance_review(study)["blocked"]:
        out.append(dict(stage="access", kind="access", reason=f"Door span blocked at bay {x+1},{y+1}",
                        cells=[(x, y)], need="Required"))
    return out


def construction_quantities(study, equipment_labour=0):
    """Match construction::studio_estimate for the same floor columns."""
    heights = study.heights()
    foundations, floors = len(heights), sum(heights.values())
    edges = sum(max(0, h - heights.get((x + dx, y + dy), 0))
                for (x, y), h in heights.items()
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)))
    labour = foundations + floors + edges + int(equipment_labour)
    return dict(labour=labour, ticks=max(30, labour), concrete=(foundations + floors + 3) // 4,
                steel=(floors + edges + 7) // 8, fuel=(labour + 15) // 16, machinery=(labour + 31) // 32)


def projection(study, *, today: _dt.date | None = None) -> dict:
    """Dated projection. ``label`` always says projection; ``hidden`` names each missing input."""
    today = today or _dt.date.today()
    profile = resolved_profile(study, study.catalog_id, draft_shares(study)) if study.catalog_id else None
    rows = stages(study)
    found = bottlenecks(study)
    primary = found[0] if found and found[0]["need"] == "Required" else None
    limiting = [b for b in found if primary and b["need"] == "Required" and RANK.get(b["kind"]) == RANK.get(primary["kind"])]
    if not study.catalog_id:
        headline = "No role linked: nothing to project. Link a role in Role & Game Link."
    elif primary:
        headline = f"Primary constraint: {primary['stage'].replace('_', ' ')} ({primary['kind']})."
        if len(limiting) > 1:
            headline += f" {len(limiting) - 1} other stage(s) are equally limiting; fixing one leaves the others binding."
    else:
        headline = "Required stages present. Port types match." if rows else "No equipment stages defined for this role."
    from .study_role_link import catalog_row
    from .study_role import construction_cost
    role = catalog_row(study.catalog_id) or {}
    invalid = {(r["x"], r["y"], r["piece_id"]) for r in se.review(study)}
    installed = installed_profile(study.catalog_id, study.equipment, invalid)
    costs = []
    for key, title, unit in (("power_mw", "Power", "MW"), ("workers", "Staffing", "workers"),
                             ("buffer", "Output buffer", "units per output")):
        value = (profile or {}).get(key)
        costs.append(dict(key=key, label=title, unit=unit, value=value,
                          text=f"{value:g} {unit}" if value is not None else "not available"))
    if backup := installed["equipment_backup"]:
        total = sum(backup.values())
        mix = ", ".join(f"{fuel.lower()} {mw:g}" + (" by day" if fuel == "Solar" else "")
                        for fuel, mw in sorted(backup.items()))
        costs.append(dict(key="backup_mw", label="Backup power", unit="MW", value=total,
                          text=f"{total:g} MW without the grid ({mix})"))
    return dict(label=f"Projection · {today.isoformat()} · role + installed equipment, not a measured tick",
                date=today.isoformat(), kind="projection", headline=headline, stages=rows,
                bottlenecks=found, primary=primary, costs=costs, installed=installed,
                recipe=dict(inputs=list(role.get("consumes_resources") or []),
                            outputs=list(role.get("produces_resources") or [])),
                construction=(construction_cost(study, role, (installed["equipment_cost"], installed["equipment_labour"]))
                              if role else None),
                quantities=construction_quantities(study, installed["equipment_labour"]),
                measured_output=None, maintenance=role.get("maintenance"), damage=None,
                hidden=[dict(name=n, missing_input=m) for n, m in HIDDEN
                        if n != "Output per tick" or installed["installed_capacity_per_tick"] is None])


def bottleneck_cells(study, index: int) -> list[tuple[int, int]]:
    """Plan coordinates to highlight for bottleneck ``index`` (selection returns to Plan)."""
    found = bottlenecks(study)
    if not 0 <= index < len(found):
        raise IndexError("No such bottleneck")
    return [tuple(c) for c in found[index]["cells"]]


def format_value(value, unit: str) -> str:
    """Display rule shared with the UI: None is 'not available', never 0."""
    return "not available" if value is None else f"{value:g} {unit}"


PRODUCTS = ("Gasoline", "Diesel", "JetFuel", "Residue")
NOT_MEASURED = "not measured"


def _count(value):
    return value if isinstance(value, int) and not isinstance(value, bool) and value >= 0 else None


def site_record(sample, dump_tick=None):
    """Per-site record from one ``studio_operations.sites`` row, or None if stale/malformed.

    Same stale rule as game_test: the window (tick, ticks) must end at the dump tick.
    Missing fields stay None (never zero); ``refinery`` is None when the site has no refinery block.
    """
    if not isinstance(sample, dict):
        return None
    tick, ticks = _count(sample.get("tick")), _count(sample.get("ticks"))
    if tick is None or not ticks or not isinstance(sample.get("produced_by_tag"), dict):
        return None
    if dump_tick is not None and not 0 <= dump_tick - tick <= ticks:
        return None
    produced = sample["produced_by_tag"]
    measured = {p: (produced[p] / ticks if isinstance(produced.get(p), (int, float)) else None) for p in PRODUCTS}
    units = sorted(({"instance_id": str(u.get("instance_id")), "health_permille": u.get("health_permille"),
                     "state": u.get("state")} for u in sample.get("equipment") or [] if isinstance(u, dict)),
                   key=lambda u: u["instance_id"])
    ref = sample.get("refinery")
    refinery = None
    if isinstance(ref, dict):
        shares = ref.get("shares_permille") if isinstance(ref.get("shares_permille"), dict) else {}
        refinery = dict(feed=ref.get("feed"), capacity_permille=ref.get("capacity_permille"),
                        shares={p: shares.get(p) for p in PRODUCTS},
                        missing=list(ref.get("missing") or []), offline=list(ref.get("offline") or []))
    return dict(entity=sample.get("entity"), catalog_id=sample.get("catalog_id"), tick=tick, ticks=ticks,
                measured_per_tick=measured, equipment=units, refinery=refinery,
                unit_basis=sample.get("unit_basis") or "resource units per sim step")


def refinery_lines(record):
    """Display lines: per-product measured vs planned share, then per-unit state. Pure text."""
    ref = record.get("refinery")
    if ref is None:
        return [f"Refinery: {NOT_MEASURED}"]
    cap = ref["capacity_permille"]
    head = f"Refinery feed {ref['feed'] or NOT_MEASURED} · capacity " + (
        NOT_MEASURED if cap is None else f"{cap / 10:g}%")
    if cap == 0 or ref["missing"]:
        head += " · stopped"
        if ref["missing"]:
            head += " (missing: " + ", ".join(ref["missing"]) + ")"
    lines = [head]
    measured = record["measured_per_tick"]
    total = sum(v for v in measured.values() if v is not None)
    for p in PRODUCTS:
        plan, got = ref["shares"][p], measured[p]
        plan_t = NOT_MEASURED if plan is None else f"{plan / 10:g}%"
        if got is None:
            got_t = NOT_MEASURED
        else:
            share = f" ({got / total * 100:.1f}%)" if total > 0 else ""
            got_t = f"{got:g}/tick{share}"
        lines.append(f"{p}: measured {got_t} vs planned {plan_t}")
    for u in record["equipment"]:
        h = u["health_permille"]
        off = " · offline" if u["instance_id"] in ref["offline"] else ""
        lines.append(f"Unit {u['instance_id']}: {u['state'] or NOT_MEASURED} · health "
                     + (NOT_MEASURED if h is None else f"{h / 10:g}%") + off)
    return lines


def stage_lines(dump):
    """One line per scenario stage from ``operations_stages``: refinery capacity/offline + unit states."""
    sec = (dump or {}).get("operations_stages")
    if not isinstance(sec, dict) or not isinstance(sec.get("stages"), list):
        return [f"Operations stages: {NOT_MEASURED}"]
    out = []
    for st in sec["stages"]:
        parts = []
        for site in st.get("sites") or []:
            ref, eq = site.get("refinery"), site.get("equipment") or []
            bits = []
            if isinstance(ref, dict):
                cap = ref.get("capacity_permille")
                bits.append("capacity " + (NOT_MEASURED if cap is None else f"{cap / 10:g}%"))
                if ref.get("missing"):
                    bits.append("missing " + ",".join(ref["missing"]))
                if ref.get("offline"):
                    bits.append("offline " + ",".join(ref["offline"]))
            if eq:
                bits.append("units " + ",".join(f"{u.get('instance_id')}={u.get('state') or NOT_MEASURED}" for u in eq))
            parts.append(f"{site.get('catalog_id')}: " + " · ".join(bits))
        out.append(f"{st.get('stage')} @{st.get('tick')}: " + ("; ".join(parts) or NOT_MEASURED))
    return out
