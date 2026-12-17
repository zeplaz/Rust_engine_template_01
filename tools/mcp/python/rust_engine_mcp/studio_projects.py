"""Named editable projects live alongside their immutable export folders."""
from dataclasses import asdict
import json
from pathlib import Path
import re
from uuid import uuid4

from .design_study import Study
from .paths import repo_root


def projects_root():
    return repo_root() / "assets/staging/artist_studio"


def new_project(kind: str, name: str, draft: Study) -> Path:
    if kind not in ("Building","Texture","Vehicle"):
        raise ValueError("Choose a building, texture or vehicle")
    name = name.strip()
    if not name or len(name)>80:
        raise ValueError("Enter a project name between 1 and 80 characters")
    slug = re.sub(r"[^\w-]+","-",name).strip("-")[:40] or "design"
    folder = projects_root() / kind / (slug+"-"+uuid4().hex[:8])
    folder.mkdir(parents=True)
    path = folder/"project.json"
    save_project(path,kind,name,draft)
    return path


def save_project(path: Path, kind: str, name: str, draft: Study):
    payload = dict(schema="artist_study_v1", asset=kind, name=name, rules=asdict(draft))
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(payload,indent=2,ensure_ascii=False),encoding="utf-8")
    temp.replace(path)


def list_projects():
    projects = []
    for path in projects_root().glob("*/*/project.json"):
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            projects.append((path.stat().st_mtime, path, str(data["asset"]), str(data["name"])))
        except (OSError, ValueError, KeyError, TypeError):
            continue
    return sorted(projects,reverse=True)
