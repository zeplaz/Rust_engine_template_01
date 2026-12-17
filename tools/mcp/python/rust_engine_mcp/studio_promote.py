"""Install a Studio export with `python -m rust_engine_mcp.studio_promote EXPORT CATALOG_ROW`."""
from __future__ import annotations

import argparse
import json
import re
import shutil
import tempfile
from pathlib import Path

from PIL import Image

from .paths import repo_root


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
    source = Path(export)
    root = repo_root()
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", catalog_id):
        raise ValueError(f"Invalid catalog row {catalog_id!r}")
    row_path = root/"assets/configs/buildings"/f"{catalog_id}.json"
    if not row_path.is_file():
        raise ValueError(f"Unknown building catalog row {catalog_id!r}")
    if not source.name.startswith("study_") or not source.is_dir():
        raise ValueError("Choose the study_* directory from a Studio Building export")

    layout_path = source/"building_bays.json"
    layout = json.loads(layout_path.read_text(encoding="utf-8"))
    if layout.get("schema") != "artist_bays_v1" or not layout.get("cells"):
        raise ValueError("Invalid artist_bays_v1 building layout")
    check_yard(layout)
    shares = catalog_tag_shares(layout)
    emission = layout["emission"]
    mask_size = (len(layout["cells"]), 4 * max(cell["floors"] for cell in layout["cells"]) + 1)
    if emission["lamp_row"] != mask_size[1] - 1:
        raise ValueError("Invalid lamp row in Studio emission layout")
    files = [layout_path]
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
    destination = parent/catalog_id
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(f"Studio package already exists at {destination}")
    with tempfile.TemporaryDirectory(prefix=".promote_", dir=parent) as staging:
        package = Path(staging)/catalog_id
        package.mkdir()
        for path in files:
            shutil.copyfile(path, package/path.name)
        write_frontage(layout, package)
        package.rename(destination)
    return destination, update_catalog_tags(row_path, shares)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("export", type=Path, help="Path to the Studio exports/study_* directory")
    parser.add_argument("catalog_row", help="Building catalog row ID")
    args = parser.parse_args()
    try:
        destination, change = install(args.export, args.catalog_row)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(str(error))
    print(destination)
    if change is None:
        print(f"{args.catalog_row}: studio_tags unchanged")
    else:
        print(f"{args.catalog_row}: studio_tags {change['before']} -> {change['after']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
