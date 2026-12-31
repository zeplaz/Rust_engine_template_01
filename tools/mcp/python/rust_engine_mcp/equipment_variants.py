"""Author immutable equipment footprint variants as regular engine kit records."""
from collections.abc import Callable
from contextlib import contextmanager
from copy import deepcopy
from dataclasses import dataclass, field
import json
import math
import os
from pathlib import Path
import re
import tempfile

from . import process_kits as pk
from .paths import repo_root

MAX_BAYS = 24
MAX_CLEARANCE_BAYS = pk.MAX_VARIANT_CLEARANCE_BAYS
CLEARANCE_OVERRIDE = "studio_variant_clearance_bays"
_TUPLES = {"footprint_bays", "reference_size_m", "local_m", "offset_m", "rgb"}
_OPTIONS = {"module_id", "motion", "material", "trim_material", "studio_capacity",
            "rated_capacity_per_tick", "backup", "resource_id", "capacity_per_tick", "clearance_m"}
REPLACEMENT_REASON = "Existing kit IDs can be referenced by installed pieces, saves and recipes. Publish a new variant to replace a selected instance."
DRAFT_USAGE_UNKNOWN = "Draft overwrite requires a complete check of installed instances and saved designs."
_SLUG = re.compile(r"[a-z][a-z0-9_]{0,31}")


@dataclass
class EditorState:
    """Undoable edit state for the footprint modifier.

    Holds the numeric editing surface (width/depth/clearance and the two operational fields) so the
    operator can undo, redo, reset or cancel without mutating the source piece or the library.
    ``cancel`` is simply discarding this state; ``reset`` returns to the opening values.
    """

    width: int
    depth: int
    radius: int
    inherit: bool
    capacity: str = ""
    workers: str = ""
    port_edits: dict = field(default_factory=dict)
    _undo: list = field(default_factory=list, repr=False)
    _redo: list = field(default_factory=list, repr=False)
    _initial: tuple = field(init=False, repr=False)

    def __post_init__(self):
        self._initial = self._snap()

    def _snap(self):
        return (self.width, self.depth, self.radius, self.inherit, self.capacity, self.workers,
                deepcopy(self.port_edits))

    def _restore(self, snap):
        (self.width, self.depth, self.radius, self.inherit, self.capacity, self.workers,
         self.port_edits) = deepcopy(snap)

    def edit(self, **changes) -> bool:
        """Apply the supplied fields, recording the previous values for one undo step."""
        before = self._snap()
        for key in ("width", "depth", "radius", "inherit", "capacity", "workers", "port_edits"):
            if key in changes and changes[key] is not None:
                setattr(self, key, deepcopy(changes[key]))
        if self._snap() == before:
            return False
        self._undo.append(before)
        self._redo.clear()
        return True

    def undo(self) -> bool:
        if not self._undo:
            return False
        self._redo.append(self._snap())
        self._restore(self._undo.pop())
        return True

    def redo(self) -> bool:
        if not self._redo:
            return False
        self._undo.append(self._snap())
        self._restore(self._redo.pop())
        return True

    def changed(self) -> bool:
        return self._snap() != self._initial

    def reset(self) -> bool:
        if not self.changed():
            return False
        self._restore(self._initial)
        self._undo.clear()
        self._redo.clear()
        return True


@dataclass(frozen=True)
class Publication:
    family: str
    piece: dict
    ron: Path

    @property
    def mirror(self) -> Path:
        return self.ron.with_suffix(".json")


def resize(piece, width, depth):
    """Centre the original assembly in a new rectangle, retaining scale and connector offsets."""
    if piece.get("module_id"):
        raise ValueError("This piece uses a fixed module and cannot be resized here.")
    if any(type(n) is not int or not 1 <= n <= MAX_BAYS for n in (width, depth)):
        raise ValueError(f"Width and depth must be between 1 and {MAX_BAYS} bays.")
    result = deepcopy(piece)
    w, d = result["footprint_bays"]
    dx, dy = (width - w) * pk.BAY_M / 2, (depth - d) * pk.BAY_M / 2
    result["footprint_bays"] = [width, depth]
    for part in result["primitive"]["Group"]:
        x, y, z = part["offset_m"]
        part["offset_m"] = [x + dx, y + dy, z]
    for collection in ("ports", "outlets", "lights"):
        for marker in result.get(collection, []):
            x, y, z = marker["local_m"]
            marker["local_m"] = [x + dx, y + dy, z]
    return result


def _ron(value, field=""):
    if field in _OPTIONS:
        return "None" if value is None else f"Some({_ron(value)})"
    if field in {"shape", "primitive"}:
        kind, body = next(iter(value.items()))
        return f"{kind}({_ron(body)})" if kind == "Group" else kind + _ron(body)
    if isinstance(value, dict):
        return "(" + ", ".join(f"{k}: {_ron(v, k)}" for k, v in value.items()) + ")"
    if isinstance(value, (tuple, list)):
        contents = ", ".join(_ron(v) for v in value)
        return f"({contents})" if field in _TUPLES else f"[{contents}]"
    if field in {"damage", "mount", "facing", "axis", "direction", "fuel"} or (
            field == "kind" and value in pk.PORT_KINDS | pk.LIGHT_KINDS | pk.DRIVES):
        return value
    return json.dumps(value, ensure_ascii=False, allow_nan=False)


def _publish_new(path, content):
    """Publish a complete file and refuse to overwrite a concurrent save."""
    with _staged_file(path, content.encode("utf-8")) as staged:
        os.link(staged, path)


@contextmanager
def _staged_file(path, content):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as handle:
        staged = Path(handle.name)
        try:
            handle.write(content)
            handle.close()
            yield staged
        finally:
            handle.close()
            staged.unlink(missing_ok=True)


@contextmanager
def _publication_lock(ron):
    """Serialize cooperating draft and publication writers for one kit ID."""
    lock = ron.with_suffix(".lock")
    try:
        handle = lock.open("x")
    except FileExistsError as err:
        raise ValueError(f"Another write for {ron.stem} is in progress.") from err
    try:
        with handle:
            yield
    finally:
        lock.unlink()


def _commit_pair(target, text, mirror_text, *, previous_mirror=None):
    if previous_mirror is None:
        _publish_new(target.mirror, mirror_text)
        try:
            _publish_new(target.ron, text)
        except BaseException:
            target.mirror.unlink()
            raise
        return

    # The old RON is untouched until the final replace. Stage the exact mirror preimage
    # before either write, so a failed RON replacement can restore the existing pair.
    with (_staged_file(target.ron, text.encode("utf-8")) as ron,
          _staged_file(target.mirror, mirror_text.encode("utf-8")) as mirror,
          _staged_file(target.mirror, previous_mirror) as rollback):
        os.replace(mirror, target.mirror)
        try:
            os.replace(ron, target.ron)
        except BaseException:
            os.replace(rollback, target.mirror)
            raise


def with_clearance(piece, radius: int | None):
    """Use the supplied radius, including zero, or defer to the source kit and recipe."""
    result = dict(piece)
    if radius is None:
        result.pop(CLEARANCE_OVERRIDE, None)
    elif type(radius) is not int or not 0 <= radius <= MAX_CLEARANCE_BAYS:
        raise ValueError(f"Clearance must be between 0 and {MAX_CLEARANCE_BAYS} bays.")
    else:
        result[CLEARANCE_OVERRIDE] = radius
    return result


def geometry_fit(piece) -> str | None:
    """Why the piece's primitive does not sit inside its footprint, or ``None`` when it fits."""
    w, d = piece["footprint_bays"]
    try:
        x0, y0, x1, y1, _ = pk.shape_extent(piece["primitive"])
    except (pk.KitError, KeyError, TypeError) as exc:
        return f"Primitive cannot be measured: {exc}"
    span_x, span_y = w * pk.BAY_M, d * pk.BAY_M
    if x0 < -0.01 or y0 < -0.01 or x1 > span_x + 0.01 or y1 > span_y + 0.01:
        return (f"Equipment extends beyond the {w}×{d} bay footprint "
                f"(spans {x0:.2f}–{x1:.2f} × {y0:.2f}–{y1:.2f} m; footprint is {span_x:g} × {span_y:g} m).")
    return None


def draft(base, width, depth, *, clearance_bays=None, rated_capacity_per_tick=None,
          workers_required=None, port_edits=None):
    """Build an unpublished trial with inherited model, ports and operational defaults."""
    piece = with_clearance(resize(base, width, depth), clearance_bays)
    if port_edits is not None:
        if not isinstance(port_edits, dict):
            raise ValueError("Port edits must be keyed by existing port ID.")
        ports = {port["id"]: port for port in piece.get("ports", [])}
        allowed = {"kind", "facing", "local_m", "direction", "resource_id", "capacity_per_tick", "clearance_m"}
        for port_id, changes in port_edits.items():
            if port_id not in ports or not isinstance(changes, dict) or changes.keys() - allowed:
                raise ValueError(f"Invalid edit for port {port_id!r}.")
            for key, value in changes.items():
                if value is None and key in {"direction", "resource_id", "capacity_per_tick", "clearance_m"}:
                    ports[port_id].pop(key, None)
                else:
                    ports[port_id][key] = deepcopy(value)
        for port in ports.values():
            problem = pk.port_problem(port, width * pk.BAY_M, depth * pk.BAY_M, piece["game_height_m"])
            if problem:
                raise ValueError(f"{port['id']}: {problem}")
    if rated_capacity_per_tick is not None:
        if not math.isfinite(rated_capacity_per_tick) or rated_capacity_per_tick <= 0:
            raise ValueError("Rated capacity must be a positive finite number.")
        piece["rated_capacity_per_tick"] = rated_capacity_per_tick
    if workers_required is not None:
        if type(workers_required) is not int or workers_required < 0:
            raise ValueError("Required workers must be a nonnegative whole number.")
        piece["workers_required"] = workers_required
    piece["studio_variant_of"] = base.get("studio_variant_of") or base["piece_id"]
    piece["studio_predecessor_id"] = base["piece_id"]
    return piece


def source_family(kits, base_id):
    matches = [family for family, kit in kits.items()
               for piece in kit["pieces"] if piece["piece_id"] == base_id]
    if len(matches) != 1:
        detail = "unavailable" if not matches else "ambiguous"
        raise ValueError(f"Source kit {base_id} is {detail}.")
    return matches[0]


def draft_problems(kits, family, piece):
    """Validate the trial against the canonical kit rules without mutating the library."""
    pid = piece["piece_id"]
    kit = kits[family]
    candidate = {**kits, family: dict(kit, pieces=[*kit["pieces"], piece])}
    return [issue for issue in pk.validate(candidate) if issue.startswith(f"{pid}:")]


def publish_problems(kits, family, base_id, width, depth, *, clearance_bays=None,
                     rated_capacity_per_tick=None, workers_required=None, slug=None,
                     root=None, port_edits=None) -> list[str]:
    """Every reason the publish operation would fail, as plain sentences. Empty = publishable.

    This is the single gate the footprint modifier uses to disable its publish button; ``preview``
    and ``save`` repeat the same checks before writing anything.
    """
    kit = kits.get(family)
    if not kit:
        return [f"Kit family {family} is unavailable."]
    try:
        if source_family(kits, base_id) != family:
            return [f"Source kit {base_id} is unavailable in kit family {family}."]
        base = next(p for p in kit["pieces"] if p["piece_id"] == base_id)
        piece = draft(base, width, depth, clearance_bays=clearance_bays,
                      rated_capacity_per_tick=rated_capacity_per_tick,
                      workers_required=workers_required, port_edits=port_edits)
    except ValueError as err:
        return [str(err)]
    problems = []
    fit = geometry_fit(piece)
    if fit:
        problems.append(fit)
    try:
        if slug is None:
            # The provisional key must leave the original and predecessor in the validator.
            pid = f"{piece['studio_variant_of']}__preview"
            ids = {p["piece_id"] for k in kits.values() for p in k["pieces"]}
            while pid in ids:
                pid += "_"
            problems.extend(draft_problems(kits, family, dict(piece, piece_id=pid)))
        else:
            preview(kits, family, piece, slug, root=root)
    except ValueError as err:
        problems.extend(str(err).splitlines())
    return problems


def _destination(piece, slug, root):
    if not isinstance(slug, str) or not _SLUG.fullmatch(slug):
        raise ValueError("Enter 1-32 lowercase letters, digits or underscores, starting with a letter.")
    lineage_root = piece["studio_variant_of"]
    if not re.fullmatch(r"[a-zA-Z0-9_-]+", lineage_root):
        raise ValueError(f"Invalid kit root ID {lineage_root!r}.")
    pid = f"{lineage_root}__{slug}"
    return pid, (root or repo_root()) / pk.KIT_DIR / f"zz_variant_{pid}.ron"


def preview(kits, family, piece, slug, *, root=None) -> Publication:
    """Resolve and validate the exact ID and files the publish operation will create."""
    pid, ron = _destination(piece, slug, root)
    target = Publication(family, dict(piece, piece_id=pid), ron)
    if os.path.lexists(ron) or os.path.lexists(target.mirror) or any(
            p["piece_id"] == pid for kit in kits.values() for p in kit["pieces"]):
        raise ValueError(f"{pid} already exists or its destination is occupied. Choose a new name.")
    errors = draft_problems(kits, family, target.piece)
    if errors:
        raise ValueError("\n".join(errors))
    return target


def _draft_preimage(target, kits, unused):
    pid = target.piece["piece_id"]
    if pk.piece_references(kits, pid):
        raise ValueError(f"Draft {pid} has kit dependencies.")
    if unused is None or unused(pid) is not True:
        raise ValueError(DRAFT_USAGE_UNKNOWN)
    try:
        raw_mirror = target.mirror.read_bytes()
        body = pk.parse_ron(target.ron.read_text(encoding="utf-8"))
        if (json.loads(raw_mirror) != body or body["family"] != target.family
                or body["recipes"] or len(body["pieces"]) != 1
                or body["pieces"][0]["piece_id"] != pid
                or body["pieces"][0]["studio_variant_of"] != target.piece["studio_variant_of"]):
            raise ValueError("draft files do not agree")
    except (OSError, ValueError, KeyError, TypeError) as err:
        raise ValueError(f"Draft {pid} has no matching RON and JSON pair.") from err
    return raw_mirror


def draft_target(target: Publication) -> Publication:
    """The private draft pair is outside the published library's top-level RON scan."""
    return Publication(target.family, target.piece, target.ron.parent / "_drafts" / target.ron.name)


def draft_write_problems(target: Publication, kits, *, overwrite: bool = False,
                         unused: Callable[[str], bool | None] | None = None) -> list[str]:
    """Explain whether the private draft action can be enabled for a publish preview."""
    target = draft_target(target)
    if overwrite:
        try:
            _draft_preimage(target, kits, unused)
        except (ValueError, OSError) as err:
            return [str(err)]
    elif os.path.lexists(target.ron) or os.path.lexists(target.mirror):
        return [f"Draft {target.piece['piece_id']} already exists."]
    return []


def save(base_id: str, slug: str, width: int, depth: int, *, clearance_bays: int | None = None,
         rated_capacity_per_tick: float | None = None, workers_required: int | None = None,
         root: Path | None = None, expected_source: dict | None = None,
         publish: bool = True, overwrite_draft: bool = False,
         unused: Callable[[str], bool | None] | None = None, port_edits=None) -> str:
    """Write a pair. Overwrite requires a private draft and an authoritative unused check.

    The usage owner must provide True only after checking all installed and saved consumers.
    False, unknown, absent or failed checks leave the draft intact. Published IDs are immutable.
    """
    if publish and overwrite_draft:
        raise ValueError("Published kit IDs are immutable. Choose a new name.")
    kits = pk.load_kits(root)
    family = source_family(kits, base_id)
    base = next(piece for piece in kits[family]["pieces"] if piece["piece_id"] == base_id)
    _, ron = _destination(dict(studio_variant_of=base.get("studio_variant_of") or base_id), slug, root)
    with _publication_lock(ron):
        kits = pk.load_kits(root)
        family = source_family(kits, base_id)
        kit = kits[family]
        current = next(piece for piece in kit["pieces"] if piece["piece_id"] == base_id)
        if current != base or (expected_source is not None and current != expected_source):
            raise ValueError("The source kit changed. Reopen the footprint modifier.")
        piece = draft(current, width, depth, clearance_bays=clearance_bays,
                      rated_capacity_per_tick=rated_capacity_per_tick, workers_required=workers_required,
                      port_edits=port_edits)
        target = preview(kits, family, piece, slug, root=root)
        previous_mirror = None
        if not publish:
            target = draft_target(target)
            if overwrite_draft:
                previous_mirror = _draft_preimage(target, kits, unused)
            else:
                target.ron.parent.mkdir(exist_ok=True)
        kit_variant = dict(family=family, compression=kit["compression"], pieces=[target.piece], recipes=[])
        text = _ron(kit_variant) + "\n"
        mirror_text = json.dumps(pk.parse_ron(text), indent=2, ensure_ascii=False) + "\n"
        _commit_pair(target, text, mirror_text, previous_mirror=previous_mirror)
        return target.piece["piece_id"]


def publish_record(family: str, record: dict, slug: str, *, base: dict | None = None,
                   root: Path | None = None) -> str:
    """Publish a complete kit record under a new ID and return that ID.

    With ``base`` the record becomes its successor: the lineage root and predecessor are set here,
    and the source must still match ``base``. Without it the slug is the ID of an original kit.
    """
    if base is not None:
        piece = dict(record, studio_variant_of=base.get("studio_variant_of") or base["piece_id"],
                     studio_predecessor_id=base["piece_id"])
        pid, ron = _destination(piece, slug, root)
    else:
        if not isinstance(slug, str) or not _SLUG.fullmatch(slug):
            raise ValueError("Enter 1-32 lowercase letters, digits or underscores, starting with a letter.")
        piece, pid = dict(record), slug
        ron = (root or repo_root()) / pk.KIT_DIR / f"zz_kit_{slug}.ron"
    piece["piece_id"] = pid
    target = Publication(family, piece, ron)
    with _publication_lock(ron):
        kits = pk.load_kits(root)
        if family not in kits:
            raise ValueError(f"Kit family {family} is unavailable.")
        if base is not None:
            current = [p for p in kits[family]["pieces"] if p["piece_id"] == base["piece_id"]]
            if current != [base]:
                raise ValueError("The source kit changed or is missing. Reopen it before publishing.")
        if os.path.lexists(ron) or os.path.lexists(target.mirror) or any(
                p["piece_id"] == pid for kit in kits.values() for p in kit["pieces"]):
            raise ValueError(f"{pid} already exists. Choose a new name.")
        errors = draft_problems(kits, family, piece)
        if errors:
            raise ValueError("\n".join(errors))
        body = dict(family=family, compression=kits[family]["compression"], pieces=[piece], recipes=[])
        text = _ron(body) + "\n"
        parsed = pk.parse_ron(text)
        if parsed != json.loads(json.dumps(body)):
            raise ValueError("The kit did not survive its own file format, so nothing was published.")
        _commit_pair(target, text, json.dumps(parsed, indent=2, ensure_ascii=False) + "\n")
    return pid
