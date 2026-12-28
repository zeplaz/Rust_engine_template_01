"""Chamfer cuts on a vehicle box. Mirrors `vehicle_grammar/chamfer.rs`."""

from __future__ import annotations

EDGES = (
    "x+y+", "x+y-", "x-y+", "x-y-",
    "x+z+", "x+z-", "x-z+", "x-z-",
    "y+z+", "y+z-", "y-z+", "y-z-",
)


def _faces(edge: str):
    if not isinstance(edge, str) or len(edge) != 4:
        return None
    axes = {"x": 0, "y": 1, "z": 2}
    if edge[0] not in axes or edge[2] not in axes or edge[1] not in "+-" or edge[3] not in "+-":
        return None
    a, b = axes[edge[0]], axes[edge[2]]
    if a == b:
        return None
    return a, edge[1] == "+", b, edge[3] == "+"


def chamfer_problem(chamfers, size_m) -> str | None:
    rows = list(chamfers or [])
    if len(rows) > 4:
        return "A part can carry at most four chamfers."
    seen = set()
    for row in rows:
        edge = row.get("edge", "")
        faces = _faces(edge)
        if faces is None:
            return f"Unknown chamfer edge {edge}."
        if edge in seen:
            return f"Chamfer edge {edge} is listed twice."
        seen.add(edge)
        setback = row.get("setback_m") or [0, 0]
        for axis, depth in ((faces[0], setback[0]), (faces[2], setback[1])):
            depth = float(depth)
            if depth < 0:
                return f"Chamfer {edge} needs a set-back of zero or more."
            if depth > float(size_m[axis]) + 1e-4:
                return f"Chamfer {edge} set-back {depth} m is past the {float(size_m[axis]):.3f} m face."
    return None


def chamfer_keeps(local, size_m, chamfers) -> bool:
    for row in chamfers or []:
        faces = _faces(row.get("edge", ""))
        if faces is None:
            continue
        axis_a, plus_a, axis_b, plus_b = faces
        setback = row.get("setback_m") or [0, 0]
        sa, sb = float(setback[0]), float(setback[1])
        if sa <= 0 or sb <= 0:
            continue

        def dist(axis, positive):
            return (float(size_m[axis]) - float(local[axis])) if positive else float(local[axis])

        if dist(axis_a, plus_a) / sa + dist(axis_b, plus_b) / sb < 1:
            return False
    return True


def chamfer_voxels(size_m, res, chamfers) -> list[tuple[tuple[float, float, float], tuple[float, float, float]]]:
    """Kept voxel centres and sizes inside a box of `size_m`, origin at the box minimum."""
    res = max(float(res), 0.05)
    counts = [max(1, round(float(size_m[i]) / res)) for i in range(3)]
    step = [float(size_m[i]) / counts[i] for i in range(3)]
    kept = []
    for x in range(counts[0]):
        for y in range(counts[1]):
            for z in range(counts[2]):
                local = ((x + 0.5) * step[0], (y + 0.5) * step[1], (z + 0.5) * step[2])
                if chamfer_keeps(local, size_m, chamfers):
                    kept.append((local, tuple(step)))
    return kept
