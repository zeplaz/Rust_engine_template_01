"""Studio design generator: one seed -> a whole building variant for the design's building type.

The Plan step's *Generate a design* calls :func:`generate_design`. The footprint (width x depth
bays) and the linked catalog row stay; shape, storeys, wings, setback, façade, entrance, surface
material and seeds change. Process plants (a catalog row with a kit recipe) get a built street
front and an open yard behind it, laid out with their required kit units.
A seed now gives a different layout than before this street-front change. Painted items that still land on a
built bay are kept; lights, door marks and courtyard paint on bays that are gone are dropped.
"""
from __future__ import annotations

import math
import random
from dataclasses import replace

from . import study_equipment
from .study_shapes import SHAPES

# Building types by kit family; rows without a family read as commercial or civic.
PROFILES = {
    "industrial": dict(
        shapes=("Block", "Corner L", "Open U", "T wing", "I wing", "Chamfered block", "Stepped terrace"),
        floors=(1, 3), materials=("Cast concrete", "Painted steel", "Bare alloy", "Kiln brick"),
        facades=("Workshop", "Ribbon"), doors=("Warehouse", "Factory", "Industrial gate", "Service")),
    "residential": dict(
        shapes=("Block", "Corner L", "Open U", "Courtyard", "T wing", "H wing", "Stepped terrace", "Chamfered block"),
        floors=(2, 6), materials=("Kiln brick", "Limestone", "Oak boards", "Cast concrete"),
        facades=("Loft", "Arcade"), doors=("Residential", "Brick entry")),
    "commercial": dict(
        shapes=("Block", "Tower on podium", "Stepped terrace", "Chamfered block", "Corner L", "Courtyard", "Cross"),
        floors=(3, 10), materials=("Cast concrete", "Limestone", "Bare alloy", "Painted steel"),
        facades=("Ribbon", "Arcade", "Loft"), doors=("Shop", "Service", "Brick entry")),
}
INDUSTRIAL_FAMILIES = {
    "refinery", "oil_well", "chemical", "power", "cement", "metals", "logistics",
    "mining", "batching", "assembly",
}

# Relative anchors for open yards. The scale and mixer serve the road, while bins,
# stockpiles and tall equipment sit behind the working apron. The seeded order
# breaks ties and placement checks still decide whether each bay is usable.
_YARD_ANCHORS = {
    "truck_scale": (.8, .9), "ore_stockpile": (.15, .2), "jaw_crusher": (.75, .35),
    "grading_screen": (.45, .6), "mine_belt": (.35, .55), "shaft_headframe": (.55, .1),
    "aggregate_bins": (.2, .25), "binder_silo": (.8, .2), "batch_tower": (.55, .45),
    "pan_mixer": (.6, .7), "prop_tank": (.6, .25),
}


def profile_for(catalog_id: str) -> tuple[str, str | None]:
    """(profile name, kit family) for a catalog row."""
    family = study_equipment.family_for(catalog_id) if catalog_id else None
    if family in INDUSTRIAL_FAMILIES:
        return "industrial", family
    if family == "residential" or (catalog_id or "").startswith(("res", "house", "apartment")):
        return "residential", family
    if (catalog_id or "").startswith(("industrial", "aluminum", "concrete", "dam", "freight", "logistics",
                                       "missile", "nuclear", "gas", "grid", "materials")):
        return "industrial", family
    return "commercial", family


def _place_units(study, recipe, rng: random.Random, optional: int, layout, *, largest_first=False):
    """Greedy, seeded layout of the recipe's required units (and a few optional ones) on open bays."""
    units = list(recipe["required"])
    if largest_first:
        units.sort(
            key=lambda unit: (max(study_equipment.clearance_bays(study, layout.pieces[pid])
                                  for pid in unit["pieces"]),
                              min(math.prod(study_equipment.footprint(layout.pieces[pid], 0))
                                  for pid in unit["pieces"])),
            reverse=True,
        )
    extra = list(recipe["optional"])
    rng.shuffle(extra)
    units += extra[:optional]
    cells = [(x, y) for y in range(study.depth) for x in range(study.width)]
    retained = {pid for _, _, pid, _ in study.equipment}
    yard_anchors = _YARD_ANCHORS if study_equipment.family_for(study.catalog_id) in {"mining", "batching"} else {}
    for unit in units:
        if retained.intersection(unit["pieces"]):
            continue
        pieces = list(unit["pieces"])
        rng.shuffle(pieces)
        placed = False
        for pid in pieces:
            order = cells[:]
            rng.shuffle(order)
            # Prefer the street half and the plot edges a little: units read better there.
            order.sort(key=lambda c: (-(c[1] >= study.depth // 2), rng.random()))
            if pid in yard_anchors:
                ax, ay = yard_anchors[pid]
                if study.detail_seed % 2:
                    ax = 1 - ax
                w, d = study_equipment.footprint(layout.pieces[pid], 0)
                order.sort(key=lambda c: (c[0] + w / 2 - ax * study.width) ** 2
                                         + (c[1] + d / 2 - ay * study.depth) ** 2)
            radius = study_equipment.clearance_bays(study, layout.pieces[pid])
            if radius:
                # Edge placements leave more usable yard outside the reserved area.
                w, d = study_equipment.footprint(layout.pieces[pid], 0)
                order.sort(key=lambda c: sum(
                    0 <= xx < study.width and 0 <= yy < study.depth
                    for xx in range(c[0] - radius, c[0] + w + radius)
                    for yy in range(c[1] - radius, c[1] + d + radius)))
            for x, y in order:
                for turn in rng.sample((0, 1), 2):
                    if study_equipment.placement_problem(study, x, y, pid, turn, layout=layout):
                        continue
                    study = replace(study, equipment=tuple(sorted((*study.equipment, (x, y, pid, turn)))))
                    placed = True
                    break
                if placed:
                    break
            if placed:
                break
    return study


def _keep_paint(study, source):
    heights = study.heights()
    return replace(
        study,
        features=tuple(r for r in source.features if (r[0], r[1]) in heights),
        zones=tuple(r for r in source.zones if (r[0], r[1]) in heights),
        lights=tuple(r for r in source.lights if (r[0], r[1]) in heights),
        yard=tuple(r for r in source.yard if (r[0], r[1]) not in heights),
    )


def _fit_required(study, recipe, rng, layout):
    """Backtrack over legal placements when greedy packing leaves required units out."""
    se = study_equipment
    present = {pid for _, _, pid, _ in study.equipment}
    units = [u for u in recipe["required"] if not present.intersection(u["pieces"])]
    units.sort(key=lambda u: (
        max(se.clearance_bays(study, layout.pieces[p]) for p in u["pieces"]),
        min(math.prod(se.footprint(layout.pieces[p], 0)) for p in u["pieces"])), reverse=True)
    options = []
    for unit in units:
        choices = []
        for pid in unit["pieces"]:
            piece = layout.pieces[pid]
            radius = se.clearance_bays(study, piece)
            for y in range(study.depth):
                for x in range(study.width):
                    for turn in (0, 1):
                        if se.placement_problem(study, x, y, pid, turn, layout=layout):
                            continue
                        cells = set(se.cells(piece, x, y, turn))
                        halo = se.clearance_cells(cells, radius)
                        level = max(layout.heights.get(c, 0) for c in cells)
                        cost = sum(0 <= a < study.width and 0 <= b < study.depth for a, b in halo)
                        choices.append((cost, rng.random(), (x, y, pid, turn), cells, halo, level))
        choices.sort(key=lambda c: (c[0], c[1]))
        options.append(choices)
    budget = 20000

    def compatible(choice, old):
        return choice[5] != old[5] or not (choice[3] & (old[3] | old[4]) or choice[4] & old[3])

    def search(remaining, placed):
        nonlocal budget
        if not remaining:
            return placed
        index = 0 if not placed else min(range(len(remaining)), key=lambda i: len(remaining[i]))
        choices = remaining[index]
        rest = remaining[:index] + remaining[index + 1:]
        for choice in choices:
            budget -= 1
            if budget < 0:
                return None
            filtered = [[c for c in group if compatible(c, choice)] for group in rest]
            if any(not group for group in filtered):
                continue
            result = search(filtered, [*placed, choice])
            if result is not None:
                return result
        return None

    result = search(options, [])
    if result is None:
        return None
    return replace(study, equipment=tuple(sorted((*study.equipment, *(c[2] for c in result)))))


def generate_design(study, seed: int, *, respect_existing=False):
    """A new design for ``study``'s building type from ``seed`` (same seed, same design)."""
    rng = random.Random(f"studio-design/{study.catalog_id}/{study.width}x{study.depth}/{seed}")
    kind, family = profile_for(study.catalog_id)
    prof = PROFILES[kind]
    shape = rng.choice([s for s in prof["shapes"] if s in SHAPES])
    lo, hi = prof["floors"]
    floors = rng.randint(lo, hi)
    surface = replace(study.surface, material=rng.choice(prof["materials"]), seed=rng.randrange(1_000_000))
    out = replace(study, shape=shape, shape_name="", floors=floors, wing=rng.randint(1, 3),
                  setback=rng.randint(0, 2), facade=rng.choice(prof["facades"]), door=rng.choice(prof["doors"]),
                  surface=surface, detail_seed=rng.randrange(1_000_000), edits=(), primary_door=None,
                  equipment=(), finishes=())
    recipe = study_equipment.recipe_for(study.catalog_id, family) if family else None
    if kind == "industrial" and recipe is not None and study.depth >= 4:
        # Plant layout: buildings on the street row (last y), the yard open behind them.
        keep = max(2, round(study.depth * rng.uniform(0.3, 0.5)))
        if family in {"mining", "batching"} and study.width >= 6:
            # A low weigh office or mixer control room keeps the process line in view.
            # Face the street from one corner, leaving the other side open for trucks.
            span = min(study.width // 2, 2 + out.wing)
            run = min(keep, 3 if family == "batching" else 2)
            left = out.detail_seed % 2 == 0
            bays = tuple((x if left else study.width - 1 - x, study.depth - 1 - y, 1)
                         for x in range(span) for y in range(run)
                         if y == 0 or x < 2)
            apron = "Paved" if study.courtyard == "Ground" and not study.yard else study.courtyard
            out = replace(out, shape="Custom", floors=1, setback=0, edits=bays, courtyard=apron)
        else:
            street = study.depth - keep
            heights = out.heights()
            out = replace(out, edits=tuple((x, y, 0) for (x, y) in heights if y < street))
    from .study_plan import locked_only, protect_equipment, protect_paint
    # Painted doors, features, tags and locked bays keep their heights; painted yard bays stay open.
    out = protect_paint(study, out)
    # Replacement mode still keeps every piece on a locked bay (hard lock).
    reserved = study if respect_existing else locked_only(study)
    if reserved.equipment:
        out = protect_equipment(reserved, out)
    out = _keep_paint(out, study)
    out = replace(out, primary_door=study.primary_door)
    if kind == "industrial" and recipe is not None:
        layout = study_equipment.PlacementLayout.from_study(out)
        optional = rng.randint(0, 2)
        best = _place_units(out, recipe, rng, optional, layout)
        missing = len(study_equipment.summary(best)["missing"])
        for _ in range(3):
            if not missing:
                break
            candidate = _place_units(out, recipe, rng, optional, layout, largest_first=True)
            candidate_missing = len(study_equipment.summary(candidate)["missing"])
            if candidate_missing < missing:
                best, missing = candidate, candidate_missing
        if missing and not out.equipment:
            # Give a compact yard one extra rear row while keeping the street shell.
            back_edge = min(y for _, y in layout.heights)
            street_edge = max(y for _, y in layout.heights)
            if street_edge - back_edge >= 2 and any(y > back_edge for _, y in layout.heights):
                held = set(study.locks) | {(r[0], r[1]) for r in (*study.features, *study.zones)}
                edits = (*out.edits, *((x, y, 0) for x, y in layout.heights if y == back_edge and (x, y) not in held))
                yard = _keep_paint(replace(out, edits=edits), study)
                candidate = _place_units(yard, recipe, rng, optional,
                                         study_equipment.PlacementLayout.from_study(yard), largest_first=True)
                if len(study_equipment.summary(candidate)["missing"]) < missing:
                    best = candidate
                    missing = len(study_equipment.summary(candidate)["missing"])
        if missing and not out.equipment and study.depth >= 4:
            # Compact sites need a continuous open yard for the flare exclusion.
            # Preserve authored locks and paint while retaining the street shell.
            held = set(study.locks) | {(r[0], r[1]) for r in (*study.features, *study.zones)}
            heights = out.heights()
            street = max(y for _, y in heights)
            edits = (*out.edits, *((x, y, 0) for x, y in heights
                                   if y <= street - 2 and (x, y) not in held))
            yard = _keep_paint(replace(out, edits=edits), study)
            layout = study_equipment.PlacementLayout.from_study(yard)
            candidate = _fit_required(yard, recipe, rng, layout)
            if candidate is not None and not study_equipment.review(candidate):
                best = candidate
                missing = len(study_equipment.summary(candidate)["missing"])
            if missing and street >= 1:
                # A one-bay street frontage is the final compact-site option.
                edits = (*yard.edits, *((x, y, 0) for x, y in yard.heights()
                                        if y < street and (x, y) not in held))
                narrow = _keep_paint(replace(yard, edits=edits), study)
                candidate = _fit_required(narrow, recipe, rng, study_equipment.PlacementLayout.from_study(narrow))
                if candidate is not None and not study_equipment.review(candidate):
                    best = candidate
        out = best
    return out


def candidate_diff(source, candidate) -> dict:
    """Counts the Apply dialog shows: built bays added/removed, objects removed, blocked items.

    ``blocked`` lists pieces that no longer fit, painted rows left on a bay that is gone and
    required units without a placement; ``first_blocked`` names the first with its repair.
    """
    old, new = source.heights(), candidate.heights()
    kept = set(candidate.equipment)
    removed = [f"{study_equipment.piece_label(r[2])} at bay {r[0]+1},{r[1]+1}"
               for r in source.equipment if r not in kept]
    stale = lambda s, h: [(r[0], r[1], r[2]) for r in (*s.features, *s.zones, *s.lights) if (r[0], r[1]) not in h]
    removed += [f"{kind} at bay {x+1},{y+1}" for x, y, kind in stale(source, new) if (x, y) in old]
    blocked = [f"{study_equipment.piece_label(r['piece_id'])} at bay {r['x']+1},{r['y']+1}: {r['reason']}"
               for r in study_equipment.review(candidate)]
    blocked += [f"{kind} at bay {x+1},{y+1} has no floor. Add a floor or clear it." for x, y, kind in stale(candidate, new)]
    blocked += [f"{name} has no valid bay. Free open ground or a flat roof for it."
                for name in study_equipment.summary(candidate)["missing"]]
    return dict(added=len(set(new) - set(old)), removed_bays=len(set(old) - set(new)),
                changed=sum(1 for p in set(old) & set(new) if old[p] != new[p]),
                removed=removed, blocked=blocked, first_blocked=blocked[0] if blocked else None)


def diff_text(diff) -> str:
    text = (f"{diff['added']} bays added · {diff['removed_bays']} removed · {diff['changed']} change height\n"
            f"{len(diff['removed'])} objects removed · {len(diff['blocked'])} blocked")
    if diff["removed"]:
        text += "\nRemoves: " + "; ".join(diff["removed"][:6])
    if diff["first_blocked"]:
        text += f"\nFirst blocked: {diff['first_blocked']}"
    return text


def describe(study) -> str:
    heights = study.heights()
    missing = study_equipment.summary(study)["missing"]
    return (f"{study.shape} · {max(heights.values())} storeys · {study.surface.material} · {study.facade}"
            + (f" · {len(study.equipment)} process units" if study.equipment else "")
            + (f"\nRequired units without a valid placement: {', '.join(missing)}" if missing else ""))
