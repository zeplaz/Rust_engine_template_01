"""An editable game vehicle: the grammar RON the engine loads, with undo, drafts and a preview mesh.

``assets/configs/vehicles/grammar/<family>.ron`` is the only vehicle document (STU-VEH-CONTRACT). The
engine reads it at start, so a published change shows after the game restarts. ``mesh`` mirrors
``vehicle_voxel_mesher.rs mesh_vehicle_state``; both are held to one fixture by a test on each side.

Vehicle frame: +X forward, +Y up, +Z right, metres, wheels on Y 0.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import re
import tempfile
import unicodedata
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from . import ron_lite, schemas, vehicle_chamfer
from .paths import repo_root
from .undo_document import UndoDocument
from .vehicle_geometry import HOUSE, MACHINE_KINDS, WORK_TIP, implement_chain, implement_errors, on_house

SCHEMA = "artist_vehicle_v1"
BOXES = ("chassis", "cab", "bed_or_hull", "turret", "barrel")
PARTS = (*BOXES, "wheels", "tracks")
RULES = ("empty", "full", "night", "damaged", "burning", "wreck")
STATES = ("empty", "full", "night", "night_full", "damaged", "burning", "wreck")
COLOURS = ("body", "trim", "glass", "cargo", "charred")
SLOTS = ("body", "trim", "glass", "cargo", "charred")
_ORDER = ("schema_version", "family_id", "kind", "seed", "proportions", *PARTS, "implements",
          "ground_contact_y",
          "voxel_resolution_m", "sockets", "livery", "material_links", "state_rules")
_QUOTED = {"family_id", "length_class", "width_class", "height_class", "camo_pattern_id"}
_OPTIONAL = {"cab", "bed_or_hull", "turret", "barrel", "wheels", "tracks", "collapse_socket", "palette",
             "rotation_deg"}
_SHORT = {"ground_contact_y", "voxel_resolution_m", "faction_tint_mask"}
_BLOCKS = {"proportions", "livery", "state_rules"}
_COMMON_SOCKETS = ("headlights", "taillights", "fire_plume", "smoke_exhaust", "wreck_pivot", "antenna", "hatch")
_KIND_SOCKET = dict(truck="cargo_bed", bus="cargo_bed", train_wagon="cargo_bed", armor="muzzle", ifv="muzzle",
                    spg="muzzle", aa="muzzle", recon="muzzle", **dict.fromkeys(MACHINE_KINDS, WORK_TIP))
IMPLEMENT = "implement:"  # prefix of a mesh quad's part name, so no implement name can shadow a part.


@dataclass(frozen=True)
class Problem:
    text: str
    row: str = ""
    blocks: bool = True


def grammar_dir() -> Path:
    return repo_root() / "assets/configs/vehicles/grammar"


def drafts_root() -> Path:
    return repo_root() / "assets/staging/artist_studio/VehicleShape"


def families() -> list[str]:
    """The game's vehicles and the drafts of new ones."""
    return sorted({p.stem for p in grammar_dir().glob("*.ron")} | {p.stem for p in drafts_root().glob("*.json")})


_ID_LENGTH = 32
_DEVICES = {"con", "prn", "aux", "nul", *(f"{port}{n}" for port in ("com", "lpt") for n in range(1, 10))}


def proposed_name(family: str) -> str:
    """The name offered for a copy of ``family``: ``civ_truck_01`` gives ``Civ truck``."""
    return label(re.sub(r"_\d+$", "", family))


def copy_id(name: str) -> str:
    """The file name a new vehicle called ``name`` gets. ``ValueError`` says why a name is refused."""
    plain = unicodedata.normalize("NFKD", name).encode("ascii", "ignore").decode().lower()
    slug = re.sub(r"[^a-z0-9]+", "_", plain).strip("_").lstrip("0123456789_")[:_ID_LENGTH].rstrip("_")
    if not slug:
        raise ValueError("Type a name with at least one letter.")
    numbered = re.search(r"_\d\d$", slug)
    base = slug[:-3] if numbered else slug
    if base in _DEVICES:
        raise ValueError(f"Windows keeps the name {base} for a device. Pick another.")
    taken = {family.lower() for family in families()}
    if slug in taken:
        raise ValueError(f"There is already a vehicle or draft called {slug}.")
    if numbered:
        return slug
    base = base[:_ID_LENGTH - 3].rstrip("_")
    number = 1
    while f"{base}_{number:02d}" in taken:
        number += 1
    return f"{base}_{number:02d}"


# ---- RON -----------------------------------------------------------------------------------


def _ron(value, key="") -> str:
    if isinstance(value, dict):
        text = "(" + ", ".join(f"{k}: {_ron(v, k)}" for k, v in value.items() if v is not None) + ")"
    elif isinstance(value, (list, tuple)):
        numbers = value and all(type(v) in (int, float) for v in value)
        text = ("(%s)" if numbers else "[%s]") % ", ".join(_ron(v) for v in value)
    elif isinstance(value, float):
        text = repr(value) if key in _SHORT else f"{value + 0.0:.3f}"
        text = "0.000" if text == "-0.000" else text
    elif isinstance(value, str):
        text = json.dumps(value) if key in _QUOTED else value
    else:
        text = str(value)
    return f"Some({text})" if key in _OPTIONAL or key == "middle_fraction" else text


def _implements_ron(rows: list[dict]) -> list[str]:
    lines = ["    implements: ["]
    for row in rows:
        head = [f"name: {json.dumps(row['name'])}"]
        if row.get("parent") is not None:
            head.append(f"parent: Some({json.dumps(row['parent'])})")
        head += [f"{k}: {_ron(row[k], k)}" for k in ("pivot_m", "rest_deg", "range_deg")]
        lines += [f"        ({', '.join(head)}, parts: [",
                  *(f"            {_ron(part)}," for part in row["parts"]), "        ]),"]
    return [*lines, "    ],"]


def to_ron(data: dict) -> str:
    """The shipped file layout: one line per part, socket, colour and state."""
    lines = ["("]
    for key in _ORDER:
        value = data.get(key)
        if value is None:
            continue
        if key == "implements":
            lines += _implements_ron(value) if value else []
        elif key == "material_links":  # Quoted ids, so the library's "Find uses" sees them.
            rows = [f"        {slot}: {json.dumps(pid)}," for slot, pid in value.items()]
            lines += ["    material_links: (", *rows, "    ),"] if rows else []
        elif key == "sockets":
            lines += ["    sockets: [", *(f"        {_ron(row)}," for row in value), "    ],"]
        elif key in _BLOCKS:
            lines += [f"    {key}: (", *(f"        {k}: {_ron(v, k)}," for k, v in value.items()), "    ),"]
        else:
            lines.append(f"    {key}: {_ron(value, key)},")
    return "\n".join([*lines, ")"]) + "\n"


def parse(text: str) -> dict:
    data = ron_lite.loads(text)
    if not isinstance(data, dict):
        raise ValueError("The vehicle file must hold one record.")
    return data


def read_game(family: str) -> tuple[dict, bytes]:
    """The game's file of one vehicle and its bytes. Refused when the vehicle inside has another name."""
    path = grammar_dir() / f"{family}.ron"
    raw = path.read_bytes()
    data = parse(raw.decode("utf-8"))
    if (inside := data.get("family_id")) != family:
        raise ValueError(f"The file is named {family} but the vehicle inside it is called {inside or 'nothing'}. "
                         "Give both the same name.")
    return data, raw


# ---- paint ---------------------------------------------------------------------------------


def materials() -> list[tuple[str, str]]:
    """``(name, id)`` of every material of the library, by name. Two alike names get their id added."""
    from . import material_library as ml
    from . import material_profiles as mp

    library = ml.MaterialLibrary()
    rows = library._rows()
    named = [(str((rows.get(pid) or {}).get("label") or mp._profile_label(pid)), pid) for pid in library.ids()]
    seen = [name for name, _ in named]
    return sorted((f"{name} ({pid})" if seen.count(name) > 1 else name, pid) for name, pid in named)


def material_colour(pid: str) -> list[float]:
    """The one colour a material gives a vehicle: the average of its saved picture."""
    from PIL import Image

    from .material_library import MaterialLibrary

    library = MaterialLibrary()
    if pid not in library.ids():
        raise ValueError("That material is no longer in the library.")
    pixel = library.albedo(pid).resize((1, 1), Image.Resampling.BOX).getpixel((0, 0))
    return [round(c / 255, 3) for c in pixel]


# ---- shape ---------------------------------------------------------------------------------

_F = np.float32


def _snap(value, res):
    """Rust ``(v / res).round() * res`` in f32: halves round away from zero."""
    q = np.asarray(value, _F) / _F(res)
    return (np.sign(q) * np.floor(np.abs(q) + _F(.5))).astype(_F) * _F(res)


def _colour(data, slot, palette):
    livery = data["livery"]
    if palette in ("charred", "scorch"):
        r, g, b, *a = livery.get("charred") or [0, 0, 0, 0]
        return [min(1, r * .7 + .15), min(1, g * .5), min(1, b * .4), *a] if palette == "scorch" else [r, g, b, *a]
    if slot == "cargo":
        return livery["cargo"] if any(livery.get("cargo") or ()) else livery["trim"]
    if slot == "charred":
        return livery["charred"] if any(livery.get("charred") or ()) else [.1, .09, .08, 1.0]
    return livery["body" if slot == "faction" else slot]


def _chamfers_apply(data, part) -> bool:
    chamfers = part.get("chamfers") or []
    if not chamfers or int(data.get("schema_version", 1)) < 2:
        return False
    return vehicle_chamfer.chamfer_problem(chamfers, part["size_m"]) is None


def _chamfer_box(out, centre, size, colour, bend, chamfers, res):
    """Exposed faces of the voxels a chamfer leaves. Same cut as the engine mesher."""
    lo, hi = _bounds(centre, size, bend)
    span = np.maximum(hi - lo, res)
    counts = [max(1, int(round(float(span[i]) / res))) for i in range(3)]
    step = span / np.array(counts, _F)
    size_m = [float(span[i]) for i in range(3)]

    def kept(x, y, z):
        if min(x, y, z) < 0 or x >= counts[0] or y >= counts[1] or z >= counts[2]:
            return False
        local = ((x + 0.5) * step[0], (y + 0.5) * step[1], (z + 0.5) * step[2])
        return vehicle_chamfer.chamfer_keeps(local, size_m, chamfers)

    faces = (
        ((0, 1, 0), (1, 0, 0), lambda x, y, z: kept(x, y + 1, z), True),
        ((0, -1, 0), (1, 0, 0), lambda x, y, z: kept(x, y - 1, z), False),
        ((0, 0, 1), (1, 0, 0), lambda x, y, z: kept(x, y, z + 1), True),
        ((0, 0, -1), (1, 0, 0), lambda x, y, z: kept(x, y, z - 1), False),
        ((1, 0, 0), (0, 0, 1), lambda x, y, z: kept(x + 1, y, z), True),
        ((-1, 0, 0), (0, 0, 1), lambda x, y, z: kept(x - 1, y, z), False),
    )
    for x in range(counts[0]):
        for y in range(counts[1]):
            for z in range(counts[2]):
                if not kept(x, y, z):
                    continue
                a = lo + step * np.array((x, y, z), _F)
                b = a + step
                for normal, _axis, blocked, _positive in faces:
                    if blocked(x, y, z):
                        continue
                    # Four corners of this voxel face, ordered so the normal points out.
                    if normal[1] > 0:
                        corners = ((a[0], b[1], a[2]), (b[0], b[1], a[2]), (b[0], b[1], b[2]), (a[0], b[1], b[2]))
                    elif normal[1] < 0:
                        corners = ((a[0], a[1], b[2]), (b[0], a[1], b[2]), (b[0], a[1], a[2]), (a[0], a[1], a[2]))
                    elif normal[2] > 0:
                        corners = ((a[0], b[1], b[2]), (b[0], b[1], b[2]), (b[0], a[1], b[2]), (a[0], a[1], b[2]))
                    elif normal[2] < 0:
                        corners = ((b[0], b[1], a[2]), (a[0], b[1], a[2]), (a[0], a[1], a[2]), (b[0], a[1], a[2]))
                    elif normal[0] > 0:
                        corners = ((b[0], b[1], a[2]), (b[0], a[1], a[2]), (b[0], a[1], b[2]), (b[0], b[1], b[2]))
                    else:
                        corners = ((a[0], b[1], b[2]), (a[0], a[1], b[2]), (a[0], a[1], a[2]), (a[0], b[1], a[2]))
                    out.append((np.array(corners, _F), normal, colour))


def _bounds(centre, size, bend):
    half = size * _F(.5)
    lo, hi = centre - half, centre + half
    if bend > 0:
        hi[1] *= _F(1 - bend * .15)
        lo[0] += _F(bend * .05) * size[0]
    return lo, hi


def _round(sides):
    turn = 2 * np.pi * np.arange(sides) / sides
    return np.stack([np.cos(turn), np.sin(turn)], 1) * .5


def _belt(length, height):
    """``belt_profile``: straight runs with half circles at both ends, in a unit square."""
    end = min(1.0, height / length)
    out = []
    for side in (-.5, .5):
        turn = np.pi * (side + np.arange(BELT_END_STEPS + 1) / BELT_END_STEPS)
        out.append(np.stack([-side * (1 - end) + np.cos(turn) * .5 * end, np.sin(turn) * .5], 1))
    return np.concatenate(out)


def _prism(out, centre, size, colour, bend, axis, profile):
    """``solid_prism``: a rounded part in the space of a box. Axis 2 for wheels and belts, 0 for barrels."""
    lo, hi = _bounds(centre, size, bend)
    n = len(profile)
    rings = []
    for w in (-.5, .5):
        unit = np.empty((n, 3))
        unit[:, axis], unit[:, 1], unit[:, 2 - axis] = w, profile[:, 1], profile[:, 0]
        rings.append(np.asarray(lo + (hi - lo) * (unit + .5), _F))
    i = np.arange(n // 2 - 1)
    caps = np.stack([i, i + 1, n - 2 - i, n - 1 - i], 1)
    k = np.arange(n)
    j = (k + 1) % n
    sides = np.stack([rings[0][k], rings[0][j], rings[1][j], rings[1][k]], 1)
    normals = _cross(sides[:, 1] - sides[:, 0], sides[:, 2] - sides[:, 0])
    normals = normals / np.maximum(np.linalg.norm(normals, axis=1), 1e-9)[:, None]
    inward = (normals * ((sides[:, 0] + sides[:, 2]) / 2 - (lo + hi) / 2)).sum(1) < 0
    normals[inward] *= -1
    quads = np.concatenate([rings[0][caps], rings[1][caps], sides])
    ends = [tuple(sign * int(a == axis) for a in range(3)) for sign in (-1, 1)]
    named = [ends[0]] * len(caps) + [ends[1]] * len(caps) + [tuple(v) for v in normals.astype(float).tolist()]
    facing = np.concatenate([np.repeat(np.array(ends, float), len(caps), 0), normals.astype(float)])
    _wound(out, quads, facing, named, colour)


def _cross(a, b):
    """``np.cross`` of rows of three, without its per-call overhead."""
    return np.stack([a[..., 1] * b[..., 2] - a[..., 2] * b[..., 1], a[..., 2] * b[..., 0] - a[..., 0] * b[..., 2],
                     a[..., 0] * b[..., 1] - a[..., 1] * b[..., 0]], -1)


def _wound(out, quads, facing, named, colour):
    """Append quads, each turned so its winding agrees with its normal."""
    turn = (_cross(quads[:, 1] - quads[:, 0], quads[:, 2] - quads[:, 0]) * facing).sum(1) < 0
    quads[turn] = quads[turn][:, [0, 3, 2, 1]]
    out.extend((p, normal, colour) for p, normal in zip(quads, named))


_BOX_FACES = np.array([(0, 1, 2, 3), (7, 6, 5, 4), (3, 2, 6, 7), (1, 0, 4, 5), (1, 5, 6, 2), (0, 3, 7, 4)])
_BOX_NORMALS = ((0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1), (1, 0, 0), (-1, 0, 0))
_BOX_FACING = np.array(_BOX_NORMALS, float)


def _box(out, centre, size, colour, bend=0.0):
    lo, hi = _bounds(centre, size, bend)
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    c = np.array([(x0, y1, z0), (x1, y1, z0), (x1, y1, z1), (x0, y1, z1),
                  (x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1)], _F)
    _wound(out, c[_BOX_FACES], _BOX_FACING, _BOX_NORMALS, colour)


def _socket(data, name):
    return next((s["translation_m"] for s in data["sockets"] if s["name"] == name), None)


# As in the engine's mesher.
TYRE_SIDES, SMALL_ROUND_SIDES, BELT_END_STEPS, ROAD_WHEEL_PROUD_M = 20, 8, 4, .04
LAMPS = dict(headlights=[1.0, .93, .7, 1.0], taillights=[.95, .08, .05, 1.0])


def _lamps(out, data, res, lit):
    """``emit_lamps``: a pair at each lit point, from inside the outermost hull face to beyond it."""
    for name in lit:
        at = _socket(data, name)
        if name not in LAMPS or not at:
            continue
        side = -1 if at[0] < 0 else 1
        hull = max(0, *(side * _snap(p["center_m"][0], res) + _snap(max(p["size_m"][0], res), res) * _F(.5)
                        for p in map(data.get, ("chassis", "cab", "bed_or_hull")) if p))
        inner, outer = hull - _F(.1), max(hull + _F(.15), _F(side * at[0]))
        first = len(out)
        for lamp in (-1, 1):
            _box(out, np.array((side * (inner + outer) * _F(.5), at[1],
                                at[2] + lamp * _F(data["proportions"]["width_m"]) * _F(.34)), _F),
                 np.array((outer - inner, .4, .5), _F), LAMPS[name])
        out[first:] = [(*quad, "lights") for quad in out[first:]]


def _angles(data: dict, angles: dict | None) -> dict[str, float]:
    """Degrees of every implement: its rest angle unless ``angles`` names it."""
    rows = {row["name"]: row for row in data.get("implements") or []}
    out = {name: row["rest_deg"] for name, row in rows.items()}
    for name, deg in (angles or {}).items():
        if name not in rows:
            raise ValueError(f"No implement is called {name}.")
        low, high = rows[name]["range_deg"]
        if not low <= deg <= high:
            raise ValueError(f"{name}: {deg:g} degrees is outside {low:g} to {high:g}.")
        out[name] = deg
    return out


def _carried(data: dict, name: str, angles: dict, points, normal):
    """Turn a box of implement ``name`` about its own pivot, then about each carrier's."""
    for row in implement_chain(data, name):
        if angle := math.radians(angles[row["name"]]):
            points = _about(points, row["pivot_m"], 2, angle)
            normal = _about(normal, 0, 2, angle)
    return points, normal


def _implement_box(data, part, res, colour, bend) -> list[tuple]:
    box: list[tuple] = []
    shape = (_snap(part["center_m"], res), _snap(np.maximum(np.array(part["size_m"], _F), _F(res)), res),
             colour, bend)
    if _chamfers_apply(data, part):
        _chamfer_box(box, *shape, part.get("chamfers") or [], res)
    else:
        _box(box, *shape)
    return box


def implement_faces(data: dict, state: str) -> dict[str, list[int]]:
    """How many faces each box of each implement has in ``mesh``: six, or more when chamfered."""
    rules = data["state_rules"]
    rule = rules["night" if state == "night_full" else state]
    res = max(data["voxel_resolution_m"], .05)
    bend = min(1.0, max(0.0, rule.get("bend_factor", 0.0))) * .3
    return {row["name"]: [len(_implement_box(data, part, res, None, bend)) if _chamfers_apply(data, part) else 6
                          for part in row["parts"]]
            for row in data.get("implements") or [] if row["name"] != "cargo_load"}


def _implements(out, data, res, palette, angles, bend):
    """Implement boxes, snapped and bent like hull boxes at angle 0, then posed."""
    for row in data.get("implements") or []:
        name = row["name"]
        if name == "cargo_load":
            continue
        for part in row["parts"]:
            colour = _colour(data, part.get("color_slot", "body"), palette)
            box = _implement_box(data, part, res, colour, bend)
            if not box:
                continue
            corners, normals = _carried(data, name, angles, np.array([q[0] for q in box]),
                                        np.array([q[1] for q in box]))
            out.extend((c, n, colour, IMPLEMENT + name) for c, n in zip(np.asarray(corners, _F), normals))


def work_tip(data: dict, angles: dict | None = None, yaw: float = 0.0) -> list[float] | None:
    """Where dust starts: the ``work_tip`` point carried by the last implement and the upper body."""
    at, rows = _socket(data, WORK_TIP), data.get("implements")
    if not at or not rows:
        return at
    name = rows[-1]["name"]
    point, _normal = _carried(data, name, _angles(data, angles), np.array(at, float), np.zeros(3))
    if yaw and on_house(data, name):
        point = _about(point, data["turret"]["pivot_m"], 1, yaw)
    return [float(v) for v in point]


def _shoes(out, run, tall, ground, z, distance):
    """Unwrapped belt distance follows the same two runs and semicircles as the game."""
    vec = lambda *v: np.array(v, _F)
    r = tall * .5
    straight = max(0., run - tall)
    half = straight + np.pi * r
    count = min(256, max(8, round(2 * half / .22)))
    pitch = 2 * half / count
    for i in range(count):
        s = (i * pitch + distance) % (2 * half)
        sign = 1 if s < half else -1
        u = s % half
        angle = max(0., u - straight) / r
        sn, cs = np.sin(angle), np.cos(angle)
        c = vec(sign * (min(u, straight) - straight / 2 + r * sn), ground + r + sign * r * cs, z)
        a = vec(cs, -sn, 0) * (sign * min(pitch, r) * .31)
        b = vec(sn, cs, 0) * (sign * r * .16)
        points = np.array([c-a, c-a-b, c+a-b, c+a])
        points[:, 1] = points[:, 1].clip(ground, ground + tall)
        out.append((points if z > 0 else points[::-1], (0, 0, 1 if z > 0 else -1), [.17, .16, .13, 1.]))


def _rubber(c):
    return [*(v * .52 for v in c[:3]), c[3]]


def mesh(data: dict, state: str, angles: dict | None = None, *, travel_m=None) -> list[tuple]:
    """Quads ``(corners, normal, rgba, part)`` in the engine's order for one state.

    ``angles`` sets implements in degrees; those not named stay at rest.
    """
    angles = _angles(data, angles)
    rules = data["state_rules"]
    rule = rules["night" if state == "night_full" else state]
    parts = list(rule["parts"])
    if state == "night_full":
        parts += [p for p in rules["full"]["parts"] if p not in parts]
    drop = {*rule.get("drop_parts", ()), *(("turret", "barrel", "cab") if state == "wreck" else ())}
    res = max(data["voxel_resolution_m"], .05)
    bend = min(1.0, max(0.0, rule.get("bend_factor", 0.0)))
    palette = rule.get("palette")
    ground = data["ground_contact_y"]
    out: list[tuple] = []
    vec = lambda *v: np.array(v, _F)
    for name in parts:
        part = data.get(name)
        if name in drop or (part is None and name != "cargo"):
            continue
        first = len(out)
        if name == "cargo":
            bed = _socket(data, "cargo_bed")
            load = next((r for r in data.get("implements", []) if r["name"] == "cargo_load"), None)
            if bed and load:
                for item in load["parts"]:
                    _box(out, _snap(item["center_m"], res), _snap(np.maximum(item["size_m"], res), res),
                         _colour(data, item.get("color_slot", "body"), palette))
            elif bed:
                p = data["proportions"]
                _box(out, _snap(vec(*bed) + vec(0, .35, 0), res),
                     _snap(vec(_F(p["length_m"]) * _F(.35), .7, _F(p["width_m"]) * _F(.7)), res),
                     _colour(data, "cargo", palette))
            out[first:] = [(*quad, name) for quad in out[first:]]
            continue
        colour = _colour(data, part.get("color_slot", "body"), palette)
        if name in BOXES:
            least = res * .5 if name == "barrel" else res
            amount = (.45 if state == "wreck" else bend) if name == "turret" else bend * .3 if name == "barrel" else bend
            shape = (_snap(part["center_m"], res), _snap(np.maximum(vec(*part["size_m"]), _F(least)), res),
                     colour, amount)
            if name == "barrel":
                _prism(out, *shape, 0, _round(SMALL_ROUND_SIDES))
            elif _chamfers_apply(data, part):
                _chamfer_box(out, *shape, part.get("chamfers") or [], res)
            else:
                _box(out, *shape)
        elif name == "wheels":
            radius, gap = _F(part["diameter_m"]) * _F(.5), _F(part["axle_spacing_m"])
            axles = max(1, part["count"] // 2)
            start = -(gap * _F(axles - 1)) * _F(.5)
            for i in range(axles):
                for side in (-1, 1):
                    # Not snapped to the voxel size: that would lift small wheels off the ground.
                    index = 2 * part.get("middle_fraction", .5) if axles == 3 and i == 1 else i
                    centre = vec(start + gap * _F(index), _F(ground) + radius, side * _F(part["track_width_m"]))
                    first_face = len(out)
                    for offset, diameter, width, paint, sides in [
                        (0, 2, .7, _rubber(colour), TYRE_SIDES),
                        (0, 1.28, .76, _colour(data, "body", palette), 8),
                        (0, .56, .82, colour, 8),
                        (.45, .17, .84, _rubber(colour), 8),
                    ]:
                        _prism(out, centre + vec(0, offset * radius, 0), vec(diameter, diameter, width) * radius,
                               paint, bend * .5, 2, _round(sides))
                    if travel_m and state != "wreck":
                        a = -travel_m / radius
                        c, s = np.cos(a), np.sin(a)
                        rot = np.array([[c, s, 0], [-s, c, 0], [0, 0, 1]])
                        out[first_face:] = [((v - centre) @ rot + centre, tuple(n @ rot), paint)
                                            for v, n, paint in out[first_face:]]
        else:
            run, tall = _F(part["run_length_m"]), _F(part["height_m"])
            wheels = max(1, part["road_wheels"])
            span = run * _F(.8)
            step = span / _F(wheels - 1) if wheels > 1 else _F(0)
            for side in (-1, 1):
                z = side * _F(part["track_width_m"])
                wide = max(res, .2)
                _prism(out, vec(0, _F(ground) + tall * _F(.5), z), vec(run, tall, wide), _rubber(colour), bend * .4,
                       2, _belt(run, tall))
                if travel_m is not None and state != "wreck":
                    _shoes(out, run, tall, ground, z + side * ((wide + ROAD_WHEEL_PROUD_M + .025) / 2 + .003), travel_m)
                for i in range(wheels):
                    centre = vec(-span * _F(.5) + step * _F(i) if wheels > 1 else 0, _F(ground) + tall * _F(.43), z)
                    d = min(tall * _F(.72), step * _F(.93) if wheels > 1 else tall)
                    depth = wide + ROAD_WHEEL_PROUD_M
                    _prism(out, centre, vec(d, d, depth), colour, 0., 2, _round(SMALL_ROUND_SIDES))
                    _prism(out, centre, vec(d * .53, d * .53, depth + .025), _colour(data, "body", palette),
                           0., 2, _round(SMALL_ROUND_SIDES))
                    if travel_m is not None and state != "wreck":
                        bolts = max(3, round(np.pi * d / .22))
                        for j in range(bolts):
                            angle = 2 * np.pi * j / bolts - travel_m * 2 / d
                            sn, cs = np.sin(angle), np.cos(angle)
                            c = centre + vec(cs * d * .18, sn * d * .18, side * ((depth + .025) / 2 + .003))
                            a, b = vec(cs, sn, 0) * d * .045, vec(-sn, cs, 0) * d * .045
                            points = np.array([c-a-b, c+a-b, c+a+b, c-a+b])
                            out.append((points if side > 0 else points[::-1], (0, 0, side), [.028, .032, .025, 1.]))
        out[first:] = [(*quad, name) for quad in out[first:]]
    if state != "wreck":  # A wreck has lost its implements.
        _implements(out, data, res, palette, angles, bend * .3)
    if "turret" in drop or "turret" not in parts:  # What the upper body carries goes with it.
        out = [q for q in out if not (q[3].startswith(IMPLEMENT) and on_house(data, q[3][len(IMPLEMENT):]))]
    _lamps(out, data, res, rule.get("lit_sockets", ()))
    pivot = _socket(data, "wreck_pivot")
    if state == "wreck" and pivot:
        for p, *_rest in out:
            p[:, 1] = _F(ground) + (p[:, 1] - _F(ground)) * _F(.45) + _F((pivot[1] - ground) * .1)
            p[:, 0] += (_F(pivot[0]) - p[:, 0]) * _F(.08)
    return out


# ---- pose ----------------------------------------------------------------------------------


def _about(points, pivot, axis: int, angle: float):
    """Turn points about ``pivot``: axis 1 is Bevy's ``from_rotation_y``, axis 2 ``from_rotation_z``."""
    i, j = (2, 0) if axis == 1 else (0, 1)
    cos, sin = math.cos(angle), math.sin(angle)
    at = np.asarray(points, float) - pivot
    out = at.copy()
    out[..., i] = at[..., i] * cos - at[..., j] * sin
    out[..., j] = at[..., i] * sin + at[..., j] * cos
    return out + pivot


def pose(data: dict, quads: list[tuple], yaw: float = 0.0, pitch: float = 0.0) -> list[tuple]:
    """``part_pose``: the turret turned ``yaw`` (+ is left) and the gun raised ``pitch``, in radians.

    Returns new quads and leaves ``data`` and ``quads`` alone. The gun turns with the turret.
    """
    out = [tuple(q) for q in quads]
    if not (yaw or pitch):
        return out
    turns = any(q[3] == "turret" for q in quads)
    by_part: dict[str, list[int]] = {}
    for i, q in enumerate(quads):
        by_part.setdefault(q[3], []).append(i)
    for part, rows in by_part.items():
        moves = []
        if part == "barrel" and pitch:
            moves.append((data["barrel"]["elevation_pivot_m"], 2, pitch))
        carried = part.startswith(IMPLEMENT) and on_house(data, part[len(IMPLEMENT):])
        if (part in ("turret", "barrel") or carried) and turns and yaw:
            moves.append((data["turret"]["pivot_m"], 1, yaw))
        if not moves:
            continue
        corners = np.array([quads[i][0] for i in rows], float)
        normals = np.array([quads[i][1] for i in rows], float)
        for pivot, axis, angle in moves:
            corners = _about(corners, pivot, axis, angle)
            normals = _about(normals, 0, axis, angle)
        for i, c, n in zip(rows, corners, normals):
            out[i] = (c, n, quads[i][2], part)
    return out


def gun_in_hull(quads: list[tuple]) -> bool:
    """Whether the gun cuts into a hull box. Touching faces do not count."""
    def boxes(*names):
        for name in names:
            own = [q for q in quads if q[3] == name]
            if name != "barrel" and len(own) > 6:  # A chamfered hull counts as the box around it.
                points = np.concatenate([q[0] for q in own])
                lo, hi = points.min(0), points.max(0)
                whole: list[tuple] = []
                _box(whole, (lo + hi) / 2, hi - lo, None)
                yield whole
                continue
            faces = 6 if name != "barrel" else max(1, len(own))  # The barrel is one rounded shape.
            yield from (own[i:i + faces] for i in range(0, len(own), faces))

    def shape(box):
        points = np.concatenate([q[0] for q in box]).astype(float)
        edges = [q[0][i] - q[0][0] for q in box for i in (1, 3)]
        return points, np.array([q[1] for q in box], float), np.array(edges, float)

    def cut(a, b):
        (p, p_faces, p_edges), (q, q_faces, q_edges) = shape(a), shape(b)
        axes = np.concatenate([p_faces, q_faces, np.cross(p_edges[:, None], q_edges[None]).reshape(-1, 3)])
        length = np.linalg.norm(axes, axis=1)
        axes = axes[length > 1e-6] / length[length > 1e-6, None]
        s, t = p @ axes.T, q @ axes.T
        return bool(np.all(np.minimum(s.max(0), t.max(0)) - np.maximum(s.min(0), t.min(0)) > 1e-3))

    return any(cut(gun, hull) for gun in boxes("barrel") for hull in boxes("chassis", "cab", "bed_or_hull"))


# ---- document ------------------------------------------------------------------------------


class VehicleDocument(UndoDocument):
    def __init__(self, data: dict, *, source: str, draft: bool = False):
        super().__init__(data)
        self.family = data["family_id"]
        self.source = source  # sha256 of the published file this work started from; "" for a new copy.
        self.published = parse(self.path.read_text(encoding="utf-8")) if self.path.is_file() else {}
        self._saved = json.dumps(self.value)
        self.from_draft = draft

    @property
    def path(self) -> Path:
        return grammar_dir() / f"{self.value['family_id']}.ron"

    @property
    def draft_path(self) -> Path:
        return drafts_root() / f"{self.family}.json"

    @classmethod
    def open(cls, family: str) -> "VehicleDocument":
        """The saved draft when there is one, else the game's file."""
        path = grammar_dir() / f"{family}.ron"
        draft = drafts_root() / f"{family}.json"
        game = read_game(family) if path.is_file() or not draft.is_file() else None
        if draft.is_file():
            raw = json.loads(draft.read_text(encoding="utf-8"))
            if not isinstance(raw, dict) or raw.get("schema") != SCHEMA or raw["vehicle"].get("family_id") != family:
                raise ValueError(f"The draft of {family} is damaged: {draft.name}")
            return cls(raw["vehicle"], source=raw["source"], draft=True)
        data, raw = game
        return cls(data, source=_sha(raw))

    @property
    def new_file(self) -> bool:
        """A copy that was never published."""
        return not self.source

    def copy(self, name: str) -> "VehicleDocument":
        """This vehicle as shown, unsaved edits included, saved as the draft of a new one."""
        data = {**self.value, "family_id": copy_id(name)}
        other = type(self)(data, source="")
        other.save_draft()
        return other

    @property
    def dirty(self) -> bool:
        return json.dumps(self.value) != self._saved

    @property
    def changed_elsewhere(self) -> bool:
        """The game's file is no longer the one this work started from."""
        if self.new_file:
            return self.path.is_file()
        return not self.path.is_file() or _sha(self.path.read_bytes()) != self.source

    # ---- edits ---------------------------------------------------------------------------

    def set_part(self, name: str, key: str, value, axis: int | None = None) -> bool:
        def mutate(data):
            if axis is None:
                data[name][key] = value
            else:
                data[name][key][axis] = float(value)
        return self.change(mutate)

    def set_socket(self, name: str, axis: int, value: float) -> bool:
        def mutate(data):
            next(s for s in data["sockets"] if s["name"] == name)["translation_m"][axis] = float(value)
        return self.change(mutate)

    def paint_from(self, slot: str, pid: str) -> bool:
        """Give one of the vehicle's colours the colour of a material, and remember which."""
        rgb = material_colour(pid)

        def mutate(data):
            data["livery"][slot] = [*rgb, (data["livery"].get(slot) or (0, 0, 0, 1.0))[3]]
            data.setdefault("material_links", {})[slot] = pid
        return self.change(mutate)

    def set_colour(self, slot: str, value: list[float] | None = None) -> bool:
        """Forget the material of a colour and, with ``value``, set the artist's own colour."""
        def mutate(data):
            if value is not None:
                data["livery"][slot] = value
            data.get("material_links", {}).pop(slot, None)
            if not data.get("material_links"):
                data.pop("material_links", None)
        return self.change(mutate)

    def set_value(self, group: str, key: str, value) -> bool:
        return self.change(lambda data: data[group].__setitem__(key, value) if group else data.__setitem__(key, value))

    def resize(self, key: str, metres: float) -> bool:
        """Scale the whole vehicle along one axis: parts, running gear and attach points."""
        if not metres > 0:
            raise ValueError("Size must be above zero.")
        axis = dict(length_m=0, height_m=1, width_m=2)[key]
        scale = metres / self.value["proportions"][key]

        def mutate(data):
            data["proportions"][key] = float(metres)
            for name in BOXES:
                if part := data.get(name):
                    for field in ("size_m", "center_m", "pivot_m", "elevation_pivot_m"):
                        if field in part:
                            part[field][axis] = round(part[field][axis] * scale, 3)
            for socket in data["sockets"]:
                socket["translation_m"][axis] = round(socket["translation_m"][axis] * scale, 3)
            for row in data.get("implements") or []:
                row["pivot_m"][axis] = round(row["pivot_m"][axis] * scale, 3)
                for part in row["parts"]:
                    for field in ("size_m", "center_m"):
                        part[field][axis] = round(part[field][axis] * scale, 3)
            gear = {"length_m": (("wheels", "axle_spacing_m"), ("tracks", "run_length_m")),
                    "width_m": (("wheels", "track_width_m"), ("tracks", "track_width_m")),
                    "height_m": (("wheels", "diameter_m"), ("tracks", "height_m"))}[key]
            for name, field in gear:
                if data.get(name):
                    data[name][field] = round(data[name][field] * scale, 3)
        return self.change(mutate)

    def add_part(self, name: str) -> bool:
        if self.value.get(name) is not None:
            raise ValueError("The vehicle already has this part.")
        p = self.value["proportions"]
        length, wide, tall = p["length_m"], p["width_m"], p["height_m"]
        box = lambda size, centre, slot, **more: dict(
            size_m=[round(v, 3) for v in size], center_m=[round(v, 3) for v in centre], **more, color_slot=slot)
        new = {
            "cab": lambda: box((length * .25, tall * .5, wide * .9), (length * .3, tall * .5, 0), "trim"),
            "bed_or_hull": lambda: box((length * .55, tall * .4, wide * .85), (-length * .12, tall * .4, 0), "body"),
            "turret": lambda: box((length * .2, tall * .3, wide * .5), (0, tall * .7, 0), "body",
                                  pivot_m=[0.0, round(tall * .55, 3), 0.0]),
            "barrel": lambda: box((length * .4, .22, .22), (length * .2, tall * .7, 0), "trim",
                                  elevation_pivot_m=[0.0, round(tall * .7, 3), 0.0]),
            "wheels": lambda: dict(count=4, diameter_m=.9, axle_spacing_m=round(length * .5, 3),
                                   track_width_m=round(wide * .42, 3), color_slot="trim"),
            "tracks": lambda: dict(run_length_m=round(length * .85, 3), road_wheels=6, height_m=.55,
                                   track_width_m=round(wide * .48, 3), color_slot="trim"),
        }[name]()

        def mutate(data):
            data[name] = new
            for state, rule in data["state_rules"].items():
                if name not in rule["parts"] and not (state == "wreck" and name in ("cab", "turret", "barrel")):
                    rule["parts"].append(name)
        return self.change(mutate)

    def remove_part(self, name: str) -> bool:
        if name == "chassis":
            raise ValueError("Every vehicle keeps its chassis.")
        return self.change(lambda data: data.__setitem__(name, None))

    # ---- checks --------------------------------------------------------------------------

    def problems(self) -> list[Problem]:
        """What the engine or the format would refuse, then what would look wrong in the game."""
        data, out = self.value, []
        add = lambda text, row="", blocks=True: out.append(Problem(text, row, blocks))
        if links := data.get("material_links"):
            known = {pid for _, pid in materials()}
            for slot, pid in links.items():
                if pid not in known:
                    add(f"The {slot} colour came from {pid}, which is no longer in the material library.", slot, False)
        clean = {k: v for k, v in data.items() if v is not None}
        for error in sorted(schemas.vehicle_grammar_errors(clean), key=lambda e: list(map(str, e.absolute_path))):
            where = [str(p) for p in error.absolute_path]
            row = where[0] if where else ""
            if row == "sockets" and len(where) > 1:
                row = data["sockets"][int(where[1])]["name"]
            add(f"{' '.join(where).replace('_', ' ')}: {error.message}", row)
        if any(p.blocks for p in out):
            return out
        for text in implement_errors(data):
            add(text, "implements")
        if not (data.get("wheels") or data.get("tracks")):
            add("Add wheels or tracks, so the vehicle stands on the ground.")
        have = {s["name"] for s in data["sockets"]}
        for name in (*_COMMON_SOCKETS, _KIND_SOCKET.get(data["kind"])):
            if name and name not in have:
                add(f"The attach point {name.replace('_', ' ')} is missing.")
        for name in BOXES:
            if data.get(name) and min(data[name]["size_m"]) <= 0:
                add(f"{label(name)} needs a size above zero.", name)
            chamfers = (data.get(name) or {}).get("chamfers") or []
            if chamfers and int(data.get("schema_version", 1)) < 2:
                add("A chamfer needs schema version 2.", name)
            elif chamfers and (why := vehicle_chamfer.chamfer_problem(chamfers, data[name]["size_m"])):
                add(why, name)
        for row in data.get("implements") or []:
            for part in row.get("parts") or []:
                chamfers = part.get("chamfers") or []
                if chamfers and int(data.get("schema_version", 1)) < 2:
                    add("A chamfer needs schema version 2.", row["name"])
                elif chamfers and (why := vehicle_chamfer.chamfer_problem(chamfers, part["size_m"])):
                    add(why, row["name"])
        if any(p.blocks for p in out):
            return out
        front, back = _socket(data, "headlights")[0], _socket(data, "taillights")[0]
        if not front > 0 > back:
            add("Headlights go ahead of the middle and taillights behind it, or the vehicle drives backwards.",
                "headlights" if front <= 0 else "taillights")
        if data.get("cab") and data["cab"]["center_m"][0] < 0 and front > 0:
            add("The cab is behind the middle.", "cab", False)
        quads = mesh(data, "empty")
        turns = range(0, 360, 5) if data.get("turret") else (0,)
        if any(gun_in_hull(pose(data, quads, math.radians(yaw))) for yaw in turns):
            add("The level gun passes through the hull. Raise the gun or lower the hull.", "barrel", False)
        points = np.concatenate([q[0] for q in quads])
        sunk = [q[3] for q in quads if q[3].startswith(IMPLEMENT) and q[0][:, 1].min() < data["ground_contact_y"] - .01]
        for name in dict.fromkeys(sunk):
            add(f"{label(name[len(IMPLEMENT):])} goes below the ground at rest.", "implements")
        if abs(float(points[:, 1].min()) - data["ground_contact_y"]) > data["voxel_resolution_m"] * 1.5:
            add("The lowest part does not touch the ground.", "wheels" if data.get("wheels") else "tracks")
        real = points.max(0) - points.min(0)
        for axis, key, name in ((0, "length_m", "long"), (2, "width_m", "wide")):
            want = data["proportions"][key]
            if abs(real[axis] - want) > max(.6, want * .15):
                add(f"The parts are {real[axis]:.1f} m {name} and the vehicle's size says {want:g} m.", "", False)
        return out

    def changes(self) -> list[str]:
        """What publishing would alter, in reading order."""
        if not self.published:
            return [f"New vehicle: {self.family}"]
        out = []

        def walk(old, new, path):
            if isinstance(old, dict) and isinstance(new, dict):
                for key in dict.fromkeys((*old, *new)):
                    walk(old.get(key), new.get(key), (*path, key))
            elif old != new:
                name = " ".join(label(p) if p in PARTS else p.replace("_m", "").replace("_", " ") for p in path)
                show = lambda v: "none" if v is None else f"{v:g}" if isinstance(v, float) else (
                    " × ".join(f"{n:g}" for n in v) if isinstance(v, list) and all(type(n) is float for n in v)
                    else "yes" if isinstance(v, dict) else ", ".join(map(str, v)) if isinstance(v, list) else str(v))
                out.append(f"{name}: {show(old)} → {show(new)}")

        keyed = lambda data: {**{k: v for k, v in data.items() if k not in ("sockets", "implements", "material_links")},
                              "material of": data.get("material_links") or {},
                              "implement": {r["name"]: r for r in data.get("implements") or ()},
                              "point": {s["name"]: s["translation_m"] for s in data.get("sockets", ())}}
        walk(keyed(self.published), keyed(self.value), ())
        return out

    # ---- files ---------------------------------------------------------------------------

    def save_draft(self) -> Path:
        _write(self.draft_path, json.dumps(dict(schema=SCHEMA, source=self.source, vehicle=self.value), indent=2) + "\n")
        self._saved = json.dumps(self.value)
        self.from_draft = True
        return self.draft_path

    def discard_draft(self) -> "VehicleDocument | None":
        """Forget the draft and return the game's own version; ``None`` when that deletes a new copy."""
        self.draft_path.unlink(missing_ok=True)
        if self.new_file and not self.path.is_file():
            return None
        return type(self).open(self.family)

    def publish(self, *, replace_newer: bool = False) -> Path:
        """Write the game's file. The engine loads it at the next start."""
        if blocked := [p for p in self.problems() if p.blocks]:
            raise ValueError(blocked[0].text)
        if self.changed_elsewhere and not replace_newer:
            raise ValueError("The game's file changed after this work started.")
        text = to_ron(self.value)
        if parse(text) != parse(to_ron(parse(text))):
            raise ValueError("The vehicle file would not read back the same.")
        _write(self.path, text)
        self.value = {k: v for k, v in parse(text).items()}
        self.published, self.source = parse(text), _sha(self.path.read_bytes())
        self._saved = json.dumps(self.value)
        self.draft_path.unlink(missing_ok=True)
        self.from_draft = False
        return self.path


def label(name: str) -> str:
    return {"bed_or_hull": "Bed or hull"}.get(name, name.replace("_", " ").capitalize())


def _sha(data: bytes) -> str:
    return hashlib.sha256(data.replace(b"\r\n", b"\n")).hexdigest()


def _write(path: Path, text: str) -> None:
    from .studio_promote import _rename

    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile("w", encoding="utf-8", newline="\n", dir=path.parent, suffix=".tmp",
                                     delete=False) as handle:
        staged = Path(handle.name)
        handle.write(text)
    try:
        _rename(staged, path, move=os.replace)  # Waits when Windows still holds the file.
    finally:
        staged.unlink(missing_ok=True)


# ---- pictures ------------------------------------------------------------------------------


def project(quads, facing: int):
    """Isometric screen faces ``(points, rgb, part)`` in metres: right, down and nearness.

    Facings follow the sheets: the first drives away from the viewer and each next one turns clockwise.
    """
    turn = math.pi / 2 - 2 * math.pi * facing / 8
    cos, sin = math.cos(turn), math.sin(turn)
    light = np.array([-.35, .85, -.4]) / np.linalg.norm([-.35, .85, -.4])
    if not quads:
        return []
    corners = np.array([q[0] for q in quads], float)
    normal = np.array([q[1] for q in quads], float)
    n = np.stack([normal[:, 0] * cos + normal[:, 2] * sin, normal[:, 1], normal[:, 0] * sin - normal[:, 2] * cos], 1)
    seen = np.flatnonzero(n[:, 1] * .5 - n[:, 2] * .866 > 1e-6)  # The camera looks down at 30 degrees.
    corners, n = corners[seen], n[seen]
    shade = .62 + .38 * np.maximum(0.0, n @ light)
    x = corners[..., 0] * cos + corners[..., 2] * sin
    away = corners[..., 0] * sin - corners[..., 2] * cos
    y = corners[..., 1]
    points = np.stack([x, -(y * .866 + away * .5), y * .5 - away * .866], -1)
    colour = np.array([quads[i][2][:3] for i in seen], float).reshape(-1, 3)
    rgb = np.minimum(255, np.rint(255 * colour * shade[:, None])).astype(int).tolist()
    return [(p, tuple(c), quads[i][3]) for p, c, i in zip(points, rgb, seen.tolist())]


def render(faces, size: tuple[int, int], origin: tuple[float, float], scale: float, picked: str | None = None,
           accent=(110, 227, 196)):
    """Depth-tested picture: an RGBA array, and the index of the part under each pixel (-1 for none).

    A face is any flat convex outline. Neighbours in one plane, as on a wheel, get no line between them.
    """
    wide, tall = size
    colour = np.zeros((tall, wide, 4), np.uint8)
    face_at = np.full(tall * wide, -1)
    part_at = np.full(tall * wide, -1)
    names = [*PARTS, "cargo", "lights"]
    names += dict.fromkeys(f[2] for f in faces if f[2] not in names)
    part_id = {name: i for i, name in enumerate(names)}
    every = np.array([f[0] for f in faces], float).reshape(-1, 4, 3)
    screen = every[:, :, :2] * scale + origin
    low = np.maximum(np.floor(screen.min(1)).astype(int), 0)
    high = np.minimum(np.ceil(screen.max(1)).astype(int) + 1, (wide, tall))
    a, b = screen[:, 1] - screen[:, 0], screen[:, 3] - screen[:, 0]
    det = a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0]
    drawn = np.flatnonzero((high > low).all(1) & (np.abs(det) >= 1e-9))
    if len(drawn):
        screen, z, low, high, a, b, det = (v[drawn] for v in (screen, every[:, :, 2], low, high, a, b, det))
        rgb = np.array([faces[i][1] for i in drawn.tolist()], np.uint8)
        part = np.array([part_id[faces[i][2]] for i in drawn.tolist()])
        da, db = z[:, 1] - z[:, 0], z[:, 3] - z[:, 0]
        # Reuse the barycentric determinant instead of dispatching one solver per face.
        slope = np.stack([(da * b[:, 1] - db * a[:, 1]) / det, (db * a[:, 0] - da * b[:, 0]) / det], 1)
        plane = z[:-1, :1] + ((screen[1:] - screen[:-1, :1]) * slope[:-1, None]).sum(2)
        flat = ((part[1:] == part[:-1]) & (rgb[1:] == rgb[:-1]).all(1)
                & (np.abs(z[1:] - plane) <= 1e-4 + 1e-5 * np.abs(plane)).all(1))
        group = np.concatenate([[0], np.cumsum(~flat)])
        span = high - low
        area = span[:, 0] * span[:, 1]
        near = np.full(tall * wide, -np.inf)
        winner = np.full(tall * wide, -1)
        sign = np.sign(det)
        edges = np.roll(screen, -1, 1) - screen
        # Large faces go one by one over their own rectangle; small ones together.
        big = np.flatnonzero(area > 256)
        small = np.flatnonzero(area <= 256)
        grid, held = near.reshape(tall, wide), winner.reshape(tall, wide)
        cols, rows = np.arange(wide) + .5, np.arange(tall) + .5
        for i, (x0, y0), (x1, y1), quad, z0, (sx, sy), s in zip(
                big.tolist(), low[big].tolist(), high[big].tolist(), screen[big].tolist(), z[big, 0].tolist(),
                slope[big].tolist(), sign[big].tolist()):
            cx, cy = cols[x0:x1], rows[y0:y1, None]
            depth = z0 + (cx - quad[0][0]) * sx + (cy - quad[0][1]) * sy
            box = np.s_[y0:y1, x0:x1]
            inside = depth > grid[box] + 1e-6
            for k in range(4):  # Inside every side.
                (x, y), (nx, ny) = quad[k], quad[(k + 1) % 4]
                inside &= s * ((nx - x) * (cy - y) - (ny - y) * (cx - x)) >= -1e-9
            np.copyto(grid[box], depth, where=inside)
            np.copyto(held[box], i, where=inside)
        ends = np.cumsum(area[small])
        start = 0
        while start < len(small):
            base = ends[start] - area[small[start]]
            stop = max(start + 1, int(np.searchsorted(ends, base + 400_000, "right")))
            batch = small[start:stop]
            count = area[batch]
            face = np.repeat(batch, count)
            offset = np.arange(count.sum()) - np.repeat(np.cumsum(count) - count, count)
            width = span[face, 0]
            px = low[face, 0] + offset % width
            py = low[face, 1] + offset // width
            cx, cy = px + .5, py + .5
            inside = np.ones(len(face), bool)
            for k in range(4):
                x, y = screen[face, k, 0], screen[face, k, 1]
                ex, ey = edges[face, k, 0], edges[face, k, 1]
                inside &= sign[face] * (ex * (cy - y) - ey * (cx - x)) >= -1e-9
            face, px, py, cx, cy = face[inside], px[inside], py[inside], cx[inside], cy[inside]
            depth = z[face, 0] + (cx - screen[face, 0, 0]) * slope[face, 0] + (cy - screen[face, 0, 1]) * slope[face, 1]
            pixel = py * wide + px
            top = near.copy()
            np.maximum.at(top, pixel, depth)
            # The earliest face within a hair of the nearest one keeps the pixel.
            before = near[pixel]
            keep = (depth >= top[pixel] - 1e-6) & ((depth > before + 1e-6)
                                                   | ((np.abs(depth - before) <= 1e-6) & (face < winner[pixel])))
            face, pixel, depth = face[keep][::-1], pixel[keep][::-1], depth[keep][::-1]
            winner[pixel] = face
            near[pixel] = depth
            start = stop
        hit = winner >= 0
        won = winner[hit]
        face_at[hit], part_at[hit] = group[won], part[won]
        flat_colour = colour.reshape(-1, 4)
        flat_colour[hit, :3] = rgb[won]
        flat_colour[hit, 3] = 255
    face_at, part_at = face_at.reshape(tall, wide), part_at.reshape(tall, wide)
    for at, chosen in ((face_at, None), (part_at, names.index(picked) if picked in names else None)):
        if at is part_at and chosen is None:
            continue
        edge = np.zeros_like(at, bool)
        for axis in (0, 1):
            step = np.diff(at, axis=axis) != 0
            edge[(slice(1, None), slice(None)) if axis == 0 else (slice(None), slice(1, None))] |= step
            edge[(slice(None, -1), slice(None)) if axis == 0 else (slice(None), slice(None, -1))] |= step
        if at is face_at:
            line = edge & (at >= 0)
            colour[line, :3] = colour[line, :3] * .8
        elif chosen is not None:
            colour[edge & (at == chosen)] = (*accent, 255)
    return colour, part_at
