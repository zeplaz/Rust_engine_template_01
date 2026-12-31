"""Mesh plan for the ``module_vehicle`` geometry job, built from one vehicle grammar RON.

No bpy and no third-party imports: Blender and the tests run the same code.
Vehicle frame as in the game: +X forward, +Y up, +Z right, metres. The exported GLB keeps it.
"""

from __future__ import annotations

import json
import math
import struct
from pathlib import Path
from typing import Any

from . import ron_lite, vehicle_chamfer

GRAMMAR_DIR = "assets/configs/vehicles/grammar"
SOCKET_PREFIX = "socket_"
TOLERANCE_M = 0.01
_CYLINDER_SEGMENTS = 16  # a multiple of 4, so one vertex sits exactly at the bottom
# Same required sockets as src/presentation/vehicle_grammar/validate.rs.
_COMMON_SOCKETS = (
    "headlights", "taillights", "fire_plume", "smoke_exhaust", "wreck_pivot", "antenna", "hatch",
)
_CARGO_KINDS = ("truck", "bus", "train_wagon")
_GUN_KINDS = ("armor", "ifv", "spg", "aa", "recon")
MACHINE_KINDS = ("dozer", "excavator", "loader", "grader", "roller")
HOUSE = "house"  # an implement parent: the turret part, a machine's turning upper body.
WORK_TIP = "work_tip"


def load_grammar(params: dict[str, Any], repo: Path) -> dict[str, Any]:
    """Read the grammar named by ``params.grammar``; it must be a RON file of the game's grammar folder."""
    rel = str(params.get("grammar") or "")
    path = (Path(repo) / rel).resolve()
    if path.parent != (Path(repo) / GRAMMAR_DIR).resolve() or path.suffix != ".ron":
        raise ValueError(f"params.grammar must be a .ron file in {GRAMMAR_DIR}: {rel!r}")
    return ron_lite.load_path(path)


# ---- implements ----------------------------------------------------------------------------


def implement_errors(data: dict[str, Any]) -> list[str]:
    """What the shape of the schema cannot say: names, parents, order, loops and rest angles."""
    rows = data.get("implements") or []
    by_name = {row["name"]: row for row in rows}
    out, seen = [], set()
    for row in rows:
        name, parent = row["name"], row.get("parent")
        low, high = row["range_deg"]
        if name in seen or name == HOUSE:
            out.append(f"implement {name}: the name is used twice or reserved")
        if not row["parts"]:
            out.append(f"implement {name}: the part list is empty")
        if not low <= row["rest_deg"] <= high:
            out.append(f"implement {name}: rest {row['rest_deg']:g} is outside its range {low:g} to {high:g}")
        if parent == HOUSE:
            if not data.get("turret"):
                out.append(f"implement {name}: parent house needs a turret part")
        elif parent is not None and parent not in by_name:
            out.append(f"implement {name}: unknown parent {parent}")
        elif parent is not None and parent not in seen:
            walked, at = set(), parent
            while at in by_name and at not in walked:
                walked.add(at)
                at = by_name[at].get("parent")
            out.append(f"implement {name}: parent loop" if at in walked
                       else f"implement {name}: parent {parent} must come first")
        seen.add(name)
    return out


def implement_chain(data: dict[str, Any], name: str) -> list[dict]:
    """The implement and then each implement that carries it. Needs a list without errors."""
    by_name = {row["name"]: row for row in data.get("implements") or []}
    out = []
    while name in by_name:
        out.append(by_name[name])
        name = by_name[name].get("parent")
    return out


def on_house(data: dict[str, Any], name: str) -> bool:
    chain = implement_chain(data, name)
    return bool(chain) and chain[-1].get("parent") == HOUSE


def turn_z(point, pivot, deg: float) -> list[float]:
    """Positive raises the end that lies forward of the pivot."""
    cos, sin = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    x, y = point[0] - pivot[0], point[1] - pivot[1]
    return [pivot[0] + x * cos - y * sin, pivot[1] + x * sin + y * cos, float(point[2])]


def _at_rest(data: dict[str, Any], name: str, point) -> list[float]:
    for row in implement_chain(data, name):
        point = turn_z(point, row["pivot_m"], row["rest_deg"])
    return [float(v) for v in point]


def _implement_parts(g: dict[str, Any]) -> list[dict]:
    """One baked box per implement part, its node at the implement's posed pivot."""
    out = []
    for row in g.get("implements") or []:
        if row["name"] == "cargo_load":  # The interchange model represents the empty state.
            continue
        if row.get("parent") == HOUSE or on_house(g, row["name"]):
            if "turret" not in g["state_rules"]["empty"]["parts"]:
                continue
        origin = _at_rest(g, row["name"], row["pivot_m"])
        for i, spec in enumerate(row["parts"]):
            spec = dict(spec, _schema=int(g.get("schema_version", 1)))
            chamfers = spec.get("chamfers") or []
            if spec["_schema"] >= 2 and chamfers and vehicle_chamfer.chamfer_problem(chamfers, spec["size_m"]) is None:
                verts, faces = _chamfer_mesh(spec["center_m"], spec["size_m"], chamfers)
            else:
                verts, faces = _box(spec["center_m"], spec["size_m"])
            posed = [_at_rest(g, row["name"], [spec["center_m"][k] + v[k] for k in range(3)]) for v in verts]
            out.append(_part(f"implement_{row['name']}_{i}", spec.get("color_slot", "body"), origin,
                             ([[p[k] - origin[k] for k in range(3)] for p in posed], faces)))
    return out


def _box(center: list[float], size: list[float]) -> tuple[list, list]:
    """Eight corners and six outward faces, relative to ``center``."""
    x, y, z = (s * 0.5 for s in size)
    verts = [
        [-x, -y, -z], [x, -y, -z], [x, y, -z], [-x, y, -z],
        [-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z],
    ]
    faces = [
        [0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4],
        [3, 7, 6, 2], [1, 2, 6, 5], [0, 4, 7, 3],
    ]
    return verts, faces


def _cylinder(radius: float, width: float) -> tuple[list, list]:
    """Wheel with its axle along Z, relative to the hub."""
    n = _CYLINDER_SEGMENTS
    half = width * 0.5
    ring = [
        (radius * math.cos(math.tau * i / n), radius * math.sin(math.tau * i / n)) for i in range(n)
    ]
    verts = [[x, y, -half] for x, y in ring] + [[x, y, half] for x, y in ring]
    faces = [list(range(n - 1, -1, -1)), list(range(n, 2 * n))]
    faces += [[i, (i + 1) % n, (i + 1) % n + n, i + n] for i in range(n)]
    return verts, faces


def _part(name: str, slot: str, origin: list[float], mesh: tuple[list, list], offset=(0.0, 0.0, 0.0)) -> dict:
    """``origin`` is the node position (hub or pivot); ``offset`` moves the mesh away from it."""
    verts, faces = mesh
    return {
        "name": name,
        "slot": slot,
        "origin": [float(v) for v in origin],
        "verts": [[v[k] + offset[k] for k in range(3)] for v in verts],
        "faces": faces,
    }


def _box_part(name: str, spec: dict[str, Any], pivot_key: str | None = None) -> dict:
    center = spec["center_m"]
    origin = spec[pivot_key] if pivot_key else center
    offset = [center[k] - origin[k] for k in range(3)]
    chamfers = spec.get("chamfers") or []
    mesh = _box(center, spec["size_m"])
    if spec.get("_schema", 1) >= 2 and chamfers and vehicle_chamfer.chamfer_problem(chamfers, spec["size_m"]) is None:
        mesh = _chamfer_mesh(center, spec["size_m"], chamfers)
    return _part(name, spec.get("color_slot", "body"), origin, mesh, offset)


def _chamfer_mesh(center, size, chamfers) -> tuple[list, list]:
    """Remaining voxel boxes of a chamfered part, relative to `center`."""
    res = 0.1
    lo = [-size[k] * 0.5 for k in range(3)]
    verts, faces = [], []
    for local, step in vehicle_chamfer.chamfer_voxels(size, res, chamfers):
        base = len(verts)
        hx, hy, hz = (s * 0.5 for s in step)
        cx = lo[0] + local[0]
        cy = lo[1] + local[1]
        cz = lo[2] + local[2]
        corners, box_faces = _box([cx, cy, cz], [hx * 2, hy * 2, hz * 2])
        verts.extend(corners)
        faces.extend([[i + base for i in face] for face in box_faces])
    return verts, faces


def _wheel_parts(wheels: dict[str, Any], ground: float) -> list[dict]:
    radius = wheels["diameter_m"] * 0.5
    axles = max(int(wheels["count"]) // 2, 1)
    start = -wheels["axle_spacing_m"] * (axles - 1) * 0.5
    mesh = _cylinder(radius, radius * 0.7)
    return [
        _part(
            f"wheel_{axle}_{side}",
            wheels.get("color_slot", "body"),
            [start + wheels["axle_spacing_m"] * (2 * wheels.get("middle_fraction", .5) if axles == 3 and axle == 1 else axle), ground + radius, sign * wheels["track_width_m"]],
            mesh,
        )
        for axle in range(axles)
        for side, sign in (("l", -1.0), ("r", 1.0))
    ]


def _track_parts(tracks: dict[str, Any], ground: float, belt_width: float) -> list[dict]:
    run, height = tracks["run_length_m"], tracks["height_m"]
    slot = tracks.get("color_slot", "body")
    count = max(int(tracks["road_wheels"]), 1)
    span = run * 0.8
    step = span / (count - 1) if count > 1 else 0.0
    out = []
    for side, sign in (("l", -1.0), ("r", 1.0)):
        z = sign * tracks["track_width_m"]
        out.append(
            _part(f"track_{side}", slot, [0.0, ground + height * 0.5, z], _box([0, 0, 0], [run, height, belt_width]))
        )
        out += [
            _part(
                f"road_wheel_{i}_{side}",
                slot,
                [-span * 0.5 + step * i if count > 1 else 0., ground + height * 0.43, z],
                # Proud of the belt by 2 cm a side, so they show.
                _cylinder(min(height * .36, step * .465 if count > 1 else height * .36), belt_width + 0.04),
            )
            for i in range(count)
        ]
    return out


def _livery_color(livery: dict[str, Any], slot: str) -> list[float]:
    key = {"faction": "body", "cargo": "cargo", "charred": "charred"}.get(slot, slot)
    color = livery.get(key) or livery["trim"]
    return [float(c) for c in color] + [1.0] * (4 - len(color))


def plan_vehicle(params: dict[str, Any], repo: Path) -> dict[str, Any]:
    """Parts, materials and sockets of the undamaged, empty vehicle. Refuses unseeded jobs."""
    seed = params.get("seed")
    if not isinstance(seed, int) or isinstance(seed, bool):
        raise ValueError("module_vehicle needs an integer params.seed")
    g = load_grammar(params, repo)
    family = g["family_id"]
    if seed != g["seed"]:
        raise ValueError(f"params.seed {seed} is not the grammar seed {g['seed']} of {family}")

    sockets = [{"name": s["name"], "translation": [float(v) for v in s["translation_m"]],
                "rotation_deg": s.get("rotation_deg")} for s in g["sockets"]]
    required = list(_COMMON_SOCKETS)
    if g["kind"] in _CARGO_KINDS:
        required.append("cargo_bed")
    if g["kind"] in _GUN_KINDS:
        required.append("muzzle")
    if g["kind"] in MACHINE_KINDS:
        required.append(WORK_TIP)
    if errors := implement_errors(g):
        raise ValueError(f"{family} {errors[0]}")
    if rows := g.get("implements"):
        for s in sockets:
            if s["name"] == WORK_TIP:
                s["translation"] = _at_rest(g, rows[-1]["name"], s["translation"])
    names = [s["name"] for s in sockets]
    missing = [n for n in required if n not in names]
    if missing:
        raise ValueError(f"{family} missing required sockets: {missing}")
    if len(set(names)) != len(names):
        raise ValueError(f"{family} has a socket name twice")

    ground = float(g["ground_contact_y"])
    wanted = g["state_rules"]["empty"]["parts"]
    parts: list[dict] = []
    for name in wanted:
        spec = g.get(name)
        if not spec:
            continue
        spec = dict(spec, _schema=int(g.get("schema_version", 1)))
        if name == "chassis" or name == "cab":
            parts.append(_box_part(name, spec))
        elif name == "bed_or_hull":
            parts.append(_box_part("hull", spec))
        elif name == "turret":
            parts.append(_box_part("turret", spec, "pivot_m"))
        elif name == "barrel":
            parts.append(_box_part("barrel", spec, "elevation_pivot_m"))
        elif name == "wheels":
            parts += _wheel_parts(spec, ground)
        elif name == "tracks":
            parts += _track_parts(spec, ground, max(float(g["voxel_resolution_m"]), 0.2))
    parts += _implement_parts(g)
    if not any(p["name"].startswith(("wheel_", "track_")) for p in parts):
        raise ValueError(f"{family} has no wheels or tracks to stand on")

    materials = {
        f"vehicle_{family}_{slot}": _livery_color(g["livery"], slot)
        for slot in sorted({p["slot"] for p in parts})
    }
    for p in parts:
        p["material"] = f"vehicle_{family}_{p['slot']}"
    lo, hi = _bounds([[p["origin"][k] + v[k] for k in range(3)] for p in parts for v in p["verts"]])
    if abs(lo[1] - ground) > TOLERANCE_M:
        raise ValueError(f"{family} lowest point {lo[1]:.3f} m is off the ground contact {ground} m")
    return {
        "family_id": family,
        "ground_contact_y": ground,
        "parts": parts,
        "materials": materials,
        "sockets": sockets,
        "bounds_m": [lo, hi],
    }


def _bounds(points: list[list[float]]) -> tuple[list[float], list[float]]:
    return (
        [min(p[k] for p in points) for k in range(3)],
        [max(p[k] for p in points) for k in range(3)],
    )


def check_vehicle_glb(path: Path, plan: dict[str, Any]) -> list[str]:
    """Bounds, materials and sockets of an exported GLB against its plan. Empty list = passes."""
    try:
        data = Path(path).read_bytes()
        magic, _, _, length, kind = struct.unpack("<4sIII4s", data[:20])
        if magic != b"glTF" or kind != b"JSON":
            return ["not a binary glTF file"]
        gltf = json.loads(data[20 : 20 + length].decode("utf-8"))
    except (OSError, struct.error, ValueError) as exc:
        return [f"unreadable GLB: {exc}"]

    issues: list[str] = []
    nodes = gltf.get("nodes") or []
    points: list[list[float]] = []
    for node in nodes:
        # The op bakes geometry, so nodes are unparented and only translated.
        if node.get("children") or "matrix" in node or "scale" in node or (
            "mesh" in node and "rotation" in node
        ):
            issues.append(f"node {node.get('name')!r} has a parent link or unbaked transform")
            continue
        if "mesh" not in node:
            continue
        t = node.get("translation", [0.0, 0.0, 0.0])
        for prim in gltf["meshes"][node["mesh"]]["primitives"]:
            acc = gltf["accessors"][prim["attributes"]["POSITION"]]
            points += [[t[k] + acc[end][k] for k in range(3)] for end in ("min", "max")]

    if not points:
        issues.append("no mesh in GLB")
    else:
        for label, got, want in zip(("min", "max"), _bounds(points), plan["bounds_m"]):
            if any(abs(got[k] - want[k]) > TOLERANCE_M for k in range(3)):
                issues.append(f"bounds {label} {[round(v, 3) for v in got]} != {[round(v, 3) for v in want]}")

    found = {m.get("name") for m in gltf.get("materials") or []}
    issues += [f"missing material {name}" for name in plan["materials"] if name not in found]

    by_name = {n.get("name"): n for n in nodes}
    for socket in plan["sockets"]:
        node = by_name.get(SOCKET_PREFIX + socket["name"])
        if node is None:
            issues.append(f"missing socket {socket['name']}")
            continue
        t = node.get("translation", [0.0, 0.0, 0.0])
        if any(abs(t[k] - socket["translation"][k]) > TOLERANCE_M for k in range(3)):
            issues.append(f"socket {socket['name']} at {t}, expected {socket['translation']}")
    return issues
