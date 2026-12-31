"""Review of staged art before it enters the game. No windows here.

Today the art is vehicle sheets (``vehicle_sheets``): each folder of its staging holds one version of one
vehicle. A folder named ``<family>_<trial>`` is a trial version with its own shape file beside the sheets.
Decisions are kept in one small file in staging, tied to the pictures' content, so a redrawn sheet waits
again. ``accept`` is the only step that writes game files, and ``undo`` puts exactly those back.
"""

from __future__ import annotations

import hashlib
import json
import math
from dataclasses import dataclass, field
from pathlib import Path

from PIL import Image

from . import ron_lite
from . import vehicle_document as vd
from . import vehicle_sheets as vs
from .paths import repo_root

DECISIONS = "review_decisions.json"
WAITING, IN_GAME, ACCEPTED, REJECTED, OUT_OF_DATE = "waiting", "in_game", "accepted", "rejected", "out_of_date"
STATE_WORDS = {WAITING: "Waiting", IN_GAME: "Accepted (in the game)", ACCEPTED: "Accepted, not in the game yet",
               REJECTED: "Rejected", OUT_OF_DATE: "Out of date"}
TRUCK = "civ_truck_01"
NAMES = dict(aa_01="Anti-air", bus_01="Bus", civ_truck_01="Civilian truck", ifv_01="Infantry vehicle",
             mbt_01="Battle tank", recon_01="Recon car", spg_01="Self-propelled gun", ural_01="Ural truck",
             dozer_01="Bulldozer", excavator_01="Excavator", loader_01="Loader", grader_01="Grader", roller_01="Road roller",
             fire_engine_01="Fire engine")
_READ_ERRORS = (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError)


def name_of(family: str) -> str:
    return NAMES.get(family, vd.label(family))


@dataclass
class Version:
    key: str  # the staging folder
    family: str
    trial: str  # "" for the normal version
    folder: Path
    meta: dict
    sheets_sha: str
    state: str = WAITING
    note: str = ""


@dataclass
class Item:
    """One vehicle in the list: its normal version and any trials."""

    family: str
    versions: list[Version] = field(default_factory=list)

    @property
    def name(self) -> str:
        return name_of(self.family)

    @property
    def state(self) -> str:
        """Accepting one version settles the vehicle; else it waits while any version does."""
        states = [version.state for version in self.versions]
        for wanted in (IN_GAME, ACCEPTED, WAITING):
            if wanted in states:
                return wanted
        return states[0]

    def first(self) -> Version:
        """The version the state speaks of."""
        return next(version for version in self.versions if version.state == self.state)


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _rows(meta: dict) -> list[dict]:
    return meta["sheets"] + (meta["turret"]["sheets"] if meta.get("turret") else [])


def _decisions_path() -> Path:
    return vs.staging() / DECISIONS


def decisions() -> dict:
    """``{folder: {decision, note, sheets}}``. A damaged file raises: it is never silently replaced."""
    path = _decisions_path()
    if not path.is_file():
        return {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return dict(data["decisions"])
    except _READ_ERRORS as error:
        raise ValueError(f"{DECISIONS} cannot be read. Repair or remove it: {error}") from error


def catalog(root: Path) -> dict:
    """The game's vehicle sheet list by family."""
    return {row["id"]: row for row in ron_lite.load_path(root / vs.CATALOG)["families"]}


def _read(folder: Path) -> Version:
    """One staging folder as a version. Raises ValueError with a plain reason."""
    path = folder / "atlas_meta.json"
    if not path.is_file():
        raise ValueError("No sheet description (atlas_meta.json).")
    try:
        meta = json.loads(path.read_text(encoding="utf-8"))
        family, grid, rows = meta["family_id"], meta["grid"], _rows(meta)
        if meta["schema_version"] != 1 or not all(grid[k] > 0 for k in ("columns", "rows", "tile_px", "facings")):
            raise KeyError("schema_version")
        served = {(row["load"], row["lighting"]) for row in meta["sheets"]}
        if not {("empty", "midday"), ("empty", "night")} <= served or not isinstance(meta["grammar_sha256"], str):
            raise KeyError("sheets")
        files = sorted((row["file"], row["sha256"]) for row in rows)
    except _READ_ERRORS as error:
        raise ValueError("The sheet description has another layout or is damaged.") from error
    if folder.name != family and not folder.name.startswith(family + "_"):
        raise ValueError(f"The folder name does not match the vehicle it describes ({family}).")
    digests = []
    for file, wanted in files:
        if Path(file).name != file or not (folder / file).is_file():
            raise ValueError(f"A picture is missing: {file}")
        digests.append(_sha((folder / file).read_bytes()))
        if digests[-1] != wanted:
            raise ValueError(f"{file} differs from its description. Draw the sheets again.")
    return Version(folder.name, family, folder.name[len(family) + 1:], folder, meta, _sha("".join(digests).encode()))


def shape_path(version: Version, root: Path) -> Path:
    folder = version.folder if version.trial else root / "assets/configs/vehicles/grammar"
    return folder / f"{version.family}.ron"


def in_game(version: Version, root: Path, listed: dict) -> bool:
    """Whether the game draws exactly these pictures."""
    row = listed.get(version.family)
    if row is None:
        return False
    served = {Path(s["path"]).name for s in row["sheets"] + (row.get("turret") or {}).get("sheets", [])}
    for sheet in _rows(version.meta):
        target = root / "assets/textures/vehicles" / version.family / sheet["file"]
        if sheet["file"] not in served or not target.is_file() or _sha(target.read_bytes()) != sheet["sha256"]:
            return False
    return True


def scan(root: Path | None = None) -> tuple[list[Item], list[tuple[str, str]]]:
    """Vehicles with staged art, waiting ones first, and the folders left out with the reason."""
    root = root or repo_root()
    records, listed = decisions(), catalog(root)
    items: dict[str, Item] = {}
    skipped: list[tuple[str, str]] = []
    staging = vs.staging()
    for folder in sorted(p for p in staging.iterdir() if p.is_dir()) if staging.is_dir() else []:
        try:
            version = _read(folder)
        except (ValueError, OSError) as error:
            skipped.append((folder.name, str(error)))
            continue
        record = records.get(version.key) or {}
        same = record.get("sheets") == version.sheets_sha
        version.note = record.get("note", "")
        shape = shape_path(version, root)
        if not shape.is_file() or _sha(shape.read_bytes()) != version.meta["grammar_sha256"]:
            version.state = OUT_OF_DATE
        elif same and record.get("decision") == "reject":
            version.state = REJECTED
        elif in_game(version, root, listed):
            version.state = IN_GAME
        elif same and record.get("decision") == "accept":
            version.state = ACCEPTED
        items.setdefault(version.family, Item(version.family)).versions.append(version)
    for item in items.values():
        item.versions.sort(key=lambda v: v.trial)
    order = (WAITING, OUT_OF_DATE, ACCEPTED, REJECTED, IN_GAME)
    return sorted(items.values(), key=lambda i: (order.index(i.state), i.name)), skipped


def waiting_count(root: Path | None = None) -> int:
    return sum(item.state == WAITING for item in scan(root)[0])


# ---- what Accept would do --------------------------------------------------------------


def blocker(version: Version, root: Path | None = None) -> str:
    """Why these sheets cannot enter the game yet, in plain words; "" when they can."""
    root = root or repo_root()
    if version.state == OUT_OF_DATE:
        return "The shape changed after this sheet was drawn. Draw the sheets again, then review them."
    if version.trial:
        return ("This is a trial shape, not the shape the game uses. Still needed: put its change into the "
                "shape file, draw the sheets again and review them.")
    if version.family not in vs.KINDS or version.family not in catalog(root):
        return (f"The game cannot show the {name_of(version.family).lower()} from a sheet yet. "
                "Your choice is kept until it can.")
    try:
        vs.plan_install(version.family, root)
    except (ValueError, OSError, KeyError) as error:
        return f"It cannot be put in the game: {error}"
    return ""


def changes(version: Version, root: Path | None = None) -> list[str]:
    """Each thing Accept would change in the game, in plain words."""
    root = root or repo_root()
    _entry, writes = vs.plan_install(version.family, root)
    changed = [path for path, new in writes.items() if not path.is_file() or path.read_bytes() != new]
    new = sum(not path.is_file() for path in changed if path.suffix == ".png")
    replaced = sum(path.is_file() for path in changed if path.suffix == ".png")
    out = []
    if new or replaced:
        counts = " and ".join(f"{n} {word}" for n, word in ((new, "new"), (replaced, "replaced")) if n)
        out.append(f"Pictures in assets/textures/vehicles/{version.family}: {counts}.")
    if root / vs.CATALOG in changed:
        out.append(f"The game's vehicle sheet list: the {name_of(version.family).lower()} uses these pictures.")
    if root / vs.SPEC in changed:
        out.append("The art record of the vehicle sheets is updated.")
    return out


# ---- decisions -------------------------------------------------------------------------


@dataclass
class Step:
    """One decision, as the files it changed: path to (content before, content after). None is no file."""

    title: str
    key: str
    files: dict[Path, tuple[bytes | None, bytes | None]]


def _put(path: Path, content: bytes | None) -> None:
    if content is None:
        path.unlink(missing_ok=True)
        if path.parent.is_dir() and not any(path.parent.iterdir()):
            path.parent.rmdir()
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)


def _record(version: Version, item: Item, decision: str, note: str) -> bytes:
    records = decisions()
    if decision == "accept":  # one choice per vehicle
        for other in item.versions:
            if records.get(other.key, {}).get("decision") == "accept":
                del records[other.key]
    records[version.key] = dict(decision=decision, note=note.strip(), sheets=version.sheets_sha)
    return (json.dumps(dict(schema_version=1, decisions=records), indent=2, sort_keys=True) + "\n").encode("utf-8")


def _apply(title: str, key: str, writes: dict[Path, bytes]) -> Step:
    """Write all files or none."""
    step = Step(title, key, {path: (path.read_bytes() if path.is_file() else None, new)
                             for path, new in writes.items()})
    done: list[Path] = []
    try:
        for path, new in writes.items():
            done.append(path)
            _put(path, new)
    except OSError:
        for path in done:
            _put(path, step.files[path][0])
        raise
    return step


def _unchanged_since(version: Version) -> None:
    if _read(version.folder).sheets_sha != version.sheets_sha:
        raise ValueError("The sheets were drawn again while this was open. Look at them before deciding.")


def accept(item: Item, version: Version, note: str = "", root: Path | None = None) -> tuple[Step, str]:
    """Record the choice and, when nothing stands in the way, install the sheets.

    Returns the step for ``undo`` and what is still needed ("" when the game has them).
    """
    root = root or repo_root()
    _unchanged_since(version)
    if version.state == OUT_OF_DATE:
        raise ValueError(blocker(version, root))
    needed = "" if version.state == IN_GAME else blocker(version, root)
    writes = {}
    if not needed and version.state != IN_GAME:
        writes = vs.plan_install(version.family, root)[1]
    writes = {path: new for path, new in writes.items() if not path.is_file() or path.read_bytes() != new}
    writes[_decisions_path()] = _record(version, item, "accept", note)
    return _apply(f"accept of {name_of(version.family)}", version.key, writes), needed


def reject(item: Item, version: Version, note: str = "") -> Step:
    """Record the refusal and its note. No picture and no game file is touched."""
    _unchanged_since(version)
    return _apply(f"reject of {name_of(version.family)}", version.key,
                  {_decisions_path(): _record(version, item, "reject", note)})


def undo(step: Step) -> None:
    """Put back exactly the files ``step`` changed, unless one of them was changed again since."""
    for path, (_before, after) in step.files.items():
        if (path.read_bytes() if path.is_file() else None) != after:
            raise ValueError(f"{path.name} changed after that decision, so nothing was undone.")
    for path, (before, _after) in step.files.items():
        _put(path, before)


# ---- pictures --------------------------------------------------------------------------


def _cells(path: Path, grid: dict, count: int = 8) -> list[Image.Image]:
    with Image.open(path) as image:
        sheet = image.convert("RGBA")
    size, columns = grid["tile_px"], grid["columns"]
    return [sheet.crop((f % columns * size, f // columns * size, (f % columns + 1) * size, (f // columns + 1) * size))
            for f in range(count)]


def _with_turret(hull: list[Image.Image], path: Path, grid: dict, forward: float) -> list[Image.Image]:
    """Each hull with its turret facing forward, laid over it as the game does."""
    aims = _cells(path, grid, grid.get("facings") or grid["aims"])
    for facing, cell in enumerate(hull):
        side, turn = cell.width, facing * math.tau / 8
        top = aims[facing * len(aims) // 8].resize((side, side), Image.Resampling.LANCZOS)
        layer = Image.new("RGBA", cell.size)
        layer.paste(top, (round(math.sin(turn) * forward * side), round(-math.cos(turn) * forward * side * .5)))
        cell.alpha_composite(layer)
    return hull


def new_cells(version: Version, load: str, light: str, count: int = 8) -> tuple[list[Image.Image], bool]:
    """The first ``count`` directions of a staged sheet, and whether it has its own sheet for this load."""
    rows = {(row["load"], row["lighting"]): row["file"] for row in version.meta["sheets"]}
    own = (load, light) in rows
    cells = _cells(version.folder / rows.get((load, light), rows["empty", light]), version.meta["grid"], count)
    turret = version.meta.get("turret")
    if turret:
        top = next(row["file"] for row in turret["sheets"] if row["lighting"] == light)
        cells = _with_turret(cells, version.folder / top, turret["grid"], turret["forward"])
    return cells, own


def game_cells(family: str, load: str, light: str, root: Path | None = None) -> list[Image.Image] | None:
    """Eight directions of what the game draws now, or None when it has nothing."""
    root = root or repo_root()
    row = catalog(root).get(family)
    if row is None:
        return None
    paths = {(s["load"], s["lighting"]): s["path"] for s in row["sheets"]}
    try:
        cells = _cells(root / "assets" / paths[load, light], row)
        turret = row.get("turret")
        if turret:
            top = next(s["path"] for s in turret["sheets"] if s["lighting"] == light)
            cells = _with_turret(cells, root / "assets" / top, turret, turret["forward"])
    except (OSError, KeyError, StopIteration):
        return None
    return cells


def metres(family: str, root: Path | None = None, shape: Path | None = None) -> float:
    """The ground one sheet cell covers in the game (``vehicle_atlas.rs sprite_size_for_family``)."""
    path = shape or (root or repo_root()) / f"assets/configs/vehicles/grammar/{family}.ron"
    try:
        size = vd.parse(path.read_text(encoding="utf-8"))["proportions"]
        return min(16.0, max(5.0, max(size["length_m"], size["width_m"]) * vs.PAD))
    except _READ_ERRORS:
        return 8.0
