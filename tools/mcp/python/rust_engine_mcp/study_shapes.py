"""Building footprints and reusable, project-independent storey grids."""
from hashlib import sha256
import json
from uuid import uuid4

from .paths import repo_root

SHAPES = (
    "Block", "Corner L", "Open U", "Courtyard", "Cross",
    "T wing", "H wing", "I wing", "E wing", "Z wing", "Twin courts",
    "Chamfered block", "Stepped terrace", "Tower on podium", "Custom",
)


def _dimensions(width, depth):
    if any(type(v) is not int or not v >= 2 for v in (width, depth)):
        raise ValueError("Use at least 2 bays on each side.")


def base_heights(shape, width, depth, floors, wing, setback):
    """Street is at the bottom (+Y). A custom footprint starts empty."""
    _dimensions(width, depth)
    if shape not in SHAPES:
        raise ValueError("Unknown shape")
    if shape == "Custom":
        return {}
    if type(floors) is not int or not 1 <= floors <= 12:
        raise ValueError("Use 1–12 storeys.")
    w, d = width, depth
    t = max(1, min(wing, (min(w, d) - 1) // 2))
    result = {}
    for x in range(w):
        for y in range(d):
            ex, ey = min(x, w-1-x), min(y, d-1-y)
            vertical = (w-t)//2 <= x < (w+t)//2
            horizontal = (d-t)//2 <= y < (d+t)//2
            inside = {
                "Block": True,
                "Corner L": x < t or y < t,
                "Open U": ex < t or y < t,
                "Courtyard": min(ex, ey) < t,
                "Cross": vertical or horizontal,
                "T wing": y < t or vertical,
                "H wing": ex < t or horizontal,
                "I wing": ey < t or vertical,
                "E wing": x < t or ey < t or horizontal,
                "Z wing": ey < t or abs(x - (w-1)*(d-1-y)/(d-1)) <= max(t/2, (w-1)/(d-1)),
                "Twin courts": min(ex, ey) < t or vertical,
                "Chamfered block": ex + ey >= min(t, (min(w,d)-1)//2),
                "Stepped terrace": True,
                "Tower on podium": True,
            }[shape]
            if not inside:
                continue
            height = floors - max(0, setback - (d-1-y))
            if shape == "Stepped terrace":
                height -= y // t
            elif shape == "Tower on podium" and min(ex, ey) < t:
                height = min(height, max(1, floors//3))
            result[x, y] = max(1, height)
    return result


def _folder():
    return repo_root() / "assets/staging/artist_studio/shapes"


def _validated(name, width, depth, edits):
    _dimensions(width, depth)
    if not isinstance(name, str) or not 1 <= len(name.strip()) <= 60 or not name.isprintable():
        raise ValueError("Name the shape using 1–60 printable characters.")
    name = name.strip()
    if name.casefold() in {shape.casefold() for shape in SHAPES}:
        raise ValueError("Choose a name different from the built-in shapes.")
    heights = {}
    for x, y, h in edits:
        if (any(type(v) is not int for v in (x, y, h)) or (x, y) in heights
                or not (0 <= x < width and 0 <= y < depth and 1 <= h <= 12)):
            raise ValueError("Invalid shape cell.")
        heights[x, y] = h
    if not heights:
        raise ValueError("Add at least one bay to save the shape.")
    return name, width, depth, tuple((x, y, h) for (x, y), h in sorted(heights.items()))


def save_shape(name, width, depth, edits, *, replace=False):
    """Write a reusable template. Projects embed the values and stay independent."""
    values = _validated(name, width, depth, edits)
    name, width, depth, edits = values
    folder = _folder()
    folder.mkdir(parents=True, exist_ok=True)
    key = sha256(name.casefold().encode("utf-8")).hexdigest()
    path = folder / f"{key}.json"
    if path.exists() and not replace:
        raise FileExistsError(name)
    payload = dict(schema="studio_shape_v1", name=name, width=width, depth=depth, edits=edits)
    temp = folder / f"{uuid4().hex}.tmp"
    temp.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
    temp.replace(path)
    return values


def list_shapes():
    result = {}
    for path in _folder().glob("*.json"):
        try:
            raw = json.loads(path.read_text(encoding="utf-8"))
            if raw["schema"] == "studio_shape_v1":
                name, w, d, edits = _validated(raw["name"], raw["width"], raw["depth"], raw["edits"])
                result[name] = (w, d, edits)
        except (ValueError, TypeError, KeyError, OSError):
            continue
    return dict(sorted(result.items(), key=lambda item: item[0].casefold()))


ALIGNMENTS = ("Origin corner", "Street centre")


def align_shape(edits, width, depth, lot_width, lot_depth, alignment="Origin corner"):
    """Place a saved shape on a lot at its authored size. Never scales.

    ``Origin corner`` keeps the shape's upper-left at bay 1,1; ``Street centre`` centres it
    across the lot and puts its street edge on the lot's street edge.
    """
    if width > lot_width or depth > lot_depth:
        raise ValueError(f"Expand the lot to at least {width} × {depth} bays before applying this shape.")
    if alignment not in ALIGNMENTS:
        raise ValueError("Choose how the shape lines up with the lot.")
    dx, dy = ((0, 0) if alignment == "Origin corner"
              else ((lot_width - width) // 2, lot_depth - depth))
    return tuple((x + dx, y + dy, h) for x, y, h in edits)
