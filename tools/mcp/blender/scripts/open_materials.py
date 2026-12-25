"""Open Studio materials in Blender: ``blender --python open_materials.py -- <id> <id>``."""
import os
import sys
from pathlib import Path

import bpy

if not hasattr(bpy.types, "RUSTENGINE_OT_import_materials"):
    sys.path.insert(0, str(Path(os.environ["RUST_ENGINE_REPO"]) / "tools/mcp/blender/addon"))
    import rust_engine_studio

    rust_engine_studio.register()
bpy.ops.rustengine.import_materials(ids=" ".join(sys.argv[sys.argv.index("--") + 1:]), samples=True)
