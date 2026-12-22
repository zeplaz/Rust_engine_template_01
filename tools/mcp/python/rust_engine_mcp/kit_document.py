"""An editable equipment kit: parts, ports, outlets, lights and fields, with undo and drafts.

A document is private working state. It may be incomplete, and saving it writes a Studio project,
never a kit record. ``publish`` is the only step that adds to the kit library, always under a new ID.
"""
from __future__ import annotations

from copy import deepcopy
from dataclasses import dataclass
import json
import math
from pathlib import Path
import re
from uuid import uuid4

from . import equipment_variants as variants
from . import process_kits as pk
from .paths import repo_root

SCHEMA = "artist_kit_v1"
MAX_HEIGHT_M = 120.0  # equipment_kits.rs valid_piece
MAX_PARTS = 64

# Default size of a new part, in metres.
SHAPES = {
    "Box": dict(w=2.0, d=2.0, h=2.0),
    "Column": dict(d=2.0, h=8.0, platforms=1),
    "Stack": dict(d=1.2, h=12.0),
    "Drum": dict(d=1.6, l=3.0, axis="X", lift_m=1.0),
    "Sphere": dict(d=3.0, legs_m=1.0),
    "Lattice": dict(w=2.0, d=2.0, h=8.0),
    "Dome": dict(d=3.0, h=1.5),
    "Cone": dict(d=3.0, h=2.0, top_d=0.0),
}
SIZE_LABELS = {"w": "Width (m)", "d": "Depth (m)", "h": "Height (m)", "l": "Length (m)", "axis": "Axis",
               "lift_m": "Raised by (m)", "legs_m": "Leg height (m)", "top_d": "Top diameter (m)",
               "platforms": "Platforms"}
_MAY_BE_ZERO = {"platforms", "lift_m", "legs_m", "top_d"}
MARKERS = ("ports", "outlets", "lights")
MARKER_ID = {"ports": "id", "outlets": "outlet_id"}


def size_label(shape: str, key: str) -> str:
    return "Diameter (m)" if key == "d" and shape not in ("Box", "Lattice") else SIZE_LABELS[key]


@dataclass(frozen=True)
class Problem:
    """One reason the kit cannot be published, and the row that causes it when known."""

    text: str
    group: str = ""
    index: int = -1


def _number(value) -> bool:
    return type(value) in (int, float) and math.isfinite(value)


def blank(family: str) -> dict:
    """A one-bay starting piece that already validates once it is named."""
    return dict(
        piece_id="new_kit", families=[family], footprint_bays=[1, 1], game_height_m=2.0,
        reference_size_m=[2.0, 2.0, 2.0],
        primitive={"Group": [dict(shape={"Box": dict(SHAPES["Box"])}, offset_m=[2.0, 2.0, 0.0])]},
        module_id=None, ports=[], outlets=[], lights=[], damage="Building", mount="Ground",
        material=None, trim_material=None)


class KitDocument:
    """One kit being edited. ``base`` is the published kit it came from, or None for a new kit."""

    def __init__(self, piece: dict, family: str, *, base: dict | None = None, name: str = "",
                 path: Path | None = None, saved: dict | None = None):
        self.piece = deepcopy(piece)
        self.family = family
        self.base = deepcopy(base)
        self.name = name
        self.path = path
        self._undo: list[dict] = []
        self._redo: list[dict] = []
        self._merge = None
        self._saved = (deepcopy(self.piece if saved is None else saved), name)

    @classmethod
    def from_kit(cls, kits: dict, piece_id: str) -> "KitDocument":
        family = variants.source_family(kits, piece_id)
        base = next(p for p in kits[family]["pieces"] if p["piece_id"] == piece_id)
        return cls(base, family, base=base)

    @classmethod
    def new(cls, family: str) -> "KitDocument":
        return cls(blank(family), family)

    # ---- edits ---------------------------------------------------------------------------

    def change(self, mutate, *, merge=None) -> bool:
        """Apply ``mutate(piece)`` as one undo step. Calls sharing ``merge`` extend one step."""
        trial = deepcopy(self.piece)
        mutate(trial)
        if trial == self.piece:
            return False
        if merge is None or merge != self._merge:
            self._undo.append(self.piece)
        self._merge = merge
        self._redo.clear()
        self.piece = trial
        return True

    def seal(self) -> None:
        """End a drag or typing run, so the next edit starts a new undo step."""
        self._merge = None

    def undo(self) -> bool:
        return self._travel(self._undo, self._redo)

    def redo(self) -> bool:
        return self._travel(self._redo, self._undo)

    def _travel(self, source, target) -> bool:
        if not source:
            return False
        target.append(self.piece)
        self.piece = source.pop()
        self._merge = None
        return True

    @property
    def can_undo(self) -> bool:
        return bool(self._undo)

    @property
    def can_redo(self) -> bool:
        return bool(self._redo)

    @property
    def dirty(self) -> bool:
        return (self.piece, self.name) != self._saved

    def set_field(self, key: str, value, *, merge=None) -> bool:
        """Set a top-level field. None removes an optional one."""
        def apply(piece):
            if value is None and key not in ("material", "trim_material", "module_id"):
                piece.pop(key, None)
            else:
                piece[key] = value
        return self.change(apply, merge=merge)

    def resize(self, width: int, depth: int) -> bool:
        """Change the footprint and keep the contents centred in it."""
        resized = variants.resize(self.piece, width, depth)
        return self.change(lambda piece: piece.update(resized), merge="footprint")

    def parts(self) -> list[dict]:
        return self.piece["primitive"]["Group"]

    def rows(self, group: str) -> list[dict]:
        return self.parts() if group == "parts" else self.piece.get(group, [])

    def _centre(self) -> list[float]:
        w, d = self.piece["footprint_bays"]
        return [w * pk.BAY_M / 2, d * pk.BAY_M / 2, 0.0]

    def add(self, group: str, kind: str) -> int:
        """Append a part or marker at the footprint centre and return its index."""
        if group == "parts":
            if len(self.parts()) >= MAX_PARTS:
                raise ValueError(f"A kit can hold up to {MAX_PARTS} parts.")
            row = dict(shape={kind: dict(SHAPES[kind])}, offset_m=self._centre())
        else:
            row = {"kind": kind, "local_m": self._centre()}
            if group == "ports":
                row = dict(id=self._free_id(group, kind.lower()), **row, facing="North")
                row["local_m"][1] = 0.0
            elif group == "outlets":
                row = dict(outlet_id=self._free_id(group, kind), **row, particles_per_s=8.0)
                row["local_m"][2] = self.piece["game_height_m"]
        self.change(lambda piece: self._list(piece, group).append(row))
        return len(self.rows(group)) - 1

    def duplicate(self, group: str, index: int) -> int:
        row = deepcopy(self.rows(group)[index])
        if key := MARKER_ID.get(group):
            row[key] = self._free_id(group, row[key])
        if group == "parts" and len(self.parts()) >= MAX_PARTS:
            raise ValueError(f"A kit can hold up to {MAX_PARTS} parts.")
        self.change(lambda piece: self._list(piece, group).insert(index + 1, row))
        return index + 1

    def remove(self, group: str, index: int) -> bool:
        if group == "parts" and len(self.parts()) == 1:
            raise ValueError("A kit needs at least one part.")
        return self.change(lambda piece: self._list(piece, group).pop(index))

    def edit_row(self, group: str, index: int, changes: dict, *, merge=None) -> bool:
        """Update a part or marker. None clears an optional field; shape sizes go under ``size``."""
        def apply(piece):
            row = self._list(piece, group)[index]
            for key, value in changes.items():
                if key == "size":
                    next(iter(row["shape"].values())).update(value)
                elif value is None:
                    row.pop(key, None)
                else:
                    row[key] = value
        return self.change(apply, merge=merge)

    def move(self, group: str, index: int, x: float, y: float, *, merge=None) -> bool:
        key = "offset_m" if group == "parts" else "local_m"
        z = self.rows(group)[index][key][2]
        return self.edit_row(group, index, {key: [round(x, 3), round(y, 3), z]}, merge=merge)

    def match_height(self) -> bool:
        top = round(pk.shape_extent(self.piece["primitive"])[4], 3)
        return self.set_field("game_height_m", top)

    @staticmethod
    def _list(piece, group):
        return piece["primitive"]["Group"] if group == "parts" else piece.setdefault(group, [])

    def _free_id(self, group: str, stem: str) -> str:
        used = {row.get(MARKER_ID[group]) for row in self.rows(group)}
        stem = re.sub(r"_\d+$", "", stem)
        name, n = stem, 2
        while name in used:
            name, n = f"{stem}_{n}", n + 1
        return name

    def port_note(self, index: int) -> str:
        """Advice for a port whose arrow points across its own piece. It never blocks publishing."""
        port, (w, d) = self.rows("ports")[index], self.piece["footprint_bays"]
        x, y, _ = port["local_m"]
        inward = {"North": y >= d * pk.BAY_M, "South": y <= 0, "West": x >= w * pk.BAY_M, "East": x <= 0}
        return "This port faces into its own piece." if inward.get(port["facing"]) else ""

    # ---- checks --------------------------------------------------------------------------

    def problems(self, kits: dict) -> list[Problem]:
        """Every reason the kit cannot be published. Never raises on half-finished input."""
        piece, out = self.piece, []
        height = piece.get("game_height_m")
        bays = piece["footprint_bays"]
        if any(type(n) is not int or not 1 <= n <= variants.MAX_BAYS for n in bays):
            out.append(Problem(f"Width and depth must be between 1 and {variants.MAX_BAYS} bays."))
        if not _number(height) or not 0 < height <= MAX_HEIGHT_M:
            out.append(Problem(f"Height must be above 0 and at most {MAX_HEIGHT_M:g} m."))
        for i, part in enumerate(self.parts()):
            shape, size = next(iter(part["shape"].items()))
            for key, value in size.items():
                if key == "axis":
                    continue
                low = 0 if key in _MAY_BE_ZERO else 1e-6
                if (not _number(value) or value < low
                        or key == "platforms" and type(value) is not int):
                    need = "a whole number, 0 or more" if key == "platforms" else \
                        "0 or more" if low == 0 else "above 0"
                    out.append(Problem(f"Part {i + 1} {shape}: {size_label(shape, key).lower()} must be {need}.",
                                       "parts", i))
            if not all(map(_number, part["offset_m"])) or part["offset_m"][2] < 0:
                out.append(Problem(f"Part {i + 1} {shape}: position must be finite and not below ground.", "parts", i))
        for group in ("outlets", "lights"):
            for i, row in enumerate(piece.get(group, [])):
                if not all(map(_number, row["local_m"])):
                    out.append(Problem(f"{group[:-1].capitalize()} {i + 1}: position must be finite.", group, i))
        ids = [row.get("outlet_id") for row in piece.get("outlets", [])]
        for i, row in enumerate(piece.get("outlets", [])):
            if not row.get("outlet_id") or ids.index(row["outlet_id"]) != i:
                out.append(Problem(f"Outlet {i + 1} needs its own ID.", "outlets", i))
            rate = row.get("particles_per_s")
            if not _number(rate) or rate < 0:
                out.append(Problem(f"Outlet {i + 1}: particles per second must be 0 or more.", "outlets", i))
        for key, name in (("workers_required", "Workers"), ("power_draw", "Power draw"),
                          ("rated_capacity_per_tick", "Output per tick"), ("install_cost", "Install cost"),
                          ("install_labour", "Install labour")):
            value = piece.get(key)
            if value is not None and (not _number(value) or value < 0
                                 or key == "workers_required" and type(value) is not int):
                out.append(Problem(f"{name} must be a valid number that is not negative."))
        if out:
            return out  # The library validator assumes well-formed numbers.
        span_x, span_y = bays[0] * pk.BAY_M, bays[1] * pk.BAY_M
        for i, part in enumerate(self.parts()):
            x0, y0, x1, y1, _ = pk.shape_extent(part["shape"], tuple(part["offset_m"]))
            if x0 < -0.01 or y0 < -0.01 or x1 > span_x + 0.01 or y1 > span_y + 0.01:
                out.append(Problem(f"Part {i + 1} extends beyond the {bays[0]} × {bays[1]} bay footprint.", "parts", i))
        for i, port in enumerate(piece.get("ports", [])):
            if reason := pk.port_problem(port, span_x, span_y, height):
                out.append(Problem(f"{port.get('id') or f'Port {i + 1}'}: {reason}.", "ports", i))
        trial = dict(piece, piece_id="kit_editor_trial")
        if self.base:
            trial.update(self._lineage())
        known = ("primitive spills", "port '", "duplicate port")
        for issue in variants.draft_problems(kits, self.family, trial):
            text = issue.partition(": ")[2]
            if out and text.startswith(known):
                continue
            out.append(Problem(text[:1].upper() + text[1:] + "."))
        return out

    def clearance_conflicts(self, kits: dict) -> list[str]:
        """Recipes whose keep-out this kit's own clearance would undercut."""
        radius = self.piece.get(variants.CLEARANCE_OVERRIDE)
        if radius is None or not self.base:
            return []
        root = self._lineage()["studio_variant_of"]
        out = []
        for kit in kits.values():
            for recipe in kit["recipes"]:
                target = next(iter(recipe["target"].values()))
                out += [f"{target} keeps {rule['radius_bays']} bays clear, this kit sets {radius}"
                        for rule in recipe.get("keep_out", [])
                        if rule["piece_id"] == root and rule["radius_bays"] > radius]
        return out

    def _lineage(self) -> dict:
        return dict(studio_variant_of=self.base.get("studio_variant_of") or self.base["piece_id"],
                    studio_predecessor_id=self.base["piece_id"])

    def changes(self) -> list[str]:
        return describe_changes(self.base, self.piece) if self.base else []

    # ---- publishing ----------------------------------------------------------------------

    def target_id(self, slug: str) -> str:
        return f"{self._lineage()['studio_variant_of']}__{slug}" if self.base else slug

    def publish(self, slug: str, *, root: Path | None = None) -> str:
        """Add this kit to the library under a new ID. The source kit is never written."""
        found = self.problems(pk.load_kits(root))
        if found:
            raise ValueError("\n".join(p.text for p in found))
        return variants.publish_record(self.family, self.piece, slug, base=self.base, root=root)

    # ---- drafts --------------------------------------------------------------------------

    def save_draft(self, name: str) -> Path:
        name = name.strip()
        if not name or len(name) > 80:
            raise ValueError("Enter a draft name between 1 and 80 characters.")
        path = self.path
        if path is None:
            slug = re.sub(r"[^\w-]+", "-", name).strip("-")[:40] or "kit"
            path = drafts_root() / f"{slug}-{uuid4().hex[:8]}" / "kit.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        payload = dict(schema=SCHEMA, name=name, family=self.family, base=self.base, piece=self.piece)
        text = json.dumps(payload, indent=2, ensure_ascii=False, allow_nan=False) + "\n"
        temp = path.with_suffix(".tmp")
        temp.write_text(text, encoding="utf-8")
        temp.replace(path)
        self.path, self.name = path, name
        self._saved = (deepcopy(self.piece), name)
        return path


def drafts_root() -> Path:
    return repo_root() / "assets/staging/artist_studio/Kit"


def open_draft(path: Path) -> KitDocument:
    data = json.loads(path.read_text(encoding="utf-8"))
    piece = data.get("piece") if isinstance(data, dict) else None
    if (not isinstance(piece, dict) or data.get("schema") != SCHEMA
            or not isinstance(data.get("family"), str)
            or not isinstance((piece.get("primitive") or {}).get("Group"), list)):
        raise ValueError(f"{path.parent.name} is not a kit draft.")
    return KitDocument(piece, data["family"], base=data.get("base"), name=str(data.get("name") or ""), path=path)


def list_drafts() -> tuple[list[tuple[str, str, Path]], list[str]]:
    """``(name, family, path)`` newest first, and the folders that could not be read."""
    rows, unreadable = [], []
    for path in drafts_root().glob("*/kit.json"):
        try:
            draft = open_draft(path)
            rows.append((path.stat().st_mtime, draft.name, draft.family, path))
        except (OSError, ValueError, AttributeError):
            unreadable.append(path.parent.name)
    return [row[1:] for row in sorted(rows, key=lambda r: r[0], reverse=True)], sorted(unreadable)


_FIELDS = (("game_height_m", "Height", " m"), ("mount", "Mount", ""), ("damage", "Damage type", ""),
           ("material", "Body finish", ""), ("trim_material", "Trim finish", ""),
           ("studio_clearance_bays", "Kit clearance", " bays"),
           (variants.CLEARANCE_OVERRIDE, "Clearance", " bays"),
           ("workers_required", "Workers", ""), ("power_draw", "Power draw", ""),
           ("rated_capacity_per_tick", "Output per tick", ""), ("install_cost", "Install cost", ""),
           ("install_labour", "Install labour", ""))


def describe_changes(before: dict, after: dict) -> list[str]:
    """What a successor changes, one plain line each."""
    def show(value, unit):
        return "not set" if value is None else f"{value:g}{unit}" if _number(value) else str(value)

    lines = []
    if list(before["footprint_bays"]) != list(after["footprint_bays"]):
        (w0, d0), (w1, d1) = before["footprint_bays"], after["footprint_bays"]
        lines.append(f"Footprint {w0} × {d0} → {w1} × {d1} bays")
    for key, name, unit in _FIELDS:
        if before.get(key) != after.get(key):
            lines.append(f"{name} {show(before.get(key), unit)} → {show(after.get(key), unit)}")
    if before["primitive"] != after["primitive"]:
        a, b = len(before["primitive"]["Group"]), len(after["primitive"]["Group"])
        lines.append(f"Parts {a} → {b}" if a != b else "Parts reshaped or moved")
    for group in MARKERS:
        old, new = before.get(group, []), after.get(group, [])
        if old == new:
            continue
        key = MARKER_ID.get(group)
        if not key:
            lines.append(f"{group.capitalize()} {len(old)} → {len(new)}")
            continue
        a, b = {r.get(key): r for r in old}, {r.get(key): r for r in new}
        notes = [f"added {', '.join(map(str, b.keys() - a.keys()))}"] if b.keys() - a.keys() else []
        if a.keys() - b.keys():
            notes.append(f"removed {', '.join(map(str, a.keys() - b.keys()))}")
        if edited := [str(k) for k in a if k in b and a[k] != b[k]]:
            notes.append(f"edited {', '.join(edited)}")
        lines.append(f"{group.capitalize()}: {'; '.join(notes) or 'reordered'}")
    return lines
