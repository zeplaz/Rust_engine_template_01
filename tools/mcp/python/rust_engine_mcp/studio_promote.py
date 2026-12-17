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


def promote(export: str | Path, catalog_id: str) -> Path:
    """Validate and install the runtime assets from a Building export."""
    source = Path(export)
    root = repo_root()
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", catalog_id):
        raise ValueError(f"Invalid catalog row {catalog_id!r}")
    if not (root/"assets/configs/buildings"/f"{catalog_id}.json").is_file():
        raise ValueError(f"Unknown building catalog row {catalog_id!r}")
    if not source.name.startswith("study_") or not source.is_dir():
        raise ValueError("Choose the study_* directory from a Studio Building export")

    layout_path = source/"building_bays.json"
    layout = json.loads(layout_path.read_text(encoding="utf-8"))
    if layout.get("schema") != "artist_bays_v1" or not layout.get("cells"):
        raise ValueError("Invalid artist_bays_v1 building layout")
    check_yard(layout)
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
    return destination


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("export", type=Path, help="Path to the Studio exports/study_* directory")
    parser.add_argument("catalog_row", help="Building catalog row ID")
    args = parser.parse_args()
    try:
        destination = promote(args.export, args.catalog_row)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(str(error))
    print(destination)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
