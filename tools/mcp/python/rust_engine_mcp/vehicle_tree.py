"""The vehicle's parts as a tree, and the edits made on it.

Every edit is one undo step of the ``VehicleDocument``. A refused edit raises ``ValueError`` with the
reason the artist reads, and changes nothing. No window code.
"""

from __future__ import annotations

import re
from copy import deepcopy
from dataclasses import dataclass
from typing import NamedTuple

from .vehicle_document import BOXES, COLOURS, PARTS, VehicleDocument, label
from .vehicle_geometry import HOUSE, MACHINE_KINDS

# Same limits as src/presentation/vehicle_grammar/validate.rs.
MAX_MOVING = 12
MAX_BOXES = 12
_SAME_M = .0005  # Half the smallest step a file can hold.


class Ref(NamedTuple):
    """What a row stands for. ``kind`` is part, moving, box, point, colour or group.

    ``name`` is the fixed part, the moving part (also for its boxes), the point, colour or group.
    """

    kind: str
    name: str
    index: int | None = None


@dataclass(frozen=True)
class TreeRow:
    key: str
    label: str
    parent: str | None
    depth: int
    ref: Ref
    mark: str = ""

    @property
    def toggles(self) -> bool:
        """Whether the row can be hidden, locked and shown alone."""
        return self.ref.kind in ("part", "moving", "box")


def _moving(data: dict) -> list[dict]:
    return data.get("implements") or []


def _body(row: dict) -> tuple:
    return (row["pivot_m"], row["rest_deg"], row["range_deg"], row["parts"])


class TreeKeys:
    """Keys of moving parts, so view state follows a part through rename, nest, removal and undo.

    Keep one per open vehicle and hand it to ``rows`` after every edit.
    """

    def __init__(self):
        self._by_name: dict[str, str] = {}
        self._last: dict[str, tuple] = {}
        self._next = 0

    def moving(self, data: dict) -> dict[str, str]:
        now = {row["name"]: deepcopy(_body(row)) for row in _moving(data)}
        gone = [name for name in self._last if name not in now]
        out = {name: self._by_name[name] for name in now if name in self._last}
        for name, body in now.items():
            if name in out:
                continue
            old = next((g for g in gone if self._last[g] == body), None)
            if old is not None:  # Renamed.
                gone.remove(old)
                key = self._by_name[old]
            else:
                key = self._by_name.get(name)
            if key is None or key in out.values():
                self._next += 1
                key = f"moving:{self._next}"
            out[name] = self._by_name[name] = key
        self._last = now
        return out


def rows(document: VehicleDocument, keys: TreeKeys) -> list[TreeRow]:
    """Every row, each parent before its children. Box keys go by position."""
    data, ids, out = document.value, keys.moving(document.value), []

    def add(key, text, parent, ref, mark=""):
        depth = next((row.depth + 1 for row in out if row.key == parent), 0)
        out.append(TreeRow(key, text, parent, depth, ref, mark))
        return key

    def carried(carrier, parent):
        for row in _moving(data):
            if row.get("parent") != carrier:
                continue
            name = row["name"]
            still = "does not move" if list(row["range_deg"]) == [0, 0] else ""
            key = add(ids[name], label(name), parent, Ref("moving", name), still)
            for i in range(len(row["parts"])):
                add(f"{key}/box{i}", f"Box {i + 1}", key, Ref("box", name, i))
            carried(name, key)

    def part(name, parent=None):
        return add(f"part:{name}", _part_label(data, name), parent, Ref("part", name)) if data.get(name) else None

    for name in ("chassis", "cab", "bed_or_hull"):
        part(name)
    house = part("turret")
    part("barrel", house)
    if house:
        carried(HOUSE, house)
    carried(None, None)
    part("wheels")
    part("tracks")
    for group, title, kind, names in (
            ("points", "Attach points", "point", [s["name"] for s in data.get("sockets", ())]),
            ("colours", "Colours", "colour", [c for c in COLOURS if c in data.get("livery", {})])):
        head = add(f"group:{group}", f"{title} ({len(names)})", None, Ref("group", group))
        for name in names:
            add(f"{kind}:{name}", label(name), head, Ref(kind, name))
    return out


def _part_label(data: dict, name: str) -> str:
    if name == "turret":
        return "Upper body" if data.get("kind") in MACHINE_KINDS else "Turret"
    return "Gun" if name == "barrel" else label(name)


# ---- shared checks -------------------------------------------------------------------------


def _find(data: dict, name: str) -> dict:
    for row in _moving(data):
        if row["name"] == name:
            return row
    raise ValueError(f"No moving part is called {name}.")


def _subtree(data: dict, name: str) -> list[dict]:
    """The moving part and all it carries, in file order. Needs parents first."""
    names = {name}
    out = []
    for row in _moving(data):
        if row["name"] in names or row.get("parent") in names:
            names.add(row["name"])
            out.append(row)
    return out


def _ordered(data: dict, rows_: list[dict]) -> None:
    """Store the moving parts, parents first.

    The game hangs the work tip on the last one, so the part that was last (with what it carries) stays last.
    """
    tip = _moving(data)[-1]["name"] if _moving(data) else None
    by_name = {row["name"]: row for row in rows_}
    out: list[dict] = []

    def emit(row):
        if row in out:
            return
        if row.get("parent") in by_name:
            emit(by_name[row["parent"]])
        out.append(row)

    for row in rows_:
        emit(row)
    if not out:
        data.pop("implements", None)
        return
    data["implements"] = out
    if tip in by_name:
        last = _subtree(data, tip)
        data["implements"] = [row for row in out if row not in last] + last


def _free_name(name: str, taken: set) -> str:
    """``boom``, then ``boom_2``, ``boom_3``."""
    if name not in taken:
        return name
    base, number = re.sub(r"_\d+$", "", name), 2
    while f"{base}_{number}" in taken:
        number += 1
    return f"{base}_{number}"


def _room(data: dict, more: int) -> None:
    if len(_moving(data)) + more > MAX_MOVING:
        raise ValueError(f"A vehicle has at most {MAX_MOVING} moving parts.")


def _box_room(row: dict) -> None:
    if len(row["parts"]) >= MAX_BOXES:
        raise ValueError(f"A moving part has at most {MAX_BOXES} boxes.")


def _fixed_refusal(ref: Ref, verb: str) -> ValueError:
    if ref.kind == "point":
        return ValueError(f"Attach points cannot be {verb}: the game names them.")
    if ref.kind == "part":
        return ValueError(f"A vehicle has one {ref.name.replace('_', ' ')}.")
    return ValueError(f"Only parts and boxes can be {verb}.")


def _round(values) -> list[float]:
    return [round(float(v), 3) + 0.0 for v in values]


# ---- add -----------------------------------------------------------------------------------


def missing_parts(document: VehicleDocument) -> list[str]:
    """Fixed parts for the Add menu; add one with ``document.add_part(name)``."""
    return [name for name in PARTS if not document.value.get(name)]


def _carrier_of(ref: Ref | None) -> str | None:
    if ref is None:
        return None
    if ref.kind in ("moving", "box"):
        return ref.name
    return HOUSE if ref.kind == "part" and ref.name in ("turret", "barrel") else None


def _tip(data: dict, carrier: str | None) -> list[float]:
    """The forward end of the carrier, drawn at 0 degrees."""
    if carrier in (None, HOUSE):
        boxes = [data["turret" if carrier == HOUSE else "chassis"]]
    else:
        boxes = _find(data, carrier)["parts"]
    far = max(boxes, key=lambda b: b["center_m"][0] + b["size_m"][0] / 2)
    x, y, z = far["center_m"]
    return _round((x + far["size_m"][0] / 2, y, z))


def _add_moving(data: dict, ref: Ref | None, name: str | None) -> Ref:
    _room(data, 1)
    carrier = _carrier_of(ref)
    if carrier == HOUSE and not data.get("turret"):
        raise ValueError("The vehicle has no upper body to carry it.")
    taken = {row["name"] for row in _moving(data)}
    name = _free_name("arm", taken) if name is None else _new_name(name, taken)
    pivot = _tip(data, carrier)
    long = round(data["proportions"]["length_m"] * .2, 1)
    box = dict(size_m=[long, .3, .3], center_m=_round((pivot[0] + long / 2, pivot[1], pivot[2])), color_slot="body")
    row = dict(name=name, **({} if carrier is None else {"parent": carrier}), pivot_m=pivot,
               rest_deg=0.0, range_deg=[-45.0, 45.0], parts=[box])
    # A sibling does not take the work tip over; a part carried by the last part does.
    _ordered(data, [*_moving(data), row])
    return Ref("moving", name)


def _add_box(data: dict, ref: Ref) -> Ref:
    if ref is None or ref.kind not in ("moving", "box"):
        raise ValueError("Select a moving part first.")
    row = _find(data, ref.name)
    _box_room(row)
    x, y, z = _tip(data, ref.name)
    row["parts"].append(dict(size_m=[.4, .4, .4], center_m=_round((x + .2, y, z)), color_slot="body"))
    return Ref("box", ref.name, len(row["parts"]) - 1)


# ---- rename and nest -----------------------------------------------------------------------


def _new_name(text: str, taken: set) -> str:
    name = text.strip().lower().replace(" ", "_")
    if not re.fullmatch(r"[a-z][a-z0-9_]*", name):
        raise ValueError("A name starts with a letter and holds only letters, digits and spaces.")
    if name == HOUSE:
        raise ValueError('"house" is kept for the upper body. Pick another name.')
    if name in taken:
        raise ValueError(f"Another moving part is already called {label(name)}.")
    return name


def _rename(data: dict, ref: Ref, text: str) -> Ref:
    if ref.kind != "moving":
        raise ValueError("Attach points cannot be renamed: the game names them." if ref.kind == "point"
                         else "Only moving parts can be renamed.")
    row = _find(data, ref.name)
    name = _new_name(text, {r["name"] for r in _moving(data)} - {ref.name})
    for child in _moving(data):
        if child.get("parent") == ref.name:
            child["parent"] = name
    row["name"] = name
    return Ref("moving", name)


def _nest(data: dict, ref: Ref, carrier: str | None) -> Ref:
    if ref.kind != "moving":
        raise ValueError("Only moving parts can be carried by another part.")
    row = _find(data, ref.name)
    if carrier == HOUSE:
        if not data.get("turret"):
            raise ValueError("The vehicle has no upper body to carry it.")
    elif carrier is not None:
        _find(data, carrier)
        if carrier in {r["name"] for r in _subtree(data, ref.name)}:
            raise ValueError("A part cannot be carried by itself or by a part it carries.")
    if carrier is None:
        row.pop("parent", None)
    elif row.get("parent") != carrier:
        row["parent"] = carrier
    _ordered(data, list(_moving(data)))
    return ref


def carriers(document: VehicleDocument, ref: Ref) -> list[tuple[str | None, str]]:
    """The *Carried by* choices of a moving part: ``(carrier, words)``."""
    data = document.value
    own = {row["name"] for row in _subtree(data, ref.name)}
    out = [(None, "Nothing")]
    if data.get("turret"):
        out.append((HOUSE, _part_label(data, "turret")))
    return out + [(row["name"], label(row["name"])) for row in _moving(data) if row["name"] not in own]


def step_carrier(document: VehicleDocument, ref: Ref, step: int) -> str | None:
    """The carrier for Alt+Right (``step`` 1: the sibling above) or Alt+Left (-1: one level out)."""
    data = document.value
    if ref.kind != "moving":
        raise ValueError("Only moving parts can be carried by another part.")
    parent = _find(data, ref.name).get("parent")
    if step > 0:
        siblings = [r["name"] for r in _moving(data) if r.get("parent") == parent]
        if at := siblings.index(ref.name):
            return siblings[at - 1]
        raise ValueError("There is no part above it to carry it.")
    if parent is None:
        raise ValueError("Nothing carries it.")
    return None if parent == HOUSE else _find(data, parent).get("parent")


# ---- copy and mirror -----------------------------------------------------------------------


def _twin_tree(data: dict, name: str, change) -> str:
    """Add a changed copy of the moving part and all it carries; returns the copy's name."""
    source = _subtree(data, name)
    _room(data, len(source))
    taken = {row["name"] for row in _moving(data)}
    names, twins = {}, []
    for row in source:
        twin = deepcopy(row)
        names[row["name"]] = twin["name"] = _free_name(row["name"], taken)
        taken.add(twin["name"])
        if twin.get("parent") in names:
            twin["parent"] = names[twin["parent"]]
        change(twin)
        twins.append(twin)
    _ordered(data, [*_moving(data), *twins])
    return names[name]


def _copy(data: dict, ref: Ref) -> Ref:
    if ref.kind == "moving":
        return Ref("moving", _twin_tree(data, ref.name, lambda row: None))
    if ref.kind == "box":
        row = _find(data, ref.name)
        _box_room(row)
        row["parts"].insert(ref.index + 1, deepcopy(row["parts"][ref.index]))
        return Ref("box", ref.name, ref.index + 1)
    raise _fixed_refusal(ref, "copied")


def _flip(spec: dict) -> None:
    """Across the middle line: only the right coordinate changes sign."""
    for field in ("center_m", "pivot_m", "elevation_pivot_m"):
        if field in spec:
            x, y, z = spec[field]
            spec[field] = [x, y, -z + 0.0]


def _flip_tree_row(row: dict) -> None:
    _flip(row)
    for box in row["parts"]:
        _flip(box)


def _shape(boxes: list[dict]) -> list:
    return sorted((_round(b["size_m"]), _round(b["center_m"]), b.get("color_slot", "body")) for b in boxes)


_MIDDLE = "It is on the middle line, so its mirror is itself."


def _mirror(data: dict, ref: Ref) -> Ref:
    if ref.kind == "box":
        row = _find(data, ref.name)
        twin = deepcopy(row["parts"][ref.index])
        if abs(twin["center_m"][2]) < _SAME_M:
            raise ValueError(_MIDDLE)
        _box_room(row)
        _flip(twin)
        row["parts"].insert(ref.index + 1, twin)
        return Ref("box", ref.name, ref.index + 1)
    if ref.kind == "moving":
        source = _subtree(data, ref.name)
        flipped = deepcopy(source)
        for row in flipped:
            _flip_tree_row(row)
        if all(abs(a["pivot_m"][2]) < _SAME_M and _shape(a["parts"]) == _shape(b["parts"])
               for a, b in zip(source, flipped)):
            raise ValueError(_MIDDLE)
        return Ref("moving", _twin_tree(data, ref.name, _flip_tree_row))
    if ref.kind == "part":
        spec = data[ref.name]
        if ref.name not in BOXES or all(abs(spec[f][2]) < _SAME_M for f in
                                        ("center_m", "pivot_m", "elevation_pivot_m") if f in spec):
            raise ValueError(_MIDDLE)
        _flip(spec)
        return ref
    raise _fixed_refusal(ref, "mirrored")


# ---- remove --------------------------------------------------------------------------------


def _goes(data: dict, ref: Ref) -> list[dict]:
    """The moving parts a removal takes."""
    if ref.kind == "moving":
        return _subtree(data, ref.name)
    if ref == ("part", "turret", None):
        roots = [r["name"] for r in _moving(data) if r.get("parent") == HOUSE]
        taken = [row for name in roots for row in _subtree(data, name)]
        return [row for row in _moving(data) if row in taken]
    return []


def removal_takes(document: VehicleDocument, ref: Ref) -> list[str]:
    """What goes along with the row, for the pop-up. Empty: remove without asking."""
    goes = _goes(document.value, ref)
    return [label(row["name"]) for row in goes if ref.kind != "moving" or row["name"] != ref.name]


def _remove(data: dict, ref: Ref) -> Ref | None:
    if ref.kind == "box":
        row = _find(data, ref.name)
        if len(row["parts"]) == 1:
            raise ValueError("A moving part keeps one box. Remove the moving part instead.")
        del row["parts"][ref.index]
        return Ref("moving", ref.name)
    if ref.kind not in ("moving", "part"):
        raise ValueError("Attach points cannot be removed: the game needs them." if ref.kind == "point"
                         else "Only parts and boxes can be removed.")
    if ref == ("part", "chassis", None):
        raise ValueError("Every vehicle keeps its chassis.")
    parent = _find(data, ref.name).get("parent") if ref.kind == "moving" else None
    goes = _goes(data, ref)
    if ref.kind == "part":
        data[ref.name] = None
    if goes:
        _ordered(data, [row for row in _moving(data) if row not in goes])
    if parent == HOUSE:
        return Ref("part", "turret")
    return Ref("moving", parent) if parent else None


# ---- the page's calls ----------------------------------------------------------------------


def _apply(document: VehicleDocument, edit, *args):
    """One undo step. ``change`` works on a copy, so a refusal leaves the vehicle as it was."""
    result = []
    document.change(lambda data: result.append(edit(data, *args)))
    return result[0]


def add_moving(document: VehicleDocument, ref: Ref | None, name: str | None = None) -> Ref:
    """A new moving part with one box at its carrier's tip, carried by the selected row."""
    return _apply(document, _add_moving, ref, name)


def add_box(document: VehicleDocument, ref: Ref) -> Ref:
    return _apply(document, _add_box, ref)


def rename(document: VehicleDocument, ref: Ref, text: str) -> Ref:
    return _apply(document, _rename, ref, text)


def nest(document: VehicleDocument, ref: Ref, carrier: str | None) -> Ref:
    return _apply(document, _nest, ref, carrier)


def copy(document: VehicleDocument, ref: Ref) -> Ref:
    return _apply(document, _copy, ref)


def mirror(document: VehicleDocument, ref: Ref) -> Ref:
    return _apply(document, _mirror, ref)


def remove(document: VehicleDocument, ref: Ref) -> Ref | None:
    """Returns the row to select next."""
    return _apply(document, _remove, ref)


_EDITS = dict(add_moving=lambda data, ref: _add_moving(data, ref, None), add_box=_add_box, copy=_copy,
              mirror=_mirror, remove=_remove)


def refusal(document: VehicleDocument, action: str, ref: Ref) -> str:
    """Why ``action`` is off for the row, or "" when it can run. Changes nothing."""
    try:
        _EDITS[action](deepcopy(document.value), ref)
    except ValueError as err:
        return str(err)
    return ""
