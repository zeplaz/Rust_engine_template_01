"""APS-PROMO-GRAM — how much grammar variety reaches a player.

Sweeps every archetype × district style over a seed range, counts distinct rule
chains and, per varying layer, checks whether its rules differ in silhouette.
Silhouette is metric and engine-sourced: one grid unit (4 m), one floor (3 m),
the roof module or the footprint shape the engine actually draws. Play extraction
takes only the footprint from the grammar and resolves the roof from the style
pack's base `roof_default` slot, so the grammar's roof slot never reaches play.
The sweep also reports grammar roof slots the district's pack cannot resolve and
whether any catalog building uses the archetype at all. A rule that only changes
tags, weathering or materials is reported as "texture only": whether that reads at
play zoom is a play check, not something this sweep can decide.
"""

from __future__ import annotations

import re
from collections import Counter
from itertools import combinations
from statistics import mean
from typing import Any

from rust_engine_mcp import building_grammar
from rust_engine_mcp.assembly import load_style_pack
from rust_engine_mcp.paths import repo_root

MODULE_CONTRACT = "src/construction/procedural/module_contract.rs"
FOOTPRINT_GRID = "src/construction/procedural/footprint_grid.rs"
PILOT_CATALOG = "assets/configs/buildings/_pilot_catalog.ron"
PLAY_EXTRACT = "src/render/extraction/procedural_build_extract.rs"
CHAIN_LAYERS = ("archetype", "massing", "roof", "facade", "detail", "age")


def _engine_const(name: str) -> float:
    text = (repo_root() / MODULE_CONTRACT).read_text(encoding="utf-8")
    m = re.search(rf"pub const {name}: f32 = ([0-9.]+);", text)
    if not m:
        raise ValueError(f"{name} not found in {MODULE_CONTRACT}")
    return float(m.group(1))


def engine_shapes() -> dict[str, str]:
    """Footprint mode -> the yard injector the engine runs (`FootprintGrid::from_grammar`)."""
    text = (repo_root() / FOOTPRINT_GRID).read_text(encoding="utf-8")
    body = text.split("match result.footprint_mode.as_str()", 1)[1].split("_ =>", 1)[0]
    shapes: dict[str, str] = {}
    for arm in re.finditer(r"((?:\"[a-z_]+\"\s*\|?\s*)+)=>\s*grid\.(\w+)\(\)", body):
        for mode in re.findall(r'"([a-z_]+)"', arm.group(1)):
            shapes[mode] = arm.group(2)
    if not shapes:
        raise ValueError(f"footprint mode match not found in {FOOTPRINT_GRID}")
    return shapes


def archetypes_in_play() -> set[str]:
    """Grammar archetypes a catalog building commits through (`_pilot_catalog.ron`)."""
    text = (repo_root() / PILOT_CATALOG).read_text(encoding="utf-8")
    return set(re.findall(r'grammar_archetype_id:\s*(?:Some\()?"(\w+)"', text))


def play_roof_ignores_grammar() -> bool:
    """True while play extraction resolves the base slot, not the grammar's override."""
    text = (repo_root() / PLAY_EXTRACT).read_text(encoding="utf-8")
    return "slot_overrides" not in text and "style_pack.resolve_slot(slot_key)" in text


def _shape(result: dict[str, Any], shapes: dict[str, str]) -> str:
    # The injectors skip footprints under 4x4 cells.
    if result["width"] < 4 or result["depth"] < 4:
        return "solid"
    return shapes.get(result["footprint_mode"], "solid")


def _silhouette(
    result: dict[str, Any], unit_m: float, floor_m: float, shapes: dict[str, str], play_roof: str
) -> dict[str, Any]:
    return {
        "width_m": result["width"] * unit_m,
        "depth_m": result["depth"] * unit_m,
        "height_m": result["floors"] * floor_m,
        "roof": play_roof,
        "shape": _shape(result, shapes),
    }


def _apart(a: list[dict[str, Any]], b: list[dict[str, Any]], unit_m: float, floor_m: float) -> list[str]:
    """Reasons two rules' silhouettes differ; empty when a player sees the same massing."""
    why: list[str] = []
    for key, step in (("width_m", unit_m), ("depth_m", unit_m), ("height_m", floor_m)):
        if abs(mean(s[key] for s in a) - mean(s[key] for s in b)) >= step:
            why.append(key.removesuffix("_m"))
    for key in ("roof", "shape"):
        if {s[key] for s in a} != {s[key] for s in b}:
            why.append(key)
    return why


def grammar_rule_variety(seeds: list[int] | None = None) -> dict[str, Any]:
    seed_list = seeds or list(range(40, 64))
    unit_m = _engine_const("GRID_UNIT_M")
    floor_m = _engine_const("FLOOR_HEIGHT_M")
    shapes = engine_shapes()
    in_play = archetypes_in_play()
    roof_from_pack = play_roof_ignores_grammar()
    chains: Counter[tuple[str, ...]] = Counter()
    archetypes: list[dict[str, Any]] = []
    for archetype in building_grammar.list_archetype_ids():
        grammar = building_grammar.load_building_grammar_by_archetype(archetype)
        districts = building_grammar.list_district_styles(archetype)
        district = districts[0]
        pack_id = building_grammar.generate(archetype, district, seed_list[0])["style_pack_id"]
        pack = load_style_pack(pack_id)["slots"]
        roof_slots = sorted(
            {grammar["roof"]["default_slot"]} | {r["slot"] for r in grammar["roof"].get("by_massing") or []}
        )
        unresolved = [r for r in roof_slots if r not in pack]
        by_massing: dict[str, list[dict[str, Any]]] = {}
        for sid in (s["id"] for s in grammar["massing"]["strategies"]):
            rows = []
            for seed in seed_list:
                r = building_grammar.generate_with_overrides(archetype, district, seed, massing_strategy=sid)
                slot = "roof_default" if roof_from_pack else r["slot_overrides"].get("roof_default", "")
                rows.append(_silhouette(r, unit_m, floor_m, shapes, pack.get(slot, "hidden")))
            by_massing[sid] = rows
        pairs = []
        for (ra, sa), (rb, sb) in combinations(by_massing.items(), 2):
            why = _apart(sa, sb, unit_m, floor_m)
            pairs.append({"rules": [ra, rb], "reads_apart": bool(why), "by": why})
        alike = sorted({r for p in pairs if not p["reads_apart"] for r in p["rules"]})
        ages = {
            band["id"]: sorted(band.get("variant_tags") or ["clean"]) for band in grammar["age"]["bands"]
        }
        same_tags = [
            [a, b] for (a, ta), (b, tb) in combinations(ages.items(), 2) if ta == tb
        ]
        for d in districts:
            for seed in seed_list:
                snap = building_grammar.grammar_rule_chain_snapshot(
                    building_grammar.generate(archetype, d, seed)
                )
                chains[tuple(snap.get(k, "") for k in ("footprint_mode",) + CHAIN_LAYERS)] += 1
        archetypes.append(
            {
                "archetype": archetype,
                "districts": districts,
                "in_play": archetype in in_play,
                "style_pack": pack_id,
                "grammar_roof_slots": roof_slots,
                "roof_slots_unresolved": unresolved,
                "massing_pairs": pairs,
                "massing_candidates": alike,
                "age_bands": ages,
                "age_same_tags": same_tags,
                "texture_only": ["district_style", "facade", "detail", "age"],
            }
        )
    candidates = [
        {"archetype": a["archetype"], "rule": r} for a in archetypes for r in a["massing_candidates"]
    ]
    return {
        "task_id": "APS-PROMO-GRAM",
        "seed_count": len(seed_list),
        "grid_unit_m": unit_m,
        "floor_height_m": floor_m,
        "engine_shapes": shapes,
        "play_roof_from_style_pack": roof_from_pack,
        "distinct_chains": len(chains),
        "buildings": sum(chains.values()),
        "archetypes": archetypes,
        "massing_candidates": candidates,
        "note": (
            "Massing pairs are compared in metres. District, facade, detail and age change only "
            "tags, materials or weathering; judge those at play zoom."
        ),
    }


def variety_lines(body: dict[str, Any]) -> list[str]:
    lines = [
        f"{body['distinct_chains']} distinct rule chains over {body['buildings']} buildings "
        f"({body['seed_count']} seeds)."
    ]
    if body["play_roof_from_style_pack"]:
        lines.append("Play draws each roof from the style pack; grammar roof slots do not reach play.")
    for a in body["archetypes"]:
        apart = sum(p["reads_apart"] for p in a["massing_pairs"])
        if not a["in_play"]:
            lines.append(f"{a['archetype']}: no catalog building uses this archetype yet")
        if a["roof_slots_unresolved"]:
            lines.append(
                f"{a['archetype']}: roof slots {', '.join(a['roof_slots_unresolved'])} "
                f"are not slots in {a['style_pack']} ({a['districts'][0]}), so they would be hidden"
            )
        lines.append(
            f"{a['archetype']}: {apart}/{len(a['massing_pairs'])} massing pairs differ in silhouette"
            + (f"; look alike: {', '.join(a['massing_candidates'])}" if a["massing_candidates"] else "")
        )
        for x, y in a["age_same_tags"]:
            lines.append(f"{a['archetype']}: age {x} and {y} share variant tags")
    return lines
