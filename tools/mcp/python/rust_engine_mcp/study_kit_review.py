"""Kit review and starter layouts for a design's linked process role (PK-4).

Read only over ``Study``. Placement rules stay in ``study_equipment``; this module adds what a single
placement cannot see: which units are missing, and whether people can walk to each one.
"""

from __future__ import annotations

import random
from math import isqrt
from dataclasses import replace

from . import study_equipment as eq
from .design_study import MAX_LOT_BAYS, Study

BAYS_PER_TILE = 4
STEPS = ((1, 0), (-1, 0), (0, 1), (0, -1))
WALKABLE = ("Ground", "Grass", "Paved")
LONGEST_LOT = isqrt(MAX_LOT_BAYS)  # Starters are square, one edit per bay.


def recipe_of(study, family: str | None = None) -> dict | None:
    """The linked role's recipe: by role id, then by its library subcategory, then the family's only one."""
    if study.catalog_id:
        from .studio_projects import taxonomy_labels
        from .study_role_link import catalog_row

        exact = eq.recipe_for(study.catalog_id)
        if exact:
            return exact
        place = taxonomy_labels().get((catalog_row(study.catalog_id) or {}).get("library_subcategory"))
        for kit in eq.library()[0].values():
            for recipe in kit["recipes"]:
                if place and recipe["target"] == {"Subcategory": place}:
                    return recipe
    return eq.recipe_for("", family) if family else None


def is_process(recipe: dict | None) -> bool:
    """Plants join their units with pipes, belts or rails. Houses and shops do not."""
    return bool(recipe and recipe["connectors_allowed"])


def _missing(study, recipe) -> list[dict]:
    """Required units with no piece that will reach the game. A misplaced piece does not count."""
    left_out = {(r["x"], r["y"], r["piece_id"]) for r in eq.review(study)}
    placed = {row[2] for row in study.equipment if row[:3] not in left_out}
    painted = {feature for _, _, feature in study.features}
    placed |= {piece for piece, feature in eq.STARTER_PIECES.items() if feature in painted}
    return [u for u in recipe["required"] if not placed & set(u["pieces"])]


def _unit(name: str) -> str:
    return name.replace("_", " ")


def _around(cells) -> set[tuple[int, int]]:
    own = set(cells)
    return {(x + dx, y + dy) for x, y in own for dx, dy in STEPS} - own


def walkable(study) -> set[tuple[int, int]]:
    """Every open bay that can be reached from an entrance or a truck lane, one bay at a time."""
    from .study_plan import connector_truck_lanes

    _, pieces = eq.library()
    heights = study.heights()
    yard = {(x, y): fill for x, y, fill in study.yard}
    taken = eq._others(study, pieces)
    free = {(x, y) for x in range(study.width) for y in range(study.depth)
            if not heights.get((x, y)) and (x, y) not in taken
            and yard.get((x, y), study.courtyard) in WALKABLE}
    entrances = eq.door_approaches(study, heights)
    todo = [p for p in (entrances | connector_truck_lanes(study)) if p in free]
    # A door on the lot edge opens onto the street, which runs along that edge.
    width, depth = study.width, study.depth
    for x, y in entrances:
        if y >= depth or y < 0:
            todo += [(i, min(max(y, 0), depth - 1)) for i in range(width)]
        elif x >= width or x < 0:
            todo += [(min(max(x, 0), width - 1), i) for i in range(depth)]
    seen: set[tuple[int, int]] = set()
    while todo:
        at = todo.pop()
        if at in free and at not in seen:
            seen.add(at)
            todo += [(at[0] + dx, at[1] + dy) for dx, dy in STEPS]
    return seen


def kit_review(study, family: str | None = None) -> list[dict]:
    """Rows ``(check, ok, text, cells, game)``. ``ok`` is None for a note. ``game`` says what the engine does with it."""
    recipe = recipe_of(study, family)
    if not is_process(recipe):
        return []
    _, pieces = eq.library()
    placed = {row[2] for row in study.equipment}
    missing = [u["name"] for u in _missing(study, recipe)]
    rows = []

    def add(check, ok, text, cells=(), game="Reads"):
        rows.append(dict(check=check, ok=ok, text=text, cells=[tuple(c) for c in cells], game=game))

    for unit in recipe["required"]:
        name = _unit(unit["name"]).capitalize()
        ok = unit["name"] not in missing
        choices = " or ".join(eq.piece_label(p) for p in unit["pieces"])
        add("units", ok, f"{name} is in place." if ok else f"{name} is missing. Add {choices}.")
    optional = [_unit(u["name"]) for u in recipe["optional"] if not placed & set(u["pieces"])]
    if optional:
        add("optional", None, "Optional, not used: " + ", ".join(optional) + ".")

    reach = walkable(study)
    heights = study.heights()
    blocked = 0
    for x, y, pid, turn in study.equipment:
        if pid not in pieces:
            continue
        cells = eq.cells(pieces[pid], x, y, turn)
        if any(heights.get(c) for c in cells):
            continue  # Roof units are reached through the building.
        if not _around(cells) & reach:
            blocked += 1
            add("aisle", False, f"{eq.piece_label(pid)} cannot be reached. Leave a 1-bay path to it from a door "
                                "or truck lane.", cells, "Not in engine yet")
    if study.equipment and not blocked:
        add("aisle", True, "Every ground unit can be reached on foot.", game="Not in engine yet")

    problems = eq.review(study)
    for row in problems:
        piece = pieces.get(row["piece_id"])
        cells = eq.cells(piece, row["x"], row["y"], row["turn"]) if piece else [(row["x"], row["y"])]
        add("placement", False, f"{row['reason']} It is left out of the game.", cells)
    bad = {(r["x"], r["y"], r["piece_id"]) for r in problems}
    for x, y, pid, turn in study.equipment:
        if pid not in pieces or (x, y, pid) in bad:
            continue
        clear = eq.clearance_bays(study, pieces[pid])
        if "flare" in pid:
            add("flare", clear > 0, f"{eq.piece_label(pid)} keeps {clear} clear bays around it." if clear
                else f"{eq.piece_label(pid)} has no clear ring in its kit.",
                eq.cells(pieces[pid], x, y, turn), "Not in engine yet")
        elif "tank" in pid and pieces[pid].get("damage") == "Tank" and min(pieces[pid]["footprint_bays"]) > 1:
            # Advice only: an oil well's tank battery has no walled alternative.
            held = walled(pieces[pid])
            add("bund", True if held else None, f"{eq.piece_label(pid)} stands in a spill wall." if held
                else f"{eq.piece_label(pid)} has no wall to hold a spill.",
                eq.cells(pieces[pid], x, y, turn), "Not in engine yet")
    return rows


def walled(piece: dict) -> bool:
    """True when the piece draws a low slab or wall around most of its own ground, as tank pens do."""
    wide, deep = (4.0 * n for n in piece["footprint_bays"])
    for item in piece["primitive"].get("Group", ()):
        box = item["shape"].get("Box")
        if box and box["w"] >= wide * .8 and box["d"] >= deep * .8 and box["h"] <= 2:
            return True
    return False


def headline(rows: list[dict]) -> str:
    bad = sum(row["ok"] is False for row in rows)
    return "Kit complete." if not bad else f"{bad} thing{'s' if bad > 1 else ''} to fix in this kit."


# ---- starter layouts -----------------------------------------------------------------------


def starter(study: Study, seed: int | None = None, family: str | None = None) -> Study:
    """A small editable plant for the linked role: a control block and every required unit, aisles kept.

    A plant with nothing required (a warehouse yard) starts with two of its optional units.

    The same seed always gives the same plan. Raises ValueError when the role has no process equipment.
    """
    recipe = recipe_of(study, family)
    if not is_process(recipe):
        raise ValueError("This role has no process equipment, so there is no starter plan for it.")
    _, pieces = eq.library()
    layout_seed = study.detail_seed if seed is None else seed
    pick = random.Random(f"{layout_seed}:{study.catalog_id}")
    wanted = recipe["required"] or [u for u in recipe["optional"]
                                    if all(pieces[p]["mount"] == "Ground" for p in u["pieces"])][:2]
    units = [pick.choice(unit["pieces"]) for unit in wanted]
    size = lambda pid: max(pieces[pid]["footprint_bays"])
    # Widest clearance first: a flare claims its ring while the ground is empty.
    units.sort(key=lambda pid: (-eq.clearance_rule(pieces[pid], recipe)[0], -size(pid), pid))
    side = BAYS_PER_TILE * 3
    while side <= LONGEST_LOT:
        # Adjacent seeds alternate the loading side even with one option per stage.
        plan = _pack(study, units, pieces, side, bool(layout_seed % 2), family)
        if plan is not None:
            return plan
        side += BAYS_PER_TILE
    raise ValueError("The required units do not fit on one lot.")


def _pack(study, units, pieces, side, mirrored, family):
    left = side - 5 if mirrored else 1
    block = {(x, y) for x in range(left, left + 4) for y in range(side - 3, side - 1)}
    edits = tuple((x, y, 1 if (x, y) in block else 0) for y in range(side) for x in range(side))
    door = (left + 1, side - 2)
    plan = Study(surface=study.surface, shape="Custom", shape_name="Starter", width=side, depth=side, floors=1,
                 facade=study.facade, door="Service", sky=study.sky, azimuth=study.azimuth,
                 detail_seed=study.detail_seed, density=0, edits=edits, courtyard="Paved",
                 catalog_id=study.catalog_id, forked_from=study.forked_from, doors=((*door, 1),), primary_door=door)
    for pid in units:
        placed = None
        others = eq._others(plan, pieces)
        layout = eq.PlacementLayout.from_study(plan)
        for y in range(1, side - 1):
            for x in range(1, side - 1):
                x = side - 1 - x if mirrored else x
                for turn in (0, 1):
                    cells = eq.cells(pieces[pid], x, y, turn)
                    if any(not (0 < cx < side - 1 and 0 < cy < side - 1) for cx, cy in cells):
                        continue
                    if any(c in others or c in block for c in eq.clearance_cells(cells, 1)):
                        continue
                    if eq.placement_problem(plan, x, y, pid, turn, layout=layout) is None:
                        placed = (x, y, turn)
                        break
                if placed:
                    break
            if placed:
                break
        if placed is None:
            return None
        plan = eq.place(plan, placed[0], placed[1], pid, placed[2])
    return plan if not any(row["ok"] is False for row in kit_review(plan, family)) else None


def add_missing(study: Study) -> Study:
    """Place the first piece of each missing required unit on open ground, moving nothing already there."""
    recipe = recipe_of(study)
    missing = {u["name"] for u in _missing(study, recipe)} if is_process(recipe) else set()
    if not missing:
        return study
    _, pieces = eq.library()
    plan = replace(study)
    for unit in (u for u in recipe["required"] if u["name"] in missing):
        spots = ((x, y, pid, turn) for pid in unit["pieces"] for y in range(study.depth) for x in range(study.width)
                 for turn in range(4 if pieces[pid]["footprint_bays"][0] != pieces[pid]["footprint_bays"][1] else 1))
        before = sum(r["check"] == "aisle" and r["ok"] is False for r in kit_review(plan))
        layout = eq.PlacementLayout.from_study(plan)
        for x, y, pid, turn in spots:
            if eq.placement_problem(plan, x, y, pid, turn, layout=layout) is not None:
                continue
            after = eq.place(plan, x, y, pid, turn)
            if sum(r["check"] == "aisle" and r["ok"] is False for r in kit_review(after)) <= before:
                plan = after
                break
        else:
            raise ValueError(f"No open ground fits the {_unit(unit['name'])}. Make the lot larger or clear some bays.")
    return plan
