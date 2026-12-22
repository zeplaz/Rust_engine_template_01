"""Game building catalog: read, check and write the rows the engine registers.

A *catalog role* is one JSON file in ``assets/configs/buildings`` (file stem = id). The engine
reads the catalog at start-up (``load_building_definitions_from_dir``) and reads only
the fields in ``ENGINE_FIELDS``; everything else in a row is kept untouched on save.
``derive`` mirrors ``file_to_definition`` / ``infer_archetype`` / ``infer_family`` /
``check_industrial_governance`` in ``src/construction/building_definitions.rs`` so the Studio can
say what the game will make of a row before anyone runs the game.

A Studio design owns its authored Plan and references a role through ``Study.catalog_id``.
"""
from __future__ import annotations

import json
import re
from pathlib import Path

from .paths import repo_root

BUILDINGS_DIR = "assets/configs/buildings"
ID = re.compile(r"[a-z0-9][a-z0-9_]*(\.[a-z0-9_]+)*")
COST_RATE = "construction_cost_per_tile_floor"
DEFAULT_COST_RATE = 100
LEGACY_BUILD_FIELDS = ("building_size_x", "building_size_y", "building_height", "construction_cost")

# Field -> (kind, default) for what BuildingDefinitionFile deserializes. Order = editor order.
ENGINE_FIELDS = {
    "asset_name": ("text", ""),
    "description": ("text", ""),
    "segment": ("text", ""),
    "building_size_x": ("int", 1),
    "building_size_y": ("int", 1),
    "building_height": ("int", 0),
    "construction_cost": ("int", 0),
    COST_RATE: ("int", DEFAULT_COST_RATE),
    "power_consumption": ("float", 0.0),
    "power_generation": ("float", 0.0),
    "role_only": ("bool", False),
    "is_power": ("bool", False),
    "utility_role": ("choice", None),
    "is_productive": ("bool", False),
    "equipment_recipe_id": ("choice", None),
    "supply_chain": ("choice", None),
    "supply_chain_role": ("choice", None),
    "produces_resources": ("list", []),
    "consumes_resources": ("list", []),
    "concrete_type": ("choice", None),
    "required_research_ids": ("list", []),
    # CAT-0: declared menu placement and who sees the role (``library_taxonomy.ron``).
    "library_subcategory": ("choice", None),
    "library_visibility": ("choice", "player"),
}
VISIBILITIES = ("player", "dev", "hidden")
TAXONOMY = "assets/configs/buildings/library_taxonomy.ron"
SUPPLY_CHAINS = "assets/configs/industrial_supply_chains.json"
CONCRETE_TYPES = ("Limecrete", "Portland", "Geopolymer", "Gypsum")

# A new row starts from the fields the engine reads plus the bookkeeping keys every row carries.
TEMPLATE = {
    "asset_name": "New building",
    "asset_type": "Building",
    "segment": "Civilian",
    "description": "",
    "is_building": True,
    # CAT-0 rule 6: a role proposed from the Studio is listed in the editor, not in player menus.
    "library_visibility": "dev",
    "role_only": True,
    "is_power": False,
    "is_productive": False,
    COST_RATE: DEFAULT_COST_RATE,
    "power_generation": 0.0,
    "power_consumption": 0.0,
    "produces_resources": [],
    "consumes_resources": [],
    "version": "1.0.0",
}


def folder() -> Path:
    return repo_root()/BUILDINGS_DIR


def row_ids() -> tuple[str, ...]:
    from .study_plan import catalog_rows
    return catalog_rows(folder())


def read_row(row_id: str) -> dict:
    return json.loads((folder()/f"{row_id}.json").read_text(encoding="utf-8"))


def _rust(path: str) -> str:
    return (repo_root()/path).read_text(encoding="utf-8")


def _match_keys(text: str, fn: str) -> tuple[str, ...]:
    body = text.split(f"fn {fn}(", 1)[1].split("_ => None", 1)[0]
    return tuple(dict.fromkeys(re.findall(r'"([a-z0-9_]+)"', body)))


def role_choices() -> dict[str, tuple[str, ...]]:
    """Values the engine accepts for the role fields (parsed from the Rust match arms)."""
    try:
        supply = _match_keys(_rust("src/construction/supply_chain_role.rs"), "from_json_role")
    except (OSError, IndexError):
        supply = ()
    try:
        utility = _match_keys(_rust("src/construction/utility_infrastructure_role.rs"), "from_json")
    except (OSError, IndexError):
        utility = ()
    # "dam" is matched by infer_archetype directly, not by UtilityInfrastructureRole.
    return dict(equipment_recipe_id=equipment_recipe_ids(), supply_chain=supply_chain_ids(), supply_chain_role=supply, utility_role=tuple(dict.fromkeys(utility + ("dam",))),
                concrete_type=CONCRETE_TYPES, library_subcategory=subcategory_ids(),
                library_visibility=VISIBILITIES)


def equipment_recipe_ids() -> tuple[str, ...]:
    from .study_equipment import library

    kits, _ = library()
    return tuple(sorted({recipe["target"]["Catalog"]
                         for kit in kits.values() for recipe in kit["recipes"]
                         if "Catalog" in recipe["target"]}))


def supply_chain_ids() -> tuple[str, ...]:
    try:
        chains = json.loads((repo_root()/SUPPLY_CHAINS).read_text(encoding="utf-8"))["chains"]
    except (OSError, ValueError, KeyError):
        return ()
    return tuple(chains)


def production_fields(row_id: str, row: dict) -> set[str]:
    """Catalog controls relevant to the role, including existing legacy process declarations."""
    supply = row.get("supply_chain_role")
    if supply not in role_choices()["supply_chain_role"]:
        if row_id in {"concrete_mixer_plant", "concrete_mixer_geopolymer"}:
            supply = "concrete_mixer"
        elif row_id in {"concrete_basic_production_plant", "concrete_production_plant_copy"}:
            supply = "integrated_plant"
    concrete = supply in {"concrete_mixer", "integrated_plant"}
    process = concrete or any(row.get(key) for key in (
        "is_productive", "supply_chain", "supply_chain_role", "produces_resources", "consumes_resources",
        "is_power", "utility_role", "power_generation",
    ))
    fields = {"supply_chain", "supply_chain_role", "produces_resources", "consumes_resources"} if process else set()
    if concrete:
        fields.add("concrete_type")
    return fields


def subcategory_ids() -> tuple[str, ...]:
    """``<category>.<sub>`` ids from the shared taxonomy file, in menu order (same file the engine reads)."""
    try:
        text = (repo_root()/TAXONOMY).read_text(encoding="utf-8")
    except OSError:
        return ()
    return tuple(re.findall(r'id:\s*"([a-z0-9_]+\.[a-z0-9_]+)"', text))


def known_values() -> dict[str, tuple[str, ...]]:
    """Segments and resources already used by catalog rows, for pickers."""
    segments, resources = set(), set()
    for rid in row_ids():
        try:
            row = read_row(rid)
        except (OSError, ValueError):
            continue
        if row.get("segment"):
            segments.add(row["segment"])
        resources.update(row.get("produces_resources") or [])
        resources.update(row.get("consumes_resources") or [])
    return dict(segment=tuple(sorted(segments)), resources=tuple(sorted(resources)))


def _power_units() -> float | None:
    try:
        text = _rust("assets/config/power/power_ratings.ron")
    except OSError:
        return None
    m = re.search(r"consumption_units_per_mw\s*:\s*([0-9.]+)", text)
    return float(m.group(1)) if m else None


def derive(row_id: str, row: dict) -> dict:
    """Simulation classification, staffing, power and warnings for a role."""
    roles = role_choices()
    name = (row.get("asset_name") or row.get("description") or row_id)
    low = name.lower()
    utility = row.get("utility_role")
    produces = row.get("produces_resources") or []
    consumes = row.get("consumes_resources") or []
    sx, sy = max(1, int(row.get("building_size_x") or 1)), max(1, int(row.get("building_size_y") or 1))
    power_use = float(row.get("power_consumption") or 0)
    if ("dam" in low or "embankment" in low or "weir" in low or row.get("dam_kind") is not None
            or utility == "dam"):
        archetype = "Dam"
    elif (utility in roles["utility_role"] and utility != "dam") or row.get("is_power") \
            or float(row.get("power_generation") or 0) > 0:
        archetype = "PowerPlant"
    elif row.get("is_productive") or produces:
        archetype = "Factory"
    elif (("water plant" in low or "waterworks" in low or ("water" in low and not produces))
          and any(c.lower() == "water" for c in consumes) and power_use > 20.0):
        archetype = "WaterPlant"
    elif row.get("role_only"):
        archetype = "CivilHousing" if str(row.get("segment", "")).lower() == "civilian" else "Factory"
    elif sx <= 2 and sy <= 2 and not produces:
        archetype = "CivilHousing"
    else:
        archetype = "Factory"
    family = {"CivilHousing": "Residential", "WaterPlant": "Power", "PowerPlant": "Power",
              "Dam": "Civic"}.get(archetype)
    if family is None:
        family = ("Retail" if str(row.get("segment", "")).lower() == "civilian" and not produces
                  else "Industry")
    warnings = []
    supply = row.get("supply_chain_role")
    if row.get("is_productive") and family == "Industry" and archetype != "PowerPlant" \
            and supply not in roles["supply_chain_role"] and utility not in roles["utility_role"]:
        warnings.append("Productive industry needs a supply-chain role or a utility role "
                        "(the game logs a governance violation).")
    if supply and supply not in roles["supply_chain_role"]:
        warnings.append(f"supply_chain_role '{supply}' is not one the game knows; it is ignored.")
    if utility and utility not in roles["utility_role"]:
        warnings.append(f"utility_role '{utility}' is not one the game knows; it is ignored.")
    if row.get("concrete_type") and row["concrete_type"] not in CONCRETE_TYPES:
        warnings.append(f"concrete_type '{row['concrete_type']}' is not one the game knows; it is ignored.")
    if "dam" in low and utility != "dam" and row.get("dam_kind") is None:
        warnings.append("The name contains 'dam', so the game treats it as a dam.")
    units = _power_units()
    load = round(max(power_use/units, 0.01), 3) if units and power_use > 0 and utility != "dam" else 0.0
    return dict(archetype=archetype, family=family, display_name=name,
                workers=4 if row.get("is_productive") else 0,
                load_mw=load, generation_mw=float(row.get("power_generation") or 0), warnings=warnings)


def check_row(row_id: str, row: dict) -> list[str]:
    """Errors that stop a save (the engine would skip or misread the file)."""
    errors = []
    if not ID.fullmatch(row_id or ""):
        errors.append("Id: lower-case letters, digits and _ only, not starting with _ .")
    for key, (kind, _) in ENGINE_FIELDS.items():
        value = row.get(key)
        if key == COST_RATE and key in row:
            if type(value) is not int or not 1 <= value <= 2**32 - 1:
                errors.append(f"{COST_RATE} must be a whole number from 1 to {2**32 - 1}.")
            continue
        if value is None:
            continue
        if kind == "int" and (type(value) is not int or value < 0):
            errors.append(f"{key} must be a whole number ≥ 0.")
        elif kind == "float" and (not isinstance(value, (int, float)) or isinstance(value, bool) or value < 0):
            errors.append(f"{key} must be a number ≥ 0.")
        elif kind == "bool" and type(value) is not bool:
            errors.append(f"{key} must be true or false.")
        elif kind == "list" and (not isinstance(value, list) or not all(isinstance(v, str) and v for v in value)):
            errors.append(f"{key} must be a list of names.")
        elif kind in ("text", "choice") and not isinstance(value, str):
            errors.append(f"{key} must be text.")
    for key in ("building_size_x", "building_size_y"):
        if isinstance(row.get(key), int) and not 1 <= row[key] <= 64:
            errors.append(f"{key} must be 1–64 tiles.")
    if not str(row.get("asset_name") or "").strip():
        errors.append("Name is required.")
    visibility = row.get("library_visibility") or "player"
    if visibility not in VISIBILITIES:
        errors.append(f"library_visibility must be one of {', '.join(VISIBILITIES)}.")
    sub = row.get("library_subcategory") or ""
    known = subcategory_ids()
    if sub and known and sub not in known:
        errors.append(f"Menu placement {sub} is not in library_taxonomy.ron.")
    if visibility == "player" and not sub:
        errors.append("A player building needs a menu placement (library_subcategory).")
    return errors


def proposal_errors(before: dict, row: dict, *, new: bool) -> list[str]:
    """CAT-0 rule 6: the Studio proposes a role. It cannot put one in player menus by itself."""
    errors = []
    if new and not row.get("library_subcategory"):
        errors.append("Choose a menu placement (library_subcategory) for the new role.")
    was_player = not new and (before.get("library_visibility") or "player") == "player"
    if (row.get("library_visibility") or "player") == "player" and not was_player:
        errors.append("Keep this role on dev. Construction and economy sign its numbers before players see it.")
    return errors


def changed_fields(before: dict, after: dict) -> list[str]:
    return [k for k in dict.fromkeys([*before, *after]) if before.get(k) != after.get(k)]


def write_row(row_id: str, row: dict, *, new: bool) -> Path:
    """Save a row. ``new`` refuses to overwrite; an edit keeps key order and unknown keys."""
    errors = check_row(row_id, row)
    if errors:
        raise ValueError(" ".join(errors))
    path = folder()/f"{row_id}.json"
    if new and path.exists():
        raise ValueError(f"A game building with id {row_id} already exists.")
    if not new and not path.exists():
        raise ValueError(f"{row_id} is not in the catalog.")
    previous = {} if new else read_row(row_id)
    errors = proposal_errors(previous, row, new=new)
    if errors:
        raise ValueError(" ".join(errors))
    optional = {"utility_role", "equipment_recipe_id", "supply_chain", "supply_chain_role", "concrete_type", "library_subcategory",
                "library_visibility"}
    clean = {
        key: value for key, value in row.items()
        if key not in optional or value not in (None, "")
        or (key in previous and previous[key] == value)
    }
    path.write_text(json.dumps(clean, indent=4, ensure_ascii=False) + "\n", encoding="utf-8")
    return path


def new_row(copy_of: str | None = None) -> dict:
    if copy_of:
        row = read_row(copy_of)
        row["asset_name"] = f"{row.get('asset_name') or copy_of} copy"
        row["library_visibility"] = "dev"
        row["role_only"] = True
        row.setdefault(COST_RATE, DEFAULT_COST_RATE)
        if not row.get("equipment_recipe_id") and copy_of in equipment_recipe_ids():
            row["equipment_recipe_id"] = copy_of
        for key in LEGACY_BUILD_FIELDS:
            row.pop(key, None)
        return row
    return dict(TEMPLATE)


def linked_designs(projects) -> dict[str, list[tuple]]:
    """{row_id: [(path, name)]} for Studio designs that link to each game building."""
    from .design_study import read_project
    out: dict[str, list[tuple]] = {}
    for _, path, kind, name in projects:
        if kind != "Building":
            continue
        try:
            rid = read_project(path)[0].catalog_id
        except (OSError, ValueError, KeyError, TypeError):
            continue
        if rid:
            out.setdefault(rid, []).append((path, name))
    return out
