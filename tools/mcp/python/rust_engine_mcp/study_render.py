"""Render a draft in isolation without leaving a staged job or changing a .blend."""
from dataclasses import replace
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from PIL import Image

from .design_study import Study, write_study
from .paths import blender_exe, blender_scripts_dir, repo_root
from .study_preview import OPERATING
from .study_rig import study_rig


def render_building(study: Study, view: str, operating: str | None = None, animated: bool = False,
                    t0: float = 0.0):
    """Cycles preview of ``study`` from ``view``.

    ``operating`` (a Studio preview state) drives windows, lights, beams, warning lamp, smoke,
    steam and fans; it only shapes this render and is never written into the design. Returns one
    image, or a list of frames (``study_rig.FPS`` per second) when ``animated``.
    """
    executable = blender_exe()
    script = blender_scripts_dir() / "render_study.py"
    staging = repo_root() / "assets/staging"
    staging.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix="preview_", dir=staging) as folder:
        path = Path(folder)
        args = []
        if operating is not None:
            # Window glow follows the preview state; the saved design keeps its own power.
            write_study(replace(study, power=OPERATING[operating].power), 512, path, "Building")
            recipe = json.loads((path/"recipe.json").read_text(encoding="utf-8"))
            rig = study_rig(recipe["columns"], recipe["rules"], operating, animated, t0)
            (path/"rig.json").write_text(json.dumps(rig), encoding="utf-8")
            args = [str(path/"rig.json")]
        else:
            write_study(study, 512, path, "Building")
        try:
            process = subprocess.run(
                [str(executable), "--background", "--factory-startup", "--python-exit-code", "1",
                 "--python", str(script), "--", str(path / "recipe.json"), view, *args],
                cwd=repo_root(), capture_output=True, text=True, encoding="utf-8", errors="replace",
                timeout=300 if animated else 120, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError("Blender ran out of time. Retry when the machine is idle.") from exc
        outputs = sorted(path.glob("preview_*.png")) if animated else [path / "preview.png"]
        if process.returncode or not outputs or not all(p.is_file() for p in outputs):
            log = (process.stderr or process.stdout).strip()
            raise RuntimeError(log[-350:] or "Blender returned no preview image.")
        frames = []
        for output in outputs:
            with Image.open(output) as image:
                frames.append(image.convert("RGB"))
        if max(hi-lo for lo, hi in frames[0].getextrema()) < 10:
            raise RuntimeError("Empty Blender render. Check the camera and lighting.")
        return frames if animated else frames[0]
