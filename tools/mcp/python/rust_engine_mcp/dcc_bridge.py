"""Open Studio materials in GIMP and Blender, and install the two plug-ins.

Both programs edit ``assets/materials/textures/<id>/albedo.png`` itself. The Studio notices the change and
draws the normal and roughness maps again (``material_library.follow_edits``).
"""

from __future__ import annotations

import os
import shutil
import subprocess
from pathlib import Path

from . import material_textures as mt
from .paths import blender_exe, blender_scripts_dir, gimp_exe, repo_root

GIMP_PLUGIN = "rust_engine_materials"


def open_in_gimp(pid: str) -> None:
    subprocess.Popen([str(gimp_exe()), str(mt.texture_dir(pid) / "albedo.png")])


def open_in_blender(pids: list[str]) -> None:
    subprocess.Popen([str(blender_exe()), "--python", str(blender_scripts_dir() / "open_materials.py"),
                      "--", *pids], env={**os.environ, "RUST_ENGINE_REPO": str(repo_root())})


def _gimp_settings() -> Path:
    if own := os.environ.get("GIMP3_DIRECTORY"):
        return Path(own)
    base = Path(os.environ["APPDATA"]) / "GIMP" if os.environ.get("APPDATA") else Path.home() / ".config" / "GIMP"
    found = sorted(base.glob("3.*"), key=lambda p: [int(n) for n in p.name.split(".") if n.isdigit()])
    if not found:
        raise FileNotFoundError("Start GIMP 3 once, so it creates its settings folder.")
    return found[-1]


def install_gimp() -> Path:
    target = _gimp_settings() / "plug-ins" / GIMP_PLUGIN
    source = repo_root() / "tools" / "mcp" / "gimp" / GIMP_PLUGIN
    target.mkdir(parents=True, exist_ok=True)
    script = target / f"{GIMP_PLUGIN}.py"
    shutil.copyfile(source / script.name, script)
    script.chmod(0o755)
    (target / "repo.txt").write_text(str(repo_root()), encoding="utf-8")
    return target


def install_blender() -> str:
    """Blender copies and enables the add-on itself, so it lands in the version that will run it."""
    done = subprocess.run([str(blender_exe()), "--background", "--python-exit-code", "1", "--python",
                           str(blender_scripts_dir() / "install_addon.py")], capture_output=True, text=True,
                          timeout=180, env={**os.environ, "RUST_ENGINE_REPO": str(repo_root())})
    if done.returncode:
        raise RuntimeError((done.stderr or done.stdout)[-600:])
    return next(line.split("=", 1)[1] for line in done.stdout.splitlines() if line.startswith("INSTALLED="))
