"""Bake the loaded and night sheets named in batch.json into staging. Never installs.

From the repository root: python assets/staging/vehicle_sheets/aps_veh_sheets/run_batch.py
"""

import hashlib
import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path[:0] = [str(ROOT / "tools/mcp/python"), str(ROOT / "tools/mcp")]

from art_pipeline_suite.vehicle_families_panel import vehicle_massing_qc  # noqa: E402
from rust_engine_mcp import vehicle_document as vd  # noqa: E402
from rust_engine_mcp import vehicle_sheets as vs  # noqa: E402

# (variant, grammar state, load, lighting)
ROWS = (("empty_midday", "empty", "empty", "midday"), ("empty_night", "night", "empty", "night"),
        ("full_midday", "full", "full", "midday"), ("full_night", "night_full", "full", "night"))


def bake(family: str, seed: int) -> tuple[dict, list[str]]:
    raw = (vd.grammar_dir() / f"{family}.ron").read_bytes()
    data = vd.parse(raw.decode("utf-8"))
    if data["seed"] != seed:
        raise ValueError(f"{family}: seed is {data['seed']}, the batch says {seed}")
    folder = vs.staging() / family
    folder.mkdir(parents=True, exist_ok=True)
    rows = []
    for variant, state, load, light in ROWS:
        picture = vs.sheet(data, state)
        path = folder / f"tile_map_{family}_{variant}.png"
        picture.save(path, optimize=True)
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        vs.sheet(data, state).save(path, optimize=True)
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"{path.name}: a second bake differs")
        rows.append(dict(variant=variant, load=load, lighting=light, file=path.name, sha256=digest))
    meta = dict(schema_version=1, family_id=family, status="staged", bake_source="vehicle_grammar_v1",
                grammar_sha256=hashlib.sha256(raw).hexdigest(), seed=seed, size_vs_grammar=round(vs.fit(data), 3),
                sheets=rows, grid=dict(columns=vs.COLUMNS, rows=vs.ROWS, tile_px=vs.TILE, facings=vs.FACINGS,
                                       cell_order="row_major", unused_cells=[8]))
    (folder / "atlas_meta.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8", newline="\n")
    spec = dict(family_id=family, grid=meta["grid"],
                sheets=[dict(variant=r["variant"], path=f"{family}/{r['file']}") for r in rows])
    checked = vehicle_massing_qc(spec, repo=vs.staging())
    return meta, [f"{checked['status']}"] + checked["issues"]


def contact(families: list[str], out: Path) -> None:
    """Full-angle rows per variant, then a small row of each at about play size."""
    cell, label = 160, 190
    lines = [(f, variant) for f in families for variant, *_ in ROWS]
    small = 40
    board = Image.new("RGBA", (label + 8 * cell, len(lines) * cell + len(lines) * small + 20), (96, 104, 88, 255))
    draw = ImageDraw.Draw(board)
    top = len(lines) * cell + 10
    for n, (family, variant) in enumerate(lines):
        sheet = Image.open(vs.staging() / family / f"tile_map_{family}_{variant}.png").convert("RGBA")
        draw.text((8, n * cell + cell // 2), f"{family} {variant}", fill="white")
        draw.text((8, top + n * small + small // 2 - 5), f"{family} {variant} (small)", fill="white")
        for f in range(8):
            tile = sheet.crop((f % 3 * 512, f // 3 * 512, f % 3 * 512 + 512, f // 3 * 512 + 512))
            board.alpha_composite(tile.resize((cell, cell), Image.Resampling.LANCZOS), (label + f * cell, n * cell))
            board.alpha_composite(tile.resize((small, small), Image.Resampling.LANCZOS),
                                  (label + f * small, top + n * small))
    out.parent.mkdir(parents=True, exist_ok=True)
    board.save(out, optimize=True)


if __name__ == "__main__":
    batch = json.loads((HERE / "batch.json").read_text(encoding="utf-8"))
    for job in batch["jobs"]:
        meta, checked = bake(job["family_id"], job["seed"])
        print(job["family_id"], checked, meta["size_vs_grammar"], [r["sha256"][:12] for r in meta["sheets"]])
    contact([j["family_id"] for j in batch["jobs"]], ROOT / batch["contact_sheet"])
