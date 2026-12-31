"""Bake 2D vehicle sheets from the same shape the game meshes (U-5).

A vehicle with a turret gets a hull sheet and a turret sheet, so the game can turn the turret (VPART-2D).

``python -m rust_engine_mcp.vehicle_sheets mbt_01 ifv_01`` writes to staging only. After an
artist accepts the sheets, add ``--install``: it copies them to the game textures, pins them in the family spec
and names them in ``vehicle_atlas_catalog.ron``, which decides what the game draws.
Then run ``tools/mcp/scripts/gen_vehicle_atlas_meta.py``.

``bake(family, variant)`` draws a trial shape file kept in staging, ``<family>_<variant>/<family>.ron``,
next to it. It is for review only: ``install`` never reads that folder.

``--working`` also draws the family's second pose: a machine at work, a gun at full recoil. ``atlas_meta.json`` then
lists those sheets under ``working``. The game cannot show them yet, so ``install`` leaves them in staging.
"""

from __future__ import annotations

import hashlib
import json
import re
import sys
from pathlib import Path

import jsonschema
import numpy as np
from PIL import Image

from . import vehicle_document as vd
from .paths import repo_root

TILE, COLUMNS, ROWS, FACINGS = 512, 3, 3, 8
# Turrets turn through 16 directions. Their cells cover the same ground as a hull cell at half the pixels.
AIMS = dict(columns=4, rows=4, tile_px=256, facings=16, cell_order="row_major", unused_cells=[])
TURRET = ("turret", "barrel")
PAD = 1.2  # vehicle_atlas.rs sprite_size_for_family: one cell spans this many vehicle lengths.
NIGHT = .42  # Body brightness after dark. Lamps keep theirs.
# The families ``install`` accepts, with the kind the game's catalog gives each.
KINDS = dict(mbt_01="armor", ifv_01="mechanized", spg_01="artillery", aa_01="air_defense", recon_01="recon",
             ural_01="truck", bus_01="bus")
MILITARY = ("mbt_01", "ifv_01", "spg_01", "aa_01", "recon_01")  # drawn when no family is named
# The second pose of each machine, in degrees. Implements not named stay at rest.
WORKING = dict(
    dozer_01=dict(blade_arms=-4, blade=12, ripper=-30),
    excavator_01=dict(boom=50, stick=-130, bucket=0),
    loader_01=dict(lift_arms=40, bucket=-25),
    grader_01=dict(drawbar=4, moldboard=10),
)
RECOIL_M = .4  # military.rs RECOIL_M: how far back a gun sits at full recoil.
SPEC = "assets/configs/vehicles/vehicle_family_spec_v1.json"
CATALOG = "assets/configs/vehicles/vehicle_atlas_catalog.ron"
SPEC_SCHEMA = "tools/mcp/schemas/vehicle_family_spec_v1.schema.json"


def staging() -> Path:
    return repo_root() / "assets/staging/vehicle_sheets"


def _aims(data: dict, part: str) -> bool:
    return part in TURRET or part.startswith(vd.IMPLEMENT) and vd.on_house(data, part[len(vd.IMPLEMENT):])


def fit(data: dict) -> float:
    """1.0, or the shrink that keeps a long barrel inside its cell at every angle."""
    size = data["proportions"]
    pivot = (data.get("turret") or {}).get("pivot_m", (0, 0, 0))
    offset = np.hypot(pivot[0], pivot[2])
    reach = 0.0
    for p, _, _, part in vd.mesh(data, "night"):
        if _aims(data, part):
            # A rear pivot swings the muzzle farther out when aiming backwards.
            radius = offset + float(np.hypot(p[:, 0] - pivot[0], p[:, 2] - pivot[2]).max())
        else:
            radius = float(np.hypot(p[:, 0], p[:, 2]).max())
        reach = max(reach, radius)
    return min(1.0, .49 * max(size["length_m"], size["width_m"]) * PAD / reach)


def forward(data: dict) -> float:
    """How far the turret's pivot sits ahead of the vehicle's middle, as a share of a cell."""
    size = data["proportions"]
    return data["turret"]["pivot_m"][0] / (max(size["length_m"], size["width_m"]) * PAD) * fit(data)


def second_pose(data: dict) -> dict | None:
    """The working pose of this family: implement ``angles`` or gun ``recoil_m``. None when it has only one pose."""
    family = data["family_id"]
    if family in WORKING:
        return dict(angles=WORKING[family])
    return dict(recoil_m=RECOIL_M) if family in MILITARY else None


def shaded(data: dict, state: str, *, angles: dict | None = None, recoil_m: float = 0.0) -> list[tuple]:
    quads = vd.mesh(data, state, angles)
    if recoil_m:
        back = np.array([recoil_m, 0, 0])
        quads = [(p - back, n, c, part) if part == "barrel" else (p, n, c, part) for p, n, c, part in quads]
    if not state.startswith("night"):
        return quads
    # Small dark fittings otherwise obscure the faction wash on split night sheets.
    level = .46 if data["family_id"] in MILITARY else NIGHT
    return [(p, n, c if part == "lights" else [v * level for v in c[:3]], part) for p, n, c, part in quads]


def sheet(data: dict, state: str, layer: str = "whole", pose: dict | None = None) -> Image.Image:
    """One picture per direction: the whole vehicle, its ``hull``, or its ``turret`` with the gun.

    A turret cell has the turret's pivot in its middle, so the game can lay any aim over any hull.
    ``pose`` is a ``second_pose``. It keeps the scale of the rest pose, so a vehicle does not change size between them.
    """
    size, quads, grid = data["proportions"], shaded(data, state, **(pose or {})), dict(columns=COLUMNS, rows=ROWS, tile_px=TILE, facings=FACINGS)
    if layer == "hull":
        quads = [q for q in quads if not _aims(data, q[3])]
    elif layer == "turret":
        pivot = data["turret"]["pivot_m"]
        quads = [(p - np.array([pivot[0], 0, pivot[2]], p.dtype), n, c, part) for p, n, c, part in quads if _aims(data, part)]
        grid = AIMS
    tile, columns = grid["tile_px"], grid["columns"]
    scale = tile / (max(size["length_m"], size["width_m"]) * PAD) * fit(data)
    lift = (data["ground_contact_y"] + size["height_m"]) / 2 * .866
    out = Image.new("RGBA", (columns * tile, grid["rows"] * tile))
    for facing in range(grid["facings"]):
        # Drawn at twice the size, then halved, for smooth edges.
        origin = np.array([tile, tile + lift * scale * 2])
        pixels, _parts = vd.render(vd.project(quads, facing * 8 / grid["facings"]), (tile * 2, tile * 2), origin, scale * 2)
        cell = Image.fromarray(pixels).convert("RGBa").resize((tile, tile), Image.Resampling.BOX).convert("RGBA")
        box = cell.getbbox()
        if box is None or box[0] == 0 or box[1] == 0 or box[2] == tile or box[3] == tile:
            raise ValueError(f"{data['family_id']}: angle {facing + 1} does not fit its cell.")
        out.paste(cell, (facing % columns * tile, facing // columns * tile))
    return out


def bake(family: str, variant: str | None = None, *, working: bool = False) -> dict:
    folder = staging() / (f"{family}_{variant}" if variant else family)
    text = ((folder if variant else vd.grammar_dir()) / f"{family}.ron").read_bytes()
    data = vd.parse(text.decode("utf-8"))
    folder.mkdir(parents=True, exist_ok=True)
    split = bool(data.get("turret"))
    second = second_pose(data) if working else None
    if working and second is None:
        raise ValueError(f"{family} has no working pose.")

    def save(name: str, state: str, layer: str, pose: dict | None = None) -> dict:
        path = folder / f"tile_map_{family}_{name}.png"
        sheet(data, state, layer, pose).save(path, optimize=True)
        return dict(file=path.name, sha256=hashlib.sha256(path.read_bytes()).hexdigest())

    lights = (("empty", "midday"), ("night", "night"))
    rows = [dict(variant=f"empty_{light}", load="empty", lighting=light,
                 **save(f"{'hull' if split else 'empty'}_{light}", state, "hull" if split else "whole"))
            for state, light in lights]
    meta = dict(schema_version=1, family_id=family, status="staged", bake_source="vehicle_grammar_v1",
                grammar_sha256=hashlib.sha256(text).hexdigest(), seed=data["seed"],
                size_vs_grammar=round(fit(data), 3), sheets=rows,
                grid=dict(columns=COLUMNS, rows=ROWS, tile_px=TILE, facings=FACINGS, cell_order="row_major",
                          unused_cells=[8]))
    if split:
        meta["turret"] = dict(grid=AIMS, forward=round(forward(data), 5),
                              sheets=[dict(lighting=light, **save(f"turret_{light}", state, "turret")) for state, light in lights])
    if second:
        # Only what the turret carries moves on a split vehicle, so its hull sheet serves both poses.
        layer = "turret" if split else "whole"
        name = "turret_working" if split else "working"
        meta["working"] = dict(pose=second, layer=layer, sheets=[
            dict(lighting=light, **save(f"{name}_{light}", state, layer, second)) for state, light in lights])
    (folder / "atlas_meta.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8", newline="\n")
    return meta


def _catalog_with(raw: str, entry: dict) -> str:
    """The game's catalog text with one family pointed at its installed sheets and their grid."""
    family = entry["family_id"]
    text = raw.replace("\r\n", "\n")
    # ``(?:(?!id: ").)`` keeps the search inside this family's own record.
    found = re.search(rf'(\(\n\s+id: "{family}",(?:(?!\bid: ").)*?sheets: )\[.*?\n    \),', text, re.S)
    if found is None:
        raise ValueError(f"{family} is missing from the game's vehicle catalog.")
    head = found[1]
    if f'kind: "{entry["kind"]}",' not in head:
        raise ValueError(f"The game's vehicle catalog does not list {family} as a {entry['kind']}.")
    for field in ("columns", "rows", "tile_px", "facings"):
        head, count = re.subn(rf'\b{field}: \d+,', f'{field}: {entry["grid"][field]},', head)
        if count != 1:
            raise ValueError(f"{family}: the game's vehicle catalog has no single '{field}' line.")
    served = {(s["load"], s["lighting"]): s["path"].removeprefix("assets/") for s in entry["sheets"]}
    # A load state with no sheet of its own shows the empty one.
    lines = [f'        (load: "{load}", lighting: "{light}", path: "{served.get((load, light)) or served["empty", light]}"),'
             for load in ("empty", "full") for light in ("midday", "night")]
    block = head + "[\n" + "\n".join(lines) + "\n      ],\n"
    turret = entry.get("turret")
    if turret:
        g = turret["grid"]
        rows = "\n".join(f'        (lighting: "{s["lighting"]}", path: "{s["path"].removeprefix("assets/")}"),' for s in turret["sheets"])
        block += (f'      turret: Some((columns: {g["columns"]}, rows: {g["rows"]}, tile_px: {g["tile_px"]}, aims: {g["facings"]}, '
                  f'forward: {turret["forward"]:.5f}, sheets: [\n{rows}\n      ])),\n')
    text = text[:found.start()] + block + "    )," + text[found.end():]
    return text.replace("\n", "\r\n") if "\r\n" in raw else text


def install(family: str, root: Path | None = None) -> dict:
    """Copy accepted staged sheets into the game textures and pin them in the family spec."""
    entry, writes = plan_install(family, root)
    for path, content in writes.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
    return entry


def plan_install(family: str, root: Path | None = None) -> tuple[dict, dict[Path, bytes]]:
    """What ``install`` would do: the spec entry, and every file it writes with its new content.

    Everything is checked here and nothing is written.
    """
    root = root or repo_root()
    if family not in KINDS:
        raise ValueError(f"{family} is not a vehicle the installer knows. Nothing was copied.")
    meta = json.loads((staging() / family / "atlas_meta.json").read_text(encoding="utf-8"))
    grammar = f"assets/configs/vehicles/grammar/{family}.ron"
    if hashlib.sha256((root / grammar).read_bytes()).hexdigest() != meta["grammar_sha256"]:
        raise ValueError(f"{family} changed after its sheets were baked. Bake and review them again.")
    folder = f"assets/textures/vehicles/{family}"
    turret = meta.get("turret")
    for row in meta["sheets"] + (turret["sheets"] if turret else []):
        if hashlib.sha256((staging() / family / row["file"]).read_bytes()).hexdigest() != row["sha256"]:
            raise ValueError(f"{row['file']} is not the sheet that was reviewed.")
    served = {(row["load"], row["lighting"]) for row in meta["sheets"]}
    if not {("empty", "midday"), ("empty", "night")} <= served:
        raise ValueError(f"{family} needs an empty sheet for day and for night.")
    sheets = []
    for row in meta["sheets"]:
        sheets.append(dict(variant=row["variant"], load=row["load"], lighting=row["lighting"],
                           path=f"{folder}/{row['file']}", sha256=row["sha256"], status="baked", engine_catalog=True))
    entry = dict(family_id=family, kind=KINDS[family], grid=meta["grid"], atlas_meta=f"{folder}/atlas_meta.json",
                 bake=dict(source=meta["bake_source"], grammar=grammar, grammar_sha256=meta["grammar_sha256"],
                           seed=meta["seed"], size_vs_grammar=meta["size_vs_grammar"]),
                 sheets=sheets,
                 engine_reuse=[dict(load="full", lighting=v, reuses_variant=f"empty_{v}") for v in ("midday", "night")
                               if not any(row["load"] == "full" and row["lighting"] == v for row in sheets)])
    if turret:
        entry["turret"] = dict(grid=turret["grid"], forward=turret["forward"],
                               sheets=[dict(lighting=row["lighting"], path=f"{folder}/{row['file']}", sha256=row["sha256"])
                                       for row in turret["sheets"]])
    path = root / SPEC
    schema = json.loads((repo_root() / SPEC_SCHEMA).read_text(encoding="utf-8"))
    try:
        jsonschema.validate(entry, schema["properties"]["families"]["items"])
    except jsonschema.ValidationError as error:
        raise ValueError(f"{family}: the sheet description is not valid ({error.message}).") from error
    spec = json.loads(path.read_text(encoding="utf-8"))
    rows = spec["families"]
    at = next((i for i, row in enumerate(rows) if row["family_id"] == family), len(rows))
    rows[at:at + 1] = [entry]
    catalog = _catalog_with((root / CATALOG).read_bytes().decode("utf-8"), entry)

    writes = {root / folder / row["file"]: (staging() / family / row["file"]).read_bytes()
              for row in meta["sheets"] + (turret["sheets"] if turret else [])}
    writes[path] = (json.dumps(spec, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
    writes[root / CATALOG] = catalog.encode("utf-8")
    return entry, writes


if __name__ == "__main__":
    names = [a for a in sys.argv[1:] if not a.startswith("--")] or MILITARY
    for name in names:
        rows = (install(name) if "--install" in sys.argv else bake(name, working="--working" in sys.argv))["sheets"]
        print(name, [row["sha256"][:12] for row in rows])
