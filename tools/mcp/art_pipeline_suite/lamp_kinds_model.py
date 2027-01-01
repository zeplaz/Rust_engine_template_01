"""The game's lamp kinds for the Studio: read, check, edit, publish and draw ``lamp_kinds.ron``. No Tk here.

The rules are those of ``LampKind::check`` in ``src/render/pixel_world/power_lights/lamp_kinds.rs``: a bad row
stops the game at start, so none may be published. Publishing replaces only the changed values in the text of
the file, so comments and every other row stay byte for byte as they were.

A row is a plain dict with the names of the file. ``mount`` carries its kind in ``type``, as does each part.
"""

from __future__ import annotations

import json
import math
import re
from copy import deepcopy
from dataclasses import dataclass, field
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from rust_engine_mcp import street_lamp_document as sd
from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp.paths import repo_root
from rust_engine_mcp.street_lamp_preview import TIERS, fixture_for_state
from rust_engine_mcp.undo_document import UndoDocument

FILE = "assets/configs/lighting/lamp_kinds.ron"
SCHEMA = "artist_lamp_kinds_v1"
SIZES = ("Marker", "Small", "Normal", "Large", "Flood")
TECHNOLOGIES = ("Led", "Discharge")
FINISHES = ("Steel", "Concrete", "Dark", "Lit")
MEASURES = ("bulb_half", "halo_r", "pool_r", "lumens", "range")
FACTORS = ("brightness", "reach", "glow")
TILE_M = 16.0  # Also the metres of one display unit, in which the file gives a lamp's range.


def path() -> Path:
    return repo_root() / FILE


def draft_path() -> Path:
    return sd.drafts_root() / "kinds.json"


def undo_path() -> Path:
    return sd.drafts_root() / "kinds_last_publish.json"


# ---- reading RON, with the place of every value -------------------------------------------------


class Node:
    """One value of the file: its span in the text, and its fields, items or plain value."""

    __slots__ = ("start", "end", "tag", "value", "fields", "items")

    def __init__(self, start, tag=None):
        self.start, self.end, self.tag = start, start, tag
        self.value = self.fields = self.items = None


_SKIP = re.compile(r"(?:\s+|//[^\n]*)+")
_NUMBER = re.compile(r"[+-]?(?:\d[\d_]*(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?")
_WORD = re.compile(r"[A-Za-z_]\w*")
_STRING = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S)
_ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0"}


class _Reader:
    def __init__(self, text):
        self.text, self.at = text, 0

    def fail(self, what):
        raise ValueError(f"line {self.text.count(chr(10), 0, self.at) + 1}: {what}")

    def skip(self):
        while True:
            if found := _SKIP.match(self.text, self.at):
                self.at = found.end()
            if not self.text.startswith("/*", self.at):
                return
            depth, self.at = 1, self.at + 2
            while depth:  # RON comments nest.
                found = re.compile(r"/\*|\*/").search(self.text, self.at)
                if found is None:
                    self.fail("a comment has no end")
                depth += 1 if found[0] == "/*" else -1
                self.at = found.end()

    def take(self, sign):
        self.skip()
        if self.text.startswith(sign, self.at):
            self.at += len(sign)
            return True
        return False

    def read(self) -> Node:
        node = self.node()
        self.skip()
        if self.at != len(self.text):
            self.fail("there is something after the end of the table")
        return node

    def node(self) -> Node:
        self.skip()
        node = Node(self.at)
        if found := _STRING.match(self.text, self.at):
            self.at = found.end()
            node.value = re.sub(r"\\(?:u\{([0-9a-fA-F]+)\}|(.))", self._escape, found[1], flags=re.S)
        elif found := _NUMBER.match(self.text, self.at):
            self.at = found.end()
            node.value = float(found[0].replace("_", ""))
        elif found := _WORD.match(self.text, self.at):
            self.at = found.end()
            node.tag = node.value = found[0]
            if node.tag in ("true", "false"):
                node.value = node.tag == "true"
            elif self.text.startswith("(", self.at):
                node.value = None
                self.inside(node)
        elif self.text.startswith("(", self.at):
            self.inside(node)
        elif self.text.startswith("[", self.at):
            self.at += 1
            node.items = self.rows("]")
        else:
            self.fail("a value is missing")
        node.end = self.at
        return node

    def _escape(self, found):
        return chr(int(found[1], 16)) if found[1] else _ESCAPES.get(found[2], found[2])

    def rows(self, close):
        out = []
        while not self.take(close):
            out.append(self.node())
            if not self.take(","):
                if not self.take(close):
                    self.fail(f"',' or '{close}' is missing")
                break
        return out

    def inside(self, node):
        """``(key: value, ...)`` or ``(value, ...)``."""
        self.at += 1
        self.skip()
        if not re.compile(r"[A-Za-z_]\w*\s*:").match(self.text, self.at):
            node.items = self.rows(")")
            return
        node.fields = {}
        while not self.take(")"):
            key = _WORD.match(self.text, self.at)
            if key is None:
                self.fail("a field name is missing")
            self.at = key.end()
            if key[0] in node.fields:
                self.fail(f"{key[0]} is given twice")
            if not self.take(":"):
                self.fail(f"':' is missing after {key[0]}")
            node.fields[key[0]] = self.node()
            if not self.take(","):
                if not self.take(")"):
                    self.fail("',' or ')' is missing")
                break


def _need(ok, what):
    if not ok:
        raise ValueError(what)


def _struct(node, what, required, optional=()):
    _need(node.fields is not None, f"{what} has no named values")
    for key in node.fields:
        _need(key in required or key in optional, f"{what} has no field called {key}")
    for key in required:
        _need(key in node.fields, f"{what} needs {key}")
    return node.fields


def _number(node, what):
    _need(type(node.value) is float, f"{what} must be a number")
    return node.value


def _word(node, what, choices):
    _need(node.tag in choices and node.items is None and node.fields is None, f"{what} must be {' or '.join(choices)}")
    return node.tag


def _string(node, what):
    _need(isinstance(node.value, str) and node.tag is None, f"{what} must be in quotes")
    return node.value


def _point(node, what):
    _need(node.tag is None and node.items is not None and len(node.items) == 3, f"{what} needs three numbers")
    return [_number(item, what) for item in node.items]


def _inner(node):
    """What stands in ``Some(...)``."""
    _need(node.tag == "Some" and node.items is not None and len(node.items) == 1, "beam must be Some((...)) or None")
    return node.items[0]


def _row(node) -> dict:
    f = _struct(node, "the row", ("id", "name", "size", "technology", "mount", "parts"), (*FACTORS, "beam"))
    row = dict(id=_string(f["id"], "id"), name=_string(f["name"], "name"), size=_word(f["size"], "size", SIZES),
               technology=_word(f["technology"], "technology", TECHNOLOGIES))
    row.update({key: _number(f[key], key) if key in f else 1.0 for key in FACTORS})
    row["beam"] = None
    if "beam" in f and f["beam"].value != "None":
        beam = _struct(_inner(f["beam"]), "beam", ("out", "up", "half_angle_deg"))
        row["beam"] = {key: _number(value, f"beam {key}") for key, value in beam.items()}
    mount = f["mount"]
    if mount.tag == "Road":
        m = _struct(mount, "Road", ("spacing_m", "on_from_night", "colour", "heads"), ("middle",))
        _need(m["heads"].items is not None, "heads must be a list")
        _need("middle" not in m or type(m["middle"].value) is bool, "middle must be true or false")
        row["mount"] = dict(type="Road", spacing_m=_number(m["spacing_m"], "spacing_m"),
                            on_from_night=_number(m["on_from_night"], "on_from_night"),
                            colour=_string(m["colour"], "colour"),
                            heads=[_point(head, "a head") for head in m["heads"].items],
                            middle="middle" in m and m["middle"].value)
    else:
        row["mount"] = dict(type=_word(mount, "mount", ("Wall",)))
    _need(f["parts"].items is not None, "parts must be a list")
    row["parts"] = [_part(part) for part in f["parts"].items]
    return row


def _part(node) -> dict:
    _need(node.tag in ("Box", "Round"), "a part must be a Box or a Round")
    sizes = ("size",) if node.tag == "Box" else ("across", "tall")
    f = _struct(node, node.tag, ("at", *sizes, "finish"))
    part = dict(type=node.tag, at=_point(f["at"], "at"))
    part.update({key: _point(f[key], key) if key == "size" else _number(f[key], key) for key in sizes})
    return {**part, "finish": _word(f["finish"], "finish", FINISHES)}


# ---- the rules of the game ----------------------------------------------------------------------


def _between(value, low, high):
    return isinstance(value, (int, float)) and low <= value <= high  # False for a NaN.


def bounds(part) -> tuple[np.ndarray, np.ndarray]:
    """Lowest and highest corner (out, up, along), in the game's own precision."""
    at = np.array(part["at"], np.float32)
    size = np.array(part["size"] if part["type"] == "Box" else (part["across"], part["tall"], part["across"]),
                    np.float32)
    half = size * np.array((.5, 0, .5), np.float32)
    return at - half, at + half + size * np.array((0, 1, 0), np.float32)


def problem(row) -> str:
    """Why the game would refuse this row, in plain words. Empty when it would not."""
    beam, mount, wall = row["beam"], row["mount"], row["mount"]["type"] == "Wall"
    if not re.fullmatch(r"[a-z0-9_]+", row["id"]):
        return "The saved name may hold only small letters, digits and _."
    if row["id"] in TIERS:
        return "The saved name belongs to a plain road lamp. Choose another."
    if not row["name"].strip() or any(ord(c) < 32 for c in row["name"]):
        return "The lamp needs a name."
    if not _between(row["brightness"], .05, 5):
        return "Brightness must be between 5 and 500%."
    if not _between(row["reach"], .25, 3):
        return "Reach must be between 25 and 300%."
    if not _between(row["glow"], 0, 3):
        return "Glow must be between 0 and 300%."
    if beam:
        if not _between(beam["half_angle_deg"], 10, 80):
            return "Beam width must be between 20 and 160°."
        if not (_between(beam["out"], -1, 1) and _between(beam["up"], -1, 1)) or not (beam["out"] or beam["up"]):
            return "The beam must point somewhere."
        if wall and beam["out"] < .05:
            return "The beam of a wall lamp must point away from the wall."
    if not any(part["finish"] == "Lit" for part in row["parts"]):
        return "One part of the lamp must shine."
    for part in row["parts"]:
        low, high = bounds(part)
        if not (np.isfinite(low).all() and np.isfinite(high).all() and (low < high).all()):
            return "Every part of the lamp must be larger than 0."
        if max(np.abs(low).max(), np.abs(high).max()) > 40:
            return "No part of the lamp may be more than 40 m from its foot."
    if wall:
        return ""
    if not _between(mount["spacing_m"], 5, 200):
        return "Spacing must be between 5 and 200 m."
    if not _between(mount["on_from_night"], 0, 1):
        return "Comes on at must be between 0 (day) and 1 (night)."
    if not isinstance(mount["colour"], str) or not re.fullmatch(r"#[0-9a-fA-F]{6}", mount["colour"]):
        return "The light colour must look like #ffd27a."
    if not mount["heads"]:
        return "A road lamp needs a place its light comes from."
    if not all(_between(v, -40, 40) for head in mount["heads"] for v in head) or any(h[1] <= 0 for h in mount["heads"]):
        return "The light must come from above the ground, within 40 m."
    return ""


@dataclass
class Table:
    text: str
    sizes: dict
    rows: dict  # id -> row, in the order of the file
    nodes: dict  # id -> Node


def parse(raw: bytes | str) -> Table:
    """Read the whole file and check it as the game does."""
    try:
        text = raw.decode("utf-8") if isinstance(raw, bytes) else raw
        top = _struct(_Reader(text).read(), "the table", ("sizes", "technologies", "kinds"))
        sizes = {}
        for name, node in _struct(top["sizes"], "sizes", tuple(s.lower() for s in SIZES)).items():
            values = {k: _number(v, f"{name} {k}") for k, v in _struct(node, name, MEASURES).items()}
            _need(values["bulb_half"] > 0 and all(_between(v, 0, 100_000) for v in values.values()),
                  f"size {name}: a value is out of range")
            sizes[name.capitalize()] = values
        for name, node in _struct(top["technologies"], "technologies", ("led", "discharge")).items():
            f = _struct(node, name, ("warm_up_s", "flicker"))
            _need(_between(_number(f["warm_up_s"], name), 0, 60) and _between(_number(f["flicker"], name), 0, 1),
                  f"technology {name}: a value is out of range")
        _need(top["kinds"].items is not None, "kinds must be a list")
        rows, nodes = {}, {}
        for i, node in enumerate(top["kinds"].items, 1):
            try:
                row = _row(node)
                _need(row["id"] not in rows, f"the saved name {row['id']} is used twice")
                if why := problem(row):
                    raise ValueError(f"{row['name']}: {why}")
            except ValueError as err:
                raise ValueError(f"lamp {i}: {err}") from err
            rows[row["id"]], nodes[row["id"]] = row, node
    except (ValueError, RecursionError) as err:
        raise ValueError(f"The lamp kinds file cannot be used: {err}") from err
    return Table(text, sizes, rows, nodes)


# ---- writing: only what changed -----------------------------------------------------------------


def _ron(value, key="") -> str:
    if value is None:
        return "None"
    if isinstance(value, bool):
        return str(value).lower()
    if key == "beam":
        return "Some((%s))" % ", ".join(f"{k}: {_ron(v)}" for k, v in value.items())
    if isinstance(value, str):
        return value if key in ("size", "technology") else json.dumps(value, ensure_ascii=False)
    if isinstance(value, list):
        return ("[%s]" if key == "heads" else "(%s)") % ", ".join(map(_ron, value))
    text = f"{value:.3f}".rstrip("0")
    return "0.0" if text in ("-0.", "0.") else text + "0" * text.endswith(".")


def _rounded(value):
    if isinstance(value, dict):
        return {k: _rounded(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [_rounded(v) for v in value]
    if isinstance(value, float) and math.isfinite(value):
        return round(value, 3) + 0.0
    return value


def changes_between(old, new) -> dict:
    """``{place: value}`` for everything in ``new`` that differs, e.g. ``parts.3.at`` or ``mount.colour``."""
    out = {}

    def compare(before, after, place):
        if isinstance(before, dict) and isinstance(after, dict) and before.keys() == after.keys():
            for key in before:
                compare(before[key], after[key], f"{place}.{key}" if place else key)
        elif place == "parts" and len(before) == len(after):
            for i, pair in enumerate(zip(before, after)):
                compare(*pair, f"{place}.{i}")
        elif before != after and _rounded(after) != before:
            out[place] = _rounded(after)

    compare(old, new, "")
    return out


def with_changes(row, changes) -> dict:
    row = deepcopy(row)
    for place, value in changes.items():
        *way, last = place.split(".")
        target = row
        try:
            for step in way:
                target = target[int(step) if isinstance(target, list) else step]
            if last not in target:
                raise KeyError(last)
        except (KeyError, IndexError, TypeError, ValueError) as err:
            raise ValueError(f"{row['name']}: the game file no longer has {place.replace('.', ' ')}.") from err
        target[last] = deepcopy(value)
    return row


def _row_edits(text, node, changes) -> list[tuple[int, int, str]]:
    """Text replacements that put ``changes`` into one row of the file."""
    edits, added = [], []
    for place, value in changes.items():
        steps = place.split(".")
        target = node
        for step in steps:
            if target.tag == "Some":
                target = _inner(target)
            target = target.items[int(step)] if step.isdigit() else (target.fields or {}).get(step)
            if target is None:
                break
        if target is not None:
            edits.append((target.start, target.end, _ron(value, steps[-1])))
        elif steps[-1] in (*FACTORS, "beam"):
            added.append((steps[-1], value))
        elif place == "mount.middle":
            at = node.fields["mount"].fields["colour"].end
            edits.append((at, at, f", middle: {_ron(value)}"))
        else:
            raise ValueError(f"The game file no longer has {place.replace('.', ' ')}.")
    if added:  # Fields the row left at their default go behind the ones it has.
        at = max(node.fields[k].end for k in ("size", "technology", *FACTORS) if k in node.fields)
        lead = re.search(r"[^\n]*$", text[:node.fields["id"].start])[0]
        indent = re.match(r"\s*", lead)[0] or " "
        new_line = "\r\n" if "\r\n" in text else "\n"
        added.sort(key=lambda item: (*FACTORS, "beam").index(item[0]))
        edits.append((at, at, "".join(
            f",{new_line + indent if key == 'beam' else ' '}{key}: {_ron(value, key)}" for key, value in added)))
    return edits


def _apply(text, edits, start=0) -> str:
    for a, b, new in sorted(edits, key=lambda e: e[:2], reverse=True):
        text = text[:a - start] + new + text[b - start:]
    return text


def write(table: Table, edits: dict, new: dict) -> str:
    """The file with the changes in it. ``edits`` and ``new`` are those of ``KindsDocument.value``."""
    text, out = table.text, []
    for lid, changes in edits.items():
        if lid not in table.nodes:
            raise ValueError(f"The game file no longer has the lamp {lid}.")
        out += _row_edits(text, table.nodes[lid], changes)
    copies = {}
    for lid, made in new.items():
        if lid in table.rows:
            raise ValueError(f"The game file already has a lamp with the saved name {lid}.")
        node = table.nodes.get(made["from"])
        if node is None:
            raise ValueError(f"The game file no longer has the lamp {made['from']}, from which this one was made.")
        copies.setdefault(made["from"], []).append(
            _apply(text[node.start:node.end], _row_edits(text, node, made["edits"]), node.start))
    for base, rows in copies.items():
        node = table.nodes[base]
        reader = _Reader(text)
        reader.at = node.end
        comma = reader.take(",")
        at = reader.at if comma else node.end
        if not comma:
            out.append((at, at, ","))
        rest = re.compile(r"[ \t]*//[^\n]*").match(text, at)  # A note behind the row stays with it.
        at = rest.end() - rest[0].endswith("\r") if rest else at
        indent = re.search(r"[^\n]*$", text[:node.start])[0]
        lead = ("\r\n" if "\r\n" in text else "\n") + indent if not indent.strip() else " "
        out.append((at, at + 0, "".join(f"{lead}{row}," for row in rows)))
    # Two insertions at one place keep their order: the comma was put down first.
    merged = {}
    for a, b, words in out:
        merged[a, b] = merged.get((a, b), "") + words
    return _apply(text, [(a, b, words) for (a, b), words in merged.items()])


class KindsDocument(UndoDocument):
    """``value`` holds only what this work changes, by place, so it also fits a newer file.

    ``{"edits": {id: {place: value}}, "new": {id: {"from": id in the game, "edits": {place: value}}}}``
    """

    def __init__(self, raw: bytes, *, value: dict | None = None, source: str | None = None):
        self.table = parse(raw)
        super().__init__(value or {"edits": {}, "new": {}})
        self.source = source or vd._sha(raw)
        self.rows()  # A draft that no longer fits is found here.
        self._saved = deepcopy(self.value)

    @classmethod
    def open(cls) -> "KindsDocument":
        """The game's file with the saved draft on it."""
        raw = path().read_bytes()
        if not draft_path().is_file():
            return cls(raw)
        try:
            saved = json.loads(draft_path().read_text(encoding="utf-8"))
            _need(saved["schema"] == SCHEMA, "")
            return cls(raw, value=dict(edits=saved["edits"], new=saved["new"]), source=saved["source"])
        except (ValueError, KeyError, TypeError, AttributeError) as err:
            raise ValueError(f"The draft of the lamp kinds does not fit: {draft_path().name}. {err}".strip()) from err

    def base(self, lid) -> dict:
        """The row in the game: its own, or for a new lamp the one it was made from."""
        made = self.value["new"].get(lid)
        name = made["from"] if made else lid
        if name not in self.table.rows:
            raise ValueError(f"The game file has no lamp {name}.")
        return self.table.rows[name]

    def row(self, lid) -> dict:
        made = self.value["new"].get(lid)
        return with_changes(self.base(lid), made["edits"] if made else self.value["edits"].get(lid, {}))

    def rows(self) -> dict[str, dict]:
        """Every kind as it would be published, each new one behind the one it was made from."""
        out = {}
        for lid in (*self.table.rows, *self.value["edits"], *self.value["new"]):
            if lid in out:
                continue
            out[lid] = self.row(lid)
            out.update({n: self.row(n) for n, made in self.value["new"].items() if made["from"] == lid})
        return out

    def is_new(self, lid) -> bool:
        return lid in self.value["new"]

    def changed(self, lid) -> bool:
        return self.is_new(lid) or lid in self.value["edits"]

    def edit(self, lid, mutate, *, merge=None) -> bool:
        """Run ``mutate(row)`` on one lamp as one undo step. It may refuse with a ValueError."""
        row = self.row(lid)
        mutate(row)
        found = changes_between(self.base(lid), row)

        def store(value):
            if lid in value["new"]:
                value["new"][lid]["edits"] = found
            elif found:
                value["edits"][lid] = found
            else:
                value["edits"].pop(lid, None)
        return self.change(store, merge=merge)

    def copy(self, lid, name: str) -> str:
        """A new kind that starts as ``lid`` looks now. Returns its id, which saved games will hold."""
        name = name.strip()
        _need(name, "The lamp needs a name.")
        rows = self.rows()
        _need(name.lower() not in {row["name"].lower() for row in rows.values()}, f"There is already a lamp called {name}.")
        stem = re.sub(r"[^a-z0-9]+", "_", name.lower()).strip("_") or "lamp"
        new, n = stem, 2
        while new in rows or new in TIERS:
            new, n = f"{stem}_{n}", n + 1
        base = self.base(lid)
        row = {**rows[lid], "id": new, "name": name}
        self.change(lambda value: value["new"].update(
            {new: {"from": base["id"], "edits": changes_between(base, row)}}))
        return new

    def reset(self, lid) -> bool:
        """Put one kind back as the game has it. A new kind goes away."""
        return self.change(lambda value: (value["edits"].pop(lid, None), value["new"].pop(lid, None)))

    @property
    def dirty(self) -> bool:
        return self.value != self._saved

    @property
    def changed_elsewhere(self) -> bool:
        return not path().is_file() or vd._sha(path().read_bytes()) != self.source

    def changes(self) -> int:
        return sum(map(len, self.value["edits"].values())) + len(self.value["new"])

    def problems(self) -> list[str]:
        return [f"{row['name'] or lid}: {why}" for lid, row in self.rows().items()
                if self.changed(lid) and (why := problem(row))]

    def save_draft(self) -> Path:
        vd._write(draft_path(), json.dumps(dict(schema=SCHEMA, source=self.source, **self.value), indent=2) + "\n")
        self._saved = deepcopy(self.value)
        return draft_path()

    def publish(self, *, replace_newer: bool = False) -> Path:
        """Write the game's file in one step, keeping what it held for one undo."""
        _need(self.changes(), "Nothing has changed, so there is nothing to publish.")
        if found := self.problems():
            raise ValueError("\n".join(found))
        if self.changed_elsewhere and not replace_newer:
            raise ValueError("The lamp kinds file changed after this work started.")
        before = path().read_bytes()
        after = write(parse(before), **self.value).encode("utf-8")
        parse(after)  # What is written is checked once more as the game would read it.
        vd._write(undo_path(), json.dumps(dict(before=before.decode("utf-8"), after=vd._sha(after))) + "\n")
        sd._replace(path(), after)
        self._reset(after)
        return path()

    def _reset(self, raw: bytes) -> None:
        draft_path().unlink(missing_ok=True)
        self.__init__(raw)

    def can_undo_publish(self) -> bool:
        return undo_path().is_file()

    def undo_publish(self) -> Path:
        """Put back the file as it was before the last publish, unless something else changed it since."""
        _need(self.can_undo_publish(), "There is no publish to undo.")
        record = json.loads(undo_path().read_text(encoding="utf-8"))
        _need(vd._sha(path().read_bytes()) == record.get("after"),
              "The lamp kinds file changed after that publish, so it was left as it is.")
        before = record["before"].encode("utf-8")
        parse(before)
        sd._replace(path(), before)
        undo_path().unlink()
        self._reset(before)
        return path()


# ---- shaping ------------------------------------------------------------------------------------


def height(row) -> float:
    return max(float(bounds(part)[1][1]) for part in row["parts"])


def _tall(part):
    return part["size"][1] if part["type"] == "Box" else part["tall"]


def _post(row) -> list[dict]:
    """The parts of the post: standing on one spot, one on top of the other, from the ground up."""
    solid = [p for p in row["parts"] if p["finish"] != "Lit"]
    tallest = max(solid or row["parts"], key=_tall)
    spot = tallest["at"][0], tallest["at"][2]
    out, top = [], 0.0
    for part in sorted(solid, key=lambda p: p["at"][1]):
        if (part["at"][0], part["at"][2]) == spot and abs(part["at"][1] - top) < .01:
            out.append(part)
            top = part["at"][1] + _tall(part)
    return out


def _post_top(row) -> float:
    return max((p["at"][1] + _tall(p) for p in _post(row)), default=0.0)


def lowest(row) -> float | None:
    """How low the lamp can be made; None when it has no post to shorten."""
    top = _post_top(row)
    return round(height(row) - top + max(.3, top * .1), 2) if top > 0 else None


def set_height(row, metres: float) -> None:
    """Stretch the post; the head and arms keep their size and move with its top."""
    low = lowest(row)
    _need(low is not None, "This lamp has no post, so its height cannot be changed.")
    _need(metres >= low - 1e-6, f"Height cannot be below {low:g} m for this lamp.")
    top, post = _post_top(row), _post(row)
    more = metres - height(row)
    k = (top + more) / top
    for part in row["parts"]:
        at = part["at"]
        if any(part is p for p in post):
            foot, end = round(at[1] * k, 3), round((at[1] + _tall(part)) * k, 3)
            at[1] = foot
            if part["type"] == "Box":
                part["size"][1] = end - foot
            else:
                part["tall"] = end - foot
        else:
            at[1] = at[1] + more if at[1] >= top / 2 else at[1] * k
    for head in row["mount"].get("heads", ()):
        head[1] = head[1] + more if head[1] >= top / 2 else head[1] * k


def arm(row) -> float:
    """How far the light stands out from the post (m)."""
    return max((abs(head[i]) for head in row["mount"].get("heads", ()) for i in (0, 2)), default=0.0)


def set_arm(row, metres: float) -> None:
    """Move the heads out or in; the arms reach them, the post stays."""
    now = arm(row)
    _need(now >= .5, "This lamp has no arm.")
    _need(.5 <= metres <= 12, "Arm must be between 0.5 and 12 m.")
    more, post = metres - now, _post(row)
    core = max((float(bounds(p)[1][0] - bounds(p)[0][0]) / 2 for p in post), default=.1) + .05
    for axis in (0, 2):
        if max(abs(head[axis]) for head in row["mount"]["heads"]) < .05:
            continue
        for part in row["parts"]:
            if any(part is p for p in post):
                continue
            low, high = (float(b[axis]) for b in bounds(part))
            if low > core or high < -core:  # A head out on the arm moves as it is.
                part["at"][axis] += more if low > core else -more
            elif part["type"] == "Round":
                if axis == 0 and high > core:
                    part["across"] += 2 * more
            else:  # What reaches from the post gets longer, on the sides where it does.
                low -= more * (low < -core)
                high += more * (high > core)
                part["at"][axis], part["size"][axis] = (low + high) / 2, high - low
        for head in row["mount"]["heads"]:
            head[axis] *= metres / now


def post_width(row) -> float | None:
    """Width of the post's longest piece (m)."""
    post = _post(row)
    if not post:
        return None
    main = max(post, key=_tall)
    return main["size"][0] if main["type"] == "Box" else main["across"]


def set_post_width(row, metres: float) -> None:
    now = post_width(row)
    _need(now, "This lamp has no post.")
    _need(.03 <= metres <= 3, "Post width must be between 0.03 and 3 m.")
    for part in _post(row):
        if part["type"] == "Box":
            part["size"] = [part["size"][0] * metres / now, part["size"][1], part["size"][2] * metres / now]
        else:
            part["across"] *= metres / now


def extent(row) -> float:
    """Longest side of the whole fitting (m)."""
    pairs = [bounds(part) for part in row["parts"]]
    return float((np.max([b for _, b in pairs], 0) - np.min([a for a, _ in pairs], 0)).max())


def set_extent(row, metres: float) -> None:
    """Make a wall fitting larger or smaller as a whole."""
    _need(.05 <= metres <= 6, "Fitting size must be between 0.05 and 6 m.")
    k = metres / extent(row)
    for part in row["parts"]:
        for key in ("at", "size"):
            if key in part:
                part[key] = [v * k for v in part[key]]
        for key in ("across", "tall"):
            if key in part:
                part[key] *= k


def tilt(beam) -> float:
    """0 shines straight down, 90 level over the road or off the wall, 180 straight up; below 0 backwards."""
    return math.degrees(math.atan2(beam["out"], -beam["up"])) + 0.0


def set_tilt(row, degrees: float) -> None:
    _need(_between(degrees, -180, 180), "Beam tilt must be between -180 and 180°.")
    out, up = math.sin(math.radians(degrees)), -math.cos(math.radians(degrees))
    most = max(abs(out), abs(up))
    row["beam"].update(out=round(out / most, 3) + 0.0, up=round(up / most, 3) + 0.0)


def set_aimed(row, aimed: bool) -> None:
    wall = row["mount"]["type"] == "Wall"
    row["beam"] = dict(out=1.0 if wall else 0.0, up=-.6 if wall else -1.0, half_angle_deg=72.0) if aimed else None


def plain_row(tier: str, style: dict, sizes: dict) -> dict:
    """A plain road lamp as the game builds it (``push_lamp``): a post with a large bulb on top."""
    bulb, normal = float(style.get("bulb_half", .07)) * TILE_M, sizes["Normal"]
    tall = min(max(float(style.get("pole_h_m", 6.0)), .22 * TILE_M), 1.4 * TILE_M)
    post = max(bulb * .3, .02 * TILE_M)
    return dict(id=tier, name=tier, size="Normal", technology="Led", brightness=1.0, reach=1.0, beam=None,
                glow=float(style.get("bulb_half", .07)) / normal["bulb_half"],
                mount=dict(type="Road", spacing_m=float(style.get("spacing_m", 30)), middle=False,
                           on_from_night=float(style.get("on_from_night", .25)),
                           colour=style.get("colour", "#ffd27a"), heads=[[0.0, tall + bulb, 0.0]]),
                parts=[dict(type="Box", at=[0.0, 0.0, 0.0], size=[2 * post, tall, 2 * post], finish="Steel"),
                       dict(type="Box", at=[0.0, tall, 0.0], size=[2 * bulb] * 3, finish="Lit")])


# ---- pictures -----------------------------------------------------------------------------------
# World axes here are (out over the road, along it, up), in metres, with the lamp's foot at 0.

COLOURS = dict(Steel=(.30, .30, .32), Concrete=(.52, .51, .48), Dark=(.10, .10, .11), Burnt=(.16, .13, .11),
               Person=(.42, .46, .55), Skin=(.62, .50, .42))
WARM = (1.0, .84, .46)  # LAMP_WARM of the game.
NIGHT, DAY = np.array((.17, .20, .29)), np.array((.62, .66, .72))
SUN, SUN_COLOUR = np.array((.45, -.55, .70)) / np.linalg.norm((.45, -.55, .70)), np.array((.62, .58, .50))
FULL_LUX = 2600.0  # Light on a surface that shows its full colour at night.
WALL_TOP = 4.6
PERSON = (  # 1.75 m tall.
    dict(type="Box", at=[0, 0, -.1], size=[.16, .84, .15], finish="Person"),
    dict(type="Box", at=[0, 0, .1], size=[.16, .84, .15], finish="Person"),
    dict(type="Box", at=[0, .84, 0], size=[.24, .62, .44], finish="Person"),
    dict(type="Round", at=[0, 1.5, 0], across=.22, tall=.25, finish="Skin"))


@dataclass(frozen=True)
class View:
    night: float = 1.0
    state: str = "intact_night"  # One of STATES of street_lamp_preview, or "short" or "dark".
    street: bool = False  # Far enough away to see the next lamps.
    zoom: float = 1.0
    yaw: float = 38.0
    pitch: float = 32.0
    beam: bool = True
    hang: float = 2.2  # Height of a wall lamp, in this picture only.
    punched: frozenset = field(default_factory=frozenset)


class _Camera:
    def __init__(self, yaw, pitch):
        yaw, pitch = math.radians(yaw), math.radians(pitch)
        away = np.array((-math.sin(yaw), math.cos(yaw), 0.0))
        self.right = np.array((math.cos(yaw), math.sin(yaw), 0.0))
        self.sin, self.cos = math.sin(pitch), math.cos(pitch)
        self.away = away
        self.down = -(away * self.sin + np.array((0, 0, self.cos)))
        self.near = np.array((0, 0, self.sin)) - away * self.cos
        self.scale, self.origin = 1.0, np.zeros(2)

    def flat(self, points):
        points = np.asarray(points, float)
        return np.stack([points @ self.right, points @ self.down], -1) * self.scale + self.origin

    def place(self, scale, centre, at):
        self.scale = scale
        self.origin = np.zeros(2)
        self.origin = np.asarray(at, float) - self.flat(centre)


def _faces(parts):
    """Corners (n, 4, 3), normals and finish of each side and top, as ``push_block`` of the game makes them."""
    quads, normals, finish = [], [], []
    for part in parts:
        (x0, z0, y0), (x1, z1, y1) = bounds(part)
        if part["type"] == "Round":
            turn = (np.arange(8) + .5) * math.pi / 4
            ring = np.stack([(x0 + x1) / 2 + np.cos(turn) * (x1 - x0) / 2, (y0 + y1) / 2 + np.sin(turn) * (x1 - x0) / 2], 1)
        else:
            ring = np.array([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], float)
        for i in range(1, len(ring) - 1, 2):
            quads.append([(*ring[j], z1) for j in (0, i, i + 1, i + 2)])
            normals.append((0, 0, 1))
        for i, a in enumerate(ring):
            b = ring[(i + 1) % len(ring)]
            side = np.array((b[1] - a[1], a[0] - b[0]))
            quads.append([(*a, z0), (*b, z0), (*b, z1), (*a, z1)])
            normals.append((*(side / (np.linalg.norm(side) or 1)), 0))
        finish += [part["finish"]] * (len(quads) - len(finish))
    return np.array(quads, float), np.array(normals, float), finish


def rgb(colour) -> np.ndarray:
    """A colour as the game reads it; warm white while the text cannot be read."""
    found = re.fullmatch(r"#?([0-9a-fA-F]{6})", str(colour).strip())
    return np.array([int(found[1][i:i + 2], 16) / 255 for i in (0, 2, 4)] if found else WARM)


def dusk(night: float) -> float:
    t = min(max((night - .25) / .45, 0), 1)
    return t * t * (3 - 2 * t)


def _lamp_light(points, normals, lights):
    """Lamp light on points: the inverse square, cone and range of the game's own lights."""
    out = np.zeros(points.shape, points.dtype)
    for at, aim, half, lumens, reach, colour in lights:
        way = points - at
        far2 = np.maximum((way * way).sum(-1), .09)
        way /= np.sqrt(far2)[..., None]
        power = lumens * TILE_M ** 2 / (4 * math.pi) / far2
        power *= np.maximum(1 - (far2 / reach ** 2) ** 2, 0) ** 2 * np.maximum(-(way * normals).sum(-1), 0)
        if aim is not None:
            inner, outer = math.cos(half / 2), math.cos(half)
            power *= np.clip((way @ aim - outer) / (inner - outer), 0, 1) ** 2
        out += (power / FULL_LUX)[..., None] * colour
    return out


def _ground(x, y, row, state):
    """Surface colours around the lamp: road, kerbs, paths and grass."""
    colour = np.empty((*x.shape, 3), np.float32)
    colour[:] = (.15, .19, .12)
    road = {"washed_out": (.30, .24, .16), "fallen": (.30, .24, .16), "flooded": (.10, .20, .32)}.get(state, (.20, .20, .22))
    line = (.55, .55, .52) if state not in ("washed_out", "fallen", "flooded") else road
    if row["mount"]["type"] == "Wall":
        colour[x < 6] = (.33, .33, .32)
        colour[(x < 6) & ((np.mod(x, 1.5) < .04) | (np.mod(y, 1.5) < .04))] = (.25, .25, .25)
        return colour
    across = np.abs(x) if row["mount"].get("middle") else x
    colour[(across > -2.6) & (across < 12.0)] = (.34, .34, .33)
    if row["mount"].get("middle"):
        colour[across < 1.5] = (.17, .21, .13)
    lane = across - 1.5
    colour[(lane > -.25) & (lane < 8.25)] = (.46, .46, .44)
    colour[(lane > 0) & (lane < 8)] = road
    colour[(np.abs(lane - 4) < .07) & (np.mod(y, 6) < 3)] = line
    colour[(np.abs(lane - .3) < .05) | (np.abs(lane - 7.7) < .05)] = line
    return colour


def _wall(y, z):
    """Raw concrete with its board marks, and a door for scale."""
    colour = np.empty((*y.shape, 3), np.float32)
    colour[:] = (.44, .43, .41)
    colour[(np.mod(z, .6) < .025) | (np.mod(y + .9, 2.4) < .03)] = (.34, .33, .32)
    colour[(y > .75) & (y < 1.85) & (z < 2.15)] = (.24, .24, .23)
    colour[(y > .82) & (y < 1.78) & (z < 2.08)] = (.19, .25, .30)
    return colour


def _person_at(row):
    if row["mount"]["type"] == "Wall":
        return np.array((1.1, -1.0, 0))
    return np.array((0, 2.0, 0)) if row["mount"].get("middle") else np.array((-.5, 1.7, 0))


def _gap(row):
    return max(min(float(row["mount"]["spacing_m"]), 1e4), 5) if row["mount"]["type"] == "Road" else 0


def _frame(camera, rows, view, size):
    """Put the camera where the lamp and the person fill the picture, or where the next lamps show too."""
    wide, tall = size
    points = []
    for row in rows:
        shape = _faces(row["parts"])[0].reshape(-1, 3)
        if row["mount"]["type"] == "Wall":
            shape = np.concatenate([shape + (0, 0, view.hang), [(0, 2.4, 0), (0, -1.8, 2.8), (2.2, 0, 0)]])
        elif view.street:
            shape = np.concatenate([shape + (0, i * _gap(row), 0) for i in (-1, 0, 1)])
        points += [shape, _faces(PERSON)[0].reshape(-1, 3) + _person_at(row)]
    flat = camera.flat(np.concatenate(points))
    low, high = flat.min(0), flat.max(0)
    room = 1.2 + .1 * (high - low)
    scale = float(min((np.array(size) - 8) / (high - low + room)))
    camera.place(scale * view.zoom, np.zeros(3), (0, 0))
    camera.origin = np.array((wide, tall)) / 2 - (low + high) / 2 * camera.scale


def _lights_of(row, sizes, view, feet, colour):
    """``(fixture, level)`` of each lamp and the lights they throw, by the rules of the game."""
    m, lights, looks = sizes[row["size"]], [], []
    night_k = .18 + .82 * dusk(view.night)
    wall = row["mount"]["type"] == "Wall"
    dark_enough = wall or view.night >= row["mount"]["on_from_night"]
    for i, foot in feet:
        fixture = fixture_for_state(view.state, i, tuple(view.punched))
        level = .35 if view.state == "short" else 1.0
        if fixture != "standing_lit" or view.state == "dark" or not dark_enough:
            level = 0.0
        looks.append((fixture, level))
        if level and m["lumens"] and night_k > .4:
            at = _first_light(row)
            aim = None
            if row["beam"]:
                aim = np.array((row["beam"]["out"], 0, row["beam"]["up"]), float)
                aim /= np.linalg.norm(aim) or 1
            half = math.radians(row["beam"]["half_angle_deg"]) if row["beam"] else 0
            lights.append((foot + at, aim, half, m["lumens"] * row["brightness"] * level * night_k,
                           max(m["range"] * row["reach"] * TILE_M, .1), colour))
    return looks, lights, night_k


def _first_light(row):
    if row["mount"]["type"] == "Road":
        out, up, along = row["mount"]["heads"][0]
        return np.array((out, along, up), float)
    lit = [bounds(p) for p in row["parts"] if p["finish"] == "Lit"]
    low, high = lit[0]
    return np.array((high[0] + .05, (low[2] + high[2]) / 2, (low[1] + high[1]) / 2), float)


def _puff(picture, camera, centre, radius, strength, colour, flat=True):
    """A soft flat disc of light, added to the picture."""
    x, y = camera.flat(centre)
    rx, ry = radius * camera.scale, radius * camera.scale * (max(camera.sin, .25) if flat else 1)
    tall, wide = picture.shape[:2]
    x0, x1 = max(int(x - rx), 0), min(int(x + rx) + 2, wide)
    y0, y1 = max(int(y - ry), 0), min(int(y + ry) + 2, tall)
    if x0 >= x1 or y0 >= y1 or radius <= 0:
        return
    dx = ((np.arange(x0, x1, dtype=np.float32) - x) / rx)[None]
    dy = ((np.arange(y0, y1, dtype=np.float32) - y) / ry)[:, None]
    soft = np.maximum(1 - np.sqrt(dx * dx + dy * dy), 0) ** 2
    picture[y0:y1, x0:x1] += (soft * strength)[..., None] * np.asarray(colour, np.float32)


def scene(row, sizes, size, view=View(), *, frame_with=(), fine=True):
    """``(picture, lamps)``: the lamp on its road or wall, and ``(number, box on screen)`` of each lamp drawn.

    ``frame_with`` holds further rows that must fit, so two pictures side by side keep one scale.
    """
    if fine is False:  # A quick picture while something is being dragged.
        half = max(size[0] // 2, 1), max(size[1] // 2, 1)
        image, lamps = scene(row, sizes, half, view, frame_with=frame_with, fine=None)
        return image.resize(size, Image.Resampling.BILINEAR), lamps
    wide, tall = size
    wall = row["mount"]["type"] == "Wall"
    camera = _Camera(min(max(view.yaw, 25), 155) if wall else view.yaw, view.pitch)
    _frame(camera, (row, *frame_with), view, size)
    colour = np.array(WARM) if wall else rgb(row["mount"]["colour"])
    day = 1 - min(max(view.night, 0), 1)
    feet = [(i, np.array((0, i * _gap(row), view.hang if wall else 0.0))) for i in ((0,) if wall else range(-3, 4))]
    looks, lights, night_k = _lights_of(row, sizes, view, feet, colour)

    # Ground and wall: surface at full size, light at a third of it.
    def surface(step):
        x = (np.arange(0, wide + step - 1, step, dtype=np.float32) + .5 - camera.origin[0]) / camera.scale
        y = (np.arange(0, tall + step - 1, step, dtype=np.float32) + .5 - camera.origin[1]) / camera.scale
        side, down = np.meshgrid(x, y)
        away = -down / camera.sin
        ground = side[..., None] * camera.right[:2] + away[..., None] * camera.away[:2]
        points = np.concatenate([ground, np.zeros_like(side)[..., None]], -1).astype(np.float32)
        if not wall:
            return points, None
        along = side / camera.right[1]
        up = (-down - along * camera.away[1] * camera.sin) / camera.cos
        on = (up >= 0) & (up <= WALL_TOP)
        points[on] = np.stack([np.zeros_like(up), along, up], -1)[on]
        return points, (on, (up > WALL_TOP))

    points, where = surface(1)
    albedo = _ground(points[..., 0], points[..., 1], row, view.state)
    if wall:
        albedo[where[0]] = _wall(points[..., 1], points[..., 2])[where[0]]
    coarse, where3 = surface(3)
    normal = np.zeros(coarse.shape)
    normal[..., 2] = 1
    if wall:
        normal[where3[0]] = (1, 0, 0)
    thrown = _lamp_light(coarse, normal, lights)
    channels = [Image.fromarray(thrown[..., i].astype(np.float32)).resize((wide, tall), Image.Resampling.BILINEAR)
                for i in range(3)]
    sun = np.full((tall, wide), SUN[2], np.float32)
    if wall:
        sun[where[0]] = SUN[0]

    shape, shape_normals, finish = _faces(row["parts"])
    quads, normals, colours, names = [], [], [], []
    standing = [(n, foot, look) for (n, foot), look in zip(feet, looks) if look[0] != "gone"]
    for n, foot, (fixture, level) in standing:
        quads.append(shape + foot)
        normals.append(shape_normals)
        names += [f"lamp {n}"] * len(shape)
        for part in finish:
            lit = part == "Lit"
            if fixture == "burnt_out":
                colours.append((*COLOURS["Burnt"], 0))
            elif lit and level:
                colours.append((*(colour * level), 1))
            else:
                colours.append((*(COLOURS["Dark"] if lit else COLOURS[part]), 0))
    person, person_normals, clothes = _faces(PERSON)
    quads.append(person + _person_at(row))
    normals.append(person_normals)
    names += ["person"] * len(person)
    colours += [(*COLOURS[c], 0) for c in clothes]
    quads, normals = np.concatenate(quads), np.concatenate(normals)
    colours = np.array(colours, float)

    if day > .05:  # Shadows on the ground.
        shade = Image.new("L", (wide, tall))
        pen = ImageDraw.Draw(shade)
        flat = quads - SUN * (quads[..., 2:] / SUN[2])
        if wall:
            flat = flat[-len(person):]
        for quad in camera.flat(flat).tolist():
            pen.polygon([tuple(p) for p in quad], fill=255)
        dark = np.asarray(shade, np.float32) / 255
        sun *= 1 - .85 * (dark * ~where[0] if wall else dark)
    base = (NIGHT + (DAY - NIGHT) * day).astype(np.float32)
    picture = np.stack([albedo[..., i] * (base[i] + sun * SUN_COLOUR[i] * day * 1.1 + np.asarray(channels[i]))
                        for i in range(3)], -1)
    if wall:
        picture[where[1]] = np.array((.02, .025, .04)) + np.array((.42, .50, .58)) * day

    m = sizes[row["size"]]
    lit_lamps = [(foot, level) for _, foot, (_, level) in standing if level]
    for foot, level in lit_lamps:  # The pool the game lays on the ground under each lamp.
        if not wall:
            middle = np.mean(row["mount"]["heads"], 0)
            _puff(picture, camera, foot + (middle[0], middle[2], 0), m["pool_r"] * row["reach"] * TILE_M,
                  .30 * level * night_k, colour)

    # Solid parts, depth tested, drawn larger and made smaller again for smooth edges.
    seen = normals @ camera.near > 1e-6
    quads, normals, colours = quads[seen], normals[seen], colours[seen]
    light = base + np.maximum(normals @ SUN, 0)[:, None] * SUN_COLOUR * day * 1.1
    light = light + _lamp_light(quads.mean(1), normals, lights)
    shown = np.where(colours[:, 3:] > 0, colours[:, :3] * (1 - .35 * day), colours[:, :3] * light)
    shown = np.rint(255 * np.clip(shown, 0, 1)).astype(int).tolist()
    points3 = np.concatenate([camera.flat(quads), (quads @ camera.near)[..., None]], -1)
    more = 2 if fine else 1
    corner = np.maximum(np.floor(points3[..., :2].min((0, 1))), 0).astype(int)
    far = np.minimum(np.ceil(points3[..., :2].max((0, 1))) + 1, (wide, tall)).astype(int)
    box = np.maximum(far - corner, 1)  # Only the part of the picture that holds something.
    points3[..., :2] = (points3[..., :2] - corner) * more
    names = [n for n, keep in zip(names, seen) if keep]
    solid, _ = vd.render([(p, tuple(c), n) for p, c, n in zip(points3, shown, names)], tuple((box * more).tolist()), (0, 0), 1)
    solid = solid.astype(np.float32) / 255
    solid[..., :3] *= solid[..., 3:]
    if more > 1:
        solid = (solid[::2, ::2] + solid[1::2, ::2] + solid[::2, 1::2] + solid[1::2, 1::2]) / 4
    own = np.s_[corner[1]:corner[1] + box[1], corner[0]:corner[0] + box[0]]
    if picture[own].shape == solid[..., :3].shape:  # Else all of it lies outside the picture.
        picture[own] = picture[own] * (1 - solid[..., 3:]) + solid[..., :3]

    for foot, level in lit_lamps:  # The glow round each head.
        heads = row["mount"].get("heads") if not wall else None
        spots = [(h[0], h[2], h[1] + .3) for h in heads] if heads else [_first_light(row)]
        for spot in spots:
            _puff(picture, camera, foot + np.array(spot), m["halo_r"] * row["glow"] * TILE_M * (.35 if wall else 1),
                  .8 * level * night_k, colour)
    image = Image.fromarray((255 * np.clip(picture, 0, 1)).astype(np.uint8))
    if view.beam and row["beam"] and m["lumens"]:
        own = next(((foot, look) for n, foot, look in standing if n == 0), None)
        if own and own[1][0] != "burnt_out":
            image = _draw_beam(image, camera, row, own[0], m, colour, wall, fine)
    boxes = []
    for n, foot, _ in standing:
        flat = camera.flat(shape + foot).reshape(-1, 2)
        low, high = flat.min(0), flat.max(0)
        if (high > 0).all() and (low < (wide, tall)).all():
            boxes.append((n, (*low.tolist(), *high.tolist())))
    return image, boxes


def beam_edge(row, sizes, at, wall=False) -> list[np.ndarray]:
    """Where the rim of the beam meets the ground or wall, or ends in the air at the reach of the light."""
    beam, reach = row["beam"], max(sizes["range"] * row["reach"] * TILE_M, .1)
    aim = np.array((beam["out"], 0, beam["up"]), float)
    aim /= np.linalg.norm(aim) or 1
    side = np.array((0, 1.0, 0))
    over = np.cross(aim, side)
    half, out = math.radians(beam["half_angle_deg"]), []
    for turn in np.linspace(0, 2 * math.pi, 48, endpoint=False):
        way = aim * math.cos(half) + (side * math.cos(turn) + over * math.sin(turn)) * math.sin(half)
        far = reach
        if way[2] < -1e-6:
            far = min(far, at[2] / -way[2])
        if wall and way[0] < -1e-6:
            far = min(far, at[0] / -way[0])
        out.append(at + way * far)
    return out


def _hull(points):
    points = sorted(map(tuple, points))

    def half(row):
        out = []
        for p in row:
            while len(out) > 1 and ((out[-1][0] - out[-2][0]) * (p[1] - out[-2][1])
                                    - (out[-1][1] - out[-2][1]) * (p[0] - out[-2][0])) <= 0:
                out.pop()
            out.append(p)
        return out[:-1]
    return half(points) + half(points[::-1])


def _draw_beam(image, camera, row, foot, measures, colour, wall, fine):
    at = foot + _first_light(row)
    more = 2 if fine else 1
    rim = camera.flat(np.array(beam_edge(row, measures, at, wall))) * more
    start = tuple((camera.flat(at) * more).tolist())
    limit = 20.0 * max(image.size)
    rim = np.clip(rim, -limit, limit).tolist()
    tint = tuple(int(255 * v) for v in colour)
    sheet = Image.new("RGBA", (image.width * more, image.height * more), (*tint, 0))
    pen = ImageDraw.Draw(sheet)
    pen.polygon(_hull([start, *rim]), fill=(*tint, 20))
    for i in range(0, 48, 2):  # A dashed rim and eight rays.
        pen.line([tuple(rim[i]), tuple(rim[i + 1])], fill=(*tint, 200), width=more)
    for i in range(0, 48, 12):
        pen.line([start, tuple(rim[i])], fill=(*tint, 90), width=more)
    if more > 1:
        sheet = sheet.resize(image.size, Image.Resampling.BOX)
    return Image.alpha_composite(image.convert("RGBA"), sheet).convert("RGB")


@lru_cache(maxsize=256)
def _portrait(key: str, size, back):
    row = json.loads(key)
    low = lowest(row) if row["mount"]["type"] == "Road" else None
    if low:  # A tall post is drawn shorter, or nothing could be seen of its head.
        wide = max(float((b - a)[0]) for a, b in (bounds(p) for p in row["parts"] if p["finish"] == "Lit"))
        set_height(row, max(low, min(height(row), 2.6 * arm(row) + 1.2 + 1.4 * wide)))
    camera = _Camera(38, 14)
    wide, tall = size[0] * 3, size[1] * 3
    quads, normals, finish = _faces(row["parts"])
    flat = camera.flat(quads).reshape(-1, 2)
    low, high = flat.min(0), flat.max(0)
    scale = min((wide - 24) / max(high[0] - low[0], .01), (tall - 24) / max(high[1] - low[1], .01))
    camera.scale, camera.origin = scale, np.array((wide, tall)) / 2 - (low + high) / 2 * scale
    colour = rgb(row["mount"].get("colour", ""))
    picture = np.empty((tall, wide, 3), np.float32)
    picture[:] = rgb(back)
    lit = [bounds(p) for p in row["parts"] if p["finish"] == "Lit"]
    for a, b in lit:
        middle = ((a + b) / 2)[[0, 2, 1]]
        _puff(picture, camera, middle, min(wide, tall) * .55 / scale, .55 / len(lit) ** .5, colour, flat=False)
    seen = normals @ camera.near > 1e-6
    shade = .75 + .85 * np.maximum(normals @ np.array((.8, -.2, .55)), 0)
    faces = []
    for quad, tone, part in zip(quads[seen], shade[seen], [f for f, keep in zip(finish, seen) if keep]):
        ink = np.minimum(colour * 1.02, 1) if part == "Lit" else np.minimum(np.array(COLOURS[part]) * tone + .10, 1)
        faces.append((np.concatenate([camera.flat(quad), (quad @ camera.near)[:, None]], -1),
                      tuple(int(255 * v) for v in ink), part))
    solid, _ = vd.render(faces, (wide, tall), (0, 0), 1)
    solid = solid.astype(np.float32) / 255
    picture = np.clip(picture * (1 - solid[..., 3:]) + solid[..., :3] * solid[..., 3:], 0, 1)
    picture = picture.reshape(size[1], 3, size[0], 3, 3).mean((1, 3))
    return Image.fromarray((255 * picture).astype(np.uint8))


def portrait(row, size, back: str) -> Image.Image:
    """A small lit picture of the lamp alone, for the list."""
    return _portrait(json.dumps({k: row[k] for k in ("parts", "mount")}), tuple(size), back)
