"""Studio design generator: one seed -> a whole building variant for the design's building type.

The Plan step's *Generate a design* calls :func:`generate_design`. The footprint (width x depth
bays) and the linked catalog row stay; shape, storeys, wings, setback, façade, entrance, surface
material and seeds change. Process plants (a catalog row with a kit recipe) get a built back
block and an open yard laid out with their required kit units. Painted items that still land on a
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
INDUSTRIAL_FAMILIES = {"refinery", "oil_well", "chemical", "power", "cement", "metals", "logistics"}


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
            key=lambda unit: min(math.prod(study_equipment.footprint(layout.pieces[pid], 0))
                                 for pid in unit["pieces"]),
            reverse=True,
        )
    extra = list(recipe["optional"])
    rng.shuffle(extra)
    units += extra[:optional]
    cells = [(x, y) for y in range(study.depth) for x in range(study.width)]
    for unit in units:
        pieces = list(unit["pieces"])
        rng.shuffle(pieces)
        placed = False
        for pid in pieces:
            order = cells[:]
            rng.shuffle(order)
            # Prefer the street half and the plot edges a little: units read better there.
            order.sort(key=lambda c: (-(c[1] >= study.depth // 2), rng.random()))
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


def generate_design(study, seed: int):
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
        # Plant layout: buildings at the back, the street-side yard left open for process units.
        keep = max(2, round(study.depth * rng.uniform(0.3, 0.5)))
        heights = out.heights()
        out = replace(out, edits=tuple((x, y, 0) for (x, y) in heights if y >= keep))
    out = _keep_paint(out, study)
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
        if missing:
            # Give a compact yard one extra row while keeping at least two rows for the shell.
            back_edge = max(y for _, y in layout.heights)
            if back_edge >= 2 and any(y < back_edge for _, y in layout.heights):
                edits = (*out.edits, *((x, y, 0) for x, y in layout.heights if y == back_edge))
                yard = _keep_paint(replace(out, edits=edits), study)
                candidate = _place_units(yard, recipe, rng, optional,
                                         study_equipment.PlacementLayout.from_study(yard), largest_first=True)
                if len(study_equipment.summary(candidate)["missing"]) < missing:
                    best = candidate
        out = best
    return out


def describe(study) -> str:
    heights = study.heights()
    missing = study_equipment.summary(study)["missing"]
    return (f"{study.shape} · {max(heights.values())} storeys · {study.surface.material} · {study.facade}"
            + (f" · {len(study.equipment)} process units" if study.equipment else "")
            + (f"\nRequired units without a valid placement: {', '.join(missing)}" if missing else ""))
