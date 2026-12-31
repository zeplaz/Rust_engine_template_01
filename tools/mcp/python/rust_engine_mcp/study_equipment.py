"""PK-2 Studio process equipment: palette, placement, review, package export and preview quads.

Placed pieces live on ``Study.equipment`` as ``(x, y, piece_id, turn)``: the bay of the rotated
footprint's upper-left corner and clockwise quarter turns seen from above (+x right, +y toward
the street). Piece records come from the PK-1 kit library (``process_kits``); this module never
invents sizes. Package rows follow the adopted PK-0 contract.
"""
from __future__ import annotations

import json
import math
from collections import Counter
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path
from typing import Any

from . import process_kits
from .equipment_variants import CLEARANCE_OVERRIDE
from .paths import repo_root
from .study_geometry import SIDES, _box, _round_body, entrance_sides

BRUSH_PREFIX = "Equip:"
BAY_M, STOREY_M = 4.0, 3.0
FACING_TURN = ("North", "East", "South", "West")
ACRONYMS = {"cdu": "CDU", "vdu": "VDU", "fcc": "FCC", "hrsg": "HRSG", "gt": "GT", "ac": "AC", "1u": ""}
OUTLET_COLOURS = {
    "stack_smoke": [0.34, 0.35, 0.37, 1.0],
    "pipe_steam": [0.86, 0.9, 0.94, 1.0],
    "cooling_vapour": [0.9, 0.92, 0.95, 1.0],
    "vent_heat": [0.82, 0.68, 0.42, 1.0],
    "flare": [1.0, 0.55, 0.2, 1.0],
    "diesel_exhaust": [0.24, 0.24, 0.25, 1.0],
    "gas_exhaust": [0.82, 0.68, 0.42, 1.0],
}
# The five SEI-6P features keep their own brushes; the game draws them from prop_hint today.
STARTER_PIECES = {"prop_vent": "Vent", "stack_chimney_1u": "Smokestack", "prop_tank": "Tank",
                  "prop_transformer": "Transformer", "prop_ac": "AC"}


@lru_cache(maxsize=4)
def _library(stamp: tuple) -> tuple[dict[str, dict[str, Any]], dict[str, dict[str, Any]]]:
    kits = process_kits.load_kits()
    pieces = {p["piece_id"]: p for kit in kits.values() for p in kit["pieces"]}
    variants: dict[str, list[str]] = {}
    for pid, piece in pieces.items():
        if base := piece.get("studio_variant_of"):
            variants.setdefault(base, []).append(pid)
    for kit in kits.values():
        for recipe in kit["recipes"]:
            for unit in recipe["required"] + recipe["optional"]:
                unit["pieces"].extend(variant for pid in list(unit["pieces"]) for variant in variants.get(pid, []))
            rules = recipe.get("keep_out", [])
            rules.extend(dict(rule, piece_id=variant) for rule in list(rules)
                         for variant in variants.get(rule["piece_id"], []))
    return kits, pieces


def library() -> tuple[dict[str, dict[str, Any]], dict[str, dict[str, Any]]]:
    """(kits by family, pieces by id); reloads when a kit file changes."""
    files = process_kits.kit_files()
    return _library(tuple((p.name, p.stat().st_mtime_ns) for p in files))


def piece_label(piece_id: str) -> str:
    words = [ACRONYMS.get(w, w) for w in piece_id.split("_") if w != "prop"]
    text = " ".join(w for w in words if w)
    return text[:1].upper() + text[1:]


def _recipe_target(catalog_id: str) -> str:
    if not catalog_id or Path(catalog_id).name != catalog_id:
        return catalog_id
    from .study_role_link import catalog_row
    row = catalog_row(catalog_id) or {}
    return row.get("equipment_recipe_id") or catalog_id


def family_for(catalog_id: str) -> str | None:
    kits, _ = library()
    catalog_id = _recipe_target(catalog_id)
    for fam, kit in kits.items():
        for recipe in kit["recipes"]:
            if recipe["target"] == {"Catalog": catalog_id}:
                return fam
    return None


def recipe_for(catalog_id: str, family: str | None = None) -> dict[str, Any] | None:
    kits, _ = library()
    catalog_id = _recipe_target(catalog_id)
    for kit in kits.values():
        for recipe in kit["recipes"]:
            if recipe["target"] == {"Catalog": catalog_id}:
                return recipe
    if family:
        recipes = kits.get(family, {}).get("recipes", [])
        return recipes[0] if len(recipes) == 1 else None
    return None


def families() -> list[str]:
    kits, _ = library()
    return [f for f in kits if f != "common"]


def palette(catalog_id: str = "", family: str | None = None) -> list[tuple[str, list[str]]]:
    """Groups of piece ids for the picker: required units, optional units, then the rest of the family.

    ``family`` overrides the catalog row's family (a design with no catalog row picks one).
    The five starter features are left out: they keep their own brushes.
    """
    _, pieces = library()
    fam = family or family_for(catalog_id)
    if fam is None:
        return []
    recipe = recipe_for(catalog_id, fam)
    groups: list[tuple[str, list[str]]] = []
    seen: set[str] = set()
    if recipe:
        for title, units in (("Required", recipe["required"]), ("Optional", recipe["optional"])):
            ids = [p for u in units for p in u["pieces"] if p not in seen and p not in STARTER_PIECES]
            seen.update(ids)
            if ids:
                groups.append((title, ids))
    rest = [pid for pid, p in pieces.items() if fam in p["families"] and pid not in seen and pid not in STARTER_PIECES]
    if rest:
        groups.append(("More pieces" if groups else "Pieces", rest))
    return groups


def footprint(piece: dict[str, Any], turn: int) -> tuple[int, int]:
    w, d = piece["footprint_bays"]
    return (d, w) if turn % 2 else (w, d)


def cells(piece: dict[str, Any], x: int, y: int, turn: int) -> list[tuple[int, int]]:
    w, d = footprint(piece, turn)
    return [(x + i, y + j) for j in range(d) for i in range(w)]


def rotate_point(piece: dict[str, Any], lx: float, ly: float, turn: int) -> tuple[float, float]:
    """Kit-local metres -> rotated local metres inside the rotated footprint (clockwise turns)."""
    w, d = (v * BAY_M for v in piece["footprint_bays"])
    for _ in range(turn % 4):
        lx, ly = d - ly, lx
        w, d = d, w
    return lx, ly


def rotate_facing(facing: str, turn: int) -> str:
    if facing == "Up":
        return facing
    return FACING_TURN[(FACING_TURN.index(facing) + turn) % 4]


def connector_endpoints(equipment_rows, pieces):
    """Return (pin, port spec, rotated bay anchor) for placed equipment rows."""
    endpoints = []
    for iid, x, y, pid, turn in equipment_rows:
        piece = pieces.get(pid)
        if piece is None:
            continue
        for port in piece.get("ports", ()):
            lx, ly = rotate_point(piece, *port["local_m"][:2], turn)
            endpoints.append(((iid, pid, port["id"]), port, (x + lx / BAY_M, y + ly / BAY_M)))
    return endpoints


def _others(study, pieces, skip_index: int | None = None):
    taken: dict[tuple[int, int], str] = {}
    for i, (x, y, pid, turn) in enumerate(study.equipment):
        if i == skip_index or pid not in pieces:
            continue
        for c in cells(pieces[pid], x, y, turn):
            taken[c] = pid
    return taken


def clearance_rule(piece: dict, recipe: dict | None) -> tuple[int, str]:
    """Resolve per-variant override, recipe clearance, then kit default."""
    if CLEARANCE_OVERRIDE in piece:
        return piece[CLEARANCE_OVERRIDE], "variant override"
    pid = piece.get("studio_variant_of", piece["piece_id"])
    for rule in (recipe or {}).get("keep_out", []):
        if rule["piece_id"] == pid:
            return rule["radius_bays"], "linked recipe"
    return piece.get("studio_clearance_bays", 0), "kit default"


def clearance_bays(study, piece: dict) -> int:
    recipe = recipe_for(study.catalog_id) if study.catalog_id else None
    return clearance_rule(piece, recipe)[0]


def clearance_cells(covered, radius: int) -> set[tuple[int, int]]:
    """Square bay clearance around a footprint, excluding the footprint itself."""
    occupied = set(covered)
    if radius <= 0:
        return set()
    return {(x + dx, y + dy) for x, y in occupied
            for dx in range(-radius, radius + 1)
            for dy in range(-radius, radius + 1)} - occupied


def door_approaches(study, heights=None) -> set[tuple[int, int]]:
    """The open bay in front of every entrance. Equipment never stands there."""
    from dataclasses import asdict

    heights = heights or study.heights()
    return {(x + SIDES[face][0], y + SIDES[face][1]) for (x, y), face in entrance_sides(heights, asdict(study)).items()}


@dataclass(frozen=True)
class PlacementLayout:
    pieces: dict
    heights: dict
    features: set
    approaches: set

    @classmethod
    def from_study(cls, study):
        _, pieces = library()
        heights = study.heights()
        features = {(x, y) for x, y, _ in study.features}
        return cls(pieces, heights, features, door_approaches(study, heights))


def placement_problem(study, x: int, y: int, piece_id: str, turn: int, skip_index: int | None = None,
                      *, layout: PlacementLayout | None = None) -> str | None:
    """Why this piece cannot stand here, in plain words, or None when it can."""
    layout = layout or PlacementLayout.from_study(study)
    piece = layout.pieces.get(piece_id)
    if piece is None:
        return f"{piece_id} is not in the kit library."
    covered = cells(piece, x, y, turn)
    w, d = footprint(piece, turn)
    name = piece_label(piece_id)
    if any(not (0 <= cx < study.width and 0 <= cy < study.depth) for cx, cy in covered):
        return f"{name} needs {w} × {d} bays from here and runs off the plot."
    taken = _others(study, layout.pieces, skip_index)
    clash = next((taken[c] for c in covered if c in taken), None)
    if clash:
        return f"{name} overlaps {piece_label(clash)}."
    built = [layout.heights.get(c, 0) for c in covered]
    mount = piece["mount"]
    on_roof = all(built)
    on_ground = not any(built)
    if mount == "Ground" and not on_ground:
        return f"{name} stands on open ground. Pick open bays or remove floors first."
    if mount == "Roof" and not on_roof:
        return f"{name} goes on a roof. Every bay under it needs floors."
    if mount == "Either" and not (on_roof or on_ground):
        return f"{name} cannot straddle a roof edge. Put it all on the roof or all on the ground."
    if on_roof and len(set(built)) > 1:
        return f"{name} needs a flat roof: every bay under it at the same height."
    if on_roof and any(c in layout.features for c in covered):
        return f"{name} overlaps painted equipment on the roof."
    if on_ground and any(c in layout.approaches for c in covered):
        return f"{name} would block a door. Keep the bay in front of each entrance clear."
    # Clearances apply at the mounting level. Bays beyond the plot remain open
    # and are not treated as occupied.
    halo = clearance_cells(covered, clearance_bays(study, piece))
    level = max(built) if on_roof else 0
    if on_ground and any(layout.heights.get(c, 0) for c in halo):
        return f"{name} needs clear ground around its footprint."
    if on_roof and any(layout.heights.get(c, 0) == level and c in layout.features for c in halo):
        return f"{name} needs clear space around it on the roof."
    for i, (ox, oy, other_id, ot) in enumerate(study.equipment):
        if i == skip_index or other_id not in layout.pieces:
            continue
        other = layout.pieces[other_id]
        other_cells = cells(other, ox, oy, ot)
        other_level = max((layout.heights.get(c, 0) for c in other_cells), default=0)
        if other_level != level:
            continue
        if set(covered).intersection(clearance_cells(other_cells, clearance_bays(study, other))):
            return f"{name} violates clearance for {piece_label(other_id)}."
        if halo.intersection(other_cells):
            return f"{piece_label(other_id)} occupies the clearance around {name}."
    return None


def place(study, x: int, y: int, piece_id: str, turn: int = 0, remove: bool = False, finish: str | None = None):
    """Add a piece with its corner at (x, y), or remove the piece covering (x, y).

    ``finish`` is a material profile that replaces the kit's body material (None = kit default).
    """
    from dataclasses import replace

    from .study_instances import reconcile

    _, pieces = library()
    study = reconcile(study)
    if remove:
        keep = tuple(row for row in study.equipment
                     if row[2] not in pieces or (x, y) not in cells(pieces[row[2]], row[0], row[1], row[3]))
        kept = {(r[0], r[1], r[2]) for r in keep}
        return reconcile(replace(study, equipment=keep, finishes=tuple(f for f in study.finishes if f[:3] in kept)))
    problem = placement_problem(study, x, y, piece_id, turn % 4)
    if problem:
        raise ValueError(problem)
    if finish is not None and finish not in finish_choices():
        raise ValueError(f"{finish} is not an equipment finish.")
    study = replace(study, equipment=tuple(sorted((*study.equipment, (x, y, piece_id, turn % 4)))))
    return set_finish(study, x, y, piece_id, finish)


def finish_for(study, x: int, y: int, piece_id: str) -> str | None:
    """The finish override on a placed piece, or None for the kit default."""
    return next((f[3] for f in study.finishes if f[:3] == (x, y, piece_id)), None)


def set_finish(study, x: int, y: int, piece_id: str, finish: str | None):
    """Set or clear (None) the finish override of the piece placed at (x, y).

    The override is keyed by the piece's stable instance id (C3); ``finishes`` is rebuilt as the
    coordinate-keyed export mirror.
    """
    from dataclasses import replace
    from .study_instances import instances, reconcile

    if finish is not None and finish not in finish_choices():
        raise ValueError(f"{finish} is not an equipment finish.")
    iid = next((i for i, row in instances(study) if tuple(row[:3]) == (x, y, piece_id)), None)
    if iid is not None:
        return reconcile(study, finishes={iid: finish})
    rows = tuple(f for f in study.finishes if f[:3] != (x, y, piece_id))
    if finish is not None:
        rows = tuple(sorted((*rows, (x, y, piece_id, finish))))
    return replace(study, finishes=rows)


def finish_choices() -> list[str]:
    """Textured material profiles a piece may wear: equipment finishes first, then the rest."""
    from .material_textures import EQUIPMENT_FINISHES

    known = process_kits.finishes()
    return [m for m in EQUIPMENT_FINISHES if m in known] + sorted(known - set(EQUIPMENT_FINISHES))


def finish_label(material: str | None) -> str:
    """A finish's short name, or its library name when several materials share the short one."""
    if not material:
        return "Kit default"
    path = repo_root() / "assets/materials/profiles/material_profiles_v1.json"
    stamp = path.stat().st_mtime_ns if path.is_file() else 0
    return _shared_names(path, stamp).get(material) or _short_name(material)


def _short_name(material: str) -> str:
    return " ".join(w for w in material.split("_") if not w.isdigit()).capitalize()


@lru_cache(maxsize=1)
def _shared_names(path: Path, _stamp: int) -> dict[str, str]:
    """Library names of the materials whose short names would read the same in a list."""
    try:
        rows = json.loads(path.read_text(encoding="utf-8"))["profiles"]
    except (OSError, ValueError, KeyError):
        return {}
    short = Counter(map(_short_name, rows))
    named = {pid: str(row.get("label") or pid) for pid, row in rows.items() if short[_short_name(pid)] > 1}
    taken = Counter(named.values())
    return {pid: f"{name} ({pid})" if taken[name] > 1 else name for pid, name in named.items()}


def finish_rgb(material: str | None) -> tuple[int, int, int]:
    """Mean albedo colour of a finish, for plan blocks and the shaded preview."""
    if not material:
        return (150, 156, 160)
    path = repo_root() / "assets/materials/textures" / material / "albedo.png"
    try:
        return _mean_rgb(path, path.stat().st_mtime_ns)
    except OSError:
        return (150, 156, 160)


@lru_cache(maxsize=256)
def _mean_rgb(path: Path, _stamp: int) -> tuple[int, int, int]:
    from PIL import Image

    try:
        with Image.open(path) as im:
            return tuple(im.convert("RGB").resize((1, 1), Image.BOX).getpixel((0, 0)))
    except OSError:
        return (150, 156, 160)


def move(study, index: int, x: int, y: int):
    """Move placed piece ``index`` so its corner sits at (x, y); same turn, same rules as placing."""
    old = study.equipment[index]
    return revise(study, index, x, y, old[2], old[3], finish_for(study, *old[:3]))


def revise(study, index: int, x: int, y: int, pid: str, turn: int, finish: str | None):
    """Apply a placed-model edit as a single undo step, retaining other finish keys."""
    from dataclasses import replace
    from .study_instances import id_at, reconcile, with_row

    study = reconcile(study)
    old = study.equipment[index]
    iid = id_at(study, index)
    if pid != old[2]:
        pieces = library()[1]
        if pid in STARTER_PIECES or not set(pieces[old[2]]["families"]).intersection(
                pieces.get(pid, {}).get("families", ())):
            raise ValueError("Choose a replacement from the same equipment family.")
    problem = placement_problem(study, x, y, pid, turn % 4, skip_index=index)
    if problem:
        raise ValueError(problem)
    rows = list(study.equipment)
    rows[index] = (x, y, pid, turn % 4)
    if finish is not None and finish not in finish_choices():
        raise ValueError(f"{finish} is not an equipment finish.")
    # The instance keeps its id across move, turn, swap and the re-sort (C3).
    moved = with_row(replace(study, equipment=tuple(sorted(rows))), iid, rows[index])
    result = reconcile(moved, finishes={iid: finish})
    _no_new_problems(study, result)
    return result


def _no_new_problems(before, after):
    """Validate the whole candidate: an edit must not break any other placed piece."""
    old = {(r["x"], r["y"], r["piece_id"]) for r in review(before)}
    new = [r for r in review(after) if (r["x"], r["y"], r["piece_id"]) not in old]
    if new:
        r = new[0]
        raise ValueError(f"{piece_label(r['piece_id'])} at bay {r['x']+1},{r['y']+1}: {r['reason']}")


def remove(study, index: int):
    """Remove exactly placed piece ``index`` and its finish override."""
    from dataclasses import replace
    from .study_instances import id_at, reconcile, without

    study = reconcile(study)
    iid = id_at(study, index)
    rows = study.equipment[:index] + study.equipment[index + 1:]
    return reconcile(without(replace(study, equipment=rows), iid))


def index_of(study, row) -> int | None:
    """Reselect a piece after an edit re-sorted the equipment rows."""
    return study.equipment.index(tuple(row)) if tuple(row) in study.equipment else None


def piece_at(study, x: int, y: int) -> tuple[int, tuple] | None:
    _, pieces = library()
    for i, row in enumerate(study.equipment):
        if row[2] in pieces and (x, y) in cells(pieces[row[2]], row[0], row[1], row[3]):
            return i, row
    return None


def review(study) -> list[dict[str, Any]]:
    """Placed pieces that no longer fit (floors changed, door moved, kit edited), with the reason."""
    out = []
    if not study.equipment:
        return out
    layout = PlacementLayout.from_study(study)
    for i, (x, y, pid, turn) in enumerate(study.equipment):
        problem = placement_problem(study, x, y, pid, turn, skip_index=i, layout=layout)
        if problem:
            out.append(dict(x=x, y=y, piece_id=pid, turn=turn, reason=problem))
    return out


def _base_m(study, piece, x, y, turn, heights) -> float:
    built = [heights.get(c, 0) for c in cells(piece, x, y, turn)]
    return STOREY_M * max(built) if all(built) else 0.0


def export_rows(study, prop_modules: dict[str, str], *, problems=None) -> list[dict[str, Any]]:
    """Package ``equipment`` rows (PK-0): placed pieces that fit, plus the five painted features.

    Painted features also keep ``prop_hint`` on their cell so the game draws them before PK-5.
    """
    from .study_instances import ensure_export_ids, instances, reconcile

    study = reconcile(study)
    heights = study.heights()
    bad = {(r["x"], r["y"], r["piece_id"]) for r in (review(study) if problems is None else problems)}
    finishes = dict(study.instance_finishes)
    placed = instances(study)
    used_ids = {iid for iid, _ in placed}
    rows = [dict(instance_id=iid, piece_id=pid, x=x, y=y, turn=turn, variant=None, material=finishes.get(iid))
            for iid, (x, y, pid, turn) in placed if (x, y, pid) not in bad]
    for x, y, kind in study.features:
        if kind in prop_modules and (x, y) in heights:
            base_id = iid = f"paint_{x:02d}_{y:02d}"
            suffix = 1
            while iid in used_ids:
                iid = f"{base_id}_{suffix}"
                suffix += 1
            used_ids.add(iid)
            rows.append(dict(instance_id=iid, piece_id=prop_modules[kind], x=x, y=y, turn=0,
                             variant=None, material=None))
    ensure_export_ids(rows)
    return sorted(rows, key=lambda r: (r["y"], r["x"], r["piece_id"]))


def export_outlets(study, *, problems=None) -> list[dict[str, Any]]:
    """Kit outlets of placed pieces in package local metres (X, Y up, Z), rotated once."""
    _, pieces = library()
    heights = study.heights()
    bad = {(r["x"], r["y"], r["piece_id"]) for r in (review(study) if problems is None else problems)}
    out = []
    for x, y, pid, turn in sorted(study.equipment):
        if (x, y, pid) in bad or pid not in pieces:
            continue
        piece = pieces[pid]
        base = _base_m(study, piece, x, y, turn, heights)
        for o in piece.get("outlets", []):
            lx, ly = rotate_point(piece, o["local_m"][0], o["local_m"][1], turn)
            out.append(dict(outlet_id=f"{pid}_{x:02d}_{y:02d}_{o['outlet_id']}", kind=o["kind"],
                            local_m=[round(BAY_M * x + lx, 3), round(base + o["local_m"][2], 3), round(BAY_M * y + ly, 3)],
                            particles_per_s=o["particles_per_s"], color_srgba=OUTLET_COLOURS[o["kind"]]))
    return out


def summary(study, *, rows=None) -> dict[str, Any]:
    """Required and optional units present for the design's catalog row."""
    recipe = recipe_for(study.catalog_id) if study.catalog_id else None
    if recipe is None:
        return dict(recipe=None, missing=[], present=[], optional=[])
    if rows is None:
        rows = export_rows(study, {feature: piece for piece, feature in STARTER_PIECES.items()})
    placed = {row["piece_id"] for row in rows}
    missing = [u["name"] for u in recipe["required"] if not placed & set(u["pieces"])]
    present = [u["name"] for u in recipe["required"] if placed & set(u["pieces"])]
    optional = [u["name"] for u in recipe["optional"] if placed & set(u["pieces"])]
    return dict(recipe=recipe["target"], missing=missing, present=present, optional=optional)


# ------------------------------------------------------------------ preview geometry

# How a kit light burns once it is placed: (type, colour, behaviour, when, size).
PIECE_LIGHTS = {
    "Flood": ("Roof lamp", "#ffe2ae", "Steady", "Powered", "Normal"),
    "Window": ("Roof lamp", "#ffc878", "Steady", "Powered", "Marker"),
    "Beacon": ("Beacon", "#ff3a24", "Pulse", "Powered", "Marker"),
    "Warning": ("Beacon", "#ff2919", "Blink", "Warning", "Marker"),
}


def light_rows(study) -> list[tuple[tuple, tuple[float, float], float]]:
    """(authored light row, plot position in metres, height in metres) for each lamp on a placed piece."""
    from .study_preview import HZ_SCALE, SIZE_SLOT, WARNING_BLINK_PERIOD_S, default_light, tune_light

    if not study.equipment:
        return []
    _, pieces = library()
    heights = study.heights()
    bad = {(r["x"], r["y"], r["piece_id"]) for r in review(study)}
    out = []
    for x, y, pid, turn in study.equipment:
        piece = pieces.get(pid)
        if piece is None or (x, y, pid) in bad or not piece.get("lights"):
            continue
        base = _base_m(study, piece, x, y, turn, heights)
        for lamp in piece["lights"]:
            kind, colour, behaviour, when, size = PIECE_LIGHTS[lamp["kind"]]
            lx, ly, lz = lamp["local_m"]
            rx, ry = rotate_point(piece, lx, ly, turn)
            chz = 50 if behaviour == "Pulse" else round(HZ_SCALE / WARNING_BLINK_PERIOD_S)
            row = list(default_light(x, y, kind))
            row[3:6], row[7] = (colour, behaviour, chz), when
            out.append((tune_light(row, SIZE_SLOT, size), (BAY_M * x + rx, BAY_M * y + ry), base + lz))
    return out


def _cylinder(mat, cx, cy, z, r, h, taper=1.0):
    yield from _round_body(mat, cx, cy, z, r, h, taper)


def _drum(mat, cx, cy, z, d, length, along_x):
    r = d / 2.0
    ring = [(math.cos(i * math.pi / 6) * r, math.sin(i * math.pi / 6) * r) for i in range(12)]
    half = length / 2.0
    def at(u, a, b):
        return (cx + u, cy + a, z + r + b) if along_x else (cx + a, cy + u, z + r + b)
    for i in range(12):
        (a0, b0), (a1, b1) = ring[i - 1], ring[i]
        yield mat, [at(-half, a0, b0), at(-half, a1, b1), at(half, a1, b1), at(half, a0, b0)]
    for end in (-half, half):
        for i in range(0, 12, 2):
            yield mat, [at(end, 0, 0), at(end, *ring[i - 1]), at(end, *ring[i]), at(end, *ring[(i + 1) % 12])]


def _lattice(cx, cy, z, w, d, h):
    t = 0.3
    for px, py in ((cx - w / 2, cy - d / 2), (cx + w / 2 - t, cy - d / 2), (cx - w / 2, cy + d / 2 - t), (cx + w / 2 - t, cy + d / 2 - t)):
        yield from _box(1, px, py, z, t, t, h)
    level = 0.0
    while level <= h:
        top = min(level, h - t)
        yield from _box(2, cx - w / 2, cy - d / 2, z + top, w, t, t)
        yield from _box(2, cx - w / 2, cy + d / 2 - t, z + top, w, t, t)
        yield from _box(2, cx - w / 2, cy - d / 2, z + top, t, d, t)
        yield from _box(2, cx + w / 2 - t, cy - d / 2, z + top, t, d, t)
        level += 6.0


def _shape_quads(shape, cx, cy, z, turn):
    """Quads for one primitive centred at (cx, cy) in Blender X/Y, base at z."""
    name, body = next(iter(shape.items()))
    odd = turn % 2 == 1
    if name in ("Column", "Stack"):
        r = body["d"] / 2.0
        yield from _cylinder(1, cx, cy, z, r, body["h"], 0.92 if name == "Stack" else 1.0)
        n = int(body.get("platforms", 0))
        for k in range(1, n + 1):
            yield from _cylinder(2, cx, cy, z + body["h"] * k / (n + 1), r * 1.3, 0.2)
    elif name == "Cone":
        top = body.get("top_d", 0.0) or body["d"] * 0.05
        yield from _cylinder(1, cx, cy, z, body["d"] / 2.0, body["h"], top / body["d"])
    elif name == "Dome":
        r, h = body["d"] / 2.0, body["h"]
        for k in range(3):
            lo, hi = math.cos(math.pi / 2 * k / 3), math.cos(math.pi / 2 * (k + 1) / 3)
            yield from _cylinder(1, cx, cy, z + h * k / 3, r * lo, h / 3, max(hi, 0.05) / lo)
    elif name == "Sphere":
        r, legs = body["d"] / 2.0, body.get("legs_m", 0.0)
        for k in range(-3, 3):
            a, b = math.pi / 2 * k / 3, math.pi / 2 * (k + 1) / 3
            lo, hi = max(math.cos(a), 0.05), max(math.cos(b), 0.05)
            yield from _cylinder(1, cx, cy, z + legs + r + r * math.sin(a), r * lo, r * (math.sin(b) - math.sin(a)), hi / lo)
        if legs:
            for dx, dy in ((-1, -1), (1, -1), (-1, 1), (1, 1)):
                yield from _box(2, cx + dx * r * 0.6 - 0.15, cy + dy * r * 0.6 - 0.15, z, 0.3, 0.3, legs + r)
    elif name == "Drum":
        along_x = (body.get("axis", "X") == "X") != odd
        yield from _drum(1, cx, cy, z + body.get("lift_m", 0.0), body["d"], body["l"], along_x)
        if body.get("lift_m", 0.0) > 0:
            for u in (-0.3, 0.3):
                ox, oy = (u * body["l"], 0.0) if along_x else (0.0, u * body["l"])
                yield from _box(2, cx + ox - 0.3, cy + oy - 0.3, z, 0.6, 0.6, body["lift_m"] + body["d"] / 2)
    elif name in ("Box", "Lattice"):
        w, d = (body["d"], body["w"]) if odd else (body["w"], body["d"])
        if name == "Box":
            yield from _box(1, cx - w / 2, cy - d / 2, z, w, d, body["h"])
        else:
            yield from _lattice(cx, cy, z, w, d, body["h"])


LOOK_VOXEL_M = 0.5


def mark_radius(mark):
    return float(mark["radius_m"]) * (0.35 + 0.65 * min(int(mark["strength"]), 1000) / 1000.0)


def mark_covers(marks, x_m, y_m, scale=1.0):
    for mark in marks:
        dx, dy = x_m - mark["x_m"], y_m - mark["y_m"]
        if dx * dx + dy * dy <= (mark_radius(mark) * scale) ** 2:
            return True
    return False


def voxel_removed(damage, marks, x_m, y_m, rim):
    """Same carving rule as studio_facade.rs: the damage class chooses how the mark breaks."""
    if damage == "OpenFrame":
        return mark_covers(marks, x_m, y_m, 1.2)
    if damage == "Building":
        return rim and mark_covers(marks, x_m, y_m, 1.0)
    return mark_covers(marks, x_m, y_m, 1.0)


def look_marks(look, piece_id, footprint_m):
    marks = list(look.get("marks") or [])
    health = int(look.get("health", 1000))
    isolated = bool(look.get("isolated"))
    if marks or health >= 700 or (isolated and health > 0):
        return marks
    seed = health + 1
    for byte in piece_id.encode():
        seed = (seed * 16777619) ^ byte
    x = 0.4 if seed & 1 == 0 else max(footprint_m[0] - 0.4, 0.4)
    y = 0.4 if seed & 2 == 0 else max(footprint_m[1] - 0.4, 0.4)
    return [{"x_m": x, "y_m": y, "radius_m": 0.7, "strength": 400}]


def piece_needs_carve(look):
    if not look:
        return False
    health = int(look.get("health", 1000))
    if look.get("isolated") and health > 0 and not look.get("marks") and health >= 700:
        return False
    return bool(look.get("marks")) or health < 700


def unrotate_point(piece, rx, ry, turn):
    """Rotated local metres back to the unrotated piece frame."""
    rw, rd = (v * BAY_M for v in footprint(piece, turn))
    for _ in range(turn % 4):
        rx, ry = ry, rw - rx
        rw, rd = rd, rw
    return rx, ry


def looks_from_craters(study, pieces, craters):
    """Display looks for placed pieces under preview craters. Marks stay on the unrotated piece."""
    out = {}
    for x, y, pid, turn in study.equipment:
        piece = pieces.get(pid)
        if piece is None:
            continue
        w, d = piece["footprint_bays"]
        marks = []
        lost = 0
        for cx, cy, radius in craters:
            px, py = unrotate_point(piece, cx - x * BAY_M, cy - y * BAY_M, turn)
            if -radius <= px <= w * BAY_M + radius and -radius <= py <= d * BAY_M + radius:
                mx = min(max(px, 0.0), w * BAY_M)
                my = min(max(py, 0.0), d * BAY_M)
                dist = ((px - mx) ** 2 + (py - my) ** 2) ** 0.5
                strength = int(max(0, min(1000, round(1000 * (1.0 - dist / max(radius, 0.5))))))
                if strength:
                    marks.append({"x_m": mx, "y_m": my, "radius_m": float(radius), "strength": strength})
                    lost = max(lost, strength)
        if marks:
            out[(x, y, pid)] = {"health": max(0, 1000 - lost), "isolated": False, "marks": marks}
    return out


def _look_boxes(shape, cx, cy, z, turn):
    """Kit boxes in unrotated local metres, matching equipment_kits::shape_boxes at turn 0."""
    name, body = next(iter(shape.items()))
    if name in ("Column", "Stack"):
        r = body["d"] / 2.0
        h = body["h"]
        yield (cx - r, cy - r * 0.76, cx + r, cy + r * 0.76, z, z + h)
        yield (cx - r * 0.76, cy - r, cx + r * 0.76, cy + r, z, z + h)
    elif name == "Box":
        w, d = (body["d"], body["w"]) if turn % 2 else (body["w"], body["d"])
        # Boxes are listed in the unrotated piece frame; the caller rotates the voxel.
        yield (cx - body["w"] / 2, cy - body["d"] / 2, cx + body["w"] / 2, cy + body["d"] / 2, z, z + body["h"])
        del w, d
    elif name == "Lattice":
        yield (cx - body["w"] / 2, cy - body["d"] / 2, cx + body["w"] / 2, cy + body["d"] / 2, z, z + body["h"])
    else:
        r = float(body.get("d", body.get("w", 1.0))) / 2.0
        h = float(body.get("h", body.get("l", 1.0)))
        yield (cx - r, cy - r, cx + r, cy + r, z, z + h)


def carved_piece_quads(piece, x, y, turn, base_m, look):
    """Voxels left after the published marks, in the same Blender frame as ``piece_quads``."""
    foot = piece["footprint_bays"]
    marks = look_marks(look, piece["piece_id"], (foot[0] * BAY_M, foot[1] * BAY_M))
    damage = piece.get("damage", "Tank")
    boxes = []
    for part in piece["primitive"]["Group"]:
        lx, ly, lz = part["offset_m"]
        boxes.extend(_look_boxes(part["shape"], lx, ly, lz, 0))
    for x0, y0, x1, y1, z0, z1 in boxes:
        px = x0
        while px < x1 - 1e-4:
            py = y0
            nx = min(px + LOOK_VOXEL_M, x1)
            while py < y1 - 1e-4:
                ny = min(py + LOOK_VOXEL_M, y1)
                cx, cy = (px + nx) * 0.5, (py + ny) * 0.5
                rim = cx - x0 < LOOK_VOXEL_M or x1 - cx < LOOK_VOXEL_M or cy - y0 < LOOK_VOXEL_M or y1 - cy < LOOK_VOXEL_M
                if not voxel_removed(damage, marks, cx, cy, rim):
                    scorched = mark_covers(marks, cx, cy, 1.35)
                    corners = [rotate_point(piece, px, py, turn), rotate_point(piece, nx, py, turn),
                               rotate_point(piece, nx, ny, turn), rotate_point(piece, px, ny, turn)]
                    xs = [BAY_M * x + c[0] for c in corners]
                    ys = [-(BAY_M * y + c[1]) for c in corners]
                    lo_x, hi_x, lo_y, hi_y = min(xs), max(xs), min(ys), max(ys)
                    yield from _box(2 if scorched else 1, lo_x, lo_y, base_m + z0, hi_x - lo_x, hi_y - lo_y, z1 - z0)
                py = ny
            px = nx
    if look.get("isolated") and int(look.get("health", 1000)) > 0:
        w, d = footprint(piece, turn)
        cx, cy = BAY_M * (x + w / 2), -(BAY_M * (y + d / 2))
        yield from _box(2, cx - 0.3, cy - 0.3, base_m, 0.6, 0.6, 1.2)


def piece_quads(piece, x: int, y: int, turn: int, base_m: float, finish: str | bool | None = None, look=None):
    """Blender Z-up quads (material, corners) for one placed piece, from its primitive recipe.

    Material is 1 (body) or 2 (trim). With ``finish`` it is the finish id instead: a string replaces
    the kit body material, ``True`` keeps the kit's own (part material, else body; trim for trim).
    A ``look`` with marks carves the same voxels the game removes.
    """
    if piece_needs_carve(look):
        yield from carved_piece_quads(piece, x, y, turn, base_m, look)
        return
    if look and look.get("isolated") and int(look.get("health", 1000)) > 0:
        drawn = list(_whole_piece_quads(piece, x, y, turn, base_m, finish))
        yield from drawn
        w, d = footprint(piece, turn)
        cx, cy = BAY_M * (x + w / 2), -(BAY_M * (y + d / 2))
        yield from _box(2, cx - 0.3, cy - 0.3, base_m, 0.6, 0.6, 1.2)
        return
    yield from _whole_piece_quads(piece, x, y, turn, base_m, finish)


def _whole_piece_quads(piece, x, y, turn, base_m, finish):
    for part in piece["primitive"]["Group"]:
        lx, ly, lz = part["offset_m"]
        rx, ry = rotate_point(piece, lx, ly, turn)
        quads = _shape_quads(part["shape"], BAY_M * x + rx, -(BAY_M * y + ry), base_m + lz, turn)
        if finish is None or finish is False:
            yield from quads
            continue
        body = part.get("material") or (finish if isinstance(finish, str) else None) or piece.get("material")
        trim = piece.get("trim_material")
        for mat, quad in quads:
            yield (body if mat == 1 else trim) or mat, quad


def equipment_quads(rules: dict[str, Any], heights: dict[tuple[int, int], int]):
    """Quads for every placed piece in a study's rules (``asdict(study)``)."""
    try:
        _, pieces = library()
    except (OSError, process_kits.KitError):
        return
    for x, y, pid, turn in rules.get("equipment", ()):
        piece = pieces.get(pid)
        if piece is None:
            continue
        built = [heights.get(c, 0) for c in cells(piece, x, y, turn)]
        base = STOREY_M * max(built) if all(built) else 0.0
        yield from piece_quads(piece, x, y, turn, base)


def kit_dir() -> Path:
    return repo_root() / process_kits.KIT_DIR
