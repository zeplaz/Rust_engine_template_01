"""PLAN-ARTIST-STUDIO-VEHICLE-REFINE-v1 V1 — run: python tools/mcp/scripts/gen_vehicle_atlas_meta.py\n\nDeterministic atlas_meta v2 for vehicle families — derived from on-disk sheets + catalog grid.

No pixels are produced here; UVs are pure grid math (same as TextureAtlasLayout::from_grid).
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
V = "assets/textures/vehicles"

FAMILIES = {
    "civ_truck_01": {
        "tile_id": "civ_truck",
        "columns": 3,
        "rows": 3,
        "default_png": f"{V}/civ_truck_01/tile_map_8_empty_miday.png",
        "variants": {
            "empty_midday": f"{V}/civ_truck_01/tile_map_8_empty_miday.png",
            "empty_night": f"{V}/civ_truck_01/tile_map_8_empty_night_e4.png",
            "full_midday": f"{V}/civ_truck_01/tile_map_8_full_miday.png",
            "full_night": f"{V}/civ_truck_01/tile_map_8_full_night_e4.png",
        },
    },
    "ural_01": {
        "tile_id": "ural_truck",
        "columns": 3,
        "rows": 3,
        "default_png": f"{V}/ural_01/tile_map_ural_01_empty_midday.png",
        # full_* intentionally absent: no authored sheet on disk (catalog reuses empty as stand-in).
        "variants": {
            "empty_midday": f"{V}/ural_01/tile_map_ural_01_empty_midday.png",
            "empty_night": f"{V}/ural_01/tile_map_ural_01_empty_night_e3.4.png",
        },
    },
    "bus_01": {
        "tile_id": "bus",
        "columns": 4,
        "rows": 2,
        "default_png": f"{V}/bus_01/tilemap_bus_01_alpha.png",
        # single alpha sheet: no load/lighting axes authored yet.
        "variants": {"default": f"{V}/bus_01/tilemap_bus_01_alpha.png"},
    },
}

# Baked from the vehicle grammar (rust_engine_mcp.vehicle_sheets). One load state each.
for _fam in ("mbt_01", "ifv_01", "spg_01", "aa_01", "recon_01"):
    # A vehicle with a turret has hull sheets here. Its turret sheet is described in the family spec.
    _body = "hull" if (ROOT / V / _fam / f"tile_map_{_fam}_hull_midday.png").is_file() else "empty"
    _png = {f"empty_{v}": f"{V}/{_fam}/tile_map_{_fam}_{_body}_{v}.png" for v in ("midday", "night")}
    FAMILIES[_fam] = {"tile_id": _fam, "columns": 3, "rows": 3, "default_png": _png["empty_midday"], "variants": _png}

for fam, f in FAMILIES.items():
    cols, rows = f["columns"], f["rows"]
    lookups = []
    for variant, png in f["variants"].items():
        for facing in range(8):
            cx, cy = facing % cols, facing // cols
            lookups.append(
                {
                    "variant": variant,
                    "facing": facing,
                    "frame": 0,
                    "grid": [cx, cy],
                    "uv": [cx / cols, cy / rows, 1.0 / cols, 1.0 / rows],
                    "png": png,
                }
            )
    meta = {
        "schema_version": 2,
        "atlas_id": fam,
        "batch_id": f"vehicle_{fam}",
        "tile_id": f["tile_id"],
        "atlas_png": f["default_png"],
        "columns": cols,
        "rows": rows,
        "tile_px": 512,
        "render_contract": {"facings": 8, "tile_px": 512, "quarter_turn_fallback": True},
        "lookup_mode": "full",
        "lookups": lookups,
    }
    out = ROOT / V / fam / "atlas_meta.json"
    out.write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    print(fam, len(lookups))
