"""Scenario-only mass balance for Studio. The economy owner controls live recipes."""
from functools import lru_cache
from .paths import repo_root
from .process_kits import parse_ron
from .study_instances import instances
from . import study_equipment as se


@lru_cache(maxsize=2)
def _load(path, stamp):
    data = parse_ron(path.read_text(encoding="utf-8"))
    if data["version"] != 2:
        raise ValueError("Unsupported refinery scenario version; expected 2")
    for row in data["grades"]:
        if row["sour"] != (row["sulfur_mg_per_kg"] >= SOUR_THRESHOLD_MG_PER_KG):
            raise ValueError(f"{row['grade']}: sour flag disagrees with sulfur")
        derived = round(999.0 * 141.5 / (row["api_gravity"] + 131.5))
        if abs(row["density_kg_m3"] - derived) > 2:
            raise ValueError(f"{row['grade']}: density disagrees with API gravity")
    return data


SOUR_THRESHOLD_MG_PER_KG = 5000


def volume_m3(kg, density_kg_m3):
    return kg / density_kg_m3


def sulfur_kg(kg, sulfur_mg_per_kg):
    return kg * sulfur_mg_per_kg // 1_000_000


def cascade(feed_row, upgrades, stages, kg):
    """Pure integer cut cascade: feed grade first, then live stages in declared order.

    Applies the sour gate (hydrotreating + sulfur_recovery); returns
    products, processed and the sour-gate missing stages.
    """
    missing = []
    if feed_row["sour"]:
        missing = [k for k in ("hydrotreating", "sulfur_recovery") if k not in stages]
    processed = 0 if missing else kg
    remaining = processed
    products = dict.fromkeys(("Gasoline", "Diesel", "JetFuel"), 0)
    for row in [feed_row, *upgrades]:
        if "stage" in row and row["stage"] not in stages:
            continue
        cuts = row["cuts"]
        if len(cuts) != 3 or min(cuts) < 0 or sum(cuts) > 1000:
            raise ValueError("Invalid product fractions")
        pool = remaining
        for product, fraction in zip(products, cuts):
            amount = pool * fraction // 1000
            if amount > remaining:
                raise ValueError("invalid product balance")
            products[product] += amount
            remaining -= amount
    products["Residue"] = remaining
    return dict(products=products, processed=processed, missing=missing)


def forecast(study, grade, kg, offline_id=None):
    if type(kg) is not int or not 0 <= kg <= 2**64 - 1:
        raise ValueError("Choose a nonnegative whole mass in kg.")
    path = repo_root() / "assets/configs/refinery_scenarios.ron"
    data = _load(path, path.stat().st_mtime_ns)
    feed = next((row for row in data["grades"] if row["grade"] == grade), None)
    if feed is None:
        raise ValueError("Unknown crude grade")
    recipe = se.recipe_for("industrial_fuel_refinery")
    if not recipe:
        raise ValueError("Refinery recipe is missing")
    bad = {(r["x"], r["y"], r["piece_id"]) for r in se.review(study)}
    installed = instances(study)
    units = [(iid, f"{se.piece_label(pid)} · {x+1},{y+1}") for iid, (x, y, pid, _) in installed]
    if offline_id is not None and not any(iid == offline_id for iid, _ in units):
        raise ValueError("Select a unit in this design.")
    live = [row[2] for iid, row in installed if iid != offline_id and row[:3] not in bad]
    stages = {unit["name"] for unit in recipe["required"] + recipe["optional"]
              if any(pid in unit["pieces"] for pid in live)}
    missing = [unit["name"] for unit in recipe["required"] if unit["name"] not in stages]
    sour_missing = [k for k in ("hydrotreating", "sulfur_recovery") if feed["sour"] and k not in stages]
    missing.extend(sour_missing)
    reasons = ["Missing or offline · " + k.replace("_", " ") for k in missing]
    # Recipe-required gaps zero the batch; the cascade applies the sour gate itself.
    result = cascade(feed, data["upgrades"], stages, 0 if missing else kg)
    processed, products = result["processed"], result["products"]
    if bad:
        reasons.append("Invalid placements excluded")
    return dict(products=products, processed=processed, missing=missing)


def forecast(study, grade, kg, offline_id=None):
    if type(kg) is not int or not 0 <= kg <= 2**64 - 1:
        raise ValueError("Choose a nonnegative whole mass in kg.")
    path = repo_root() / "assets/configs/refinery_scenarios.ron"
    data = _load(path, path.stat().st_mtime_ns)
    feed = next((row for row in data["grades"] if row["grade"] == grade), None)
    if feed is None:
        raise ValueError("Unknown crude grade")
    recipe = se.recipe_for("industrial_fuel_refinery")
    if not recipe:
        raise ValueError("Refinery recipe is missing")
    bad = {(r["x"], r["y"], r["piece_id"]) for r in se.review(study)}
    installed = instances(study)
    units = [(iid, f"{se.piece_label(pid)} · {x+1},{y+1}") for iid, (x, y, pid, _) in installed]
    if offline_id is not None and not any(iid == offline_id for iid, _ in units):
        raise ValueError("Select a unit in this design.")
    live = [row[2] for iid, row in installed if iid != offline_id and row[:3] not in bad]
    stages = {unit["name"] for unit in recipe["required"] + recipe["optional"]
              if any(pid in unit["pieces"] for pid in live)}
    missing = [unit["name"] for unit in recipe["required"] if unit["name"] not in stages]
    if feed["sour"]:
        missing.extend(k for k in ("hydrotreating", "sulfur_recovery") if k not in stages)
    reasons = ["Missing or offline · " + k.replace("_", " ") for k in missing]
    processed = 0 if missing else kg
    if bad:
        reasons.append("Invalid placements excluded")
    remaining = processed
    products = dict.fromkeys(("Gasoline", "Diesel", "JetFuel"), 0)
    for row in [feed, *data["upgrades"]]:
        if "stage" in row and row["stage"] not in stages:
            continue
        cuts = row["cuts"]
        if len(cuts) != 3 or min(cuts) < 0 or sum(cuts) > 1000:
            raise ValueError("Invalid product fractions")
        pool = remaining
        for product, fraction in zip(products, cuts):
            amount = pool * fraction // 1000
            products[product] += amount
            remaining -= amount
    products["Residue"] = remaining
    return dict(products=products, processed=processed, reasons=reasons, units=units,
                unprocessed=kg-processed, stages=sorted(stages),
                api_gravity=feed["api_gravity"], sulfur_mg_per_kg=feed["sulfur_mg_per_kg"],
                density_kg_m3=feed["density_kg_m3"], volume_m3=volume_m3(kg, feed["density_kg_m3"]))
