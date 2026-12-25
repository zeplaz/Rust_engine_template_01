"""Copy the Studio add-on into this Blender and enable it. Run with ``blender --background --python``."""
import os
import shutil
from pathlib import Path

import addon_utils
import bpy

repo = Path(os.environ["RUST_ENGINE_REPO"])
target = Path(bpy.utils.user_resource("SCRIPTS", path="addons", create=True)) / "rust_engine_studio"
shutil.copytree(repo / "tools/mcp/blender/addon/rust_engine_studio", target, dirs_exist_ok=True,
                ignore=shutil.ignore_patterns("__pycache__"))
(target / "repo.txt").write_text(str(repo), encoding="utf-8")
bpy.utils.refresh_script_paths()  # A first install creates the folder after Blender looked for it.
addon_utils.modules_refresh()
bpy.ops.preferences.addon_enable(module="rust_engine_studio")
if "rust_engine_studio" not in bpy.context.preferences.addons:
    raise SystemExit("The add-on could not be enabled.")
bpy.ops.wm.save_userpref()
print(f"INSTALLED={target}")
