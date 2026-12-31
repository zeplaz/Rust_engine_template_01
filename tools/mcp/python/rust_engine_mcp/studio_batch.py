"""BLD-HEADLESS: draft, check and publish a list of buildings from one command.

``draft`` lays out each building's equipment from its kit recipe with the Studio's own seeded
generator, writes the same export the Studio writes, runs the Studio's publish checks and the
game's package check, and records one report row per building. Nothing under
``assets/buildings`` is touched. ``promote`` publishes the drafts a report passed, through the
Studio's own ``publish``, and needs a named sign-off.

A plant's lot comes from ``lot_m`` ([width, depth] in metres) in its catalogue row. A row without
one uses the lot of its authored site plan, or failing that the built-in list ``LOTS``; each report
row says which in ``lot_source``. A lot larger than the generator can fill needs a site plan.

A draft folder holds only the files publish reads. Same list, seed and lot sizes give the same
files. A building that fails is skipped whole and reported; the others continue.

    python -m rust_engine_mcp.studio_batch draft --seed 1 --out assets/staging/building_batch/b1 ID [ID ...]
    python -m rust_engine_mcp.studio_batch promote assets/staging/building_batch/b1 --variant b1 --sign-off NAME
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import tempfile
import time
from dataclasses import replace
from pathlib import Path

from PIL import Image, ImageDraw

from . import plant_plans, studio_promote, study_equipment, study_export_extent
from .design_study import Study, write_study
from .paths import repo_root
from .study_variants import generate_design

# Lot sizes tried in order, in bays (4 m), when nothing names a lot. The first one that fits every
# required unit is used.
LOTS = ((8, 8), (12, 8), (12, 12), (16, 12), (16, 16))
# The generator places one of each required unit and draws no unit rows or internal roads, so past
# the largest built-in lot it would only spread a small design over empty ground.
GENERATOR_MAX_BAYS = max(max(lot) for lot in LOTS)
SEED_TRIES = 8
MAP_SIZE = 512
REPORT = "report.json"
SHEET = "review_sheet.png"
HISTORIC_REFINERY = "industrial_fuel_refinery.pk7_twin_hc"
HISTORIC_VARIANT = "pk7_twin_hc_successor"
TANK_FARM_VARIANT = "tank_farm"


def historical_refinery_design():
    """Read the retained historical fixture; preserve its unit roster, not its missing art."""
    root = repo_root() / "assets/buildings/studio" / HISTORIC_REFINERY
    layout_bytes = (root / "building_bays.json").read_bytes()
    profile_bytes = (root / "rev_1/sim_profile.json").read_bytes()
    layout, profile = json.loads(layout_bytes), json.loads(profile_bytes)
    width, depth = layout["width"] + 4, layout["depth"] + 4
    # Preserve relative process-yard arrangement; add room at the edges and a street hall.
    hall = {(x, y) for x in range(width - 6, width - 2) for y in range(depth - 3, depth)}
    study = Study(catalog_id="industrial_fuel_refinery", width=width, depth=depth, shape="Block",
                  floors=1, facade="Workshop", door="Factory", primary_door=(width - 5, depth - 1),
                  edits=tuple((x, y, 0) for y in range(depth) for x in range(width) if (x, y) not in hall),
                  equipment=tuple((r["x"] + 2, r["y"] + 2, r["piece_id"], r["turn"])
                                  for r in layout["equipment"]))
    provenance = dict(package=HISTORIC_REFINERY, revision=1,
                      layout_sha256=hashlib.sha256(layout_bytes).hexdigest(),
                      profile_sha256=hashlib.sha256(profile_bytes).hexdigest(),
                      original_lot=[layout["width"], layout["depth"]], numeric_reference=profile)
    return study, provenance


def tank_farm_refinery_design():
    """The twin hydrocracker refinery with a product tank farm east of the process yard.

    One tank per product: diesel, gasoline, jet fuel and residue (FUEL-SORT). The pens stand a full
    pen width apart, so a fire at one has open ground to cross before it reaches the next.
    """
    base, provenance = historical_refinery_design()
    farm = ((base.width + 1, 2), (base.width + 8, 2), (base.width + 8, 9))
    width = base.width + 13
    hall = {(x, y) for y in range(base.depth) for x in range(base.width)} - {(x, y) for x, y, _ in base.edits}
    study = replace(base, width=width,
                    edits=tuple((x, y, 0) for y in range(base.depth) for x in range(width) if (x, y) not in hall),
                    equipment=base.equipment + tuple((x, y, "product_tank_pen", 0) for x, y in farm)
                    + ((base.width + 1, 9, "loading_rack", 0),))
    return study, provenance


def _role(catalog_id: str) -> dict:
    path = repo_root() / "assets/configs/buildings" / f"{catalog_id}.json"
    if not path.is_file():
        raise ValueError(f"Unknown building catalog row {catalog_id!r}")
    return json.loads(path.read_text(encoding="utf-8"))


def _metres(width: int, depth: int) -> str:
    return f"{width * study_export_extent.BAY_M} m by {depth * study_export_extent.BAY_M} m"


def row_lot(role: dict) -> tuple[int, int] | None:
    """The lot a catalogue row names in ``lot_m``, in bays; None when it names none."""
    lot = role.get("lot_m")
    if lot is None:
        return None
    limits = study_export_extent.game_limits()
    bay, least = limits["bay_m"], limits["min_bays_per_axis"]
    if not (isinstance(lot, list) and len(lot) == 2
            and all(type(side) in (int, float) and side % bay == 0 and side >= least * bay for side in lot)):
        raise ValueError(f"lot_m must be [width, depth] in metres, each a multiple of {bay} and "
                         f"at least {least * bay}; the catalogue row has {lot!r}")
    width, depth = (int(side // bay) for side in lot)
    # The game counts whole tiles, so a part tile at the edge uses all of its bays.
    per_tile = limits["bays_per_tile"]
    bays = (-(-width // per_tile) * per_tile) * (-(-depth // per_tile) * per_tile)
    if bays > limits["max_total_bays"]:
        raise ValueError(f"catalogue lot {_metres(width, depth)} takes {bays} bays; "
                         f"the limit is {limits['max_total_bays']} bays (max_total_bays)")
    return width, depth


def lot_source(catalog_id: str, lot) -> str:
    return ("catalogue row" if lot is not None else
            "site plan" if plant_plans.has_plan(catalog_id) else "built-in list")


def design(catalog_id: str, seed: int, lots=LOTS, lot=None):
    """An authored site plan when the plant has one (SCALE-PLANTS); otherwise the first complete
    generated layout: smallest lot, then lowest seed offset. None when nothing fits.

    ``lot`` is the catalogue row's lot in bays. It replaces ``lots``, and a site plan must match it.
    """
    if plant_plans.has_plan(catalog_id):
        study = plant_plans.study(catalog_id)
        if lot is not None and (study.width, study.depth) != tuple(lot):
            raise ValueError(f"catalogue lot is {_metres(*lot)} but the site plan is drawn for "
                             f"{_metres(study.width, study.depth)}; make the two agree")
        problems = study_equipment.review(study)
        if problems:
            raise ValueError(f"site plan: {problems[0]['piece_id']} at bay {problems[0]['x']},{problems[0]['y']}: "
                             f"{problems[0]['reason']}")
        missing = study_equipment.summary(study)["missing"]
        if missing:
            raise ValueError(f"site plan lacks a required stage: {missing[0]}")
        return study, seed
    if study_equipment.recipe_for(catalog_id, study_equipment.family_for(catalog_id)) is None:
        raise ValueError("no equipment recipe for this building; it needs a kit first")
    if lot is not None:
        if max(lot) > GENERATOR_MAX_BAYS:
            raise ValueError(f"the generator cannot fill the catalogue lot of {_metres(*lot)}: it places one of "
                             f"each unit, with no unit rows or internal roads, on lots up to "
                             f"{_metres(GENERATOR_MAX_BAYS, GENERATOR_MAX_BAYS)}; the plant needs a site plan")
        lots = (lot,)
    for width, depth in lots:
        for offset in range(SEED_TRIES):
            study = generate_design(Study(catalog_id=catalog_id, width=width, depth=depth),
                                    seed + offset)
            if not study_equipment.review(study) and not study_equipment.summary(study)["missing"]:
                return study, seed + offset
    return None


def _game_check(data) -> dict | None:
    """The game's package check on the files a revision would hold (as ``_write_revision`` lays them)."""
    with tempfile.TemporaryDirectory() as tmp:
        rev = Path(tmp) / "rev"
        rev.mkdir()
        for path in data["files"]:
            shutil.copyfile(path, rev / path.name)
        (rev / data["layout_name"]).write_text(json.dumps(data["layout"], indent=2), encoding="utf-8")
        return studio_promote._require_game_check(rev)


def _draft_folder(out: Path, catalog_id: str) -> Path:
    # The ID comes from CLI or a report; never let it redirect staging cleanup or publication.
    if not isinstance(catalog_id, str) or not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_.-]*", catalog_id):
        raise ValueError("Invalid building catalog ID")
    root = out.resolve()
    folder = root / f"study_{catalog_id}"
    if folder.resolve() != folder or folder.is_symlink():
        raise ValueError("Draft folder must be a direct, non-linked child of the batch folder")
    return folder


def _checked_game(data) -> dict:
    check = _game_check(data)
    if check is None:
        raise ValueError("Game package checker unavailable; build studio_package_check before drafting or promoting")
    return check


def _write_draft(study, folder: Path, picture: Path) -> None:
    """Export as the Studio does, but keep only what publish reads; the preview goes to ``picture``."""
    with tempfile.TemporaryDirectory() as tmp:
        export = Path(tmp)
        write_study(study, MAP_SIZE, export, "Building")
        folder.mkdir(parents=True)
        for name in studio_promote.REVISION_FILES:
            if (export / name).is_file():
                shutil.copyfile(export / name, folder / name)
        shutil.copyfile(export / "building.png", picture)


def draft_one(catalog_id: str, seed: int, out: Path, variant: str, pictures: Path, lots=LOTS) -> dict:
    started = time.perf_counter()
    row = dict(building=catalog_id, ok=False, seed=seed)
    folder = None
    try:
        folder = _draft_folder(out, catalog_id)
        role = _role(catalog_id)
        if variant == TANK_FARM_VARIANT and catalog_id == "industrial_fuel_refinery":
            farm, _ = tank_farm_refinery_design()
            problems = study_equipment.review(farm)
            if problems or study_equipment.summary(farm)["missing"]:
                raise ValueError(f"Tank farm refinery does not fit current kit: {problems}")
            found = farm, seed
            row["lot_source"] = "tank farm design"
        elif variant == HISTORIC_VARIANT and catalog_id == "industrial_fuel_refinery":
            historic, provenance = historical_refinery_design()
            problems = study_equipment.review(historic)
            if problems or study_equipment.summary(historic)["missing"]:
                raise ValueError(f"Historical successor does not fit current kit: {problems}")
            found = historic, seed
            row["lot_source"] = "historical design"
            row["historical_reference"] = provenance
        else:
            lot = row_lot(role)
            row["lot_source"] = lot_source(catalog_id, lot)
            found = design(catalog_id, seed, lots, lot)
            if found is None:
                raise ValueError(f"the catalogue lot of {_metres(*lot)} does not fit every required unit"
                                 if lot is not None else
                                 f"no lot size up to {_metres(*lots[-1])} fits every required unit")
        study, used = found
        if folder.exists():
            shutil.rmtree(folder)
        _write_draft(study, folder, pictures / f"{catalog_id}.png")
        data = studio_promote._prepare_export(folder, catalog_id, variant)
        check = _checked_game(data)
        numbers = studio_promote.equipment_numbers(data["layout"], catalog_id)
        utility = float(data["shares"].get("utility", 0.0))
        row.update(
            ok=True, seed_used=used, lot_bays=[study.width, study.depth],
            lot_m=[study.width * 4, study.depth * 4], tiles=list(data["extent"].tiles),
            layout="historical successor" if "historical_reference" in row else
                   "tank farm" if variant == TANK_FARM_VARIANT else
                   "site plan" if plant_plans.has_plan(catalog_id) else "generated",
            pieces=[r["piece_id"] for r in data["layout"].get("equipment", ())],
            studio_check="passed",
            game_check="passed",
            role_power=role.get("power_consumption"),
            # Same rule as `studio_power_consumption`: lit share adds to the untagged role power.
            published_power=round(float(role.get("power_consumption") or 0.0) * (1.0 + utility)
                                  + numbers["equipment_power"], 3),
            equipment_workers=numbers["equipment_workers"],
            installed_capacity_per_tick=numbers["installed_capacity_per_tick"],
            shares=data["shares"], display_name=role.get("asset_name") or catalog_id,
            bytes=sum(p.stat().st_size for p in folder.iterdir() if p.is_file()),
        )
        if "historical_reference" in row:
            profile = row["historical_reference"]["numeric_reference"]
            row["equipment_power"] = numbers["equipment_power"]
            row["reference_delta"] = {
                key: numbers[key] - profile[key] for key in ("equipment_power", "equipment_workers")
            }
    except (OSError, ValueError, KeyError, TypeError) as error:
        row["failure"] = str(error)
        if folder is not None and folder.exists():
            shutil.rmtree(folder)
    row["seconds"] = round(time.perf_counter() - started, 2)
    return row


def review_sheet(out: Path, rows, pictures: Path) -> Path | None:
    """One picture of every passed draft, labelled, for the sign-off."""
    good = [r for r in rows if r["ok"]]
    if not good:
        return None
    cell, label, cols = 384, 44, min(4, len(good))
    lines = -(-len(good) // cols)
    sheet = Image.new("RGB", (cols * cell, lines * (cell + label)), (24, 26, 30))
    pen = ImageDraw.Draw(sheet)
    for index, row in enumerate(good):
        x, y = (index % cols) * cell, (index // cols) * (cell + label)
        picture = Image.open(pictures / f"{row['building']}.png").convert("RGB")
        picture.thumbnail((cell, cell))
        sheet.paste(picture, (x + (cell - picture.width) // 2, y + (cell - picture.height) // 2))
        pen.text((x + 8, y + cell + 4), row["building"], fill=(235, 235, 235))
        pen.text((x + 8, y + cell + 22),
                 f"{row['lot_m'][0]} m x {row['lot_m'][1]} m, {len(row['pieces'])} units, power {row['published_power']}",
                 fill=(170, 175, 185))
    path = out / SHEET
    sheet.save(path)
    return path


def draft(ids, seed: int, out: Path, variant: str, lots=LOTS) -> dict:
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        pictures = Path(tmp)
        rows = [draft_one(catalog_id, seed, out, variant, pictures, lots) for catalog_id in dict.fromkeys(ids)]
        review_sheet(out, rows, pictures)
    report = dict(schema="studio_batch_v1", seed=seed, variant=variant, rows=rows)
    stable = json.loads(json.dumps(report))
    for row in stable["rows"]:
        row.pop("seconds", None)
    (out / REPORT).write_text(json.dumps(stable, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return report


def promote(out: Path, variant: str, sign_off: str) -> list[dict]:
    """Publish every passed draft as ``<building>.<variant>`` through the Studio's own publish."""
    if not sign_off.strip():
        raise ValueError("Promotion needs a named sign-off")
    report = json.loads((out / REPORT).read_text(encoding="utf-8"))
    if any("historical_reference" in row for row in report["rows"]) and variant != HISTORIC_VARIANT:
        raise ValueError("Historical successor must keep its separate variant ID")
    if variant == "pk7_twin_hc" and any(row["building"] == "industrial_fuel_refinery" for row in report["rows"]):
        raise ValueError("The historical refinery fixture is retained; publish a separate variant")
    results = []
    for row in report["rows"]:
        if not row["ok"]:
            continue
        try:
            folder = _draft_folder(out, row["building"])
            if row.get("game_check") != "passed":
                raise ValueError("Draft has no passing game package check; draft it again before promotion")
            # The reviewed bytes may have changed. Reuse the exact Studio preparation/check on disk.
            _checked_game(studio_promote._prepare_export(folder, row["building"], variant))
            done = studio_promote.publish(folder, row["building"], mode="variant",
                                          variant=variant, author=sign_off.strip(),
                                          display_name=row.get("display_name", ""))
            results.append(dict(building=row["building"], ok=True, package=done["package"],
                                revision=done["revision"], profile=done["profile"],
                                game_check="passed" if done.get("check") is not None else "not run"))
        except (OSError, ValueError, KeyError, TypeError) as error:
            results.append(dict(building=row["building"], ok=False, failure=str(error)))
    return results


def _print(rows) -> None:
    for row in rows:
        if row["ok"] and "pieces" in row:
            print(f"ok    {row['building']}: {row['lot_m'][0]} m x {row['lot_m'][1]} m "
                  f"(lot from {row['lot_source']}), {len(row['pieces'])} units, power {row['role_power']} -> {row['published_power']}, "
                  f"game check {row['game_check']}, {row['seconds']} s")
        elif row["ok"]:
            print(f"ok    {row['building']}: {row['package']} revision {row['revision']} "
                  f"profile {row['profile']}, game check {row['game_check']}")
        else:
            print(f"skip  {row['building']}: {row['failure']}")


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    one = sub.add_parser("draft", help="lay out, export and check a list of buildings")
    one.add_argument("ids", nargs="+", help="Building catalog row IDs")
    one.add_argument("--seed", type=int, default=1)
    one.add_argument("--variant", default="b1", help="Variant suffix the drafts are checked as")
    one.add_argument("--out", type=Path, required=True, help="Batch folder (drafts, report, review sheet)")
    two = sub.add_parser("promote", help="publish the drafts a report passed")
    two.add_argument("out", type=Path, help="Batch folder written by draft")
    two.add_argument("--variant", default=None, help="Variant suffix (default: the one drafted)")
    two.add_argument("--sign-off", required=True, help="Who approved this batch")
    args = parser.parse_args(argv)
    if args.command == "draft":
        rows = draft(args.ids, args.seed, args.out, args.variant)["rows"]
    else:
        variant = args.variant or json.loads((args.out / REPORT).read_text(encoding="utf-8"))["variant"]
        rows = promote(args.out, variant, args.sign_off)
    _print(rows)
    return 0 if all(row["ok"] for row in rows) else 1


if __name__ == "__main__":
    raise SystemExit(main())
