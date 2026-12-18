"""Materials workspace model (B2.7–B2.10): wall picking, scoped facade styles, signs and export review.

Face keys stay ``(x, y, storey, side)`` in model coordinates (``study_wall_finish``). Resolution is
base → local override → reset: the building facade (``Study.facade``) and base surface apply unless a
local ``Study.wall_finishes`` row overrides that face; reset removes the override. Door faces keep their
structural opening: a scoped style never replaces a door.
"""
from __future__ import annotations

from dataclasses import replace

from .study_wall_finish import SCOPES, SIDES, WINDOWS, Finish, faces, local_openings, orphaned_walls, sample, targets

# Facade variants offered as wall-finish styles ("Inherited" = use the building facade).
FACADE_STYLES = {"Blank": "Blank wall", "Single": "Single window", "Paired": "Paired windows",
                 "Divided": "Divided window", "Ribbon": "Ribbon window", "Gabled": "Gabled opening",
                 "Infill": "Infill panel"}
FIXED_AZIMUTH = 245  # before/after compare under one sun
SIGN_BOX = (46, 2, 275, 25)  # sign_patch pasted at (46, 2), 229 × 23 px, in the 320 × 240 sample
SIGN_TEXT_PX = (55, 220)
GABLE_APEX_PX = 26        # study_wall_finish.sample draws the gable apex at y = 26     # text origin and right limit inside the sample
DAMAGE_STAGES = ("Intact", "Scarred", "Compromised", "Collapsed")
SIGN_VISIBLE = {"Intact": True, "Scarred": True, "Compromised": False, "Collapsed": False}


def face_label(key) -> str:
    x, y, z, side = key
    return f"bay {x + 1},{y + 1} · storey {z + 1} · {SIDES[side]}"


def wall_at(study, x: int, y: int, side: int, storey: int | None = None):
    """Pick a wall from a plan bay edge (or a draft hit) → face key, lowest exposed storey by default."""
    walls = faces(study)
    keys = sorted(k for k in walls if k[0] == x and k[1] == y and k[3] == side
                  and (storey is None or k[2] == storey))
    if not keys:
        raise ValueError(f"No exposed {SIDES[side]} wall at bay {x + 1},{y + 1}.")
    return keys[0]


def affected_faces(study, key, scope: str) -> list[dict]:
    """Every face an apply would touch, listed and flagged before applying."""
    walls = faces(study)
    own = {tuple(r[:4]) for r in study.wall_finishes}
    out = []
    for k in sorted(targets(walls, key, scope), key=lambda k: (k[2], k[3], k[1], k[0])):
        out.append(dict(key=k, label=face_label(k), door=bool(walls[k]), overridden=k in own,
                        skipped="door opening kept" if walls[k] else ""))
    return out


def resolve(study, key) -> dict:
    """Effective look of one face and where it comes from: base, override or orphan."""
    walls = faces(study)
    own = {tuple(r[:4]): r[4] for r in study.wall_finishes}
    if key not in walls:
        return dict(source="orphan" if key in own else "none", finish=own.get(key), window=None,
                    facade=study.facade, door=False)
    finish = own.get(key)
    window = finish.window if finish and finish.window != "Inherited" else f"Facade {study.facade}"
    return dict(source="override" if finish else "base", finish=finish or Finish(study.surface),
                window=window, facade=study.facade, door=bool(walls[key]))


def apply_scope(study, key, scope: str, finish: Finish):
    """Apply ``finish`` to the scope. Door faces keep the structural opening (style stays Inherited).

    Returns (study, affected rows). One call = one undo step in the lab.
    """
    if not isinstance(finish, Finish):
        raise ValueError("Choose a finish")
    rows = affected_faces(study, key, scope)
    layers = {tuple(r[:4]): r[4] for r in study.wall_finishes}
    for row in rows:
        layers[row["key"]] = replace(finish, window="Inherited") if row["door"] else finish
    out = replace(study, wall_finishes=tuple((*k, v) for k, v in sorted(layers.items())))
    return out, rows


def reset_scope(study, key, scope: str):
    """Reset returns the scope to the base facade and surface."""
    rows = affected_faces(study, key, scope)
    gone = {r["key"] for r in rows}
    return replace(study, wall_finishes=tuple(r for r in study.wall_finishes if tuple(r[:4]) not in gone)), rows


def reset_orphans(study):
    lost = set(orphaned_walls(study))
    return replace(study, wall_finishes=tuple(r for r in study.wall_finishes if tuple(r[:4]) not in lost))


def preserves_openings(study, key, finish: Finish) -> bool:
    """A door face always keeps its structural opening whatever style is chosen."""
    door = faces(study).get(key)
    return not door or local_openings(study, finish, door) == local_openings(study, None, door)


def sign_checks(study, key, finish: Finish) -> list[dict]:
    """Bounds, layering, readability, font, atlas and damage visibility for a sign overlay.

    ``severity`` is "error" (blocks Apply), "warn" or "info". Signs are anchored to the face key.
    """
    out = []
    if not (finish.sign or finish.pixels):
        return out
    from PIL import ImageFont

    font = ImageFont.load_default()
    width = font.getbbox(finish.sign)[2] if finish.sign else 0
    if SIGN_TEXT_PX[0] + width > SIGN_TEXT_PX[1]:
        out.append(dict(check="bounds", severity="error",
                        text=f"Sign text is {width} px wide; the panel holds {SIGN_TEXT_PX[1] - SIGN_TEXT_PX[0]} px."))
    else:
        out.append(dict(check="bounds", severity="info", text="Text and pixel grid fit the 229 × 23 px panel."))
    door = faces(study).get(key, False)
    spans, top, bottom = local_openings(study, finish, door)
    clash = [s for s in spans if 2 * top <= SIGN_BOX[3] and 2 * s[1] >= SIGN_BOX[0] and 2 * s[0] <= SIGN_BOX[2]]
    if finish.window == "Gabled" and spans and not door:
        clash = clash or ([spans[0]] if GABLE_APEX_PX <= SIGN_BOX[3] else [])
    out.append(dict(check="layering", severity="warn" if clash else "info",
                    text="Sign overlaps the opening below it; the sign draws on top." if clash
                    else "Sign sits above the openings (sign layer on top)."))
    if finish.sign and len(finish.sign.strip()) < len(finish.sign):
        out.append(dict(check="readability", severity="warn", text="Leading or trailing spaces shift the text."))
    out.append(dict(check="readability", severity="info", text="Amber on dark panel, fixed contrast."))
    out.append(dict(check="font", severity="warn",
                    text="Built-in Studio pixel font only; the game has no sign font or reader yet (Studio-only)."))
    out.append(dict(check="atlas", severity="warn",
                    text="No atlas reference: signs are not packed into a game atlas yet."))
    hidden = [s for s in DAMAGE_STAGES if not SIGN_VISIBLE[s]]
    out.append(dict(check="damage", severity="info",
                    text="Visible while " + ", ".join(s for s in DAMAGE_STAGES if SIGN_VISIBLE[s]).lower()
                    + "; hidden once the wall is " + " or ".join(hidden).lower() + "."))
    return out


def sign_visible(stage: str) -> bool:
    if stage not in SIGN_VISIBLE:
        raise ValueError(f"Unknown damage stage {stage}")
    return SIGN_VISIBLE[stage]


def before_after(study, key, finish: Finish, channel: str = "Lit"):
    """(before, after) samples of one face under the same fixed sun."""
    fixed = replace(study, azimuth=FIXED_AZIMUTH)
    walls = faces(study)
    if key not in walls:
        raise ValueError("Choose an exposed wall")
    current = resolve(study, key)["finish"]
    return sample(fixed, current, walls[key], channel), sample(fixed, finish, walls[key], channel)


def orphan_rows(study) -> list[dict]:
    return [dict(key=k, label=face_label(k)) for k in orphaned_walls(study)]


def export_review(study, base_catalog_id: str | None = None) -> dict:
    """Export gate for Review & export: enabled flag, reason, violations and Studio-only items."""
    from .study_export_extent import export_gate
    from .study_plan import catalog_rows

    gate = export_gate(study, base_catalog_id=base_catalog_id or (study.catalog_id or None),
                       known_rows=catalog_rows())
    return dict(enabled=gate["enabled"], reason=gate["reason"], violations=gate["limits"]["violations"],
                studio_only=gate["studio_only"], limits=gate["limits"]["limits"])


def prepare_compatible_copy(study):
    """(copy, stripped rows). The copy becomes a NEW draft; the original is untouched."""
    from .study_export_extent import compatible_copy

    return compatible_copy(study)
