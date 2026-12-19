"""Author immutable equipment footprint variants as regular engine kit records."""
from copy import deepcopy
from dataclasses import dataclass, field
import json
import math
import os
from pathlib import Path
import re
import tempfile

from . import process_kits as pk
from .paths import repo_root

MAX_BAYS = 24
MAX_CLEARANCE_BAYS = pk.MAX_VARIANT_CLEARANCE_BAYS
CLEARANCE_OVERRIDE = "studio_variant_clearance_bays"
_TUPLES = {"footprint_bays", "reference_size_m", "local_m", "offset_m"}
_OPTIONS = {"module_id", "material", "trim_material", "studio_capacity"}
REPLACEMENT_REASON = "Existing kit IDs can be referenced by installed pieces, saves and recipes. Publish a new variant to replace a selected instance."


@dataclass
class EditorState:
    """Undoable edit state for the footprint modifier.

    Holds the numeric editing surface (width/depth/clearance and the two operational fields) so the
    operator can undo, redo, reset or cancel without mutating the source piece or the library.
    ``cancel`` is simply discarding this state; ``reset`` returns to the opening values.
    """

    width: int
    depth: int
    radius: int
    inherit: bool
    capacity: str = ""
    workers: str = ""
    _undo: list = field(default_factory=list, repr=False)
    _redo: list = field(default_factory=list, repr=False)
    _initial: tuple = field(init=False, repr=False)

    def __post_init__(self):
        self._initial = self._snap()

    def _snap(self):
        return (self.width, self.depth, self.radius, self.inherit, self.capacity, self.workers)

    def _restore(self, snap):
        (self.width, self.depth, self.radius, self.inherit, self.capacity, self.workers) = snap

    def edit(self, **changes) -> bool:
        """Apply the supplied fields, recording the previous values for one undo step."""
        before = self._snap()
        for key in ("width", "depth", "radius", "inherit", "capacity", "workers"):
            if key in changes and changes[key] is not None:
                setattr(self, key, changes[key])
        if self._snap() == before:
            return False
        self._undo.append(before)
        self._redo.clear()
        return True

    def undo(self) -> bool:
        if not self._undo:
            return False
        self._redo.append(self._snap())
        self._restore(self._undo.pop())
        return True

    def redo(self) -> bool:
        if not self._redo:
            return False
        self._undo.append(self._snap())
        self._restore(self._redo.pop())
        return True

    def changed(self) -> bool:
        return self._snap() != self._initial

    def reset(self) -> bool:
        if not self.changed():
            return False
        self._restore(self._initial)
        self._undo.clear()
        self._redo.clear()
        return True


@dataclass(frozen=True)
class Publication:
    family: str
    piece: dict
    ron: Path

    @property
    def mirror(self) -> Path:
        return self.ron.with_suffix(".json")


def resize(piece, width, depth):
    """Centre the original assembly in a new rectangle, retaining scale and connector offsets."""
    if piece.get("module_id"):
        raise ValueError("This piece uses a fixed module and cannot be resized here.")
    if any(type(n) is not int or not 1 <= n <= MAX_BAYS for n in (width, depth)):
        raise ValueError(f"Width and depth must be between 1 and {MAX_BAYS} bays.")
    result = deepcopy(piece)
    w, d = result["footprint_bays"]
    dx, dy = (width - w) * pk.BAY_M / 2, (depth - d) * pk.BAY_M / 2
    result["footprint_bays"] = [width, depth]
    for part in result["primitive"]["Group"]:
        x, y, z = part["offset_m"]
        part["offset_m"] = [x + dx, y + dy, z]
    for collection in ("ports", "outlets", "lights"):
        for marker in result.get(collection, []):
            x, y, z = marker["local_m"]
            marker["local_m"] = [x + dx, y + dy, z]
    return result


def _ron(value, field=""):
    if field in _OPTIONS:
        return "None" if value is None else f"Some({_ron(value)})"
    if field in {"shape", "primitive"}:
        kind, body = next(iter(value.items()))
        return f"{kind}({_ron(body)})" if kind == "Group" else kind + _ron(body)
    if isinstance(value, dict):
        return "(" + ", ".join(f"{k}: {_ron(v, k)}" for k, v in value.items()) + ")"
    if isinstance(value, (tuple, list)):
        contents = ", ".join(_ron(v) for v in value)
        return f"({contents})" if field in _TUPLES else f"[{contents}]"
    if field in {"damage", "mount", "facing", "axis"} or (
            field == "kind" and value in pk.PORT_KINDS | pk.LIGHT_KINDS):
        return value
    return json.dumps(value, ensure_ascii=False, allow_nan=False)


def _publish_new(path, content):
    """Publish a complete file and refuse to overwrite a concurrent save."""
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", newline="\n", dir=path.parent,
                                     delete=False) as handle:
        staged = Path(handle.name)
    try:
        staged.write_text(content, encoding="utf-8", newline="\n")
        os.link(staged, path)
    finally:
        staged.unlink()


def with_clearance(piece, radius: int | None):
    """Use the supplied radius, including zero, or defer to the source kit and recipe."""
    result = dict(piece)
    if radius is None:
        result.pop(CLEARANCE_OVERRIDE, None)
    elif type(radius) is not int or not 0 <= radius <= MAX_CLEARANCE_BAYS:
        raise ValueError(f"Clearance must be between 0 and {MAX_CLEARANCE_BAYS} bays.")
    else:
        result[CLEARANCE_OVERRIDE] = radius
    return result


def geometry_fit(piece) -> str | None:
    """Why the piece's primitive does not sit inside its footprint, or ``None`` when it fits."""
    w, d = piece["footprint_bays"]
    try:
        x0, y0, x1, y1, _ = pk.shape_extent(piece["primitive"])
    except (pk.KitError, KeyError, TypeError) as exc:
        return f"Primitive cannot be measured: {exc}"
    span_x, span_y = w * pk.BAY_M, d * pk.BAY_M
    if x0 < -0.01 or y0 < -0.01 or x1 > span_x + 0.01 or y1 > span_y + 0.01:
        return (f"Equipment extends beyond the {w}×{d} bay footprint "
                f"(spans {x0:.2f}–{x1:.2f} × {y0:.2f}–{y1:.2f} m; footprint is {span_x:g} × {span_y:g} m).")
    return None


def draft(base, width, depth, *, clearance_bays=None, rated_capacity_per_tick=None,
          workers_required=None):
    """Build an unpublished trial with inherited model, ports and operational defaults."""
    piece = with_clearance(resize(base, width, depth), clearance_bays)
    if rated_capacity_per_tick is not None:
        if not math.isfinite(rated_capacity_per_tick) or rated_capacity_per_tick <= 0:
            raise ValueError("Rated capacity must be a positive finite number.")
        piece["rated_capacity_per_tick"] = rated_capacity_per_tick
    if workers_required is not None:
        if type(workers_required) is not int or workers_required < 0:
            raise ValueError("Required workers must be a nonnegative whole number.")
        piece["workers_required"] = workers_required
    piece["studio_variant_of"] = base.get("studio_variant_of", base["piece_id"])
    return piece


def source_family(kits, base_id):
    for family, kit in kits.items():
        if any(piece["piece_id"] == base_id for piece in kit["pieces"]):
            return family
    raise ValueError(f"Source kit {base_id} is unavailable.")


def draft_problems(kits, family, piece):
    """Validate the trial against the canonical kit rules without mutating the library."""
    pid = piece["piece_id"]
    kit = kits[family]
    pieces = [p for p in kit["pieces"] if p["piece_id"] != pid]
    candidate = {**kits, family: dict(kit, pieces=[*pieces, piece])}
    return [issue for issue in pk.validate(candidate) if issue.startswith(f"{pid}:")]


def publish_problems(kits, family, base_id, width, depth, *, clearance_bays=None,
                     rated_capacity_per_tick=None, workers_required=None, slug=None) -> list[str]:
    """Every reason the publish operation would fail, as plain sentences. Empty = publishable.

    This is the single gate the footprint modifier uses to disable its publish button; ``preview``
    and ``save`` repeat the same checks before writing anything.
    """
    kit = kits.get(family)
    if not kit:
        return [f"Kit family {family} is unavailable."]
    base = next((p for p in kit["pieces"] if p["piece_id"] == base_id), None)
    if base is None:
        return [f"Source kit {base_id} is unavailable."]
    if slug is not None and not re.fullmatch(r"[a-z][a-z0-9_]{0,31}", slug):
        return ["Enter 1–32 lowercase letters, digits or underscores, starting with a letter."]
    try:
        piece = draft(base, width, depth, clearance_bays=clearance_bays,
                      rated_capacity_per_tick=rated_capacity_per_tick,
                      workers_required=workers_required)
    except ValueError as err:
        return [str(err)]
    problems = []
    fit = geometry_fit(piece)
    if fit:
        problems.append(fit)
    if slug is not None:
        pid = f"{piece['studio_variant_of']}__{slug}"
        if any(p["piece_id"] == pid for k in kits.values() for p in k["pieces"]):
            problems.append(f"{pid} already exists. Choose a new name.")
    problems.extend(draft_problems(kits, family, piece))
    return problems


def preview(kits, family, piece, slug, *, root=None) -> Publication:
    """Resolve and validate the exact ID and files the publish operation will create."""
    if not re.fullmatch(r"[a-z][a-z0-9_]{0,31}", slug):
        raise ValueError("Enter 1–32 lowercase letters, digits or underscores, starting with a letter.")
    pid = f"{piece['studio_variant_of']}__{slug}"
    ron = (root or repo_root()) / pk.KIT_DIR / f"zz_variant_{pid}.ron"
    target = Publication(family, dict(piece, piece_id=pid), ron)
    if ron.exists() or target.mirror.exists() or any(
            p["piece_id"] == pid for kit in kits.values() for p in kit["pieces"]):
        raise ValueError(f"{pid} already exists or its destination is occupied. Choose a new name.")
    errors = draft_problems(kits, family, target.piece)
    if errors:
        raise ValueError("\n".join(errors))
    return target


def save(base_id: str, slug: str, width: int, depth: int, *, clearance_bays: int | None = None,
         rated_capacity_per_tick: float | None = None, workers_required: int | None = None,
         root: Path | None = None, expected_source: dict | None = None) -> str:
    """Publish a distinct piece id with a matching kit mirror. Existing pieces stay untouched."""
    kits = pk.load_kits(root)
    family = source_family(kits, base_id)
    kit = kits[family]
    base = next(piece for piece in kit["pieces"] if piece["piece_id"] == base_id)
    if expected_source is not None and base != expected_source:
        raise ValueError("The source kit changed. Reopen the footprint modifier.")
    piece = draft(base, width, depth, clearance_bays=clearance_bays,
                  rated_capacity_per_tick=rated_capacity_per_tick, workers_required=workers_required)
    target = preview(kits, family, piece, slug, root=root)
    kit_variant = dict(family=family, compression=kit["compression"], pieces=[target.piece], recipes=[])
    text = _ron(kit_variant) + "\n"
    # Publish the mirror first so kit readers never see an incomplete pair.
    _publish_new(target.mirror, json.dumps(pk.parse_ron(text), indent=2, ensure_ascii=False) + "\n")
    try:
        _publish_new(target.ron, text)
    except Exception:
        target.mirror.unlink()
        raise
    return target.piece["piece_id"]
