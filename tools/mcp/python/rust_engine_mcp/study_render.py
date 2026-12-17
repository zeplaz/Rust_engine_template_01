"""Render a draft in isolation without leaving a staged job or changing a .blend."""
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from PIL import Image

from .design_study import Study, write_study
from .paths import blender_exe, blender_scripts_dir, repo_root


def render_building(study: Study, view: str) -> Image.Image:
    executable = blender_exe()
    script = blender_scripts_dir() / "render_study.py"
    staging = repo_root() / "assets/staging"
    staging.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix="preview_", dir=staging) as folder:
        path = Path(folder)
        write_study(study, 512, path, "Building")
        try:
            process = subprocess.run(
                [str(executable), "--background", "--factory-startup", "--python-exit-code", "1",
                 "--python", str(script), "--", str(path / "recipe.json"), view],
                cwd=repo_root(), capture_output=True, text=True, encoding="utf-8", errors="replace",
                timeout=120, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError("Blender exceeded two minutes. Retry when the machine is idle.") from exc
        output = path / "preview.png"
        if process.returncode or not output.is_file():
            log = (process.stderr or process.stdout).strip()
            raise RuntimeError(log[-350:] or "Blender returned no preview image.")
        with Image.open(output) as image:
            frame = image.convert("RGB")
            if max(hi-lo for lo,hi in frame.getextrema()) < 10:
                raise RuntimeError("Empty Blender render. Check the camera and lighting.")
            return frame
