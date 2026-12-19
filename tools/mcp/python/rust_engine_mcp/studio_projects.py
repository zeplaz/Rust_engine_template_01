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
    design_id = uuid4().hex
    folder = projects_root() / kind / (slug+"-"+design_id[:8])
    folder.mkdir(parents=True)
    path = folder/"project.json"
    save_project(path,kind,name,draft,design_id=design_id)
    return path


def project_design_id(path: Path) -> str:
    """The stable Studio design id of a saved project ("" when absent)."""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return str(data.get("design_id") or "")
    except (OSError, ValueError, TypeError):
        return ""


def save_project(path: Path, kind: str, name: str, draft: Study, design_id: str = ""):
    # CAT-5: a re-save without an explicit design id keeps the project's stable id, so the
    # project → published-variant link (library.json ``design_id``) survives every save.
    if not design_id and path.is_file():
        design_id = project_design_id(path)
    payload = dict(schema="artist_study_v1", asset=kind, name=name, rules=asdict(draft))
    if design_id:
        payload["design_id"] = design_id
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


# ---- CAT-5: Designs page data (search, status, menu placement, lineage) -------------------

TAXONOMY_PATH = "assets/configs/buildings/library_taxonomy.ron"


def taxonomy_labels() -> dict[str, str]:
    """{category or subcategory id: display label} from the engine's shared taxonomy file."""
    try:
        text = (repo_root()/TAXONOMY_PATH).read_text(encoding="utf-8")
    except OSError:
        return {}
    return dict(re.findall(r'id:\s*"([a-z0-9_]+(?:\.[a-z0-9_]+)?)"\s*,\s*label:\s*"([^"]+)"', text))


def placement_for(catalog_id: str) -> dict:
    """Where a design appears in the game library, or why it cannot be published.

    Reads the engine's taxonomy file and CAT-4's ``variant_menu_placement``. Returns
    ``dict(category, subcategory, path, ok, reason)`` where ``category``/``subcategory`` are
    display labels and ``path`` is "Category → Subcategory". ``ok`` is False (and ``reason``
    non-empty) when the role is unlinked, missing, dev-only, or has no declared subcategory.
    """
    from . import studio_promote
    if not catalog_id:
        return dict(category="", subcategory="", path="", ok=False,
                    reason="Unlinked art draft. Link a game role before publishing.")
    try:
        placement = studio_promote.variant_menu_placement(catalog_id)
    except ValueError as exc:
        return dict(category="", subcategory="", path="", ok=False, reason=str(exc))
    row_path = repo_root()/"assets/configs/buildings"/f"{catalog_id}.json"
    try:
        row = json.loads(row_path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        row = {}
    if str(row.get("library_visibility") or "player") == "dev":
        return dict(category="", subcategory="", path="", ok=False,
                    reason=f"{catalog_id} is a dev-only role and is not shown in the player library.")
    category = placement.get("category")
    subcategory = placement.get("subcategory")
    if not category or not subcategory:
        return dict(category="", subcategory="", path="", ok=False,
                    reason=f"{catalog_id} has no menu placement (library_subcategory). "
                           "Set one on the Game buildings page before publishing.")
    labels = taxonomy_labels()
    cat_label = labels.get(category, category)
    sub_label = labels.get(f"{category}.{subcategory}", subcategory)
    return dict(category=cat_label, subcategory=sub_label,
                path=f"{cat_label} → {sub_label}", ok=True, reason="")


def published_packages(design_id: str, catalog_id: str) -> list[dict]:
    """Published Studio packages for this design, one row per package (newest revision).

    A variant package is matched by its ``library.json`` ``design_id``; a base role package
    (no library record) is matched by its folder name against ``catalog_id``.
    """
    from . import studio_promote
    root = repo_root()/"assets/buildings/studio"
    if not root.is_dir():
        return []
    out = []
    for package_dir in sorted(p for p in root.iterdir() if p.is_dir()):
        lib_path = package_dir/"library.json"
        data = {}
        if lib_path.is_file():
            try:
                data = json.loads(lib_path.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                data = {}
        owner = str(data.get("design_id") or "")
        base = str(data.get("base_catalog_id") or package_dir.name.partition(".")[0])
        if design_id:
            if owner != design_id:
                continue
        elif base != catalog_id:
            continue
        if catalog_id and base != catalog_id:
            continue
        try:
            revisions = studio_promote.read_revisions(package_dir.name)
        except (OSError, ValueError):
            revisions = []
        published = [r for r in revisions if r.get("status") == "published"]
        if not published:
            continue
        newest = max(published, key=lambda r: int(r.get("revision") or 0))
        out.append(dict(package_id=package_dir.name, revision=int(newest["revision"]),
                        profile=str(newest.get("profile") or ""),
                        published_at=str(newest.get("published_at") or ""),
                        variant_id=str(data.get("variant_id") or ""),
                        style_pack=str(data.get("style_pack") or "")))
    return out


def _project_exports(path: Path) -> bool:
    exports = path.parent/"exports"
    return exports.is_dir() and any(p.is_dir() and p.name.startswith("study_")
                                    for p in exports.iterdir())


def design_records(projects=None, *, dirty=()):
    """One row per saved project for the Designs page.

    ``dirty`` is a set of project paths whose open draft differs from its saved copy, so a
    published design can be marked ``out of date``. Each row carries the searchable fields
    (kind, name, role, category, subcategory, style pack, status) plus placement and lineage.
    """
    dirty = set(dirty)
    records = []
    for _mtime, path, kind, name in (projects if projects is not None else list_projects()):
        design_id = project_design_id(path)
        catalog_id = ""
        forked_from = ""
        try:
            from .design_study import read_project
            study, _kind = read_project(path)
            catalog_id = study.catalog_id
            forked_from = study.forked_from
        except (OSError, ValueError, KeyError, TypeError):
            pass
        if catalog_id:
            placement = placement_for(catalog_id)
        else:
            placement = dict(category="", subcategory="", path="", ok=False,
                             reason="Unlinked art draft. Link a game role before publishing.")
        packages = published_packages(design_id, catalog_id)
        exported = _project_exports(path)
        status = ("out of date" if path in dirty else "published") if packages else \
                 ("exported" if exported else "draft")
        records.append(dict(
            path=path, kind=kind, name=name, design_id=design_id, catalog_id=catalog_id,
            category=placement["category"], subcategory=placement["subcategory"],
            placement=placement["path"], placement_ok=placement["ok"],
            placement_reason=placement["reason"], status=status, packages=packages,
            style_pack=", ".join(sorted({p["style_pack"] for p in packages if p["style_pack"]})),
            forked_from=forked_from))
    return records


def filter_designs(records, query=""):
    """Substring filter over kind, name, role, category, subcategory, style pack and status.

    Every whitespace-separated term must match somewhere in the record's searchable text.
    """
    terms = [t for t in re.split(r"\s+", (query or "").strip().lower()) if t]
    if not terms:
        return records
    out = []
    for record in records:
        haystack = " ".join((
            record["kind"], record["name"], record["catalog_id"],
            record["category"], record["subcategory"], record["placement"],
            record["style_pack"], record["status"], record["forked_from"],
        )).lower()
        if all(term in haystack for term in terms):
            out.append(record)
    return out
