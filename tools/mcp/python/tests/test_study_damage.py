"""Studio damage preview mirrors the engine's D-1 stage pattern and site damage read."""
import re

import pytest

from art_pipeline_suite import study_damage as dmg
from rust_engine_mcp import design_study as lab
from rust_engine_mcp.paths import repo_root


def _rust(path):
    return (repo_root()/path).read_text(encoding="utf-8")


def test_stage_pattern_and_hash_match_engine_source():
    layers = _rust("src/render/pixel_world/layers.rs")
    body = layers.split("fn damage_stage_column_fracs(", 1)[1].split("\n}\n", 1)[0]
    for stage, triple in dmg.STAGE_PATTERN.items():
        found = re.search(rf"S::{stage}\s*=>\s*\(([0-9.]+),\s*([0-9.]+),\s*([0-9.]+)\)", body)
        assert found, stage
        assert tuple(float(v) for v in found.groups()) == pytest.approx(triple)
    assert f"0x{dmg.SALT:X}" in body
    mix = layers.split("fn mix64(", 1)[1].split("\n}\n", 1)[0].replace("_", "")
    for const in ("9E3779B97F4A7C15", "BF58476D1CE4E5B9", "94D049BB133111EB"):
        assert "0x" + const in mix
    demolish = _rust("src/construction/demolish.rs")
    collapse = re.search(r"DESTRUCTIBLE_COLLAPSE_INTEGRITY: f32 = ([0-9.]+)", demolish)
    assert float(collapse.group(1)) == pytest.approx(dmg.COLLAPSE_INTEGRITY)
    read = _rust("src/construction/damage_read.rs")
    for label in ("Operational", "Damaged", "Breached", "Failed"):
        assert f'"{label}"' in read


def test_mix64_is_splitmix64():
    # First SplitMix64 output for seed 0.
    assert dmg.mix64(0) == 0xE220A8397B1DCDAF


def test_stages_cut_floors_per_gameplay_tile():
    heights = lab.Study(shape="Block", width=16, depth=12, floors=8).heights()
    assert dmg.damaged_heights(heights, "Intact") == heights
    for stage in ("Scarred", "Compromised", "Collapsed"):
        left = dmg.damaged_heights(heights, stage)
        assert all(left[p] <= heights[p] for p in heights)
        assert left == dmg.damaged_heights(heights, stage), "deterministic"
        # Four bays share one tile, so every bay in a tile keeps the same share.
        for (x, y), n in left.items():
            assert n == int(heights[x, y] * dmg.tile_fraction(stage, x // 4, y // 4))
    collapsed = dmg.damaged_heights(heights, "Collapsed")
    assert all(n <= 0.1 * heights[p] for p, n in collapsed.items())
    with pytest.raises(ValueError):
        dmg.damaged_heights(heights, "Melted")


def test_damage_read_labels_follow_engine_ladder():
    heights = lab.Study(shape="Block", width=16, depth=12, floors=8).heights()
    assert dmg.damage_read(heights, "Intact")["label"] == "Operational"
    assert dmg.damage_read(heights, "Scarred")["label"] in ("Damaged", "Breached")
    assert dmg.damage_read(heights, "Compromised")["label"] == "Breached"
    assert dmg.damage_read(heights, "Collapsed")["label"] == "Failed"
    note = dmg.damage_note(heights, "Compromised")
    assert "Breached" in note and "floors lost" in note


def test_plan_canvas_shows_lost_floors(tk_root):
    from art_pipeline_suite.plan_canvas import PlanCanvas
    canvas = PlanCanvas(tk_root, lambda *a: None)
    canvas.configure(width=400, height=400)
    canvas.pack()
    tk_root.update_idletasks()
    study = lab.Study(shape="Block", width=8, depth=8, floors=6)
    canvas.update_plan(study, "Height", "Collapsed")
    assert canvas.standing == dmg.damaged_heights(study.heights(), "Collapsed")
    assert sum(canvas.standing.values()) < sum(canvas.heights.values())
    texts = [canvas.itemcget(i, "text") for i in canvas.find_withtag("info")]
    assert any("Collapsed preview" in t for t in texts)
    canvas.update_plan(study, "Height")
    assert canvas.standing == canvas.heights
    assert not any("preview" in canvas.itemcget(i, "text") for i in canvas.find_withtag("info"))
    canvas.destroy()
