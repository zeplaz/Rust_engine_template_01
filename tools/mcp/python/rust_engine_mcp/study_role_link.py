"""Role & Game Link model: compare the linked role with a candidate beside the same plan.

Read-only except ``apply_role`` / ``unlink``, which change only ``catalog_id`` (the plan, equipment,
finishes, tags, yard, lights and seed are preserved). A role template proposes a *new* draft through
``study_plan.catalog_building``; it never overwrites the open one.

Resolved profile values mirror ``src/construction/building_definitions.rs``:
``studio_power_consumption`` (base × (1 + utility share)), ``studio_workers_required`` and
``studio_output_buffer_cap`` (``OUTPUT_BUFFER_CAP`` × (1 + 2 × storage share)). The catalogue row
*inherits* the shares in its own ``studio_tags``; a draft promoted as a variant *recomputes* them from
the untagged base and the draft's painted tags.
"""
from __future__ import annotations

from dataclasses import replace
import json

from . import study_equipment as equipment
from .study_plan import catalog_rows, power_review, repo_root, tag_review

PROFILE_ROWS = (("power_mw", "Power", "MW"), ("workers", "Staffing", "workers"),
                ("buffer", "Output buffer", "units per output"))
TAG_KEYS = {"Utility room": "utility", "Workshop": "workshop", "Storage": "storage", "Reinforced": "reinforced"}
OUTPUT_BUFFER_CAP = 200.0
UNLINKED = "Unlinked art draft"


def catalog_row(catalog_id: str) -> dict | None:
    if not catalog_id or catalog_id.startswith('_') or any(c in catalog_id for c in '/\\:'):
        return None
    try:
        return json.loads((repo_root() / "assets/configs/buildings" / f"{catalog_id}.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None


def draft_shares(study) -> dict[str, float]:
    """Use-tag floor-area shares of the draft, keyed like ``studio_tags``."""
    out = {}
    for tag, row in tag_review(study).items():
        if tag in TAG_KEYS and row.get("share"):
            out[TAG_KEYS[tag]] = round(min(max(float(row["share"]), 0.0), 1.0), 3)
    return out


def catalog_shares(row: dict | None) -> dict[str, float]:
    tags = (row or {}).get("studio_tags") or {}
    return {k: round(min(max(float(v), 0.0), 1.0), 3) for k, v in tags.items()
            if isinstance(v, (int, float)) and v == v and v > 0}


def resolved_profile(study, catalog_id: str, shares: dict[str, float]) -> dict | None:
    """Power (MW), staffing and output buffer the game resolves for ``catalog_id`` with ``shares``.

    None when the role is unknown. ``power_mw`` is None when the base load cannot be read
    (never reported as zero for a missing value).
    """
    row = catalog_row(catalog_id)
    if row is None:
        return None
    base = power_review(replace(study, catalog_id=catalog_id))["load_mw"]
    productive = bool(row.get("is_productive"))
    power = None if base is None else round(base * (1 + shares.get("utility", 0.0)), 3)
    from .study_operations import installed_profile
    equipment_power = installed_profile(catalog_id, study.equipment)["equipment_power"]
    return dict(power_mw=power, equipment_power=equipment_power,
                workers=4 + int(8 * shares.get("workshop", 0.0) + .5) if productive else 0,
                buffer=round(OUTPUT_BUFFER_CAP * (1 + 2 * shares.get("storage", 0.0)), 1)
                if row.get("produces_resources") else None,
                productive=productive)


def _delta(a, b):
    if a is None or b is None:
        return None
    return round(b - a, 3)


def side(study, catalog_id: str) -> dict:
    """Everything one column of the comparison shows for ``catalog_id`` against this plan."""
    row = catalog_row(catalog_id)
    if not catalog_id:
        return dict(id="", name=UNLINKED, known=False, inputs=[], outputs=[], tiles=None,
                    inherited=None, recomputed=None, recipe=None, missing=[], present=[], optional=[],
                    construction_cost=None, fits=None, fit_detail="No role. The draft stays editable and saveable.")
    if row is None:
        return dict(id=catalog_id, name=catalog_id, known=False, inputs=[], outputs=[], tiles=None,
                    inherited=None, recomputed=None, recipe=None, missing=[], present=[], optional=[],
                    construction_cost=None, fits=False, fit_detail=f"{catalog_id} is not in the game catalogue.")
    linked = replace(study, catalog_id=catalog_id)
    kit = equipment.summary(linked)
    from .study_export_extent import study_limits
    from .study_role import construction_cost
    limits = study_limits(linked)
    tiles = limits["tiles"]
    fits = limits["ok"]
    return dict(id=catalog_id, name=str(row.get("asset_name") or catalog_id), known=True,
                inputs=list(row.get("consumes_resources") or []), outputs=list(row.get("produces_resources") or []),
                tiles=tiles, inherited=resolved_profile(study, catalog_id, catalog_shares(row)),
                recomputed=resolved_profile(study, catalog_id, draft_shares(study)),
                recipe=kit["recipe"], missing=kit["missing"], present=kit["present"], optional=kit["optional"],
                construction_cost=construction_cost(study, row),
                fits=fits, fit_detail=limits["reason"] or "Authored export extent is within game limits.")


def _fmt(value, unit):
    if value is None:
        return "unknown"
    return f"{value:g} {unit}"


def profile_rows(current: dict, candidate: dict) -> list[dict]:
    """Resolved values and deltas for the table beside the role picker.

    ``inherited`` = catalogue row with its own tag shares; ``recomputed`` = draft tags applied to the
    untagged base (what a promoted variant would get). Delta columns compare candidate to current
    (recomputed values) and, within the candidate, recomputed to inherited.
    """
    out = []
    for key, title, unit in PROFILE_ROWS:
        cur = (current.get("recomputed") or {}).get(key)
        inh = (candidate.get("inherited") or {}).get(key)
        rec = (candidate.get("recomputed") or {}).get(key)
        out.append(dict(key=key, label=title, unit=unit, current=cur, inherited=inh, recomputed=rec,
                        delta_role=_delta(cur, rec), delta_tags=_delta(inh, rec),
                        source="recomputed" if _delta(inh, rec) else "inherited",
                        text=f"{_fmt(cur, unit)} → {_fmt(rec, unit)}"))
    return out


def plan_facts(study) -> dict:
    """Plan-derived geometry the role is checked against (never a second editable footprint)."""
    from .design_study import yard_fills
    from .study_plan import entrance_review

    heights = study.heights()
    rows = equipment.export_rows(study, {f: p for p, f in equipment.STARTER_PIECES.items()})
    _, pieces = equipment.library()
    sockets: dict[str, int] = {}
    for r in rows:
        for port in pieces.get(r["piece_id"], {}).get("ports", []):
            sockets[port["kind"]] = sockets.get(port["kind"], 0) + 1
    outlets = equipment.export_outlets(study)
    access = entrance_review(study)
    storeys = sorted(set(heights.values()))
    return dict(lot_m=(study.width * 4, study.depth * 4),
                envelope_tiles=(-(-study.width // 4), -(-study.depth // 4)),
                occupied_m2=len(heights) * 16, floor_m2=sum(heights.values()) * 16,
                open_m2=(study.width * study.depth - len(heights)) * 16,
                yard_m2=len(yard_fills(study, heights)) * 16,
                heights_m=(storeys[0] * 3, storeys[-1] * 3), storeys=storeys,
                entrances=access["count"], street=len(access.get("street") or []),
                blocked_doors=[tuple(p) for p in access["blocked"]], access_known=access["available"],
                sockets=dict(sorted(sockets.items())), outlets=len(outlets))


def _piece_cells(study, x, y, pid, turn):
    piece = equipment.library()[1].get(pid)
    return equipment.cells(piece, x, y, turn) if piece else [(x, y)]


def discrepancies(study, catalog_id: str) -> list[dict]:
    """Each conflict with the plan cells it concerns (bay coordinates the plan canvas highlights).

    ``action`` is ("plan", None) to revise the plan or ("equipment", unit) to open the browser
    filtered to a missing requirement.
    """
    linked = replace(study, catalog_id=catalog_id)
    out = []
    for r in equipment.review(linked):
        out.append(dict(kind="placement", reason=f"{equipment.piece_label(r['piece_id'])}: {r['reason']}",
                        cells=_piece_cells(study, r["x"], r["y"], r["piece_id"], r["turn"]), action=("plan", None)))
    from .study_plan import entrance_review
    for x, y in entrance_review(linked)["blocked"]:
        out.append(dict(kind="access", reason=f"Door span blocked at bay {x+1},{y+1}", cells=[(x, y)],
                        action=("plan", None)))
    from .study_export_extent import study_limits
    for issue in study_limits(linked)["violations"]:
        if issue["blocks_export"]:
            out.append(dict(kind="export_limit", reason=issue["reason"], cells=issue["at"] if issue["frame"] == "lot bay" else [], action=("plan", None)))
    recipe = equipment.recipe_for(catalog_id) if catalog_id else None
    if recipe:
        # equipment.review already accounts for both pieces, their levels and variant overrides.
        for unit in side(study, catalog_id)["missing"]:
            out.append(dict(kind="missing", reason=f"Required stage missing: {unit}", cells=[],
                            action=("equipment", unit)))
    return out


def compare(study, candidate_id: str) -> dict:
    """Current vs candidate role beside the same plan. Never mutates ``study``."""
    current = side(study, study.catalog_id)
    candidate = side(study, candidate_id)
    stages_now, stages_then = set(current["missing"]), set(candidate["missing"])
    issues = discrepancies(study, candidate_id) if candidate_id else []
    compatibility = dict(
        plan=not any(d["kind"] in {"access", "export_limit"} for d in issues),
        equipment=not any(d["kind"] == "placement" for d in issues),
        production=not candidate["missing"] if candidate["recipe"] else None,
        missing_stages=list(candidate["missing"]))
    return dict(current=current, candidate=candidate, compatibility=compatibility, rows=profile_rows(current, candidate),
                plan=plan_facts(study), discrepancies=issues,
                missing_stages=candidate["missing"], newly_missing=sorted(stages_then - stages_now),
                resolved=sorted(stages_now - stages_then),
                footprint_conflict=candidate["fits"] is False,
                export=export_block_reason(replace(study, catalog_id=candidate_id)),
                notes=["Catalogue size and height fields are not inputs here: the plan supplies geometry.",
                       "Base row inherits its catalogue tag shares; a promoted variant recomputes from the draft tags."])


def apply_role(study, catalog_id: str):
    """Link ``catalog_id``. Only the link changes; every plan edit is preserved."""
    from .study_role import with_role

    linked = with_role(study, catalog_id)
    assert replace(linked, catalog_id=study.catalog_id) == study
    return linked


def unlink(study):
    return replace(study, catalog_id="")


def template_draft(catalog_id: str):
    """``(name, study, notes)`` for a NEW draft proposed from a role template (open draft untouched)."""
    from .study_plan import catalog_building

    return catalog_building(catalog_id)


def export_block_reason(study) -> str:
    """Why game export is blocked for this link, or "". Saving and Studio packages never block."""
    if not study.catalog_id:
        return "Unlinked art draft. Link a role to export it to the game; saving still works."
    row = catalog_row(study.catalog_id)
    if row is None:
        return f"{study.catalog_id} is not in the game catalogue. Choose another role."
    s = side(study, study.catalog_id)
    if not s["fits"]:
        return s["fit_detail"]
    return ""


def link_summary(study) -> str:
    """Compact line for the Plan Process group."""
    if not study.catalog_id:
        return f"Role · {UNLINKED}"
    s = side(study, study.catalog_id)
    parts = [f"Role · {s['name']}"]
    if s["fits"] is not None:
        parts.append("fits" if s["fits"] else "export limit conflict")
    if s["missing"]:
        parts.append(f"{len(s['missing'])} required stage{'s' if len(s['missing']) != 1 else ''} missing")
    elif s["recipe"]:
        parts.append("all required stages installed")
    return " · ".join(parts)
