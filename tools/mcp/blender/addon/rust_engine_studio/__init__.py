"""Rust Engine Studio — Blender addon sharing StudioTask / headless job ops.

Install: Blender → Preferences → Add-ons → Install → select this folder's parent
zip, or symlink ``tools/mcp/blender/addon/rust_engine_studio`` into Blender addons.

Operators wrap the same headless scripts under ``tools/mcp/blender/scripts/``.
"""

bl_info = {
    "name": "Rust Engine Studio",
    "author": "Rust Engine",
    "version": (1, 0, 0),
    "blender": (3, 6, 0),
    "location": "View3D > Sidebar > Rust Engine",
    "description": "Enqueue/poll StudioTasks and run geometry/assembly jobs",
    "category": "Import-Export",
}

import json
import math
import os
import sys
from pathlib import Path

import bpy
from bpy.props import BoolProperty, EnumProperty, StringProperty
from bpy.types import Operator, Panel


def _repo_root_from_addon() -> Path:
    if os.environ.get("RUST_ENGINE_REPO"):
        return Path(os.environ["RUST_ENGINE_REPO"]).resolve()
    installed = Path(__file__).with_name("repo.txt")  # Written by ``cli install-art-plugins``.
    if installed.is_file():
        return Path(installed.read_text(encoding="utf-8").strip())
    # .../tools/mcp/blender/addon/rust_engine_studio/__init__.py → repo
    return Path(__file__).resolve().parents[5]


def _ensure_mcp_path() -> Path:
    root = _repo_root_from_addon()
    py = root / "tools" / "mcp" / "python"
    if str(py) not in sys.path:
        sys.path.insert(0, str(py))
    scripts = root / "tools" / "mcp" / "blender" / "scripts"
    if str(scripts) not in sys.path:
        sys.path.insert(0, str(scripts))
    return root


class RUSTENGINE_OT_poll_task(Operator):
    bl_idname = "rustengine.poll_studio_task"
    bl_label = "Poll Studio Task"
    task_id: StringProperty(name="Task ID", default="")

    def execute(self, context):
        _ensure_mcp_path()
        from rust_engine_mcp import studio_task

        tid = self.task_id.strip() or getattr(context.scene, "rustengine_task_id", "")
        st = studio_task.read_task(tid)
        if st is None:
            self.report({"ERROR"}, f"task not found: {tid}")
            return {"CANCELLED"}
        self.report({"INFO"}, f"{tid}: {st.get('status')}")
        print(json.dumps(st, indent=2))
        return {"FINISHED"}


class RUSTENGINE_OT_run_geometry(Operator):
    bl_idname = "rustengine.run_geometry_job"
    bl_label = "Run Geometry Job JSON"
    job_path: StringProperty(name="Job JSON", subtype="FILE_PATH", default="")

    def execute(self, context):
        _ensure_mcp_path()
        try:
            from rust_engine_mcp import studio_task

            path = studio_task.resolve_payload({"payload_path": bpy.path.abspath(self.job_path)})
            if not path or not path.is_file():
                raise FileNotFoundError(f"Missing geometry job: {self.job_path}")
            tid = context.scene.rustengine_task_id.strip()
            task = studio_task.read_task(tid) if tid else None
            if not task or studio_task.resolve_payload(task) != path:
                job = json.loads(path.read_text(encoding="utf-8"))
                seed = int((job.get("params") or {}).get("seed", job.get("seed", 0)))
                task = studio_task.enqueue(
                    kind="geometry",
                    seed=seed,
                    payload_path=studio_task.payload_path_for_task(path=path),
                    task_id=str(job.get("job_id") or f"geo_{path.stem}"),
                    blender_session="addon",
                )
            # The worker resets its scene. Never import it into the artist's session.
            context.scene.rustengine_task_id = task["task_id"]
            result = studio_task.run_queued_geometry(task["task_id"])
            if result["status"] != "done":
                raise RuntimeError(result.get("error") or result["status"])
            self.report({"INFO"}, f"done {task['task_id']}")
            return {"FINISHED"}
        except Exception as exc:  # Surface schema, configuration and launch errors in Blender.
            self.report({"ERROR"}, str(exc))
            return {"CANCELLED"}


class RUSTENGINE_OT_open_staging(Operator):
    bl_idname = "rustengine.open_staging"
    bl_label = "Open Staging Folder"

    def execute(self, context):
        root = _ensure_mcp_path()
        staging = root / "assets" / "staging"
        staging.mkdir(parents=True, exist_ok=True)
        bpy.ops.wm.path_open(filepath=str(staging))
        return {"FINISHED"}


class RUSTENGINE_OT_escalate_param_frame(Operator):
    bl_idname = "rustengine.escalate_param_frame"
    bl_label = "Escalate ParamFrame Hints"
    task_id: StringProperty(name="Task ID", default="")
    param_frame_path: StringProperty(name="ParamFrame JSON", subtype="FILE_PATH", default="")

    def execute(self, context):
        _ensure_mcp_path()
        from rust_engine_mcp import studio_task

        tid = self.task_id.strip() or getattr(context.scene, "rustengine_task_id", "")
        pf = self.param_frame_path.strip() or getattr(context.scene, "rustengine_job_path", "")
        try:
            result = studio_task.escalate_from_param_frame(
                task_id=tid if tid else None,
                param_frame_path=pf if pf and not tid else None,
                blender_session="addon",
            )
        except (FileNotFoundError, ValueError) as exc:
            self.report({"ERROR"}, str(exc))
            return {"CANCELLED"}
        kinds = ", ".join(c.get("kind", "?") for c in result.get("children", []))
        self.report({"INFO"}, f"escalated: {kinds}")
        print(json.dumps(result, indent=2))
        return {"FINISHED"}


class RUSTENGINE_OT_consume_handoff(Operator):
    bl_idname = "rustengine.consume_handoff"
    bl_label = "Consume APS Handoff"

    def execute(self, context):
        _ensure_mcp_path()
        from rust_engine_mcp import studio_task

        try:
            task = studio_task.consume_blender_handoff()
            if not task:
                self.report({"WARNING"}, "No pending Studio handoffs")
                return {"CANCELLED"}
            payload = studio_task.resolve_payload(task)
            context.scene.rustengine_task_id = task["task_id"]
            context.scene.rustengine_job_path = str(payload) if payload else ""
            self.report({"INFO"}, f"Loaded {task['kind']} handoff {task['task_id']}")
        except Exception as exc:
            self.report({"ERROR"}, str(exc))
            return {"CANCELLED"}
        return {"FINISHED"}


def _add_study_lights(context, sky, azimuth):
    """Local preview rig, leaving world, exposure and existing objects intact."""
    from mathutils import Vector
    elevation, energy, tint, fill = {
        "Day": (60, 3.2, (1.0, .92, .79), 1.1),
        "Dusk": (26, 1.55, (1.0, .57, .31), .55),
        "Night": (44, .32, (.52, .67, 1.0), .13),
    }[sky]
    rig = bpy.data.collections.new("Studio lighting · " + sky)
    context.collection.children.link(rig)
    for name, direction, angle, strength, color in (
        ("Key", azimuth, elevation, energy, tint),
        ("Sky", azimuth+180, 55, fill, (.62, .77, 1.0)),
    ):
        light = bpy.data.lights.new("Studio " + name, "SUN")
        light.energy = strength
        light.color = color
        light.angle = math.radians(3 if name == "Key" else 35)
        light.use_shadow = name == "Key"
        obj = bpy.data.objects.new(light.name, light)
        a = math.radians(direction)
        # Studio plan rows increase southwards. Blender Y increases northwards.
        obj.location = Vector((math.cos(a), math.sin(a), math.tan(math.radians(angle)))) * 20
        obj.rotation_euler = (-obj.location).to_track_quat("-Z", "Y").to_euler()
        rig.objects.link(obj)


def _study_emission(mat, inputs, color, level, strength):
    nodes = mat.node_tree.nodes
    links = mat.node_tree.links
    state = nodes.new("ShaderNodeValue")
    state.name = state.label = "Power · 0 off / 0.35 brownout / 1 on"
    state.width = 245
    state.location = (-760, -90)
    state.outputs[0].default_value = level
    scale = nodes.new("ShaderNodeMath")
    scale.operation = "MULTIPLY"
    scale.label = "Fixture intensity"
    scale.location = (-465, -90)
    scale.inputs[1].default_value = strength
    links.new(state.outputs[0], scale.inputs[0])
    links.new(scale.outputs[0], inputs["Emission Strength"])
    inputs["Emission Color" if "Emission Color" in inputs else "Emission"].default_value = color


def _add_study_building(context, wall, quads, level):
    mesh = bpy.data.meshes.new("Studio facade study")
    mesh.from_pydata([p for _, quad in quads for p in quad], [],
                     [tuple(range(i, i+4)) for i in range(0, len(quads)*4, 4)])
    mesh.materials.append(wall)
    for name, tint in (("Roof", (.28,.32,.35,1)), ("Frame", (.035,.04,.05,1)),
                       ("Glass", (.06,.13,.2,1)), ("Occupied", (.06,.13,.2,1)),
                       ("Lamp", (.12,.14,.15,1))):
        if name == "Lamp" and not any(index == 5 for index, _ in quads):
            continue
        mat = bpy.data.materials.new("Studio " + name)
        mat.use_nodes = True
        mat.diffuse_color = tint
        inputs = mat.node_tree.nodes.get("Principled BSDF").inputs
        inputs["Base Color"].default_value = tint
        if name == "Occupied":
            _study_emission(mat,inputs,(1,.6,.24,1),level,2.5)
        elif name == "Lamp":
            _study_emission(mat,inputs,(1,.82,.46,1),level,6.0)
        mesh.materials.append(mat)
    uv = mesh.uv_layers.new(name="UVMap")
    for poly, (material, _) in zip(mesh.polygons, quads):
        poly.material_index = material
        for index, coord in zip(poly.loop_indices, ((0,0),(2,0),(2,1.5),(0,1.5))):
            uv.data[index].uv = coord
    mesh.update()
    obj = bpy.data.objects.new("Studio building study", mesh)
    obj["studio_recipe"] = wall["studio_recipe"]
    context.collection.objects.link(obj)


def _emissive(name, colour, strength=0.0, mix_alpha=None):
    """Emission material; mix_alpha blends with Transparent for beams and puffs."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    for node in list(nodes):
        nodes.remove(node)
    out = nodes.new("ShaderNodeOutputMaterial")
    emit = nodes.new("ShaderNodeEmission")
    emit.inputs["Color"].default_value = (*colour, 1.0)
    emit.inputs["Strength"].default_value = strength
    if mix_alpha is None:
        links.new(emit.outputs[0], out.inputs["Surface"])
    else:
        clear = nodes.new("ShaderNodeBsdfTransparent")
        mix = nodes.new("ShaderNodeMixShader")
        mix.inputs[0].default_value = mix_alpha
        links.new(clear.outputs[0], mix.inputs[1])
        links.new(emit.outputs[0], mix.inputs[2])
        links.new(mix.outputs[0], out.inputs["Surface"])
    mat.diffuse_color = (*colour, 1.0)
    return mat, emit.inputs["Strength"]


def _quad_object(name, quads, material, collection, origin=(0, 0, 0)):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([p for quad in quads for p in quad], [],
                     [tuple(range(i, i+4)) for i in range(0, len(quads)*4, 4)])
    mesh.materials.append(material)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    obj.location = origin
    collection.objects.link(obj)
    return obj


def _key(target, path, values):
    """Set ``path`` per rendered frame; one value is a still (no keyframes)."""
    for frame, value in enumerate(values, 1):
        setattr(target, path, value)
        if len(values) > 1:
            target.keyframe_insert(path, frame=frame)


def _add_study_rig(context, rig):
    """Lights, beams, warning lamp, smoke, steam and fans from rust_engine_mcp.study_rig."""
    prefs = context.preferences.edit
    old_interp = prefs.keyframe_new_interpolation_type
    prefs.keyframe_new_interpolation_type = "CONSTANT"
    try:
        _build_rig(context, rig)
    finally:
        prefs.keyframe_new_interpolation_type = old_interp


def _build_rig(context, rig):
    coll = bpy.data.collections.new("Studio lights and effects")
    context.collection.children.link(coll)
    frames = len(rig["times"])
    beams = 0
    metal = bpy.data.materials.new("Studio fixture")
    metal.diffuse_color = (.08, .09, .1, 1)
    for fx in rig["fixtures"]:
        colour = tuple(fx["colour"])
        _quad_object(fx["name"] + " · body", fx["body"], metal, coll)
        bulb_mat, bulb_strength = _emissive(fx["name"] + " · bulb", colour)
        bulb = _quad_object(fx["name"] + " · bulb", fx["bulb"], bulb_mat, coll)
        # The lamp sits inside its glowing bulb: the bulb must not shadow its own light.
        bulb.visible_shadow = False
        _key(bulb_strength, "default_value", [12.0*v for v in fx["levels"]])
        pivot = bpy.data.objects.new(fx["name"], None)
        pivot.location = fx["origin"]
        coll.objects.link(pivot)
        lamp = bpy.data.lights.new(fx["name"] + " · lamp", fx["lamp"]["type"])
        lamp.color = colour
        lamp.shadow_soft_size = .15
        lamp_obj = bpy.data.objects.new(lamp.name, lamp)
        lamp_obj.parent = pivot
        coll.objects.link(lamp_obj)
        _key(lamp, "energy", [fx["lamp"]["energy"]*v for v in fx["levels"]])
        beam = fx.get("beam")
        if beam:
            lamp.spot_size = math.radians(beam["spread_deg"]*1.4)
            lamp.spot_blend = .35
            # Spot shines along local -Z; turn it to the pivot's +X, the beam axis.
            lamp_obj.rotation_euler = (0, -math.pi/2, 0)
            # The beam is the spot light itself: it lights what it hits, is blocked by anything in
            # front (shadows) and shows in the air through the scene haze added below.
            lamp.use_shadow = True
            beams += 1
            from rust_engine_mcp.study_rig import beam_direction
            rotations = []
            for heading in beam["headings"]:
                dx, dy, dz = beam_direction(heading, beam["tilt_deg"])
                rotations.append((0.0, -math.asin(max(-1, min(1, dz))), math.atan2(dy, dx)))
            _key(pivot, "rotation_euler", rotations)
    warn = rig["warning"]
    if any(warn["levels"]):
        red = (1.0, .16, .1)
        mat, strength = _emissive("Studio warning lamp", red)
        x, y, z = warn["origin"]
        quads = [q for q in _study_dome(x, y, z)]
        _quad_object("Studio warning lamp", quads, mat, coll)
        _key(strength, "default_value", [20.0*v for v in warn["levels"]])
        light = bpy.data.lights.new("Studio warning lamp · lamp", "POINT")
        light.color = red
        obj = bpy.data.objects.new(light.name, light)
        obj.location = (x, y, z+.3)
        coll.objects.link(obj)
        _key(light, "energy", [300.0*v for v in warn["levels"]])
    for index, fx in enumerate(rig["effects"]):
        if fx["kind"] in ("smoke", "steam"):
            tint = (.32, .3, .29) if fx["kind"] == "smoke" else (.92, .94, .96)
            mat, strength = _emissive(f"Studio {fx['kind']}", tint, .6 if fx["kind"] == "smoke" else 1.4,
                                      mix_alpha=.55 if fx["kind"] == "smoke" else .4)
            for k, puff in enumerate(fx["puffs"]):
                bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=2, radius=.9 if fx["kind"] == "smoke" else .5)
                obj = context.active_object
                obj.name = f"Studio {fx['kind']} {index}.{k}"
                for user in list(obj.users_collection):
                    user.objects.unlink(obj)
                coll.objects.link(obj)
                obj.data.materials.append(mat)
                ox, oy, oz = fx["origin"]
                _key(obj, "location", [(ox+dx, oy+dy, oz+dz) for dx, dy, dz, _ in puff])
                _key(obj, "scale", [(sc, sc, sc) for *_, sc in puff])
        elif fx["kind"] == "fan":
            x, y, z = fx["origin"]
            blades = []
            for a in range(4):
                c, s = math.cos(a*math.pi/2), math.sin(a*math.pi/2)
                blades.append([(0, 0, 0), (.5*c-.12*s, .5*s+.12*c, 0), (.5*c+.12*s, .5*s-.12*c, 0), (0, 0, 0)])
            fan = _quad_object(f"Studio fan {index}", blades, metal, coll, origin=(x, y, z))
            _key(fan, "rotation_euler", [(0, 0, a) for a in fx["angles"]])
    if beams:
        _add_haze(coll, rig)
    # The render script reads this, not the scene range (a new scene already spans 250 frames).
    context.scene["studio_frames"] = frames
    context.scene.frame_start, context.scene.frame_end = 1, frames
    context.scene.frame_current = 1
    context.scene.render.fps = rig["fps"]


def _add_haze(coll, rig):
    """Thin air volume around the building and its beams, so light shafts show and are shadowed."""
    points = [f["origin"] for f in rig["fixtures"]]
    reach = max((f["beam"]["length"] for f in rig["fixtures"] if "beam" in f), default=10.0)
    lo = [min(p[i] for p in points) - reach for i in range(3)]
    hi = [max(p[i] for p in points) + reach for i in range(3)]
    lo[2] = 0.0
    hi[2] = max(points, key=lambda p: p[2])[2] + 8.0
    mesh = bpy.data.meshes.new("Studio beam haze")
    corners = [(x, y, z) for z in (lo[2], hi[2]) for y in (lo[1], hi[1]) for x in (lo[0], hi[0])]
    # Outward normals (each face counter-clockwise seen from outside) so Cycles sees a closed volume.
    faces = [f[::-1] for f in ((0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3))]
    mesh.from_pydata(corners, [], faces)
    mat = bpy.data.materials.new("Studio beam haze")
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    for node in list(nodes):
        nodes.remove(node)
    out = nodes.new("ShaderNodeOutputMaterial")
    scatter = nodes.new("ShaderNodeVolumeScatter")
    scatter.inputs["Density"].default_value = .02 * max(.3, rig["fixtures"][0]["night"] if rig["fixtures"] else 1)
    scatter.inputs["Anisotropy"].default_value = .55
    links.new(scatter.outputs[0], out.inputs["Volume"])
    mesh.materials.append(mat)
    obj = bpy.data.objects.new("Studio beam haze", mesh)
    obj.visible_shadow = False
    coll.objects.link(obj)


def _study_dome(x, y, z):
    ring = [(math.cos(i*math.pi/4)*.28, math.sin(i*math.pi/4)*.28) for i in range(8)]
    for i in range(8):
        a, b = ring[i-1], ring[i]
        yield [(x+a[0], y+a[1], z), (x+b[0], y+b[1], z), (x+b[0]*.4, y+b[1]*.4, z+.32), (x+a[0]*.4, y+a[1]*.4, z+.32)]


class RUSTENGINE_OT_study_material(Operator):
    bl_idname = "rustengine.study_material"
    bl_label = "Import Studio Material"
    bl_options = {"REGISTER", "UNDO"}
    filepath: StringProperty(name="Study recipe", subtype="FILE_PATH")
    building: BoolProperty(name="Include building geometry", default=False)
    lighting: BoolProperty(name="Add study key and sky lights", default=False)
    rig: StringProperty(name="Lights and effects rig (studio_rig_v1 JSON)", default="", options={"HIDDEN"})
    filter_glob: StringProperty(default="recipe.json", options={"HIDDEN"})

    def invoke(self, context, event):
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        _ensure_mcp_path()
        try:
            from ops.export_glb import _build_pbr_material
            path = Path(bpy.path.abspath(self.filepath))
            data = json.loads(path.read_text(encoding="utf-8"))
            if not isinstance(data, dict) or data.get("schema") != "artist_study_v1":
                raise ValueError("Choose a staged Artist Studio recipe.json")
            keys = ("albedo", "normal", "roughness", "metallic", "height", "depth", "ao", "bump", "orm")
            maps = {key: path.with_name(key + ".png") for key in keys}
            size = data.get("size")
            if size not in (256, 512, 1024):
                raise ValueError("Unsupported study resolution")
            for image in maps.values():
                with image.open("rb") as stream:
                    header = stream.read(24)
                if (not header.startswith(b"\x89PNG\r\n\x1a\n")
                        or header[16:24] != int(size).to_bytes(4, "big") * 2):
                    raise ValueError(f"Invalid map or size: {image.name}")
            if self.building:
                if data.get("asset", "Building") != "Building":
                    raise ValueError("Choose a building recipe or use Import Studio Material.")
                from rust_engine_mcp.study_geometry import emission_scale, study_quads
                quads = list(study_quads(data["columns"], data["rules"]))
                level = emission_scale(data["rules"])
                if self.lighting:
                    sky, azimuth = data["rules"]["sky"], data["rules"].get("azimuth",245)
                    if sky not in ("Day", "Dusk", "Night") or not 0 <= azimuth <= 360:
                        raise ValueError("Invalid lighting controls")
            mat = _build_pbr_material(path.parent.name, maps, study=True)
            mat.use_fake_user = True
            mat["studio_recipe"] = str(path)
            if self.building:
                _add_study_building(context, mat, quads, level)
                if self.lighting:
                    _add_study_lights(context, sky, azimuth)
                if self.rig:
                    rig = json.loads(Path(self.rig).read_text(encoding="utf-8"))
                else:
                    # Plain import: a still of the design's own power state.
                    from rust_engine_mcp.study_rig import study_rig
                    from rust_engine_mcp.study_preview import POWER_OPERATING
                    rig = study_rig(data["columns"], data["rules"],
                                    POWER_OPERATING.get(data["rules"].get("power"), "Powered · running"))
                _add_study_rig(context, rig)
                self.report({"INFO"}, "Added building study at the origin")
            else:
                self.report({"INFO"}, f"Created {mat.name}. Assign it in Material Properties.")
            return {"FINISHED"}
        except (ImportError, OSError, RuntimeError, ValueError, KeyError, TypeError) as exc:
            self.report({"ERROR"}, str(exc))
            return {"CANCELLED"}


def _material_rows() -> dict:
    path = _repo_root_from_addon() / "assets/materials/profiles/material_profiles_v1.json"
    return json.loads(path.read_text(encoding="utf-8")).get("profiles") or {}


_pack_items = []  # Blender needs Python to keep the strings of a dynamic list alive.


def _pack_choices(_self, _context):
    try:
        packs = sorted({row["pack"] for row in _material_rows().values() if row.get("pack")})
    except (OSError, ValueError):
        packs = []
    _pack_items[:] = [("ALL", "All packs", "Every material cut from a scan"), *((p, p, "") for p in packs)]
    return _pack_items


class RUSTENGINE_OT_import_materials(Operator):
    """Bring Studio materials in as assets. Painting on them and saving the image edits the Studio's own file"""
    bl_idname = "rustengine.import_materials"
    bl_label = "Import Texture Pack"
    bl_options = {"REGISTER", "UNDO"}
    pack: EnumProperty(name="Pack", items=_pack_choices)
    ids: StringProperty(default="", options={"HIDDEN"})
    samples: BoolProperty(name="Add a sample plane for each", default=True)

    def invoke(self, context, event):
        return context.window_manager.invoke_props_dialog(self)

    def execute(self, context):
        _ensure_mcp_path()
        try:
            from ops.export_glb import _build_pbr_material

            rows, folder = _material_rows(), _repo_root_from_addon() / "assets/materials/textures"
            pids = self.ids.split() or [pid for pid, row in sorted(rows.items())
                                        if row.get("pack") and self.pack in ("ALL", row["pack"])]
            pids = [pid for pid in pids if (folder / pid / "albedo.png").is_file()]
            if not pids:
                raise ValueError("No packs yet. Import a scan on the Studio's Materials page first.")
            for i, pid in enumerate(pids):
                maps = {key: folder / pid / f"{key}.png" for key in ("albedo", "normal", "roughness")}
                maps = {key: path for key, path in maps.items() if path.is_file()}
                mat = bpy.data.materials.get(f"pbr_{pid}")
                if mat is None:
                    mat = _build_pbr_material(pid, maps, metallic=float((rows.get(pid) or {}).get("metallic") or 0))
                    mat.use_fake_user = True
                    mat.asset_mark()
                else:  # Already here and perhaps assigned: read its pictures again.
                    for node in mat.node_tree.nodes:
                        if getattr(node, "image", None) and not node.image.is_dirty:
                            node.image.reload()
                if self.samples and f"sample_{pid}" not in bpy.data.objects:
                    # 4 m is the size one tile covers in the game.
                    bpy.ops.mesh.primitive_plane_add(size=4, location=(i % 6 * 4.5, -(i // 6) * 4.5, 0))
                    context.object.name = f"sample_{pid}"
                    context.object.data.materials.append(mat)
            self.report({"INFO"}, f"Imported {len(pids)} materials")
            return {"FINISHED"}
        except (ImportError, OSError, RuntimeError, ValueError, KeyError) as exc:
            self.report({"ERROR"}, str(exc))
            return {"CANCELLED"}


class RUSTENGINE_PT_panel(Panel):
    bl_label = "Rust Engine Studio"
    bl_idname = "RUSTENGINE_PT_panel"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Rust Engine"

    def draw(self, context):
        layout = self.layout
        sc = context.scene
        layout.prop(sc, "rustengine_task_id")
        layout.prop(sc, "rustengine_job_path")
        layout.operator("rustengine.consume_handoff")
        layout.operator("rustengine.poll_studio_task").task_id = sc.rustengine_task_id
        esc = layout.operator("rustengine.escalate_param_frame")
        esc.task_id = sc.rustengine_task_id
        esc.param_frame_path = sc.rustengine_job_path
        op = layout.operator("rustengine.run_geometry_job")
        op.job_path = sc.rustengine_job_path
        layout.operator("rustengine.open_staging")
        layout.operator("rustengine.import_materials")
        layout.operator("rustengine.study_material")
        layout.operator("rustengine.study_material", text="Import Building Study").building = True


_CLASSES = (
    RUSTENGINE_OT_study_material,
    RUSTENGINE_OT_import_materials,
    RUSTENGINE_OT_poll_task,
    RUSTENGINE_OT_run_geometry,
    RUSTENGINE_OT_open_staging,
    RUSTENGINE_OT_escalate_param_frame,
    RUSTENGINE_OT_consume_handoff,
    RUSTENGINE_PT_panel,
)


def register():
    bpy.types.Scene.rustengine_task_id = StringProperty(name="Task ID", default="")
    bpy.types.Scene.rustengine_job_path = StringProperty(
        name="Job JSON", subtype="FILE_PATH", default=""
    )
    for cls in _CLASSES:
        bpy.utils.register_class(cls)


def unregister():
    for cls in reversed(_CLASSES):
        bpy.utils.unregister_class(cls)
    del bpy.types.Scene.rustengine_task_id
    del bpy.types.Scene.rustengine_job_path


if __name__ == "__main__":
    register()
