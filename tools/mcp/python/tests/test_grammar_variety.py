"""APS-PROMO-GRAM: rule-chain variety and silhouette differences use engine facts."""

from __future__ import annotations

from rust_engine_mcp import building_grammar
from rust_engine_mcp.grammar_variety import engine_shapes, grammar_rule_variety, variety_lines


def test_engine_shapes_follow_footprint_grid() -> None:
    shapes = engine_shapes()
    assert shapes["yard_interior"] == shapes["u_shape"] == "inject_interior_yard"
    assert shapes["l_shape"] == shapes["t_shape"] == "inject_l_shape_yard_v1"
    assert "rect" not in shapes


def test_sweep_covers_every_archetype_and_is_deterministic() -> None:
    seeds = [40, 41, 42, 43, 44, 45]
    a = grammar_rule_variety(seeds)
    b = grammar_rule_variety(seeds)
    assert a == b
    assert [x["archetype"] for x in a["archetypes"]] == building_grammar.list_archetype_ids()
    assert a["grid_unit_m"] == 4.0 and a["floor_height_m"] == 3.0
    assert 1 <= a["distinct_chains"] <= a["buildings"]


def test_candidates_are_the_pairs_that_look_alike() -> None:
    body = grammar_rule_variety([40, 41, 42, 43])
    for arch in body["archetypes"]:
        n = len(arch["massing_pairs"])
        strategies = len(
            building_grammar.load_building_grammar_by_archetype(arch["archetype"])["massing"]["strategies"]
        )
        assert n == strategies * (strategies - 1) // 2
        for pair in arch["massing_pairs"]:
            assert pair["reads_apart"] == bool(pair["by"])
            if not pair["reads_apart"]:
                assert set(pair["rules"]) <= set(arch["massing_candidates"])
    assert variety_lines(body)[0].endswith("(4 seeds).")


def test_play_roof_and_catalog_facts_come_from_engine_files() -> None:
    from rust_engine_mcp.assembly import load_style_pack
    from rust_engine_mcp.grammar_variety import archetypes_in_play, play_roof_ignores_grammar

    # Play extraction resolves the base roof slot; if this flips, roofs count again.
    assert play_roof_ignores_grammar()
    assert "IndustrialWarehouse" in archetypes_in_play()
    body = grammar_rule_variety([40, 41])
    assert body["play_roof_from_style_pack"]
    for arch in body["archetypes"]:
        slots = load_style_pack(arch["style_pack"])["slots"]
        assert arch["roof_slots_unresolved"] == [r for r in arch["grammar_roof_slots"] if r not in slots]
        for pair in arch["massing_pairs"]:
            assert "roof" not in pair["by"]
