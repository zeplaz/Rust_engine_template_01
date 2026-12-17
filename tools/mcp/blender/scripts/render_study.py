"""Blender background entry point for the Artist Studio preview window."""
from pathlib import Path
import sys

import bpy
from mathutils import Vector


def main():
    args = sys.argv[sys.argv.index("--")+1:]
    recipe, view = args[:2]
    rig = args[2] if len(args) > 2 else ""
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "addon"))
    import rust_engine_studio as addon

    addon.register()
    scene = bpy.context.scene
    for obj in scene.objects:
        obj.hide_render = True
    if bpy.ops.rustengine.study_material(filepath=recipe, building=True, lighting=True, rig=rig) != {"FINISHED"}:
        raise RuntimeError("Study import failed")
    bpy.context.view_layer.update()
    model = bpy.data.objects["Studio building study"]
    corners = [Vector(point) for point in model.bound_box]
    center = sum(corners, Vector()) / 8
    camera = scene.camera
    camera.data.type = "ORTHO"
    camera.data.clip_end = 500
    direction = {"Street": (1,-1,.85), "Rear": (-1,1,.85), "Roof": (0,-.001,1)}[view]
    camera.location = center + Vector(direction).normalized()*150
    camera.rotation_euler = (center-camera.location).to_track_quat("-Z","Y").to_euler()
    inverse = camera.rotation_euler.to_matrix().transposed()
    offsets = [inverse @ (p-center) for p in corners]
    camera.data.ortho_scale = 2.22*max(max(abs(p.x), abs(p.y)*1.25) for p in offsets)
    bpy.ops.mesh.primitive_plane_add(size=500, location=(center.x,center.y,-.02))
    bpy.context.object.data.materials.append(model.data.materials[1])
    animated = int(scene.get("studio_frames", 1)) > 1
    scene.render.engine = "CYCLES"
    scene.cycles.samples = 6 if animated else 8
    scene.render.resolution_x = 720 if animated else 900
    scene.render.resolution_y = 576 if animated else 720
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    if animated:
        # Frames preview_0001.png … ; the Studio plays them as a loop.
        scene.render.filepath = str(Path(recipe).with_name("preview_"))
        bpy.ops.render.render(animation=True)
    else:
        scene.render.filepath = str(Path(recipe).with_name("preview.png"))
        bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    main()
