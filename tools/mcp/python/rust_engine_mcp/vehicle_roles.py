"""Which vehicle does which job: ``assets/configs/vehicles/vehicle_roles.ron``.

The game owns the list of roles and the kinds each accepts; an artist changes only ``family``. A role
changes looks only. Publishing swaps the family text in place, so comments and order stay as they are.
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from pathlib import Path

from . import ron_lite
from . import vehicle_document as vd
from .paths import repo_root
from .undo_document import UndoDocument

SCHEMA = "artist_vehicle_roles_v1"
VERSION = 1
LABELS = dict(
    cargo_light="Light freight", cargo_heavy="Heavy freight", cargo_tanker="Fuel tanker", passenger="Passengers",
    rail_engine="Rail engine",
    rail_wagon="Rail wagon", unit_armor="Armour unit", unit_mechanized="Mechanised unit",
    unit_artillery="Artillery unit", unit_air_defense="Air defence unit", unit_recon="Recon unit",
    unit_engineer="Engineer unit", machine_dozer="Dozer", machine_excavator="Excavator", machine_loader="Loader",
    machine_grader="Grader", machine_roller="Road roller", fire_engine="Fire engine")
KINDS = dict(truck="truck", bus="bus", train_engine="train engine", train_wagon="train wagon", armor="tank",
             ifv="infantry vehicle", spg="self-propelled gun", aa="anti-air vehicle", recon="recon car",
             dozer="dozer", excavator="excavator", loader="loader", grader="grader", roller="road roller")
_COMMENT_OR_TEXT = re.compile(r'("(?:\\.|[^"\\])*")|//[^\n]*|/\*.*?\*/', re.S)
_FAMILY_NAME = re.compile(r"[A-Za-z0-9_]+")


@dataclass(frozen=True)
class Role:
    id: str
    family: str
    kinds: tuple[str, ...]
    span: tuple[int, int]  # Where the family name sits in the file's text.


def path() -> Path:
    return repo_root() / "assets/configs/vehicles/vehicle_roles.ron"


def draft_path() -> Path:
    return vd.drafts_root().parent / "VehicleRoles" / "roles.json"


def role_label(role: str) -> str:
    return LABELS.get(role, vd.label(role))


def a_kind(kind: str) -> str:
    word = KINDS.get(kind, kind.replace("_", " "))
    return ("an " if word[:1] in "aeiou" else "a ") + word


def needs(role: Role) -> str:
    return "needs " + " or ".join(a_kind(k) for k in role.kinds)


def refusal(role: Role, kind: str | None) -> str:
    """Why a vehicle of this kind cannot hold the role. Empty when it fits."""
    if kind in role.kinds:
        return ""
    need = needs(role).capitalize()
    return f"{need}; this is {a_kind(kind)}." if kind else f"{need}."


def kind_of(family: str) -> str | None:
    """The kind in the vehicle's published file, or None when there is no readable file."""
    try:
        return vd.parse((vd.grammar_dir() / f"{family}.ron").read_text(encoding="utf-8")).get("kind")
    except (OSError, ValueError):
        return None


def parse(text: str) -> dict[str, Role]:
    """Every role in file order. Raises ValueError naming the line or the role."""
    def refuse(why: str, at: int | None = None):
        line = "" if at is None else f", line {text.count(chr(10), 0, at) + 1}"
        raise ValueError(f"vehicle_roles.ron{line}: {why}")

    try:
        data = ron_lite.loads(text)
    except ron_lite.RonLiteError as err:
        found = re.search(r" at (\d+)$", str(err))
        refuse(f"cannot be read ({err}).", int(found[1]) if found else len(text))
    if not isinstance(data, dict) or data.get("schema_version") != VERSION:
        refuse(f"schema_version must be {VERSION}.")
    rows = data.get("roles")
    if not isinstance(rows, list) or not rows:
        refuse("the list of roles is missing.")
    # Comments become spaces, so positions still match the file. Rows are the innermost brackets.
    bare = _COMMENT_OR_TEXT.sub(lambda m: m[1] or re.sub(r"[^\n]", " ", m[0]), text)
    places = list(re.finditer(r"\(([^()]*)\)", bare))
    if len(places) != len(rows):
        refuse("every role must be one ( … ) record.")
    out: dict[str, Role] = {}
    for row, place in zip(rows, places):
        at = place.start()
        if not isinstance(row, dict) or not isinstance(row.get("id"), str) or not row["id"]:
            refuse("a role has no id.", at)
        name = row["id"]
        if extra := sorted(set(row) - {"id", "family", "kinds"}):
            refuse(f"role {name} has an unknown entry: {', '.join(extra)}.", at)
        if name in out:
            refuse(f"role {name} is listed twice.", at)
        found = re.search(r'\bfamily\s*:\s*"([^"]*)"', place[0])
        if not found or not _FAMILY_NAME.fullmatch(found[1]):
            refuse(f"role {name} has no vehicle.", at)
        kinds = row.get("kinds")
        if not isinstance(kinds, list) or not kinds or not all(isinstance(k, str) for k in kinds):
            refuse(f"role {name} lists no kinds.", at)
        out[name] = Role(name, found[1], tuple(kinds), (at + found.start(1), at + found.end(1)))
    return out


class RoleDocument(UndoDocument):
    """``value`` holds only the roles this work changes, so other edits to the file survive a publish."""

    def __init__(self, text: str, *, changes: dict | None = None, source: str, draft: bool = False):
        self.roles = parse(text)  # As published.
        super().__init__({r: f for r, f in (changes or {}).items()
                          if r in self.roles and self.roles[r].family != f})
        self.source = source  # sha256 of the published file this work started from.
        self.from_draft = draft
        self._saved = dict(self.value)

    @classmethod
    def open(cls) -> "RoleDocument":
        """The game's file with the saved draft's changes on it."""
        raw = path().read_bytes()
        text = raw.decode("utf-8")
        draft = draft_path()
        if not draft.is_file():
            return cls(text, source=vd._sha(raw))
        saved = json.loads(draft.read_text(encoding="utf-8"))
        if not isinstance(saved, dict) or saved.get("schema") != SCHEMA or not isinstance(saved.get("changes"), dict):
            raise ValueError(f"The draft of the vehicle roles is damaged: {draft}")
        return cls(text, changes=saved["changes"], source=saved.get("source", ""), draft=True)

    def family(self, role: str) -> str:
        return self.value.get(role, self.roles[role].family)

    def held_by(self, family: str) -> list[str]:
        return [r for r in self.roles if self.family(r) == family]

    def give(self, role: str, family: str, kind: str | None) -> bool:
        """Hand the role to a vehicle. A role can only move, so it is never empty."""
        if not _FAMILY_NAME.fullmatch(family or ""):
            raise ValueError(f"{role_label(role)} needs a vehicle.")
        if why := refusal(self.roles[role], kind):
            raise ValueError(f"{role_label(role)}: {why}")

        def mutate(changes):
            changes.pop(role, None)
            if family != self.roles[role].family:
                changes[role] = family
        return self.change(mutate)

    @property
    def dirty(self) -> bool:
        return self.value != self._saved

    @property
    def changed_elsewhere(self) -> bool:
        return not path().is_file() or vd._sha(path().read_bytes()) != self.source

    def changes(self) -> list[tuple[str, str, str]]:
        """``(role, holder now, holder after publishing)`` in file order."""
        return [(r, self.roles[r].family, self.value[r]) for r in self.roles if r in self.value]

    def save_draft(self) -> Path:
        vd._write(draft_path(), json.dumps(dict(schema=SCHEMA, source=self.source, changes=self.value), indent=2) + "\n")
        self._saved = dict(self.value)
        self.from_draft = True
        return draft_path()

    def publish(self, *, replace_newer: bool = False) -> Path:
        """Write the role file in one step. Undo ends here."""
        if self.changed_elsewhere and not replace_newer:
            raise ValueError("The role file changed after this work started.")
        text = path().read_text(encoding="utf-8")
        now = parse(text)
        for role, family in self.value.items():
            if role not in now:
                raise ValueError(f"The game no longer has the role {role_label(role)}.")
            kind = kind_of(family)
            if kind is None:
                raise ValueError(f"Publish the vehicle {family} first; the game does not have it yet.")
            if why := refusal(now[role], kind):
                raise ValueError(f"{role_label(role)}: {why}")
        # From the end, so earlier positions stay true.
        for role in sorted(self.value, key=lambda r: now[r].span, reverse=True):
            start, end = now[role].span
            text = text[:start] + self.value[role] + text[end:]
        parse(text)
        vd._write(path(), text)
        self.roles, self.source = parse(text), vd._sha(path().read_bytes())
        self.value, self._saved, self._undo, self._redo = {}, {}, [], []
        self.from_draft = False
        draft_path().unlink(missing_ok=True)
        return path()
