"""Vehicle module from a vehicle grammar RON (``params.grammar``, ``params.seed``).

The plan is in ``rust_engine_mcp.vehicle_geometry``; this op only turns it into Blender objects
and exports them itself, to keep livery colours and socket empties.
"""

from __future__ import annotations

import math
import sys
from pathlib import Path

import bpy

_PYTHON_DIR = Path(__file__).resolve().parents[3] / "python"
if str(_PYTHON_DIR) not in sys.path:
    sys.path.insert(0, str(_PYTHON_DIR))

from rust_engine_mcp.vehicle_geometry import SOCKET_PREFIX, plan_vehicle  # noqa: E402

from ops.export_glb import ensure_mesh_uv_layers  # noqa: E402


def _to_blender(v: list[float]) -> tuple[float, float, float]:
    """Vehicle frame (+Y up) to Blender (+Z up); ``export_yup`` maps it back."""
    return (v[0], -v[2], v[1])


def _material(name: str, rgba: list[float]) -> bpy.types.Material:
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (rgba[0], rgba[1], rgba[2], 1.0)
    bsdf.inputs["Roughness"].default_value = 0.65
    return mat


def build(params: dict) -> None:
    plan = plan_vehicle(params, Path(params["_repo_root"]))
    materials = {name: _material(name, rgba) for name, rgba in plan["materials"].items()}
    collection = bpy.context.scene.collection
    meshes = []
    for part in plan["parts"]:
        mesh = bpy.data.meshes.new(part["name"])
        mesh.from_pydata([_to_blender(v) for v in part["verts"]], [], part["faces"])
        mesh.materials.append(materials[part["material"]])
        obj = bpy.data.objects.new(part["name"], mesh)
        obj.location = _to_blender(part["origin"])
        collection.objects.link(obj)
        meshes.append(obj)
    for socket in plan["sockets"]:
        empty = bpy.data.objects.new(SOCKET_PREFIX + socket["name"], None)
        empty.location = _to_blender(socket["translation"])
        if socket["rotation_deg"]:
            x, y, z = (math.radians(a) for a in socket["rotation_deg"])
            empty.rotation_euler = (x, -z, y)
        collection.objects.link(empty)

    ensure_mesh_uv_layers(meshes)
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.export_scene.gltf(
        filepath=params["_output_glb"],
        export_format="GLB",
        use_selection=True,
        export_yup=True,
        export_materials="EXPORT",
    )
