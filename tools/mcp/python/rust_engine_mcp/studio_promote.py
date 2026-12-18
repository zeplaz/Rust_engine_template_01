"""Install a Studio export with `python -m rust_engine_mcp.studio_promote EXPORT CATALOG_ROW`."""
from __future__ import annotations

import argparse
import json
import re
import shutil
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


def write_frontage(layout, directory):
    """Project only the local ground plan for construction. Never pass render data to simulation."""
    review = layout["entrance_review"]
    if review["blocked"]:
        raise ValueError(f"Blocked entrance bays {review['blocked']}")
    cells = [{k: c[k] for k in ("x", "y", "entrance_face")} | ({"primary": True} if c.get("primary") else {})
             for c in layout["cells"]]
    frontage = dict(width=layout["width"], depth=layout["depth"], cells=cells, span=review["span"])
    (directory/"frontage.json").write_text(json.dumps(frontage), encoding="utf-8")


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


def install(export: str | Path, catalog_id: str) -> tuple[Path, dict | None]:
    """Install the package, then write its use tag shares to the catalog row.

    Returns the package directory and the `studio_tags` change ({"before", "after"}) or None.
    """
    result = install_report(export, catalog_id)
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


def install_report(export: str | Path, catalog_id: str, *, variant: str | None = None,
                   display_name: str = "") -> dict:
    """``install`` with the full promotion result.

    Keys: ``package``, ``studio_tags``, ``extent`` (lot, exported origin, padding, tile mask,
    reserved open areas, dropped margin rows), ``limits`` (game limits and violations),
    ``catalog_tiles`` and ``fits_catalog`` (canonical tiles against the row's building size),
    ``instance_ids`` (Studio equipment IDs in row order).
    The package is written in canonical coordinates (study_export_extent).
    """
    source = Path(export)
    root = repo_root()
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", catalog_id):
        raise ValueError(f"Invalid catalog row {catalog_id!r}")
    row_path = root/"assets/configs/buildings"/f"{catalog_id}.json"
    if not row_path.is_file():
        raise ValueError(f"Unknown building catalog row {catalog_id!r}")
    role = json.loads(row_path.read_text(encoding="utf-8"))
    if role.get("role_only") and variant is None:
        variant = source.name
    if not source.name.startswith("study_") or not source.is_dir():
        raise ValueError("Choose the study_* directory from a Studio Building export")

    recipe = source/"recipe.json"
    if recipe.is_file():
        unsupported = extent_mod.recipe_studio_only(json.loads(recipe.read_text(encoding="utf-8")))
        if unsupported:
            raise ValueError("Local wall finishes, openings and signs have no game reader. "
                             + extent_mod.studio_only_reason(unsupported))
    layout_path = source/"building_bays.json"
    layout = json.loads(layout_path.read_text(encoding="utf-8"))
    if layout.get("schema") != "artist_bays_v1" or not layout.get("cells"):
        raise ValueError("Invalid artist_bays_v1 building layout")
    if variant is not None and layout.get("equipment_review"):
        problem = layout["equipment_review"][0]
        raise ValueError(f"Resolve equipment at bay {problem['x']+1},{problem['y']+1}: {problem['reason']}")
    check_yard(layout)
    extent = extent_mod.extent_from_layout(layout)
    limits = extent_mod.limits_report(extent, equipment_review=layout.get("equipment_review") or ())
    if not limits["ok"]:
        first = next(v for v in limits["violations"] if v["blocks_export"])
        raise ValueError(f"{first['id']}: {first['reason']} at {first['at']}")
    layout, notes = extent_mod.canonical_layout(layout, extent)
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

    parent = root/"assets/buildings/studio"
    parent.mkdir(parents=True, exist_ok=True)
    package_id = catalog_id
    if variant is not None:
        package_id = f"{catalog_id}.{variant}"
        if extent_mod.variant_base_id(package_id) != catalog_id or re.search(r"-p\d+$", variant):
            raise ValueError("Choose a variant ID using letters, digits, _ or - without a profile suffix.")
        height = max(c["floors"] for c in layout["cells"]) * layout["storey_m"]
        library = extent_mod.variant_library(extent, package_id, catalog_id,
                                             display_name.strip() or package_id, height)
        issues = extent_mod.variant_problems(library, package_id, extent.size, [catalog_id])
        if issues:
            raise ValueError(issues[0]["reason"])
    destination = parent/package_id
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(f"Studio package already exists at {destination}")
    with tempfile.TemporaryDirectory(prefix=".promote_", dir=parent) as staging:
        package = Path(staging)/package_id
        package.mkdir()
        if variant is not None:
            (package/"library.json").write_text(json.dumps(library, indent=2), encoding="utf-8")
            revision = package/"rev_1"
            revision.mkdir()
            from .study_operations import installed_profile
            placed = [(r["x"], r["y"], r["piece_id"], r["turn"]) for r in layout.get("equipment", ())]
            profile = dict(schema="sim_profile_v1", **shares,
                           **installed_profile(catalog_id, placed, set()))
            (revision/"sim_profile.json").write_text(json.dumps(profile, sort_keys=True, separators=(",", ":")), encoding="utf-8")
        for path in files:
            shutil.copyfile(path, package/path.name)
        (package/layout_path.name).write_text(json.dumps(layout, indent=2), encoding="utf-8")
        write_frontage(layout, package)
        _rename(package, destination)
    catalog_tiles = _catalog_tiles(row_path)
    return dict(package=destination, studio_tags=update_catalog_tags(row_path, shares) if variant is None else None,
                extent=extent_mod.promotion_summary(extent, notes), limits=limits,
                catalog_tiles=catalog_tiles,
                fits_catalog=None if catalog_tiles is None else catalog_tiles == list(extent.tiles),
                instance_ids=instance_ids)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("export", type=Path, help="Path to the Studio exports/study_* directory")
    parser.add_argument("catalog_row", help="Building catalog row ID")
    parser.add_argument("--variant", help="Unique design suffix for the selected role")
    args = parser.parse_args()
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
    if change is None:
        print(f"{args.catalog_row}: studio_tags unchanged")
    else:
        print(f"{args.catalog_row}: studio_tags {change['before']} -> {change['after']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
