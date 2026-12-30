"""SCALE-PLANTS: authored site plans for heavy plants at about 0.7 of real size (BLD-SCALE).

A plan is plain data: the lot in 4 m bays, the buildings on it (x, y, width, depth, floors) and the
units (x, y, piece, quarter turns). The street is the far edge (largest y); at least one building
stands on it, and every unit stands behind it. `study()` turns a plan into a Studio design, so the
same checks, export and publish apply as for a design drawn by hand.

Each plan answers the plant pattern on the board: the repeated unit and its count, the shape of
the main building, the sections a working plant always has, what the site holds besides buildings,
and where it grows. Real sizes are first figures to be checked against a second source.
"""
from __future__ import annotations

from .design_study import Study


def _row(piece, x, y, count, step, turn=0, along="x"):
    return [(x + step * i if along == "x" else x, y if along == "x" else y + step * i, piece, turn)
            for i in range(count)]


def _smelter():
    # Two potroom lines of seven hall lengths (672 m each) with a 64 m passage between them, as in
    # the two-line reference plant. One rectifier substation and two gas treatment centres serve
    # the pair. Casting house at the tapping end, anode plant and alumina silos on the rail side.
    # Grows south: a third line fits between the silos and the lot edge.
    units = _row("potroom_hall", 30, 30, 7, 24) + _row("potroom_hall", 30, 56, 7, 24)
    units += [(4, 40, "rectifier_substation", 0), (60, 40, "gas_treatment_centre", 0),
              (110, 40, "gas_treatment_centre", 0), (4, 70, "casting_house", 0),
              (120, 74, "anode_plant", 0)]
    units += _row("alumina_silo", 40, 8, 4, 10)
    return dict(lot=(213, 113), units=units,
                look=("Painted steel", "Workshop", "Factory"),
                buildings=[(150, 105, 40, 8, 2), (40, 107, 16, 6, 1), (199, 66, 12, 10, 1), (90, 96, 20, 8, 1)],
                note="852 m by 452 m; two 672 m potroom lines; real reference about 1200 m by 250 m of potrooms on 80 ha")


def _steel_mill():
    # Repeated unit: the blast furnace with its stove row (two here), then long rolling lines.
    # Raw side (stock yards, sinter plant, coke batteries) on the rail edge, iron and steel making
    # in the middle, three rolling lines of six hall lengths toward the street. Grows by a third
    # furnace west of the first and another rolling line.
    units = _row("stock_yard", 10, 4, 4, 26)
    units += [(120, 4, "sinter_plant", 0), (140, 4, "coke_battery", 0), (148, 4, "coke_battery", 0)]
    units += [(30, 36, "blast_furnace_large", 0), (42, 36, "stove_row", 0),
              (60, 36, "blast_furnace_large", 0), (72, 36, "stove_row", 0), (100, 32, "steel_shop", 0)]
    for y in (66, 80, 94):
        units += _row("rolling_mill_hall", 40, y, 6, 24)
    return dict(lot=(300, 140), units=units, look=("Kiln brick", "Workshop", "Factory"),
                buildings=[(120, 132, 40, 8, 3), (250, 134, 12, 6, 1), (200, 60, 24, 12, 1), (10, 112, 20, 10, 1)],
                note="1200 m by 560 m; two blast furnaces, three 576 m rolling lines; real integrated works run 2 to 4 km")


def _alumina_refinery():
    # Repeated unit: tanks. Two digester trains, six thickeners, three precipitator rows, two
    # calciners, two product silos. The residue pond lies outside the lot. Grows east.
    units = [(20, 10, "digester_train", 0), (30, 10, "digester_train", 0)]
    units += _row("thickener_tank", 44, 10, 3, 13) + _row("thickener_tank", 44, 24, 3, 13)
    units += _row("precipitator_row", 90, 10, 3, 8)
    units += [(118, 10, "calciner_unit", 0), (118, 24, "calciner_unit", 0)] + _row("alumina_silo", 118, 40, 2, 8)
    return dict(lot=(140, 90), units=units, look=("Cast concrete", "Ribbon", "Industrial gate"),
                buildings=[(50, 82, 40, 8, 2), (10, 84, 10, 6, 1), (20, 50, 16, 8, 1)],
                note="560 m by 360 m; real Bayer refineries cover about 1 km a side plus a larger residue area")


def _coal_plant():
    # Repeated unit: boiler and turbine set, four side by side in one line. Two shared stacks,
    # two stock yards on the rail side, two cooling towers and the switchyard. Grows by a fifth set.
    units = _row("coal_stockyard", 30, 8, 2, 28)
    units += [(50, 40, "power_stack", 0), (74, 40, "power_stack", 0)]
    units += _row("boiler_unit", 40, 48, 4, 12) + _row("turbine_hall_unit", 40, 61, 4, 12)
    units += [(100, 30, "cooling_tower_large", 0), (124, 30, "cooling_tower_large", 0), (100, 62, "switchyard", 0)]
    return dict(lot=(160, 110), units=units, look=("Cast concrete", "Ribbon", "Industrial gate"),
                buildings=[(60, 102, 30, 8, 3), (20, 104, 10, 6, 1), (100, 84, 20, 8, 1)],
                note="640 m by 440 m; four generating units; real four-unit stations are about 900 m by 600 m")


def _gas_plant():
    # Repeated unit: the combined cycle block (three), each a turbine, boiler and stack in line.
    units = _row("gt_power_block", 10, 8, 3, 12) + [(48, 10, "switchyard", 0)]
    return dict(lot=(72, 48), units=units, look=("Painted steel", "Ribbon", "Service"),
                buildings=[(20, 42, 24, 6, 2), (54, 42, 8, 6, 1)],
                note="288 m by 192 m; three blocks; real plants are about 400 m by 250 m")


def _nuclear_plant():
    # Repeated unit: the reactor with its turbine hall (two). Towers set apart, wide open buffer
    # kept inside the lot. Grows by a third unit east of the second.
    units = [(36, 34, "reactor_containment", 0), (66, 34, "reactor_containment", 0),
             (30, 50, "nuclear_turbine_hall", 0), (60, 50, "nuclear_turbine_hall", 0),
             (104, 14, "cooling_tower_large", 0), (104, 40, "cooling_tower_large", 0), (104, 66, "switchyard", 0)]
    return dict(lot=(150, 110), units=units, look=("Cast concrete", "Ribbon", "Industrial gate"),
                buildings=[(50, 100, 40, 10, 3), (10, 104, 10, 6, 1), (96, 100, 8, 8, 1), (20, 70, 16, 10, 2)],
                note="600 m by 440 m; two reactors; real two-unit sites are about 1 km a side with their buffer")


def _cement_kiln():
    # Each line has a preheater, kiln, cooler and clinker store. One raw mill and
    # a row of cement silos by the loading side. The quarry lies outside the lot.
    units = [(12, 8, "raw_mill_house", 0), (30, 8, "preheater_tower_large", 0), (31, 14, "kiln_line", 0),
             (32, 31, "clinker_cooler", 0), (27, 35, "clinker_store", 0),
             (52, 8, "preheater_tower_large", 0), (53, 14, "kiln_line", 0),
             (54, 31, "clinker_cooler", 0), (49, 35, "clinker_store", 0), (72, 14, "cement_silo_row", 0)]
    return dict(lot=(90, 60), units=units, look=("Cast concrete", "Workshop", "Warehouse"),
                buildings=[(30, 52, 30, 8, 2), (70, 54, 8, 6, 1), (8, 34, 12, 8, 1)],
                note="360 m by 240 m; two kiln lines; real works are about 500 m by 350 m without the quarry")


def _refinery():
    # Repeated unit: the storage tank (eight crude, twelve product) in two farms on the rail side.
    # One process train in the middle: crude and vacuum columns with their heaters, two
    # hydrocracker blocks, reformer, hydrotreater, two cooler banks. Flare set apart in the far
    # corner, loading gantry by the product farm. Grows by a second train east of the first.
    # Unit figures total the published variant exactly: power 39, workers 24.
    units = _row("crude_tank_large", 10, 10, 4, 14) + _row("crude_tank_large", 10, 24, 4, 14)
    units += _row("product_tank_large", 80, 10, 6, 11) + _row("product_tank_large", 80, 22, 6, 11)
    units += [(150, 10, "loading_gantry", 0)]
    units += [(60, 60, "cdu_column", 0), (64, 60, "vdu_column", 0), (60, 66, "fired_heater", 0),
              (64, 66, "fired_heater", 0), (80, 56, "hydrocracker_block", 0), (90, 56, "hydrocracker_block", 0),
              (102, 56, "reformer", 0), (106, 56, "hydrotreater", 0),
              (112, 56, "cooling_cell_bank", 0), (117, 56, "cooling_cell_bank", 0), (230, 10, "flare_tall", 0)]
    return dict(lot=(250, 160), units=units, look=("Painted steel", "Ribbon", "Industrial gate"),
                buildings=[(100, 151, 40, 8, 3), (60, 110, 12, 6, 1), (150, 100, 20, 10, 1), (20, 153, 10, 6, 1)],
                note="1000 m by 640 m; twenty large tanks, one process train; real refineries cover 1 to 3 km a side")


PLANS = {"aluminum_smelter1": _smelter, "industrial_fuel_refinery": _refinery, "industrial_steel_mill": _steel_mill,
         "aluminum_alumina_refinery": _alumina_refinery, "utilities_coal_plant": _coal_plant,
         "gas_turbine_cc": _gas_plant, "nuclear_plant_pwr": _nuclear_plant,
         "concrete_cement_kiln": _cement_kiln}


def has_plan(catalog_id: str) -> bool:
    return catalog_id in PLANS


def _yard(plan, floors):
    """Quality pass: paved aprons round every unit and building, a ring road and cross roads,
    a grass verge by the street and a tree belt on the other three edges. Open ground elsewhere."""
    from . import study_equipment

    width, depth = plan["lot"]
    pieces = study_equipment.library()[1]
    paved, solid = set(), set(floors)
    rects = [(x, y, *study_equipment.footprint(pieces[pid], turn)) for x, y, pid, turn in plan["units"]]
    rects += [(x, y, w, d) for x, y, w, d, _ in plan["buildings"]]
    for x0, y0, w, d in rects:
        paved.update((x, y) for x in range(x0 - 1, x0 + w + 1) for y in range(y0 - 1, y0 + d + 1))
    ring = 3
    for x in range(ring, width - ring):
        paved.update(((x, ring), (x, ring + 1), (x, depth - ring - 3), (x, depth - ring - 2)))
    for y in range(ring, depth - ring - 1):
        paved.update(((ring, y), (ring + 1, y), (width - ring - 2, y), (width - ring - 1, y)))
    # Cross roads on a regular pitch, shifted off any unit row they would run along.
    for x in range(ring + 26, width - ring - 4, 26):
        paved.update((x + i, y) for y in range(ring, depth - ring - 1) for i in (0, 1))
    for y in range(ring + 24, depth - ring - 4, 24):
        paved.update((x, y + i) for x in range(ring, width - ring) for i in (0, 1))
    trees = {(x, y) for x in range(width) for y in range(depth - 1)
             if (x == 0 or x == width - 1 or y == 0) and (x + y) % 2 == 0}
    grass = {(x, y) for x in range(width) for y in (depth - 2, depth - 1)}
    out = {}
    for cell in grass:
        out[cell] = "Grass"
    for cell in trees:
        out[cell] = "Trees"
    for cell in paved:
        out[cell] = "Paved"
    return tuple((x, y, fill) for (x, y), fill in sorted(out.items())
                 if 0 <= x < width and 0 <= y < depth and (x, y) not in solid)


def study(catalog_id: str) -> Study:
    from dataclasses import replace

    plan = PLANS[catalog_id]()
    width, depth = plan["lot"]
    floors = {}
    for x0, y0, w, d, h in plan["buildings"]:
        for x in range(x0, x0 + w):
            for y in range(y0, y0 + d):
                floors[x, y] = h
    top = max(floors.values())
    edits = tuple((x, y, floors.get((x, y), 0)) for y in range(depth) for x in range(width)
                  if floors.get((x, y), 0) != top)
    material, facade, door = plan.get("look", ("Painted steel", "Workshop", "Factory"))
    # The main building is the first one listed; its middle street bay is the primary door.
    x0, y0, w, d, _ = plan["buildings"][0]
    base = Study()
    return Study(shape="Block", width=width, depth=depth, floors=top, edits=edits, catalog_id=catalog_id,
                 equipment=tuple(sorted(plan["units"])), yard=_yard(plan, floors), facade=facade, door=door,
                 surface=replace(base.surface, material=material), primary_door=(x0 + w // 2, y0 + d - 1),
                 density=14)


def note(catalog_id: str) -> str:
    return PLANS[catalog_id]()["note"]
