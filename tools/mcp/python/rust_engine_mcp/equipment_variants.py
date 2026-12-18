"""Author immutable equipment footprint variants as regular engine kit records."""
from copy import deepcopy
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


def resize(piece, width, depth):
    """Centre the original assembly in a new rectangle, retaining scale and connector offsets."""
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


def save(base_id: str, slug: str, width: int, depth: int, *, clearance_bays: int | None = None,
         rated_capacity_per_tick: float | None = None, workers_required: int | None = None,
         root: Path | None = None) -> str:
    """Publish a distinct piece id with a matching kit mirror. Existing pieces stay untouched."""
    if not re.fullmatch(r"[a-z][a-z0-9_]{0,31}", slug):
        raise ValueError("Use 1–32 lowercase letters, digits or underscores, starting with a letter.")
    root = root or repo_root()
    kits = pk.load_kits(root)
    pieces = {piece["piece_id"]: (kit, piece) for kit in kits.values() for piece in kit["pieces"]}
    kit, base = pieces[base_id]
    if base.get("module_id"):
        raise ValueError("This piece uses a fixed module and cannot be resized here.")
    original = base.get("studio_variant_of", base_id)
    pid = f"{original}__{slug}"
    if pid in pieces:
        raise ValueError(f"{pid} already exists. Choose a new name.")
    piece = with_clearance(resize(base, width, depth), clearance_bays)
    if rated_capacity_per_tick is not None:
        if not math.isfinite(rated_capacity_per_tick) or rated_capacity_per_tick <= 0:
            raise ValueError("Rated capacity must be a positive finite number.")
        piece["rated_capacity_per_tick"] = rated_capacity_per_tick
    if workers_required is not None:
        if type(workers_required) is not int or workers_required < 0:
            raise ValueError("Required workers must be a nonnegative whole number.")
        piece["workers_required"] = workers_required
    piece.update(piece_id=pid, studio_variant_of=original)
    kit_variant = dict(family=kit["family"], compression=kit["compression"], pieces=[piece], recipes=[])
    kit["pieces"].append(piece)
    errors = [issue for issue in pk.validate(kits) if issue.startswith(f"{pid}:")]
    if errors:
        raise ValueError("\n".join(errors))
    text = _ron(kit_variant) + "\n"
    ron = root / pk.KIT_DIR / f"zz_variant_{pid}.ron"
    mirror = ron.with_suffix(".json")
    # Publish the mirror first so kit readers never see an incomplete pair.
    _publish_new(mirror, json.dumps(pk.parse_ron(text), indent=2, ensure_ascii=False) + "\n")
    try:
        _publish_new(ron, text)
    except Exception:
        mirror.unlink()
        raise
    return pid
