"""Bay-level authoring and export. Coordinates are local, not simulation tile IDs."""
from dataclasses import asdict, replace
import json

from PIL import Image

import re

from .study_geometry import bays, entrance_sides, resolved_features, emission_scale, FEATURE_TYPES, SIDES
from .design_study import ZONES, YARD_FILLS, Study
from .study_preview import AIMED, LIGHT_KINDS, LIGHT_TYPES, default_light
from .paths import repo_root
from . import study_equipment


DOOR_MODULES = {
    "Service":"door_concrete_service_1u", "Warehouse":"door_warehouse",
    "Shop":"door_double_shop", "Brick entry":"door_brick_residential_1u",
    "Garage":"door_garage", "Factory":"door_factory", "Residential":"door_residential",
    "Industrial gate":"door_gate_industrial",
}
PROP_MODULES = {"Vent":"prop_vent","Smokestack":"stack_chimney_1u","Tank":"prop_tank",
                "AC":"prop_ac","Transformer":"prop_transformer"}


def _rows(mapping):
    return tuple((x,y,value) for (x,y),value in sorted(mapping.items()))


def paint_bay(study, x, y, brush, remove=False, turn=0, finish=None):
    if not (0 <= x < study.width and 0 <= y < study.depth):
        return study
    if brush.startswith(study_equipment.BRUSH_PREFIX):
        # Left click puts the piece's corner here; right click removes the piece under the cursor.
        return study_equipment.place(study, x, y, brush[len(study_equipment.BRUSH_PREFIX):], turn, remove, finish)
    if brush == "Clear":
        return clear_bay(study, x, y, remove)
    heights = study.heights()
    point = x,y
    height = heights.get(point,0)
    edits = {(i,j):h for i,j,h in study.edits}
    features = {(i,j):k for i,j,k in study.features}
    zones = {(i,j):k for i,j,k in study.zones}
    yard = {(i,j):k for i,j,k in study.yard}
    if brush in YARD_FILLS:
        if height:
            raise ValueError("Courtyard fills go on open bays. Remove the floors first or pick another brush.")
        if remove:
            yard.pop(point,None)
        else:
            yard[point] = brush
        return replace(study,yard=_rows(yard))
    if brush in LIGHT_KINDS:
        if not height:
            raise ValueError("Add a bay with the Height brush first.")
        lights = [row for row in study.lights if (row[0],row[1],row[2]) != (x,y,brush)]
        if not remove:
            lights.append(default_light(x,y,brush))
        return replace(study,lights=tuple(lights))
    if brush == "Height":
        value = min(12,max(0,height + (-1 if remove else 1)))
        if value == height:
            return study
        if not value:
            if len(heights)==1:
                raise ValueError("Keep one bay or start a new outline with Edit shape.")
            zones.pop(point,None)
            features.pop(point,None)
            study = replace(study,lights=tuple(r for r in study.lights if (r[0],r[1]) != point))
            if study.primary_door == point:
                study = replace(study, primary_door=None)
        edits[point] = value
        if not height:
            # A new bay covers the ground; its courtyard override no longer applies.
            study = replace(study,yard=_rows({p:k for p,k in yard.items() if p != point}))
    elif not height:
        raise ValueError("Add a bay with the Height brush first.")
    elif brush in ZONES:
        if remove:
            zones.pop(point,None)
        else:
            zones[point] = brush
    elif brush in FEATURE_TYPES:
        if remove:
            features.pop(point,None)
            if brush=="Door" and study.primary_door == point:
                study = replace(study, primary_door=None)
        else:
            if brush=="Door" and all((x+dx,y+dy) in heights for dx,dy in SIDES):
                raise ValueError("Doors need an exposed edge. Pick a perimeter or courtyard bay.")
            features[point] = brush
    else:
        raise ValueError("Choose a brush.")
    return replace(study,edits=_rows(edits),features=_rows(features),zones=_rows(zones))


def clear_bay(study, x, y, remove=False):
    """Clear brush: erase everything painted on a bay except its floors.

    Left click removes the bay's feature, use tag, lights, courtyard fill and any equipment piece
    over it; a built bay also keeps a Clear mark so generated roof equipment skips it. Right click
    lifts the Clear mark only.
    """
    point = (x, y)
    features = {(i, j): k for i, j, k in study.features}
    if remove:
        if features.get(point) != "Clear":
            return study
        features.pop(point)
        return replace(study, features=_rows(features))
    built = point in study.heights()
    features.pop(point, None)
    if built:
        features[point] = "Clear"
    zones = {(i, j): k for i, j, k in study.zones if (i, j) != point}
    yard = {(i, j): k for i, j, k in study.yard if (i, j) != point}
    lights = tuple(r for r in study.lights if (r[0], r[1]) != point)
    study = replace(study, features=_rows(features), zones=_rows(zones), yard=_rows(yard), lights=lights,
                    primary_door=None if study.primary_door == point else study.primary_door)
    if study_equipment.piece_at(study, x, y) is not None:
        study = study_equipment.place(study, x, y, "", remove=True)
    return study


def inactive_edits(study):
    heights = study.heights()
    entries = entrance_sides(heights,asdict(study))
    return [(x,y,tag) for x,y,tag in (*study.features,*study.zones,*((r[0],r[1],r[2]) for r in study.lights))
            if (x,y) not in heights or (tag=="Door" and (x,y) not in entries)]


def entrance_review(study):
    """Check contiguous exposed ground bays against the real production door span."""
    heights = study.heights()
    entries = entrance_sides(heights,asdict(study))
    module = DOOR_MODULES[study.door]
    review = dict(module=module, count=len(entries), span=None, blocked=[], available=False)
    try:
        path = repo_root()/"assets/configs/buildings/_module_index.json"
        catalog = json.loads(path.read_text(encoding="utf-8"))["entries"]
        row = next(r for r in catalog if r["module_id"] == module)
        span = int(row["grid_units"][0])
        review.update(span=span, job=row["job_id"], available=(repo_root()/row["glb"]).is_file())
    except (OSError, ValueError, TypeError, IndexError, KeyError, StopIteration):
        return review
    for (x,y),face in sorted(entries.items()):
        dx,dy = SIDES[face]
        length = 1
        for sign in (-1,1):
            for i in range(1,span):
                p = (x+sign*i*dy,y-sign*i*dx)
                if p not in heights or p in entries or (p[0]+dx,p[1]+dy) in heights:
                    break
                length += 1
        if length < span:
            review["blocked"].append([x,y])
    street = [(x, y) for (x, y), face in sorted(entries.items()) if face == 1]
    primary = study.primary_door if study.primary_door in street else None
    review["primary"] = list(primary) if primary else None
    review["street"] = [list(p) for p in street]
    return review


# Painted markers that look like electrical load in the studio. The game ignores them.
LOAD_MARKERS = ("Transformer", "Utility room", "Workshop")


def _ron_number(text, key):
    match = re.search(rf"\b{key}\s*:\s*([0-9.]+)", text)
    return float(match.group(1)) if match else None


GRID_ROLE_SOURCE = "src/construction/utility_infrastructure_role.rs"


def grid_roles():
    """Roles and catalog ids the engine treats as grid equipment, not load (read from Rust)."""
    text = (repo_root()/GRID_ROLE_SOURCE).read_text(encoding="utf-8")
    found = []
    for name in ("from_json", "from_catalog_id"):
        body = text.split(f"fn {name}(",1)[1].split("_ => None",1)[0]
        found.append(set(re.findall(r'"([a-z0-9_]+)"', body)))
    return found[0], found[1]


def catalog_rows():
    """Building catalog rows the engine registers (file stems, skipping _index files)."""
    folder = repo_root()/"assets/configs/buildings"
    return tuple(sorted(p.stem for p in folder.glob("*.json") if not p.name.startswith("_")))


def power_note(review):
    """One plain sentence for the studio panel: what the game's grid sees for this building."""
    if review["load_mw"] is None:
        head = ("Not linked. Pick the game building this design stands for to see the power "
                "it draws in game. The link changes nothing in the game.")
    elif not review["load_mw"]:
        head = f"Draws no power from the grid in game ({review['catalog_id']})."
    else:
        share = review["transformer_share"]
        head = (f"Draws {review['load_mw']} MW from the grid in game"
                + (f", {round(share*100)}% of one transformer yard." if share else "."))
    if review.get("generation_mw"):
        head += f" Generates {review['generation_mw']:g} MW."
    return " ".join([head, *review["warnings"]])


def power_review(study):
    """Report the game's electrical load for the catalog row (power_ratings.ron + catalog JSON).

    The engine loads a building as catalog power_consumption / consumption_units_per_mw.
    Painted transformers and utility tags are visual only.
    """
    markers = sorted({k for _,_,k in (*study.features,*study.zones) if k in LOAD_MARKERS})
    review = dict(catalog_id=study.catalog_id or None, load_mw=None, transformer_share=None,
                  markers=markers, warnings=[])
    if not study.catalog_id:
        if markers:
            review["warnings"].append(
                f"Painted markers ({', '.join(markers)}) are visual only. Choose a catalog row to see the game load.")
        return review
    try:
        ratings = (repo_root()/"assets/config/power/power_ratings.ron").read_text(encoding="utf-8")
        row = json.loads((repo_root()/"assets/configs/buildings"/f"{study.catalog_id}.json")
                         .read_text(encoding="utf-8"))
        units = _ron_number(ratings, "consumption_units_per_mw")
        yard = _ron_number(ratings, "transformer")
        consumption = float(row.get("power_consumption") or 0.0)
        review["generation_mw"] = float(row.get("power_generation") or 0.0)
    except (OSError, ValueError, TypeError, AttributeError):
        review["warnings"].append(f"Catalog row {study.catalog_id} was not found or could not be read.")
        return review
    if not units:
        review["warnings"].append("power_ratings.ron has no consumption_units_per_mw.")
        return review
    try:
        roles, ids = grid_roles()
    except (OSError, IndexError):
        roles, ids = set(), set()
        review["warnings"].append("Could not read the engine's grid roles. Load may be overstated.")
    role = row.get("utility_role")
    if role in roles or study.catalog_id in ids:
        review["warnings"].append(f"{study.catalog_id} is grid equipment ({role or 'catalog id'}), not a load.")
        review["load_mw"] = 0.0
        return review
    if consumption <= 0 or role == "dam":
        load = 0.0
    else:
        load = max(consumption/units, 0.01)
    review["load_mw"] = round(load, 3)
    if yard and load:
        review["transformer_share"] = round(load/yard, 3)
    if not load and markers:
        review["warnings"].append(
            f"The game draws no load for {study.catalog_id}. Painted markers ({', '.join(markers)}) do not add demand.")
    elif markers:
        review["warnings"].append(
            f"Painted markers ({', '.join(markers)}) do not change demand. The game load is {review['load_mw']} MW.")
    return review


def yard_held_bays(study, inactive=None):
    """Open in-grid bays whose courtyard fill stays Ground because a leftover item still sits there.

    The export keeps yard cells off inactive bays (see export_yard), so a painted feature, tag or
    light left behind by a shape change holds the bay at Ground. Sorted by (y, x).
    """
    heights = study.heights()
    inactive = inactive_edits(study) if inactive is None else inactive
    override = {(x,y):fill for x,y,fill in study.yard}
    held = {(x,y) for x,y,_ in inactive
            if 0 <= x < study.width and 0 <= y < study.depth and (x,y) not in heights
            and override.get((x,y),study.courtyard) != "Ground"}
    return sorted(held, key=lambda p: (p[1],p[0]))


def clear_yard_leftovers(study):
    """Remove leftover features, tags and lights from the bays listed by yard_held_bays."""
    held = set(yard_held_bays(study))
    if not held:
        return study
    keep = lambda rows: tuple(r for r in rows if (r[0],r[1]) not in held)
    return replace(study,features=keep(study.features),zones=keep(study.zones),lights=keep(study.lights))


def export_yard(study, inactive=None):
    """Optional `yard` key: fill per open in-grid bay, or None when every open bay is Ground.

    Lists every bay inside the grid that is neither built nor inactive, sorted by (y, x).
    Overrides on built bays are dropped. The engine draws these as a look only.
    """
    heights = study.heights()
    inactive = inactive_edits(study) if inactive is None else inactive
    skip = set(heights) | {(row[0],row[1]) for row in inactive}
    override = {(x,y):fill for x,y,fill in study.yard}
    cells = [[x,y,override.get((x,y),study.courtyard).lower()]
             for y in range(study.depth) for x in range(study.width) if (x,y) not in skip]
    if all(fill == "ground" for _,_,fill in cells):
        return None
    return dict(seed=study.detail_seed, cells=cells)


def export_plan(study, out):
    """Write normalized emission weights indexed by local bay, face and floor."""
    rules = asdict(study)
    heights = study.heights()
    features = resolved_features(heights,rules)
    entrances = entrance_sides(heights,rules)
    zones = {(x,y):name for x,y,name in study.zones}
    points = sorted(heights)
    cells = []
    for index,(x,y) in enumerate(points):
        prop = features.get((x,y))
        side = entrances.get((x,y))
        cells.append(dict(x=x,y=y,floors=heights[x,y],column=index,
                          local_tile=[x//4,y//4],bay_in_tile=[x%4,y%4],
                          zone=zones.get((x,y)),feature=prop,prop_hint=PROP_MODULES.get(prop),
                          entrance_face=side,door_hint=DOOR_MODULES[study.door] if side is not None else None,
                          **({"primary": True} if study.primary_door == (x, y) and side == 1 else {})))
    # Red = windows, green = exterior lamps, blue = entrance glazing.
    # The top row beyond all floors carries the roof lamp channel.
    rows = max(heights.values())*4
    mask = Image.new("RGB",(len(points),rows+1))
    column = {p:i for i,p in enumerate(points)}
    for x,y,z,side,door,lit in bays(heights,dict(rules,sky="Night",power="Powered")):
        if lit:
            mask.putpixel((column[x,y],4*z+side),(0,0,255) if door else (255,0,0))
    roof_lamps = {p for p,f in features.items() if f=="Lamp"}
    roof_lamps |= {(r[0],r[1]) for r in study.lights if r[2]=="Roof lamp" and (r[0],r[1]) in heights}
    for point in roof_lamps:
        mask.putpixel((column[point],rows),(0,255,0))
    maps = {}
    for state,power in (("powered","Powered"),("brownout","Brownout"),("off","Off")):
        value = round(255*emission_scale(dict(sky="Night",power=power)))
        name = f"emission_{state}.png"
        mask.point(lambda n: round(n*value/255)).save(out/name)
        maps[state] = name
    equipment_review = study_equipment.review(study)
    equipment = study_equipment.export_rows(study, PROP_MODULES, problems=equipment_review)
    layout = dict(schema="artist_bays_v1", bay_m=4, storey_m=3, tile_m=16,
                  origin="local upper left, +x right, +y toward street, before site rotation",
                  width=study.width,
                  depth=study.depth, cells=cells, inactive=inactive_edits(study),
                  entrance_review=entrance_review(study),
                  power_review=power_review(study),
                  lights=export_lights(study),
                  outlets=export_outlets(study) + study_equipment.export_outlets(study, problems=equipment_review),
                  equipment=equipment,
                  equipment_review=equipment_review,
                  kit_summary=study_equipment.summary(study, rows=equipment),
                  usage_tags=tag_review(study),
                  emission=dict(maps=maps, channels=["windows","roof lamps","entrances"],
                                row="4 * floor + face", faces=["east","south","west","north"],
                                lamp_row=rows, column="cells[].column", color_space="linear"))
    yard = export_yard(study, layout["inactive"])
    if yard is not None:
        layout["yard"] = yard
    (out/"building_bays.json").write_text(json.dumps(layout,indent=2),encoding="utf-8")
    return dict(layout="building_bays.json",emission=maps)


BAYS_PER_TILE = 4  # One 16 m game tile holds four 4 m studio bays.


def catalog_building(row):
    """Start a studio design from a game catalog row (assets/configs/buildings/<row>.json).

    The footprint comes from building_size_x/y in 16 m tiles, storeys from building_height,
    and the design keeps the row as catalog_id so Game checks read its real load.
    Returns (name, study, notes); notes say what was clamped to the studio's limits.
    """
    if row not in catalog_rows():
        raise ValueError(f"{row} is not a building in the game catalog")
    data = json.loads((repo_root()/"assets/configs/buildings"/f"{row}.json").read_text(encoding="utf-8"))
    tiles_x, tiles_y = data.get("building_size_x"), data.get("building_size_y")
    if not tiles_x or not tiles_y:
        raise ValueError(f"{row} has no building size")
    notes = []
    width, depth = tiles_x*BAYS_PER_TILE, tiles_y*BAYS_PER_TILE
    if width > 24 or depth > 24:
        notes.append(f"Game footprint {tiles_x} × {tiles_y} tiles ({width*4} × {depth*4} m) is larger "
                     "than the studio's 24 bays. Imported at the limit.")
    floors = int(data.get("building_height") or 1)
    if not 1 <= floors <= 12:
        notes.append(f"building_height {floors} is outside 1–12 storeys. Imported as {min(12,max(1,floors))}.")
    study = Study(shape="Block", width=min(24,max(2,width)), depth=min(24,max(2,depth)),
                  floors=min(12,max(1,floors)), setback=0, catalog_id=row)
    name = str(data.get("asset_name") or row).strip()[:80] or row
    return name, study, notes


def catalog_choices():
    """(row, label) for every game building, labelled for a picker."""
    out = []
    for row in catalog_rows():
        try:
            data = json.loads((repo_root()/"assets/configs/buildings"/f"{row}.json").read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        x, y = data.get("building_size_x"), data.get("building_size_y")
        if not x or not y:
            continue
        out.append((row, f"{data.get('asset_name') or row}  ·  {x} × {y} tiles  ·  {row}"))
    return tuple(out)


def export_lights(study):
    """Authored lights in local metres (bay centre, roof or face height) with their behaviour."""
    heights = study.heights()
    out = []
    for x,y,kind,colour,behaviour,chz,irregular,when,aim,swivel,arc,rpm in study.lights:
        if (x,y) not in heights:
            continue
        roof = kind in ("Roof lamp","Beacon","Floodlight","Lighthouse")
        row = dict(x=x,y=y,kind=kind,local_m=[4*x+2,4*y+2],
                   height_m=round(3*heights[x,y]+(1.4 if kind=="Lighthouse" else 0.55),2) if roof else 2.2,
                   colour=colour,behaviour=behaviour,pulse_hz=chz/100,irregularity=irregular/100,
                   active_when=when,engine=LIGHT_TYPES[kind]["engine"])
        if kind in AIMED:
            # Heading in degrees clockwise from the street side (+y), seen from above.
            row.update(aim_deg=aim,swivel=swivel,sweep_arc_deg=arc if swivel=="Sweep" else None,
                       turn_rpm=rpm if swivel!="Fixed" else None)
        out.append(row)
    return out


OUTLET_KINDS = {
    "Smokestack": ("stack_smoke", [0.34, 0.35, 0.37, 1.0], 8.0),
    "Vent": ("pipe_steam", [0.86, 0.9, 0.94, 1.0], 6.0),
    "Tank": ("pipe_steam", [0.86, 0.9, 0.94, 1.0], 4.0),
    "Transformer": ("vent_heat", [0.82, 0.68, 0.42, 1.0], 3.0),
    "AC": ("vent_heat", [0.82, 0.68, 0.42, 1.0], 3.0),
}


def export_outlets(study):
    """Export supported Studio props as package-only, local-metre emitter anchors.

    The package model pivot is the ground plane: X/Z are bay-centre metres and Y is
    up.  IDs are derived from sorted authored coordinates, so re-exporting a study
    does not renumber an outlet when unrelated props are added.
    """
    heights = study.heights()
    rows = sorted((x, y, kind) for x, y, kind in study.features
                  if kind in OUTLET_KINDS and (x, y) in heights)
    outlets = []
    for x, y, feature in rows:
        kind, colour, rate = OUTLET_KINDS[feature]
        outlets.append(dict(outlet_id=f"{kind}_{x:02d}_{y:02d}", kind=kind,
                            local_m=[4 * x + 2, 3 * heights[x, y], 4 * y + 2],
                            particles_per_s=rate, color_srgba=colour))
    return outlets


def outlet_note(study, load):
    """Lighting-step text: exported anchors and the operating plume at the chosen load."""
    outlets = export_outlets(study)
    if not outlets:
        return ("No painted stack, vent, tank, transformer or AC. Export writes an empty "
                "outlet list, so the game will not invent a roof plume.")
    kinds = ", ".join(sorted({row["kind"].replace("_", " ") for row in outlets}))
    if load <= 0:
        return (f"{len(outlets)} emitter anchor{'s' if len(outlets) != 1 else ''} ({kinds}). "
                "Chosen load is 0, so the Lighting preview keeps the outlets quiet.")
    return (f"{len(outlets)} emitter anchor{'s' if len(outlets) != 1 else ''} ({kinds}). "
            f"Operating plume follows the chosen load at {round(load * 100)}%.")


# What each use tag would drive in the game and where that lives. None of these are read yet:
# the engine has no adapter for studio packages (APS-PROMO-MASK) and tag effects are APS-TAG-SIM.
TAG_TARGETS = {
    "Utility room": ("electrical demand",
                     "catalog power_consumption → PowerFlowBook demand (entities/production/power)"),
    "Workshop": ("jobs",
                 "catalog workers_required → FacilityInputs.workforce (economy/facility_inputs.rs)"),
    "Storage": ("buffer capacity",
                "OUTPUT_BUFFER_CAP / INPUT_BUFFER_TARGET, one value for every site (economy/resource_flow.rs)"),
    "Reinforced": ("blast resistance",
                   "DestructibleDamage / SiteColumnIntegrity per 16 m column (construction)"),
}


def tag_review(study):
    """Floor area per use tag and the game field it would drive. Studio only until APS-TAG-SIM."""
    heights = study.heights()
    total = sum(heights.values())*16
    out = {}
    for x,y,tag in study.zones:
        if (x,y) not in heights:
            continue
        row = out.setdefault(tag, dict(bays=0, floor_area_m2=0))
        row["bays"] += 1
        row["floor_area_m2"] += heights[x,y]*16
    for tag,row in out.items():
        effect, target = TAG_TARGETS[tag]
        row.update(share=round(row["floor_area_m2"]/total,3) if total else 0.0,
                   would_drive=effect, game_target=target, read_by_game=False)
    return out


def tag_note(study):
    """Panel text: what the painted tags amount to, and that the game does not read them yet."""
    review = tag_review(study)
    if not review:
        return ("Use tags mark what each bay is for. The game does not read them yet "
                "(board card APS-TAG-SIM), so they create no demand, jobs or storage.")
    parts = [f"{tag} {row['floor_area_m2']} m² ({round(row['share']*100)}%) → would drive {row['would_drive']}"
             for tag,row in sorted(review.items())]
    return ("; ".join(parts) + ". Studio only: the game does not read tags yet (APS-TAG-SIM). "
            "The export records them for the future adapter.")
