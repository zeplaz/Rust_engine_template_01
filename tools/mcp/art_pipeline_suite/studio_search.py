"""One search over everything the Studio can open. No widgets: build once, then query as often as liked.

The matching rule is the one the Designs, kit and material pages use: every typed word must appear.
"""

from __future__ import annotations

from dataclasses import dataclass, field

from rust_engine_mcp import kit_document, material_library, studio_projects, study_equipment, vehicle_document
from rust_engine_mcp import material_profiles, process_kits, vehicle_roles
from rust_engine_mcp.paths import repo_root
from rust_engine_mcp.street_lamp_preview import STATES, TIERS
from rust_engine_mcp.study_plan import catalog_choices

# Result group of each kind, in list order.
GROUPS = (("Designs", ("design",)), ("Equipment kits", ("kit", "kit_draft")), ("Materials", ("material",)),
          ("Vehicles", ("vehicle",)), ("Vehicle roles", ("vehicle_role",)), ("Street lamps", ("lamp",)),
          ("Building roles", ("role",)))
PER_GROUP = 8


@dataclass(frozen=True)
class Entry:
    kind: str
    key: object  # what ``studio_links.open`` takes
    text: str    # the result row
    words: str   # lower-case searchable text


@dataclass(frozen=True)
class Index:
    entries: tuple = ()
    unreadable: tuple = field(default=())  # group names that could not be listed

    def query(self, text: str, per_group: int = PER_GROUP):
        """``[(group, rows, matches)]`` for the groups with a match; ``rows`` is capped, ``matches`` is not."""
        terms = text.lower().split()
        if not terms:
            return []
        hits = [e for e in self.entries if all(term in e.words for term in terms)]
        out = []
        for title, kinds in GROUPS:
            rows = [e for e in hits if e.kind in kinds]
            if rows:
                out.append((title, rows[:per_group], len(rows)))
        return out


def _entry(kind, key, parts, more=()):
    shown = [str(p) for p in parts if p]
    return Entry(kind, key, "  ·  ".join(shown), " ".join([*shown, *(str(m) for m in more)]).lower())


def _roles():
    return {row: text.split("  ·  ")[0] for row, text in catalog_choices()}


def _designs():
    roles = _roles()
    for r in studio_projects.design_records():
        yield _entry("design", r["path"], ("Design", r["name"], r["status"], roles.get(r["catalog_id"])),
                     (r["kind"], r["catalog_id"], r["category"], r["subcategory"], r["placement"],
                      r["style_pack"], r["forked_from"]))


def _kits():
    for family, kit in study_equipment.library()[0].items():
        for piece in kit["pieces"]:
            pid = piece["piece_id"]
            yield _entry("kit", pid, ("Kit", study_equipment.piece_label(pid), family.replace("_", " ")), (pid, family))
    for name, family, path in kit_document.list_drafts()[0]:
        yield _entry("kit_draft", path, ("Draft", name, family.replace("_", " ")), (family,))


def _materials():
    library = material_library.MaterialLibrary()
    for pid in library.ids():
        f = library.fields(pid)
        yield _entry("material", pid, ("Material", f["label"], f["category"]), (pid,))


def _vehicles():
    from .vehicle_editor import names

    for family in vehicle_document.families():
        yield _entry("vehicle", family, ("Vehicle", names(family)), (family,))


def _vehicle_roles():
    from .vehicle_editor import names

    doc, known = vehicle_roles.RoleDocument.open(), set(vehicle_document.families())
    for role in doc.roles:
        family = doc.family(role)
        if family in known:
            yield _entry("vehicle_role", role, ("Vehicle role", vehicle_roles.role_label(role), names(family)),
                         (role, family))


def _lamps():
    for tier in TIERS:
        for state in STATES:
            yield _entry("lamp", f"{tier}/{state}", ("Street lamp", tier, state.replace("_", " ")))


def _role_rows():
    for row, name in _roles().items():
        yield _entry("role", row, ("Role", name), (row,))


SOURCES = (("Designs", _designs), ("Equipment kits", _kits), ("Materials", _materials),
           ("Vehicles", _vehicles), ("Vehicle roles", _vehicle_roles), ("Street lamps", _lamps),
           ("Building roles", _role_rows))


def stamp() -> frozenset:
    """A cheap mark of the files the lists are read from; it differs after a save, rename or removal."""
    paths = [material_profiles.registry_path(), vehicle_roles.path(), vehicle_roles.draft_path(),
             *process_kits.kit_files()]
    for folder, pattern in ((kit_document.drafts_root(), "*/kit.json"), (vehicle_document.grammar_dir(), "*.ron"),
                            (studio_projects.projects_root(), "*/*/project.json"),
                            (repo_root() / "assets/configs/buildings", "*.json")):
        paths.extend(folder.glob(pattern))
    marks = set()
    for path in paths:
        try:
            marks.add((str(path), path.stat().st_mtime_ns))
        except OSError:
            continue  # not there
    return frozenset(marks)


def build(sources=SOURCES) -> Index:
    """Read every list from disk. One that fails is named, and the others still work."""
    entries, unreadable = [], []
    for title, source in sources:
        try:
            entries.extend(source())
        except (OSError, ValueError, KeyError, TypeError) as err:
            unreadable.append(title)
            print(f"Studio search could not list {title}: {err}")
    return Index(tuple(entries), tuple(unreadable))
