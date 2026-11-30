"""PT-5-001 — warehouse v2 full tile batch spec (16 keys x 8 facings = 128 stills) is self-consistent.

Spec-only: no Blender, no pixels. Guards the batch ⇄ matrix ⇄ visual_config ⇄ bake-wave contract so the
burn row (burning_00..07, incl. board "frames 5-8" = burning_04..07) cannot silently drift.
"""

from __future__ import annotations

import json
import re

from rust_engine_mcp.atlas_meta_v2_pack import cell_png_basename
from rust_engine_mcp.building_definition import BakeCell
from rust_engine_mcp.paths import repo_root
from rust_engine_mcp.validators.atlas_meta import _required_lookup_keys
from rust_engine_mcp.validators.tile_batch import validate_tile_batch
from rust_engine_mcp.validators.visual_config import load_visual_config
from rust_engine_mcp.variant_matrix_expand import VARIANT_BAKE, load_variant_matrix

BATCH = "tools/mcp/schemas/examples/tile_batch_warehouse_industrial_west_v2_full_v1.json"
BURN = [f"burning_{i:02d}" for i in range(8)]


def _batch() -> dict:
    return json.loads((repo_root() / BATCH).read_text(encoding="utf-8"))


def test_batch_validates_and_is_not_ship():
    rep = validate_tile_batch(repo_root() / BATCH)
    assert rep.status == "passed", rep.summary
    b = _batch()
    assert b["ship"] is False
    assert b["bake_source"] == "keyframe_pack"


def test_variants_match_matrix_and_canonical_bake_params():
    b = _batch()
    keys = [v["variant_key"] for v in b["variants"]]
    matrix = load_variant_matrix(repo_root() / b["matrix_ref"])
    assert set(keys) == set(matrix["variant_keys"])
    assert len(keys) == len(set(keys)) == 16
    for v in b["variants"]:
        row = {k: x for k, x in v.items() if k != "variant_key"}
        assert row == VARIANT_BAKE[v["variant_key"]], v["variant_key"]


def test_burn_frame_params_are_distinct_per_key():
    frames = {v["variant_key"]: v.get("fire_frame") for v in _batch()["variants"] if v["variant_key"] in BURN}
    assert frames == {k: int(k[-2:]) for k in BURN}


def test_visual_config_requires_full_128_cells():
    b = _batch()
    vc = dict(load_visual_config(repo_root() / b["visual_config_ref"]))
    # GATE HOLE (coder-mcp): while visual_config carries minimum_g4_* fields, atlas_meta_v2 only
    # requires the 24 minimum cells even for lookup_mode "full". Strip them to see the full set
    # the spec promises; the validator must use this set once it honours lookup_mode.
    for k in [k for k in vc if k.startswith("minimum_g4")]:
        vc.pop(k)
    required = _required_lookup_keys(vc, facings=8)
    # states x 8 facings + burning_00..07 x 8 facings (frame 0 — key encodes the frame)
    assert len(required) == 128
    assert {k for k, _, _ in required} == {v["variant_key"] for v in b["variants"]}


def test_bake_waves_partition_every_still_exactly_once():
    b = _batch()
    names: list[str] = []
    for wave in b["bake_waves"]:
        for key in wave["variant_keys"]:
            for facing in wave["facings"]:
                names.append(cell_png_basename(BakeCell(key, facing, 0, {})))
    assert len(names) == len(set(names)) == 128
    assert sum(w["stills"] for w in b["bake_waves"]) == 128
    assert all(re.fullmatch(r"[a-z0-9_]+_f[0-7]\.png", n) for n in names)


def test_requested_burn_delta_is_in_a_wave_and_atlas_grid_fits():
    b = _batch()
    fire_wave = next(w for w in b["bake_waves"] if set(BURN) <= set(w["variant_keys"]))
    assert {"burning_04", "burning_05", "burning_06", "burning_07"} <= set(fire_wave["variant_keys"])
    atlas = b["atlas"]
    assert atlas["columns"] * atlas["rows"] == 128
    assert atlas["atlas_id"] == "warehouse_industrial_west_v2"


def test_assembly_inputs_exist_on_disk():
    ref = _batch()["assembly_ref"]
    root = repo_root()
    assert (root / ref["assembly_snapshot"]).is_file()
    assert (root / ref["assembly_blend"]).is_file()
