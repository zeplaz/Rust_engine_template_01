"""Read-only comparison between an authored building and a candidate catalogue role."""
from collections import Counter
from dataclasses import replace
import json

from . import game_test, study_equipment as equipment
from .design_study import yard_fills
from .study_plan import catalog_rows, entrance_review, power_note, power_review, tag_review, repo_root
from .studio_promote import catalog_tag_shares


def construction_cost(study, row=None, equipment=(0, 0)):
    """Candidate construction charge from authored floor volume at the catalog rate.

    ``equipment`` is the installed units' (cost, labour); cost adds to the charge (labour is
    reported by ``construction_quantities``).
    """
    from math import ceil
    rate = (row or {}).get("construction_cost_per_tile_floor", 100)
    return ceil(sum(study.heights().values()) * rate / 16) + int(equipment[0])


def operating_profile(productive, shares):
    """Definition-level projections checked against the Rust tag fixture."""
    return dict(load_factor=1 + shares.get("utility", 0),
                workers=4 + int(8 * shares.get("workshop", 0) + .5) if productive else 0,
                buffer=200 * (1 + 2 * shares.get("storage", 0)))


def process_note(study):
    if not study.catalog_id or study.catalog_id not in catalog_rows():
        return "Choose a role to compare process inputs and outputs."
    path = repo_root() / "assets/configs/buildings" / (study.catalog_id + ".json")
    try:
        row = json.loads(path.read_text(encoding="utf8"))
    except (OSError, ValueError):
        return "Process definition unavailable."
    shares = catalog_tag_shares({"usage_tags": tag_review(study)})
    profile = operating_profile(row.get("is_productive"), shares)
    inputs = ", ".join(row.get("consumes_resources") or []) or "none"
    outputs = ", ".join(row.get("produces_resources") or []) or "none"
    lines = [f"Inputs · {inputs}", f"Outputs · {outputs}", "Projected after tag promotion",
             f"Utility · {profile['load_factor']:.3g}× base load"]
    if row.get("is_productive"):
        lines.append(f"Workshop · {profile['workers']} workers")
    if row.get("produces_resources"):
        lines.append(f"Storage · {profile['buffer']:g} units per output")
    return "\n".join(lines)


def with_role(study, catalog_id):
    """A link is metadata. Only the separate import action builds a new floor plan."""
    if catalog_id and catalog_id != study.catalog_id and catalog_id not in catalog_rows():
        raise ValueError(f"Unknown role {catalog_id}. Refresh the catalogue.")
    return replace(study, catalog_id=catalog_id)


def role_review(study, catalog_id):
    candidate = with_role(study, catalog_id)
    heights = candidate.heights()
    access = entrance_review(candidate)
    rejected = equipment.review(candidate)
    rows = equipment.export_rows(candidate, {feature: pid for pid, feature in equipment.STARTER_PIECES.items()},
                                 problems=rejected)
    _, pieces = equipment.library()
    ports = Counter(port["kind"] for row in rows for port in pieces.get(row["piece_id"], {}).get("ports", []))
    issues = [((r["x"], r["y"]), r["reason"]) for r in rejected]
    issues.extend((tuple(cell), "Door span blocked") for cell in access["blocked"])
    return dict(
        candidate=candidate,
        construction_cost=construction_cost(candidate, json.loads((repo_root()/"assets/configs/buildings"/f"{catalog_id}.json").read_text(encoding="utf8")) if catalog_id else None),
        process=process_note(candidate),
        link=game_test.role_compatibility(candidate),
        envelope=game_test.footprint_tiles(candidate),
        occupied_tiles=len(game_test.massing_columns(candidate)),
        built_m2=len(heights) * 16,
        floor_m2=sum(heights.values()) * 16,
        max_height_m=max(heights.values(), default=0) * 3,
        open_m2=(candidate.width * candidate.depth - len(heights)) * 16,
        yard_m2=len(yard_fills(candidate, heights)) * 16,
        access=access,
        ports=ports,
        recipe=equipment.summary(candidate, rows=rows),
        power=power_note(power_review(candidate)),
        issues=issues,
    )
