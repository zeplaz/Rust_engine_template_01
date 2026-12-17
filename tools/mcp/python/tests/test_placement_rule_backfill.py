"""APS-GRAM-P3-002: example snapshots carry placement_rule_id, and backfill matches the generator."""
import copy
import glob
import json

from rust_engine_mcp import assembly
from rust_engine_mcp.paths import repo_root


def test_backfill_matches_fresh_generation():
    snap = assembly.generate_assembly_snapshot(
        archetype_id="IndustrialWarehouse", district_style="industrial_west",
        seed=42, source_tier="production", write=False)
    placements = snap["module_placements"]
    assert placements and all(p.get("placement_rule_id") for p in placements)
    stale = copy.deepcopy(snap)
    for p in stale["module_placements"]:
        p.pop("placement_rule_id")
    assert assembly.backfill_placement_rule_ids(stale) == len(placements)
    assert [p["placement_rule_id"] for p in stale["module_placements"]] == \
        [p["placement_rule_id"] for p in placements]
    assert assembly.backfill_placement_rule_ids(stale) == 0, "idempotent"


def test_plain_footprint_uses_slot_rule():
    snap = {"module_placements": [{"slot_key": "wall_basic"}, {"slot_key": "roof", "placement_rule_id": "kept"}]}
    assert assembly.backfill_placement_rule_ids(snap) == 1
    assert snap["module_placements"][0]["placement_rule_id"] == "slot/wall_basic"
    assert snap["module_placements"][1]["placement_rule_id"] == "kept"


def test_examples_are_not_stale():
    paths = glob.glob(str(repo_root()/"tools/mcp/schemas/examples/assembly_snapshot_*.json"))
    assert paths
    for path in paths:
        snap = json.loads(open(path, encoding="utf-8").read())
        for p in snap.get("module_placements") or []:
            assert p.get("placement_rule_id"), path
