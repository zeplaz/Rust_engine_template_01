"""Bake 2D vehicle sheets from the same shape the game meshes (U-5).

``python -m rust_engine_mcp.vehicle_sheets mbt_01 ifv_01`` writes to staging only. After an
artist accepts the sheets, add ``--install``: it copies them to the game textures and pins them in the family spec.
Then run ``tools/mcp/scripts/gen_vehicle_atlas_meta.py``. ``vehicle_atlas_catalog.ron`` decides what the game draws.
"""

from __future__ import annotations

import hashlib
import json
import shutil
import sys
from pathlib import Path

import numpy as np
from PIL import Image

from . import vehicle_document as vd
from .paths import repo_root

TILE, COLUMNS, ROWS, FACINGS = 512, 3, 3, 8
PAD = 1.2  # vehicle_atlas.rs sprite_size_for_family: one cell spans this many vehicle lengths.
NIGHT = .42  # Body brightness after dark. Lamps keep theirs.
KINDS = dict(mbt_01="armor", ifv_01="mechanized", spg_01="artillery", aa_01="air_defense", recon_01="recon")
MILITARY = tuple(KINDS)
SPEC = "assets/configs/vehicles/vehicle_family_spec_v1.json"


def staging() -> Path:
    return repo_root() / "assets/staging/vehicle_sheets"


def fit(data: dict) -> float:
    """1.0, or the shrink that keeps a long barrel inside its cell at every angle."""
    size = data["proportions"]
    reach = max(float(np.hypot(p[:, 0], p[:, 2]).max()) for p, *_rest in vd.mesh(data, "night"))
    return min(1.0, .49 * max(size["length_m"], size["width_m"]) * PAD / reach)


def sheet(data: dict, state: str) -> Image.Image:
    size = data["proportions"]
    scale = TILE / (max(size["length_m"], size["width_m"]) * PAD) * fit(data)
    quads = vd.mesh(data, state)
    if state.startswith("night"):
        quads = [(p, n, c if part == "lights" else [v * NIGHT for v in c[:3]], part) for p, n, c, part in quads]
    middle = [0, (data["ground_contact_y"] + size["height_m"]) / 2 * .866]
    out = Image.new("RGBA", (COLUMNS * TILE, ROWS * TILE))
    for facing in range(FACINGS):
        # Drawn at twice the size, then halved, for smooth edges.
        origin = np.array([TILE - middle[0], TILE + middle[1] * scale * 2])
        pixels, _parts = vd.render(vd.project(quads, facing), (TILE * 2, TILE * 2), origin, scale * 2)
        cell = Image.fromarray(pixels).convert("RGBa").resize((TILE, TILE), Image.Resampling.BOX).convert("RGBA")
        box = cell.getbbox()
        if box is None or box[0] == 0 or box[1] == 0 or box[2] == TILE or box[3] == TILE:
            raise ValueError(f"{data['family_id']}: angle {facing + 1} does not fit its cell.")
        out.paste(cell, (facing % COLUMNS * TILE, facing // COLUMNS * TILE))
    return out


def bake(family: str) -> dict:
    source = vd.grammar_dir() / f"{family}.ron"
    text = source.read_bytes()
    data = vd.parse(text.decode("utf-8"))
    folder = staging() / family
    folder.mkdir(parents=True, exist_ok=True)
    rows = []
    for state, load, lighting in (("empty", "empty", "midday"), ("night", "empty", "night")):
        path = folder / f"tile_map_{family}_{load}_{lighting}.png"
        sheet(data, state).save(path, optimize=True)
        rows.append(dict(variant=f"{load}_{lighting}", load=load, lighting=lighting, file=path.name,
                         sha256=hashlib.sha256(path.read_bytes()).hexdigest()))
    meta = dict(schema_version=1, family_id=family, status="staged", bake_source="vehicle_grammar_v1",
                grammar_sha256=hashlib.sha256(text).hexdigest(), seed=data["seed"],
                size_vs_grammar=round(fit(data), 3), sheets=rows,
                grid=dict(columns=COLUMNS, rows=ROWS, tile_px=TILE, facings=FACINGS, cell_order="row_major",
                          unused_cells=[8]))
    (folder / "atlas_meta.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8", newline="\n")
    return meta


def install(family: str, root: Path | None = None) -> dict:
    """Copy accepted staged sheets into the game textures and pin them in the family spec."""
    root = root or repo_root()
    meta = json.loads((staging() / family / "atlas_meta.json").read_text(encoding="utf-8"))
    grammar = f"assets/configs/vehicles/grammar/{family}.ron"
    if hashlib.sha256((root / grammar).read_bytes()).hexdigest() != meta["grammar_sha256"]:
        raise ValueError(f"{family} changed after its sheets were baked. Bake and review them again.")
    folder = f"assets/textures/vehicles/{family}"
    for row in meta["sheets"]:
        if hashlib.sha256((staging() / family / row["file"]).read_bytes()).hexdigest() != row["sha256"]:
            raise ValueError(f"{row['file']} is not the sheet that was reviewed.")
    (root / folder).mkdir(parents=True, exist_ok=True)
    sheets = []
    for row in meta["sheets"]:
        shutil.copyfile(staging() / family / row["file"], root / folder / row["file"])
        sheets.append(dict(variant=row["variant"], load=row["load"], lighting=row["lighting"],
                           path=f"{folder}/{row['file']}", sha256=row["sha256"], status="baked", engine_catalog=True))
    entry = dict(family_id=family, kind=KINDS[family], grid=meta["grid"], atlas_meta=f"{folder}/atlas_meta.json",
                 bake=dict(source=meta["bake_source"], grammar=grammar, grammar_sha256=meta["grammar_sha256"],
                           seed=meta["seed"], size_vs_grammar=meta["size_vs_grammar"]),
                 sheets=sheets,
                 engine_reuse=[dict(load="full", lighting=v, reuses_variant=f"empty_{v}") for v in ("midday", "night")])
    path = root / SPEC
    spec = json.loads(path.read_text(encoding="utf-8"))
    rows = spec["families"]
    at = next((i for i, row in enumerate(rows) if row["family_id"] == family), len(rows))
    rows[at:at + 1] = [entry]
    path.write_text(json.dumps(spec, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    return entry


if __name__ == "__main__":
    names = [a for a in sys.argv[1:] if a != "--install"] or MILITARY
    for name in names:
        rows = (install if "--install" in sys.argv else bake)(name)["sheets"]
        print(name, [row["sha256"][:12] for row in rows])
