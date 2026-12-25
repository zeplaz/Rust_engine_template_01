"""Publish the street-lamp looks: ``assets/config/infrastructure/street_lamp_styles_v1.json``.

Publishing replaces only the changed values in the file's text, so entries this module does not know
stay byte for byte as they were. None of the five known values is read by the simulation.
"""

from __future__ import annotations

import json
import re
from json.decoder import scanstring
from pathlib import Path

from . import vehicle_document as vd
from .paths import repo_root
from .street_lamp_preview import STYLE_PACK, TIER_WORDS, TIERS
from .undo_document import UndoDocument

SCHEMA = "artist_street_lamps_v1"
# (key, words, unit, lowest, highest). The colour has no range.
FIELDS = (("pole_h_m", "Post height", "m", 3.0, 12.0), ("bulb_half", "Bulb size", "tiles", 0.03, 0.15),
          ("spacing_m", "Post spacing", "m", 10.0, 120.0),
          ("on_from_night", "Night level", "0-1", 0.0, 1.0), ("colour", "Light colour", "", None, None))
KEYS = tuple(f[0] for f in FIELDS)
_COLOUR = re.compile(r"#[0-9a-fA-F]{6}")


def path() -> Path:
    return repo_root() / STYLE_PACK


def drafts_root() -> Path:
    return repo_root() / "assets/staging/artist_studio/StreetLamps"


def draft_path() -> Path:
    return drafts_root() / "lamps.json"


def undo_path() -> Path:
    return drafts_root() / "last_publish.json"


def _spans(text: str) -> dict[tuple[str, ...], tuple[int, int]]:
    """Where every value sits in the JSON text, by its path of keys. The text must already parse."""
    out, decoder = {}, json.JSONDecoder()

    def skip(at):
        while at < len(text) and text[at] in " \t\r\n,:":
            at += 1
        return at

    def value(at, keys):
        start = at = skip(at)
        if text[at] == "{":
            at = skip(at + 1)
            while text[at] != "}":
                key, at = scanstring(text, at + 1)
                at = skip(value(at, (*keys, key)))
            at += 1
        else:
            at = decoder.raw_decode(text, at)[1]
        out[keys] = (start, at)
        return at

    value(0, ())
    return out


def parse(raw: bytes) -> dict[str, dict]:
    try:
        data = json.loads(raw.decode("utf-8"))
    except ValueError as err:
        raise ValueError(f"The street lamp file cannot be read: {err}") from err
    styles = data.get("styles") if isinstance(data, dict) else None
    if not isinstance(styles, dict) or not all(isinstance(row, dict) for row in styles.values()):
        raise ValueError("The street lamp file has no list of road types.")
    return styles


def _replace(path_: Path, data: bytes) -> None:
    """The whole file or nothing."""
    from .studio_promote import _replace_file

    path_.parent.mkdir(parents=True, exist_ok=True)
    _replace_file(path_, data)


def reason(key: str, value) -> str:
    """Why this value cannot be published. Empty when it can."""
    _, words, unit, low, high = FIELDS[KEYS.index(key)]
    if key == "colour":
        return "" if isinstance(value, str) and _COLOUR.fullmatch(value) else f"{words} must look like #ffd27a."
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not low <= value <= high:
        unit = "" if unit == "0-1" else f" {unit}"
        return f"{words} must be between {low:g} and {high:g}{unit}."
    return ""


class LampDocument(UndoDocument):
    """``value`` holds only what this work changes: ``{road type: {key: value}}``."""

    def __init__(self, raw: bytes, *, changes: dict | None = None, source: str | None = None):
        self.published = parse(raw)
        kept = {tier: {k: v for k, v in row.items() if k in self.published.get(tier, {})
                       and v != self.published[tier][k]} for tier, row in (changes or {}).items()}
        super().__init__({tier: row for tier, row in kept.items() if row})
        self.source = source or vd._sha(raw)  # The published file this work started from.
        self._saved = json.loads(json.dumps(self.value))

    @classmethod
    def open(cls) -> "LampDocument":
        """The game's file with the saved draft's changes on it."""
        raw = path().read_bytes()
        if not draft_path().is_file():
            return cls(raw)
        saved = json.loads(draft_path().read_text(encoding="utf-8"))
        if not isinstance(saved, dict) or saved.get("schema") != SCHEMA or not isinstance(saved.get("changes"), dict):
            raise ValueError(f"The street lamp draft is damaged: {draft_path().name}")
        return cls(raw, changes=saved["changes"], source=saved.get("source"))

    def styles(self) -> dict[str, dict]:
        return {tier: {**row, **self.value.get(tier, {})} for tier, row in self.published.items()}

    def others(self, tier: str) -> dict:
        """Entries the Studio shows and never changes."""
        return {k: v for k, v in self.published.get(tier, {}).items() if k not in KEYS}

    def set(self, tier: str, key: str, value) -> bool:
        if tier not in TIERS or key not in KEYS or key not in self.published.get(tier, {}):
            raise ValueError("The game file has no such value to change.")

        def mutate(changes):
            row = changes.setdefault(tier, {})
            row.pop(key, None)
            if value != self.published[tier][key]:
                row[key] = value
            if not row:
                del changes[tier]
        return self.change(mutate)

    @property
    def dirty(self) -> bool:
        return self.value != self._saved

    @property
    def changed_elsewhere(self) -> bool:
        return not path().is_file() or vd._sha(path().read_bytes()) != self.source

    def changes(self) -> int:
        return sum(len(row) for row in self.value.values())

    def problems(self) -> list[str]:
        return [f"{TIER_WORDS.get(tier, tier)}: {why}" for tier, row in self.value.items()
                for key, value in row.items() if (why := reason(key, value))]

    def save_draft(self) -> Path:
        vd._write(draft_path(), json.dumps(dict(schema=SCHEMA, source=self.source, changes=self.value), indent=2) + "\n")
        self._saved = json.loads(json.dumps(self.value))
        return draft_path()

    def publish(self, *, replace_newer: bool = False) -> Path:
        """Write the game's file in one step, keeping what it held for one undo."""
        if not self.value:
            raise ValueError("Nothing has changed, so there is nothing to publish.")
        if found := self.problems():
            raise ValueError("\n".join(found))
        if self.changed_elsewhere and not replace_newer:
            raise ValueError("The street lamp file changed after this work started.")
        before = path().read_bytes()
        parse(before)
        text = before.decode("utf-8")
        spans = _spans(text)
        edits = []
        for tier, row in self.value.items():
            for key, value in row.items():
                if ("styles", tier, key) not in spans:
                    raise ValueError(f"The game file no longer has {key} for {TIER_WORDS.get(tier, tier)}.")
                edits.append((spans["styles", tier, key], json.dumps(value)))
        for (start, end), new in sorted(edits, reverse=True):
            text = text[:start] + new + text[end:]
        after = text.encode("utf-8")
        parse(after)
        vd._write(undo_path(), json.dumps(dict(before=before.decode("utf-8"), after=vd._sha(after))) + "\n")
        _replace(path(), after)
        self._reset(after)
        draft_path().unlink(missing_ok=True)
        return path()

    def _reset(self, raw: bytes) -> None:
        self.published, self.source = parse(raw), vd._sha(raw)
        self.value, self._saved, self._undo, self._redo, self._merge = {}, {}, [], [], None

    def can_undo_publish(self) -> bool:
        return undo_path().is_file()

    def undo_publish(self) -> Path:
        """Put back the file as it was before the last publish, unless something else changed it since."""
        if not self.can_undo_publish():
            raise ValueError("There is no publish to undo.")
        record = json.loads(undo_path().read_text(encoding="utf-8"))
        if vd._sha(path().read_bytes()) != record.get("after"):
            raise ValueError("The street lamp file changed after that publish, so it was left as it is.")
        before = record["before"].encode("utf-8")
        parse(before)
        _replace(path(), before)
        undo_path().unlink()
        self._reset(before)
        return path()
