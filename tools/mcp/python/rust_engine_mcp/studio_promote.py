"""Install a Studio export with `python -m rust_engine_mcp.studio_promote EXPORT CATALOG_ROW`.

CAT-4 also exposes ``publish`` (new revision / new variant / new variant that replaces),
``withdraw`` and ``recall``: revision folders ``rev_<n>/`` with a PAR-REVDIR manifest and the
PAR-PIN ``sim_profile.json`` (use-tag shares + frontage, canonical JSON).
"""
from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import json
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image

from .paths import repo_root
from . import study_export_extent as extent_mod


def _check_png(path: Path, size: tuple[int, int] | None = None) -> None:
    with Image.open(path) as image:
        if image.format != "PNG" or (size is not None and image.size != size):
            raise ValueError(f"Invalid package image {path.name}")
        if max(image.size) > 4096:
            raise ValueError(f"Oversized package image {path.name}")
        image.verify()


THUMBNAIL_NAME = "thumbnail.png"
THUMBNAIL_MAX = 256


def _write_thumbnail(albedo: Path, package: Path) -> str:
    """Capture the variant card thumbnail from the baked albedo (deterministic downscale)."""
    with Image.open(albedo) as image:
        thumbnail = image.convert("RGB")
        thumbnail.thumbnail((THUMBNAIL_MAX, THUMBNAIL_MAX), Image.Resampling.LANCZOS)
        thumbnail.save(package/THUMBNAIL_NAME)
    return THUMBNAIL_NAME


YARD_FILLS = ("ground", "grass", "paved", "trees", "pool")


def check_yard(layout) -> None:
    """Validate the optional courtyard fill key. It is copied to the package unchanged."""
    if "yard" not in layout:
        return
    yard = layout["yard"]
    if not isinstance(yard, dict) or type(yard.get("seed")) is not int or not isinstance(yard.get("cells"), list):
        raise ValueError("Invalid courtyard fill: yard needs an integer seed and a cells list")
    built = {(c["x"], c["y"]) for c in layout["cells"]}
    inactive = {(row[0], row[1]) for row in layout.get("inactive", ())}
    seen = set()
    for row in yard["cells"]:
        if (not isinstance(row, list) or len(row) != 3 or type(row[0]) is not int
                or type(row[1]) is not int or not isinstance(row[2], str)):
            raise ValueError(f"Invalid courtyard fill cell {row!r}: expected [x, y, fill]")
        x, y, fill = row
        if fill not in YARD_FILLS:
            raise ValueError(f"Unknown courtyard fill {fill!r} at {x}, {y}. Use one of {', '.join(YARD_FILLS)}")
        if not (0 <= x < layout["width"] and 0 <= y < layout["depth"]):
            raise ValueError(f"Courtyard fill at {x}, {y} is outside the {layout['width']} × {layout['depth']} grid")
        if (x, y) in built:
            raise ValueError(f"Courtyard fill at {x}, {y} is on a built bay")
        if (x, y) in inactive:
            raise ValueError(f"Courtyard fill at {x}, {y} is on an inactive bay")
        if (x, y) in seen:
            raise ValueError(f"Courtyard fill at {x}, {y} is listed twice")
        seen.add((x, y))


def frontage_dict(layout):
    """The frontage content written to ``frontage.json`` and folded into ``sim_profile.json``.

    Project only the local ground plan for construction. Never pass render data to simulation.
    """
    review = layout["entrance_review"]
    if review["blocked"]:
        raise ValueError(f"Blocked entrance bays {review['blocked']}")
    if layout.get("access_errors"):
        raise ValueError("Invalid access: " + "; ".join(layout["access_errors"]))
    cells = [{k: c[k] for k in ("x", "y", "entrance_face")} | ({"primary": True} if c.get("primary") else {})
             for c in layout["cells"]]
    frontage = dict(width=layout["width"], depth=layout["depth"], cells=cells, span=review["span"])
    if layout.get("access") is not None:
        frontage["access"] = layout["access"]
    return frontage


def write_frontage(layout, directory):
    """Project only the local ground plan for construction. Never pass render data to simulation."""
    (directory/"frontage.json").write_text(json.dumps(frontage_dict(layout)), encoding="utf-8")


# Studio use tag -> catalog `studio_tags` key (APS-TAG-SIM). The game reads tags only from the catalog row.
CATALOG_TAG_KEYS = {"Utility room": "utility", "Workshop": "workshop", "Storage": "storage", "Reinforced": "reinforced"}


def catalog_tag_shares(layout) -> dict:
    """Each use tag's share of total floor area, 0..1 to 3 decimals. Zero shares are omitted."""
    tags = layout.get("usage_tags") or {}
    total = sum(16 * cell.get("floors", 0) for cell in layout.get("cells", ()))
    shares = {}
    for tag, key in CATALOG_TAG_KEYS.items():
        row = tags.get(tag)
        if not isinstance(row, dict):
            continue
        if total and isinstance(row.get("floor_area_m2"), (int, float)):
            share = row["floor_area_m2"] / total
        else:
            share = row.get("share", 0.0) or 0.0
        share = round(min(max(float(share), 0.0), 1.0), 3)
        if share > 0:
            shares[key] = share
    return shares


def _json_style(text: str) -> dict:
    """Detect indentation, newline and escaping so a rewrite only changes what it must."""
    newline = "\r\n" if "\r\n" in text else "\n"
    indent = None
    for line in text.splitlines()[1:]:
        stripped = line.lstrip(" \t")
        if stripped and stripped != line:
            lead = line[:len(line) - len(stripped)]
            indent = lead if lead.startswith("\t") else len(lead)
            break
    return dict(newline=newline, indent=indent, trailing=text.endswith(("\n", "\r\n")),
                ensure_ascii="\\u" in text)


def update_catalog_tags(row_path: Path, shares: dict) -> dict | None:
    """Set or remove `studio_tags` in a catalog row. Returns {"before", "after"} or None if unchanged."""
    text = row_path.read_bytes().decode("utf-8")  # keep CRLF visible for style detection
    row = json.loads(text)
    if not isinstance(row, dict):
        raise ValueError(f"Catalog row {row_path.name} is not a JSON object")
    before = row.get("studio_tags")
    after = dict(shares) or None
    if before == after:
        return None
    if after is None:
        row.pop("studio_tags", None)
    else:
        row["studio_tags"] = after  # replaces in place when present, otherwise appends
    style = _json_style(text)
    out = json.dumps(row, indent=style["indent"], ensure_ascii=style["ensure_ascii"])
    if style["newline"] != "\n":
        out = out.replace("\n", style["newline"])
    if style["trailing"]:
        out += style["newline"]
    row_path.write_bytes(out.encode("utf-8"))
    return dict(before=before, after=after)


def promote(export: str | Path, catalog_id: str) -> Path:
    """Validate and install the runtime assets from a Building export."""
    return install(export, catalog_id)[0]


def install(export: str | Path, catalog_id: str, variant: str | None = None,
            display_name: str = "") -> tuple[Path, dict | None]:
    """Install the package, then write its use tag shares to the catalog row.

    With ``variant``, installs ``<catalog_id>.<variant>`` as a Studio variant (LIB-0 rule 3):
    the package carries ``library.json`` and a thumbnail, and the catalog row is left untouched.

    Returns the package directory and the `studio_tags` change ({"before", "after"}) or None.
    """
    result = install_report(export, catalog_id, variant=variant, display_name=display_name)
    return result["package"], result["studio_tags"]


def _rename(source: Path, destination: Path, attempts: int = 5) -> None:
    """Atomic folder move. Windows scanners briefly lock fresh files, so retry a few times."""
    for attempt in range(attempts):
        try:
            source.rename(destination)
            return
        except PermissionError:
            if attempt == attempts - 1:
                raise
            time.sleep(0.05 * (attempt + 1))


def _catalog_tiles(row_path: Path):
    try:
        row = json.loads(row_path.read_text(encoding="utf-8"))
        return [int(row["building_size_x"]), int(row["building_size_y"])]
    except (OSError, ValueError, TypeError, KeyError):
        return None


def equipment_instance_ids(rows, *, strict: bool) -> list:
    """Studio instance IDs of equipment rows, in row order.

    With ``strict`` (a variant install), rows must each carry a unique ID; otherwise the
    install is refused. Without it, a missing ID is listed as None.
    """
    ids = [r.get("instance_id") for r in rows]
    if strict and rows and (any(not i for i in ids) or len(set(ids)) != len(ids)):
        raise ValueError("Re-export the design: equipment rows need unique instance IDs.")
    return ids


def _menu_placement(row: dict) -> dict:
    """Split a role's ``library_subcategory`` (``<category>.<sub>``) into its two ids."""
    placement = row.get("library_subcategory")
    if isinstance(placement, str) and placement.strip():
        category, _, subcategory = placement.strip().partition(".")
        return dict(category=category, subcategory=subcategory)
    return dict(category=None, subcategory=None)


def variant_menu_placement(catalog_id: str) -> dict:
    """Where a promoted variant will appear: the base role's category and subcategory.

    LIB-0 rule 5: taxonomy is data. The variant inherits the base role's ``library_subcategory``
    (a ``<category>.<sub>`` id from ``library_taxonomy.ron``). Raises ``ValueError`` when the
    catalog role is missing.
    """
    row_path = repo_root()/"assets/configs/buildings"/f"{catalog_id}.json"
    if not row_path.is_file():
        raise ValueError(f"Unknown building catalog row {catalog_id!r}")
    return _menu_placement(json.loads(row_path.read_text(encoding="utf-8")))


# ---- revisions, simulation profiles and lineage (CAT-4) ---------------------------------------
STUDIO_PACKAGES = "assets/buildings/studio"
DEFAULT_RIGHTS = {"use": True, "source": True, "trade": True}
# Revision content, in addition to ``sim_profile.json`` and ``manifest.json`` (which is excluded
# from the hash). ``frontage.json`` stays at the package root: construction reads it there.
REVISION_FILES = ("building_bays.json", "emission_powered.png", "emission_brownout.png",
                  "emission_off.png", "albedo.png", "signs.png")


def package_path(package_id: str) -> Path:
    return repo_root() / STUDIO_PACKAGES / package_id


def studio_package_check(package_dir: Path) -> dict | None:
    """Run the leaf crate's `studio_package_check` on a package directory (PAR-SCHEMA rule 3).

    Returns ``{"ok": bool, "verdicts": [...]}`` parsed from the binary's JSON, or ``None`` when
    the binary has not been built (the Python-side ``limits_report`` still gates the export with
    the same stable ids, so promotion never silently accepts a rejected package).
    """
    debug = repo_root() / "target" / "debug" / "studio_package_check.exe"
    release = repo_root() / "target" / "release" / "studio_package_check.exe"
    exe = debug if debug.is_file() else (release if release.is_file() else None)
    if exe is None:
        return None
    try:
        proc = subprocess.run([str(exe), str(package_dir)], capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.SubprocessError):
        return None
    try:
        verdict = json.loads(proc.stdout.strip() or "{}")
    except ValueError:
        return None
    verdict.setdefault("ok", proc.returncode == 0)
    return verdict


def _variant_id_ok(package_id: str, variant: str, catalog_id: str) -> None:
    if extent_mod.variant_base_id(package_id) != catalog_id or re.search(r"-p\d+$", variant):
        raise ValueError("Choose a variant ID using letters, digits, _ or - without a profile suffix.")


def _variant_library(extent, package_id, catalog_id, display_name, layout, placement):
    """The ``library.json`` record read_studio_variant expects, with the LIB-0 rule-3 extras."""
    height = max(c["floors"] for c in layout["cells"]) * layout["storey_m"]
    library = extent_mod.variant_library(extent, package_id, catalog_id,
                                         display_name.strip() or package_id, height)
    library.update(
        category=placement["category"],
        subcategory=placement["subcategory"],
        thumbnail=THUMBNAIL_NAME,
        style_pack="",
        units=[dict(piece_id=r["piece_id"], instance_id=r["instance_id"])
               for r in layout.get("equipment", ())],
    )
    issues = extent_mod.variant_problems(library, package_id, extent.size, [catalog_id])
    if issues:
        raise ValueError(issues[0]["reason"])
    return library


def profile_document(layout, shares):
    """PAR-PIN rule 1: the revision's simulation inputs (use-tag shares + frontage), not results."""
    return dict(schema="sim_profile_v1", **shares, frontage=frontage_dict(layout))


def canonical_json(obj) -> bytes:
    """Canonical JSON: sorted keys, no insignificant whitespace (equal content, equal bytes)."""
    return json.dumps(obj, sort_keys=True, separators=(",", ":")).encode("utf-8")


def profile_sha256(profile) -> str:
    """SHA-256 over the canonical ``sim_profile.json`` bytes (PAR-PIN rule 2)."""
    return hashlib.sha256(canonical_json(profile)).hexdigest()


def revision_hash(directory: Path) -> str:
    """PAR-REVDIR recipe: SHA-256 over every file except ``manifest.json``, sorted by
    ``/``-separated relative path, each fed as path bytes, one 0 byte, then the file bytes."""
    entries = sorted(p.relative_to(directory).as_posix()
                     for p in directory.rglob("*") if p.is_file())
    entries = [rel for rel in entries if rel != "manifest.json"]
    digest = hashlib.sha256()
    for rel in entries:
        digest.update(rel.encode("utf-8"))
        digest.update(b"\0")
        digest.update((directory / rel).read_bytes())
    return digest.hexdigest()


def read_revisions(package_id: str) -> list[dict]:
    """The variant-level ``revisions.json`` rows (an empty list when absent)."""
    path = package_path(package_id) / "revisions.json"
    if not path.is_file():
        return []
    data = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(data, list):
        return data
    if isinstance(data, dict) and isinstance(data.get("revisions"), list):
        return data["revisions"]
    raise ValueError(f"Invalid revisions.json in {package_id}")


def write_revisions(package_id: str, rows: list[dict]) -> None:
    folder = package_path(package_id)
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "revisions.json").write_text(json.dumps({"revisions": rows}, indent=2), encoding="utf-8")


def _published_at(now=None) -> str:
    return (now or _dt.datetime.now(_dt.timezone.utc)).isoformat()


def _find_row(rows, revision):
    for row in rows:
        if row.get("revision") == revision:
            return row
    return None


def _next_revision(rows) -> int:
    return max((int(r["revision"]) for r in rows if isinstance(r.get("revision"), int)), default=0) + 1


def _newest_published_sha256(rows) -> str:
    published = [r for r in rows if r.get("status") == "published" and r.get("sha256")]
    return max(published, key=lambda r: r["revision"])["sha256"] if published else ""


def newest_published(package_id: str) -> int | None:
    """The highest ``published`` revision number (withdrawn and recalled are never newest)."""
    published = [int(r["revision"]) for r in read_revisions(package_id)
                 if r.get("status") == "published" and isinstance(r.get("revision"), int)]
    return max(published) if published else None


def _next_profile(rows, phash: str) -> str:
    """Reuse an existing profile number when ``profile_sha256`` matches, else the next ``p<k>``."""
    for row in rows:
        if row.get("profile_sha256") == phash and isinstance(row.get("profile"), str) and row["profile"]:
            return row["profile"]
    numbers = [int(r["profile"][1:]) for r in rows if isinstance(r.get("profile"), str)
               and r["profile"].startswith("p") and r["profile"][1:].isdigit()]
    return f"p{max(numbers, default=0) + 1}"


def _manifest(package_id, revision, sha256, parent_sha256, author, rights) -> dict:
    return dict(package_id=package_id, revision=revision, sha256=sha256,
                parent_sha256=parent_sha256, author=author, rights=rights)


def _prepare_export(export, catalog_id, variant=None):
    """Validate a Studio export and return everything a package or revision needs to write.

    Mirrors the old ``install_report`` validation: canonical layout, limits, use-tag shares,
    instance IDs, the emission masks and the albedo are all checked once here.
    """
    from .study_plan import validate_layout_connector_pins

    source = Path(export)
    root = repo_root()
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", catalog_id):
        raise ValueError(f"Invalid catalog row {catalog_id!r}")
    row_path = root/"assets/configs/buildings"/f"{catalog_id}.json"
    if not row_path.is_file():
        raise ValueError(f"Unknown building catalog row {catalog_id!r}")
    role = json.loads(row_path.read_text(encoding="utf-8"))
    placement = _menu_placement(role)
    if role.get("role_only") and variant is None:
        variant = source.name
    if not source.name.startswith("study_") or not source.is_dir():
        raise ValueError("Choose the study_* directory from a Studio Building export")
    layout_path = source/"building_bays.json"
    layout = json.loads(layout_path.read_text(encoding="utf-8"))
    if layout.get("schema") != "artist_bays_v1" or not layout.get("cells"):
        raise ValueError("Invalid artist_bays_v1 building layout")
    if variant is not None and layout.get("equipment_review"):
        problem = layout["equipment_review"][0]
        raise ValueError(f"Resolve equipment at bay {problem['x']+1},{problem['y']+1}: {problem['reason']}")
    validate_layout_connector_pins(layout)
    check_yard(layout)
    wall_problems = extent_mod.wall_section_problems(layout)
    if wall_problems:
        raise ValueError(f"wall_sections: {wall_problems[0]['reason']}")
    extent = extent_mod.extent_from_layout(layout)
    limits = extent_mod.limits_report(extent, equipment_review=layout.get("equipment_review") or ())
    if not limits["ok"]:
        first = next(v for v in limits["violations"] if v["blocks_export"])
        raise ValueError(f"{first['id']}: {first['reason']} at {first['at']}")
    layout, notes = extent_mod.canonical_layout(layout, extent)
    validate_layout_connector_pins(layout)
    shares = catalog_tag_shares(layout)
    instance_ids = equipment_instance_ids(layout.get("equipment", ()), strict=variant is not None)
    emission = layout["emission"]
    mask_size = (len(layout["cells"]), 4 * max(cell["floors"] for cell in layout["cells"]) + 1)
    if emission["lamp_row"] != mask_size[1] - 1:
        raise ValueError("Invalid lamp row in Studio emission layout")
    files = []
    for state in ("powered", "brownout", "off"):
        name = f"emission_{state}.png"
        if emission["maps"].get(state) != name:
            raise ValueError(f"Invalid {state} emission map name")
        path = source/name
        _check_png(path, mask_size)
        files.append(path)
    albedo = source/"albedo.png"
    _check_png(albedo)
    files.append(albedo)
    signs = source/"signs.png"
    if signs.is_file():
        _check_png(signs)
        files.append(signs)
    elif any(row.get("sign_ref") for row in layout.get("wall_sections", ())):
        raise ValueError("wall_sections references a baked sign but signs.png is missing")
    return dict(source=source, layout=layout, layout_name=layout_path.name, files=files, albedo=albedo,
                extent=extent, notes=notes, limits=limits, shares=shares, instance_ids=instance_ids,
                placement=placement, variant=variant, role=role, catalog_tiles=_catalog_tiles(row_path),
                row_path=row_path)


def _migrate_flat(package_id: str, *, now=None) -> bool:
    """Turn a legacy flat package (``building_bays.json`` at the root, no ``rev_*``) into ``rev_1/``.

    The migrated revision is profile ``p1`` (PAR-PIN rule 5). ``frontage.json`` stays at the root.
    """
    pkg = package_path(package_id)
    if not pkg.is_dir():
        return False
    if any(child.name.startswith("rev_") for child in pkg.iterdir()):
        return False
    layout_path = pkg / "building_bays.json"
    if not layout_path.is_file():
        return False
    layout = json.loads(layout_path.read_text(encoding="utf-8"))
    profile = profile_document(layout, catalog_tag_shares(layout))
    rev = pkg / "rev_1"
    rev.mkdir()
    for name in REVISION_FILES:
        source = pkg / name
        if source.is_file():
            source.rename(rev / name)
    (rev / "sim_profile.json").write_bytes(canonical_json(profile))
    sha256 = revision_hash(rev)
    (rev / "manifest.json").write_text(
        json.dumps(_manifest(package_id, 1, sha256, "", "", dict(DEFAULT_RIGHTS)), indent=2),
        encoding="utf-8")
    rows = read_revisions(package_id)
    rows.append(dict(revision=1, sha256=sha256, profile="p1", profile_sha256=profile_sha256(profile),
                     status="published", reason="", fix_revision=None, published_at=_published_at(now)))
    write_revisions(package_id, rows)
    return True


def _existing_footprint(package_id):
    """The ``(tiles, mask)`` of the newest published revision, or None when nothing is comparable."""
    pkg = package_path(package_id)
    rows = sorted((r for r in read_revisions(package_id)
                   if r.get("status") == "published" and isinstance(r.get("revision"), int)),
                  key=lambda r: r["revision"], reverse=True)
    layout = None
    for row in rows:
        candidate = pkg / f"rev_{row['revision']}" / "building_bays.json"
        if candidate.is_file():
            layout = json.loads(candidate.read_text(encoding="utf-8"))
            break
    if layout is None:
        flat = pkg / "building_bays.json"
        if flat.is_file():
            layout = json.loads(flat.read_text(encoding="utf-8"))
    if layout is None:
        return None
    extent = extent_mod.extent_from_layout(layout)
    return (tuple(extent.tiles), tuple(extent.mask))


def _check_footprint(package_id, extent) -> None:
    """A new revision refuses a footprint change under the same variant id (CAT-0 rule 4)."""
    existing = _existing_footprint(package_id)
    if existing is not None and existing != (tuple(extent.tiles), tuple(extent.mask)):
        raise ValueError("A new revision cannot change the footprint under the same variant id; "
                         "publish it as a new variant")


def _write_revision(data, catalog_id, package_id, revision, parent_sha256, author, rights, now,
                    *, design_id="", forked_from=None, display_name=""):
    """Write ``rev_<revision>/`` (manifest, package files, ``sim_profile.json``), then update the
    variant-level ``revisions.json``, ``frontage.json``, ``library.json`` and thumbnail. An existing
    revision folder is never edited (PAR-REV rule 2)."""
    layout = data["layout"]
    pkg = package_path(package_id)
    pkg.mkdir(parents=True, exist_ok=True)
    rev = pkg / f"rev_{revision}"
    if rev.exists():
        raise FileExistsError(f"Revision folder already exists at {rev}")
    rev.mkdir()
    for path in data["files"]:
        shutil.copyfile(path, rev / path.name)
    (rev / data["layout_name"]).write_text(json.dumps(layout, indent=2), encoding="utf-8")
    profile = profile_document(layout, data["shares"])
    (rev / "sim_profile.json").write_bytes(canonical_json(profile))
    sha256 = revision_hash(rev)
    manifest = _manifest(package_id, revision, sha256, parent_sha256, author,
                         dict(rights) if rights else dict(DEFAULT_RIGHTS))
    (rev / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    # Construction reads frontage.json at the package root (studio_entrance.rs), never inside rev.
    write_frontage(layout, pkg)
    phash = profile_sha256(profile)
    rows = read_revisions(package_id)
    profile_number = _next_profile(rows, phash)
    rows.append(dict(revision=revision, sha256=sha256, profile=profile_number, profile_sha256=phash,
                     status="published", reason="", fix_revision=None, published_at=_published_at(now)))
    write_revisions(package_id, rows)
    if data["variant"] is not None:
        _write_thumbnail(data["albedo"], pkg)
        library = _variant_library(data["extent"], package_id, catalog_id, display_name, layout,
                                   data["placement"])
        existing = {}
        lib_path = pkg / "library.json"
        if lib_path.is_file():
            existing = json.loads(lib_path.read_text(encoding="utf-8"))
        library.update(
            revision=revision,
            design_id=design_id or existing.get("design_id") or "",
            forked_from=(forked_from if forked_from is not None else existing.get("forked_from")) or "",
            published_at=_published_at(now),
        )
        # Preserve a retirement: publishing a new revision of a retired variant must not silently
        # un-retire it (PAR-REV rule 5 / CAT-9-SIBLING `retired` -> `replaced_by`).
        for key in ("retired", "replaced_by"):
            if key in existing:
                library[key] = existing[key]
        lib_path.write_text(json.dumps(library, indent=2), encoding="utf-8")
    return dict(package=package_id, revision=revision, sha256=sha256, profile=profile_number,
                profile_sha256=phash)


def _retire_variant(old_id: str, new_id: str) -> None:
    """Mark an old variant ``retired`` with ``replaced_by`` (PAR-REV rule 5)."""
    lib_path = package_path(old_id) / "library.json"
    if not lib_path.is_file():
        raise ValueError(f"No library record for {old_id} to retire")
    library = json.loads(lib_path.read_text(encoding="utf-8"))
    library["retired"] = True
    library["replaced_by"] = new_id
    lib_path.write_text(json.dumps(library, indent=2), encoding="utf-8")


def publish(export, catalog_id, *, mode="revision", variant=None, replace=None, display_name="",
            author="", design_id="", forked_from=None, rights=None, now=None) -> dict:
    """Publish a Studio export (PAR-REV rule 5).

    ``mode``: ``revision`` appends ``rev_<n+1>`` to an existing package (same footprint),
    ``variant`` creates a new sibling ``<catalog_id>.<variant>``, and ``replace`` creates a new
    variant that retires ``replace`` (the old variant's ``library.json`` gains ``retired`` +
    ``replaced_by``). A footprint change under the same variant id is refused.
    """
    if mode not in ("revision", "variant", "replace"):
        raise ValueError("Choose new revision, new variant, or new variant that replaces")
    variant = (variant or "").strip() or None
    replace = (replace or "").strip() or None
    if mode in ("variant", "replace") and not variant:
        raise ValueError("A new variant needs a variant ID")
    if mode == "replace" and not replace:
        raise ValueError("A replacement needs the variant ID being replaced")

    data = _prepare_export(export, catalog_id, variant)
    variant = data["variant"]
    package_id = catalog_id if variant is None else f"{catalog_id}.{variant}"
    if variant is not None:
        _variant_id_ok(package_id, variant, catalog_id)
    if mode in ("variant", "replace"):
        if package_path(package_id).exists():
            raise FileExistsError(f"Studio package already exists at {package_path(package_id)}")
        revision, parent_sha256, retired = 1, "", None
    else:
        if not package_path(package_id).exists():
            raise ValueError(f"No existing package {package_id} to revise")
        _migrate_flat(package_id, now=now)
        _check_footprint(package_id, data["extent"])
        rows = read_revisions(package_id)
        revision = _next_revision(rows)
        parent_sha256 = _newest_published_sha256(rows)
        retired = None

    result = _write_revision(data, catalog_id, package_id, revision, parent_sha256, author, rights,
                             now, design_id=design_id, forked_from=forked_from, display_name=display_name)
    if mode == "replace":
        old_id = f"{catalog_id}.{replace}"
        _retire_variant(old_id, package_id)
        result["retired"] = old_id
    return result


def withdraw(package_id: str, revision: int, reason: str) -> dict:
    """Mark a revision ``withdrawn`` (broken art) with a reason (PAR-REV rule 7)."""
    reason = (reason or "").strip()
    if not reason:
        raise ValueError("A withdrawal needs a reason")
    rows = read_revisions(package_id)
    row = _find_row(rows, revision)
    if row is None:
        raise ValueError(f"{package_id} has no revision {revision}")
    row["status"] = "withdrawn"
    row["reason"] = reason
    row["fix_revision"] = None
    write_revisions(package_id, rows)
    return row


def recall(package_id: str, revision: int, fix_revision: int, reason: str) -> dict:
    """Mark a revision ``recalled`` and name a fix revision of the SAME variant (PAR-REV rule 8).

    A fix revision in another variant is refused.
    """
    reason = (reason or "").strip()
    if not reason:
        raise ValueError("A recall needs a reason")
    rows = read_revisions(package_id)
    row = _find_row(rows, revision)
    if row is None:
        raise ValueError(f"{package_id} has no revision {revision}")
    if not any(r.get("revision") == fix_revision and r.get("status") == "published" for r in rows):
        raise ValueError(f"Fix revision {fix_revision} is not a published revision of {package_id}; "
                         "a recall never crosses variants")
    row["status"] = "recalled"
    row["reason"] = reason
    row["fix_revision"] = fix_revision
    write_revisions(package_id, rows)
    return row


def install_report(export: str | Path, catalog_id: str, *, variant: str | None = None,
                   display_name: str = "") -> dict:
    """``install`` with the full promotion result.

    Keys: ``package``, ``studio_tags``, ``extent`` (lot, exported origin, padding, tile mask,
    reserved open areas, dropped margin rows), ``limits`` (game limits and violations),
    ``catalog_tiles`` and ``fits_catalog`` (canonical tiles against the row's building size),
    ``instance_ids`` (Studio equipment IDs in row order), and ``category``/``subcategory``
    (the library placement a promoted variant inherits from its base role, LIB-0 rule 5).
    The package is written in canonical coordinates (study_export_extent).

    A variant install now publishes ``rev_1/`` with the CAT-4 manifest and ``sim_profile.json``;
    a role install keeps the legacy flat package (it migrates to ``rev_1/`` on its first publish).
    """
    data = _prepare_export(export, catalog_id, variant)
    variant = data["variant"]
    package_id = catalog_id if variant is None else f"{catalog_id}.{variant}"
    if variant is not None:
        _variant_id_ok(package_id, variant, catalog_id)
    parent = repo_root()/"assets/buildings/studio"
    parent.mkdir(parents=True, exist_ok=True)
    destination = parent/package_id
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(f"Studio package already exists at {destination}")
    if variant is not None:
        _write_revision(data, catalog_id, package_id, 1, "", "", None, None, display_name=display_name)
    else:
        with tempfile.TemporaryDirectory(prefix=".promote_", dir=parent) as staging:
            package = Path(staging)/package_id
            package.mkdir()
            for path in data["files"]:
                shutil.copyfile(path, package/path.name)
            (package/data["layout_name"]).write_text(json.dumps(data["layout"], indent=2), encoding="utf-8")
            write_frontage(data["layout"], package)
            _rename(package, destination)
    catalog_tiles = data["catalog_tiles"]
    check_dir = destination
    if not (check_dir / "building_bays.json").is_file():
        check_dir = destination / "rev_1"
    return dict(package=destination,
                studio_tags=update_catalog_tags(data["row_path"], data["shares"]) if variant is None else None,
                extent=extent_mod.promotion_summary(data["extent"], data["notes"]), limits=data["limits"],
                check=studio_package_check(check_dir),
                catalog_tiles=catalog_tiles,
                fits_catalog=None if catalog_tiles is None else catalog_tiles == list(data["extent"].tiles),
                instance_ids=data["instance_ids"],
                category=data["placement"]["category"], subcategory=data["placement"]["subcategory"])


def _promote_cli(argv):
    parser = argparse.ArgumentParser(description="Install a Studio export")
    parser.add_argument("export", type=Path, help="Path to the Studio exports/study_* directory")
    parser.add_argument("catalog_row", help="Building catalog row ID")
    parser.add_argument("--variant", help="Unique design suffix for the selected role")
    args = parser.parse_args(argv)
    try:
        result = install_report(args.export, args.catalog_row, variant=args.variant)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(str(error))
    destination, change, extent = result["package"], result["studio_tags"], result["extent"]
    print(destination)
    print(f"exported origin {extent['origin']} (lot bays), padding {extent['padding']}, "
          f"{extent['tiles'][0]} x {extent['tiles'][1]} tiles, {extent['occupied_tiles']} occupied")
    if result["fits_catalog"] is False:
        print(f"{args.catalog_row}: catalogue size {result['catalog_tiles']} differs from the exported tiles")
    for row in result["limits"]["violations"]:
        print(f"{row['id']}: {row['reason']} {row['at']}")
    check = result.get("check")
    if check is not None:
        for row in check.get("verdicts", ()):
            print(f"{row['id']}: {row['reason']}")
    if change is None:
        print(f"{args.catalog_row}: studio_tags unchanged")
    else:
        print(f"{args.catalog_row}: studio_tags {change['before']} -> {change['after']}")
    return 0


def _publish_cli(argv):
    parser = argparse.ArgumentParser(description="Publish a Studio variant revision")
    parser.add_argument("export", type=Path, help="Path to the Studio exports/study_* directory")
    parser.add_argument("catalog_row", help="Building catalog row ID")
    parser.add_argument("--mode", choices=("revision", "variant", "replace"), default="revision",
                        help="new revision, new variant, or new variant that replaces")
    parser.add_argument("--variant", help="Variant suffix (required for variant/replace)")
    parser.add_argument("--replace", help="Existing variant suffix this new variant replaces")
    parser.add_argument("--author", default="", help="Revision author")
    parser.add_argument("--design-id", default="", help="Studio design id")
    parser.add_argument("--forked-from", default=None, help="Design id this design was forked from")
    args = parser.parse_args(argv)
    try:
        result = publish(args.export, args.catalog_row, mode=args.mode, variant=args.variant,
                         replace=args.replace, author=args.author, design_id=args.design_id,
                         forked_from=args.forked_from)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(str(error))
    print(f"{result['package']} revision {result['revision']} profile {result['profile']} "
          f"sha256 {result['sha256']}")
    if result.get("retired"):
        print(f"retired {result['retired']} (replaced by {result['package']})")
    return 0


def _withdraw_cli(argv):
    parser = argparse.ArgumentParser(description="Withdraw a Studio revision (broken art)")
    parser.add_argument("package_id", help="The package id (catalog row or <role>.<variant>)")
    parser.add_argument("revision", type=int, help="Revision number to withdraw")
    parser.add_argument("--reason", required=True, help="Why this revision is withdrawn")
    args = parser.parse_args(argv)
    try:
        withdraw(args.package_id, args.revision, args.reason)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(str(error))
    print(f"{args.package_id} revision {args.revision} withdrawn")
    return 0


def _recall_cli(argv):
    parser = argparse.ArgumentParser(description="Recall a Studio revision (faulty simulation data)")
    parser.add_argument("package_id", help="The package id (catalog row or <role>.<variant>)")
    parser.add_argument("revision", type=int, help="Revision number to recall")
    parser.add_argument("fix_revision", type=int, help="Fix revision of the SAME variant")
    parser.add_argument("--reason", required=True, help="Why this revision is recalled")
    args = parser.parse_args(argv)
    try:
        recall(args.package_id, args.revision, args.fix_revision, args.reason)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(str(error))
    print(f"{args.package_id} revision {args.revision} recalled to revision {args.fix_revision}")
    return 0


def main() -> int:
    argv = sys.argv[1:]
    command = argv[0] if argv and argv[0] in ("publish", "withdraw", "recall") else "promote"
    rest = argv[1:] if command != "promote" else argv
    return {"promote": _promote_cli, "publish": _publish_cli,
            "withdraw": _withdraw_cli, "recall": _recall_cli}[command](rest)


if __name__ == "__main__":
    raise SystemExit(main())
