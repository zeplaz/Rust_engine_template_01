"""PK-1: the process kit library parses, validates and has current JSON mirrors."""
from __future__ import annotations

import copy

import pytest

from rust_engine_mcp import process_kits as pk


@pytest.fixture(scope="module")
def kits():
    return pk.load_kits()


@pytest.mark.parametrize("platforms, radius", [(0, 5.0), (2, 6.5)])
def test_column_bounds_include_platforms_at_part_offset(platforms, radius):
    column = {"Column": {"d": 10.0, "h": 20.0, "platforms": platforms}}
    group = {"Group": [{"offset_m": [2, -1, 3], "shape": column}]}
    assert pk.shape_extent(group) == (2 - radius, -1 - radius, 2 + radius, -1 + radius, 23)


def test_every_kit_file_is_valid_and_mirrored(kits):
    assert pk.validate(kits, pk.catalog_ids()) == []
    assert pk.stale_mirrors() == []


def test_each_family_ships_and_recipes_name_existing_pieces(kits):
    assert {"common", "refinery", "oil_well", "chemical", "power", "cement", "metals", "logistics", "residential"} <= set(kits)
    pieces = {p["piece_id"] for k in kits.values() for p in k["pieces"]}
    for kit in kits.values():
        for recipe in kit["recipes"]:
            for unit in recipe["required"] + recipe["optional"]:
                assert set(unit["pieces"]) <= pieces, unit


def test_refinery_recipe_has_the_main_units(kits):
    recipe = next(r for r in kits["refinery"]["recipes"] if r["target"] == {"Catalog": "industrial_fuel_refinery"})
    required = {u["name"] for u in recipe["required"]}
    optional = {u["name"] for u in recipe["optional"]}
    assert {"distillation", "heating", "storage", "flare", "cooling"} <= required
    assert {"hydrocracking", "catalytic_cracking", "reforming", "coking"} <= optional


def test_required_refinery_units_fit_the_base_plot(kits):
    """The smallest piece of each required unit fits the 3x3-tile (12x12-bay) catalog plot."""
    pieces = {p["piece_id"]: p for k in kits.values() for p in k["pieces"]}
    recipe = kits["refinery"]["recipes"][0]
    area = sum(min(pieces[p]["footprint_bays"][0] * pieces[p]["footprint_bays"][1] for p in u["pieces"]) for u in recipe["required"])
    assert area <= 12 * 12 // 2


def test_starter_features_keep_their_studio_ids(kits):
    common = {p["piece_id"]: p for p in kits["common"]["pieces"]}
    for hint in ("prop_vent", "stack_chimney_1u", "prop_tank", "prop_transformer", "prop_ac"):
        assert common[hint]["module_id"] == hint


def test_parser_reads_the_serde_subset():
    body = pk.parse_ron('( a: Some(1.5), b: None, c: [Pipe, Column(d: 2.0, h: 3.0)], t: (1, 2), g: Group([(x: 1)]) )')
    assert body == {"a": 1.5, "b": None, "c": ["Pipe", {"Column": {"d": 2.0, "h": 3.0}}], "t": [1, 2], "g": {"Group": [{"x": 1}]}}
    with pytest.raises(pk.KitError):
        pk.parse_ron("( a: 1 ) junk")


def _broken(kits, family, piece_id, **change):
    out = copy.deepcopy(kits)
    piece = next(p for p in out[family]["pieces"] if p["piece_id"] == piece_id)
    piece.update(change)
    return out


@pytest.mark.parametrize(
    "change, words",
    [
        ({"footprint_bays": [1, 1]}, "spills outside"),
        ({"game_height_m": 90.0}, "primitive top"),
        ({"damage": "Wobbly"}, "damage class"),
        ({"ports": [{"id": "x", "kind": "Pipe", "local_m": [30.0, 0.0, 0.0], "facing": "West"}]}, "outside the piece"),
        ({"outlets": [{"outlet_id": "x", "kind": "glitter", "local_m": [1.0, 1.0, 1.0], "particles_per_s": 1}]}, "outlet kind"),
        ({"outlets": [{"outlet_id": "fan_0", "kind": "vent_heat", "local_m": [4.0, 4.0, 12.0], "particles_per_s": 4.0}]}, "fan outlet"),
    ],
)
def test_validator_catches_bad_pieces(kits, change, words):
    problems = pk.validate(_broken(kits, "refinery", "cdu_column", **change))
    assert any(words in p for p in problems), problems


@pytest.mark.parametrize("change, words", [
    ({"kind": "Wiggle"}, "is unknown"),
    ({"travel_m": 0.0}, "travel other than 0"),
    ({"travel_m": 40.0}, "outside the footprint"),
    ({"kind": "Belt"}, "cannot lift"),
    ({"rgb": [1.0, 0.5]}, "three values"),
    ({"rgb": None}, "needs kind"),
])
def test_a_moving_part_needs_a_drive_that_can_be_drawn(kits, change, words):
    out = copy.deepcopy(kits)
    crane = next(p for p in out["logistics"]["pieces"] if p["piece_id"] == "gantry_crane")
    part = next(p for p in crane["primitive"]["Group"] if (p.get("motion") or {}).get("kind") == "Suspended")
    part["motion"].update(change)
    problems = pk.validate(out)
    assert any("motion" in p and words in p for p in problems), problems


def test_the_crane_load_clears_the_stacks_it_passes(kits):
    parts = next(p for p in kits["logistics"]["pieces"] if p["piece_id"] == "gantry_crane")["primitive"]["Group"]
    box = lambda p: pk.shape_extent(p["shape"], tuple(p["offset_m"]))
    moving = [p for p in parts if (p.get("motion") or {}).get("kind") == "Suspended"]
    # The lattice frame and the ladder on it are not in the load's lane.
    fixed = [box(p) + (p["offset_m"][2],) for p in parts if not p.get("motion") and "Box" in p["shape"]]
    hits = lambda a, b: a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]
    for part in moving:
        x0, y0, x1, y1, top = box(part)
        base, motion = part["offset_m"][2], part["motion"]
        assert not [f for f in fixed if hits((x0, y0, x1, y1), f) and base < f[4] and f[5] < top], "stands in a stack"
        # Travel at full lift, then the last 52% of the lift comes back over the far stack.
        lane = (x0, y0, x1, y1 + motion["travel_m"])
        assert all(base + 0.48 * motion["lift_m"] >= f[4] for f in fixed if hits(lane, f) and f[5] < 6.0)


def test_the_artist_tool_writes_motion_back_as_it_was(kits):
    from rust_engine_mcp.equipment_variants import _ron
    crane = next(p for p in kits["logistics"]["pieces"] if p["piece_id"] == "gantry_crane")
    assert pk.parse_ron(_ron(crane)) == crane


def test_a_flare_piece_must_carry_a_burning_outlet(kits):
    problems = pk.validate(_broken(
        kits, "refinery", "flare_tall",
        outlets=[{"outlet_id": "flame", "kind": "vent_heat", "local_m": [4.0, 4.0, 63.0], "particles_per_s": 4.0}],
    ))
    assert any("flare outlet" in p for p in problems), problems
    pieces = {p["piece_id"]: p for kit in kits.values() for p in kit["pieces"]}
    assert any(o["kind"] == "flare" for o in pieces["flare_tall"]["outlets"])
    assert [o["outlet_id"] for o in pieces["cooling_cell_bank"]["outlets"]] == ["fan_0", "fan_1", "fan_2", "fan_3"]
    assert any(o["kind"] == "flare" for o in pieces["fired_heater"]["outlets"])
    assert any(o["kind"] == "flare" for o in pieces["kiln_line"]["outlets"])
    assert any(o["kind"] == "flare" for o in pieces["reformer"]["outlets"])
    assert any(o["kind"] == "flare" for o in pieces["anode_plant"]["outlets"])
    assert any(o["kind"] == "stack_smoke" for o in pieces["gt_power_block"]["outlets"])
    assert [o["outlet_id"] for o in pieces["clinker_cooler"]["outlets"]] == ["fan_0", "fan_1"]
    oil = next(r for r in kits["oil_well"]["recipes"] if r["target"] == {"Catalog": "industrial_oil_well"})
    assert any(u["name"] == "flare" for u in oil["required"])
    kiln = next(r for r in kits["cement"]["recipes"] if r["target"] == {"Catalog": "concrete_cement_kiln"})
    assert any(u["name"] == "cooler" for u in kiln["required"])


@pytest.mark.parametrize("family, ids", [
    ("mining", "concrete_aggregate_mine aluminum_bauxite_mine industrial_metal_mine"),
    ("batching", "concrete_basic_production_plant concrete_production_plant_copy concrete_mixer_plant concrete_mixer_geopolymer"),
    ("assembly", "aluminum_fabrication_plant industrial_machinery_works missile_body_plant missile_seeker_plant "
                 "missile_warhead_plant uas_battery_plant uas_fiber_plant uas_final_assembly"),
    ("logistics", "materials_import_terminal"),
])
def test_industrial_recipes_select_a_process_layout(kits, family, ids):
    from rust_engine_mcp.study_variants import profile_for

    for catalog_id in ids.split():
        matches = [(name, recipe) for name, kit in kits.items() for recipe in kit["recipes"]
                   if recipe["target"] == {"Catalog": catalog_id}]
        assert len(matches) == 1, catalog_id
        name, recipe = matches[0]
        assert name == family and recipe["required"], catalog_id
        assert profile_for(catalog_id) == ("industrial", family)


def test_validator_catches_missing_pieces_and_catalog_rows(kits):
    out = copy.deepcopy(kits)
    out["refinery"]["recipes"][0]["required"].append({"name": "ghost", "pieces": ["no_such_piece"]})
    out["refinery"]["recipes"][0]["target"] = {"Catalog": "no_such_catalog"}
    problems = pk.validate(out, pk.catalog_ids())
    assert any("missing piece no_such_piece" in p for p in problems)
    assert any("no catalog row no_such_catalog" in p for p in problems)
