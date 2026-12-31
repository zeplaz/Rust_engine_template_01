"""PK-1 process kit library: RON loader, validator and JSON mirror writer.

The RON files in ``assets/configs/buildings/process_kits/`` are the source (PK-0). Each has a
generated ``.json`` mirror beside it for Studio tools. The RON subset is the one serde writes
for these records: unnamed structs ``(field: value)``, tuples ``(a, b)``, lists, strings,
numbers, ``true``/``false``, ``None``/``Some(x)``, unit enum variants ``Pipe`` and data
variants ``Column(d: 5.0)`` / ``Group([...])``. Mirrors follow serde_json's externally
tagged form, so the engine and the Studio read the same values.

Run ``python -m rust_engine_mcp.process_kits --write`` after editing a kit file.
"""
from __future__ import annotations

import json
import math
from functools import lru_cache
import re
import sys
from pathlib import Path
from typing import Any

from .paths import repo_root
from .port_semantics import DIRECTIONS as PORT_DIRECTIONS, port_problem, port_pair_problem

KIT_DIR = Path("assets/configs/buildings/process_kits")
BAY_M = 4.0
MAX_VARIANT_CLEARANCE_BAYS = 12
TILE_BAYS = 4

SHAPES = {"Column", "Drum", "Sphere", "Box", "Lattice", "Stack", "Dome", "Cone", "Group"}
PORT_KINDS = {"Pipe", "Conveyor", "Power", "Rail"}
FACINGS = {"North", "East", "South", "West", "Up"}
DAMAGE = {"OpenFrame", "PressureVessel", "Tank", "Building"}
MOUNTS = {"Ground", "Roof", "Either"}
CONNECTORS = {"PipeRun", "PipeRack", "Conveyor", "RailSpur", "Cable"}
# FB-3 / FB-5 outlet kinds (studio_package.rs outlet table).
BACKUP_FUELS = {"Diesel", "LNG", "Solar"}
OUTLET_KINDS = {"diesel_exhaust", "gas_exhaust", "stack_smoke", "pipe_steam", "cooling_vapour", "vent_heat", "flare"}
LIGHT_KINDS = {"Warning", "Flood", "Window", "Beacon"}
# Drives of a moving part (equipment_kits.rs Drive). Rope and Suspended also lift.
DRIVES = {"Bridge", "Rope", "Suspended", "Belt"}

_TOKEN = re.compile(
    r"""\s*(?:
        (?P<comment>//[^\n]*)
      | (?P<string>"(?:[^"\\]|\\.)*")
      | (?P<number>-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?)
      | (?P<ident>[A-Za-z_][A-Za-z0-9_]*)
      | (?P<punct>[()\[\],:])
    )""",
    re.VERBOSE,
)


class KitError(ValueError):
    pass


def _tokens(text: str) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    pos = 0
    while pos < len(text):
        if text[pos:].strip() == "":
            break
        m = _TOKEN.match(text, pos)
        if not m or m.end() == pos:
            line = text.count("\n", 0, pos) + 1
            raise KitError(f"line {line}: cannot read {text[pos:pos + 20]!r}")
        pos = m.end()
        kind = m.lastgroup
        if kind == "comment":
            continue
        out.append((kind, m.group(kind)))
    return out


class _Parser:
    def __init__(self, text: str) -> None:
        self.toks = _tokens(text)
        self.i = 0

    def peek(self, off: int = 0) -> tuple[str, str] | None:
        j = self.i + off
        return self.toks[j] if j < len(self.toks) else None

    def take(self, value: str | None = None) -> tuple[str, str]:
        tok = self.peek()
        if tok is None or (value is not None and tok[1] != value):
            raise KitError(f"expected {value or 'a value'} at token {self.i}, found {tok}")
        self.i += 1
        return tok

    def value(self) -> Any:
        tok = self.peek()
        if tok is None:
            raise KitError("unexpected end of file")
        kind, text = tok
        if kind == "string":
            self.i += 1
            return json.loads(text)
        if kind == "number":
            self.i += 1
            return float(text) if any(c in text for c in ".eE") else int(text)
        if text == "[":
            return self.seq("[", "]")
        if text == "(":
            return self.paren()
        if kind == "ident":
            self.i += 1
            if text in ("true", "false"):
                return text == "true"
            if text == "None":
                return None
            nxt = self.peek()
            if text == "Some" and nxt and nxt[1] == "(":
                self.take("(")
                inner = self.value()
                self.take(")")
                return inner
            if nxt and nxt[1] == "(":
                inner = self.paren()
                if isinstance(inner, list) and len(inner) == 1:
                    inner = inner[0]
                return {text: inner}
            return text
        raise KitError(f"unexpected {text!r}")

    def seq(self, open_: str, close: str) -> list[Any]:
        self.take(open_)
        items: list[Any] = []
        while self.peek() and self.peek()[1] != close:
            items.append(self.value())
            if self.peek() and self.peek()[1] == ",":
                self.take(",")
        self.take(close)
        return items

    def paren(self) -> Any:
        a, b = self.peek(1), self.peek(2)
        if a and a[0] == "ident" and b and b[1] == ":":
            self.take("(")
            obj: dict[str, Any] = {}
            while self.peek() and self.peek()[1] != ")":
                key = self.take()[1]
                self.take(":")
                if key in obj:
                    raise KitError(f"duplicate field {key}")
                obj[key] = self.value()
                if self.peek() and self.peek()[1] == ",":
                    self.take(",")
            self.take(")")
            return obj
        return self.seq("(", ")")


def parse_ron(text: str) -> Any:
    p = _Parser(text)
    v = p.value()
    if p.peek() is not None:
        raise KitError(f"trailing data at token {p.i}")
    return v


def kit_files(root: Path | None = None) -> list[Path]:
    return sorted(((root or repo_root()) / KIT_DIR).glob("*.ron"))


def load_kits(root: Path | None = None) -> dict[str, dict[str, Any]]:
    """Family name -> parsed kit file."""
    out: dict[str, dict[str, Any]] = {}
    for path in kit_files(root):
        body = parse_ron(path.read_text(encoding="utf-8"))
        family = body["family"]
        if family in out:
            out[family]["pieces"].extend(body["pieces"])
            out[family]["recipes"].extend(body["recipes"])
        else:
            out[family] = body
    return out


def mirror_text(path: Path) -> str:
    return json.dumps(parse_ron(path.read_text(encoding="utf-8")), indent=2, ensure_ascii=False) + "\n"


def write_mirrors(root: Path | None = None) -> list[Path]:
    written = []
    for path in kit_files(root):
        out = path.with_suffix(".json")
        out.write_text(mirror_text(path), encoding="utf-8", newline="\n")
        written.append(out)
    return written


def stale_mirrors(root: Path | None = None) -> list[str]:
    stale = []
    for path in kit_files(root):
        out = path.with_suffix(".json")
        if not out.exists() or out.read_text(encoding="utf-8") != mirror_text(path):
            stale.append(out.name)
    return stale


def piece_references(kits: dict, piece_id: str) -> list[str]:
    """Known exact-ID references in kit definitions, excluding the definition itself."""
    references = []
    for family, kit in kits.items():
        for piece in kit["pieces"]:
            owner = piece["piece_id"]
            if owner == piece_id:
                continue
            if piece_id in (piece.get("studio_variant_of"), piece.get("studio_predecessor_id")):
                references.append(f"{owner} lineage")
            if any(a.get("piece_id") == piece_id for a in piece.get("studio_attachments", [])):
                references.append(f"{owner} attachment")
        for recipe in kit["recipes"]:
            _, target = _variant(recipe["target"])
            for unit in recipe["required"] + recipe["optional"]:
                if piece_id in unit["pieces"]:
                    references.append(f"{family} recipe {target}, {unit['name']}")
            if any(rule["piece_id"] == piece_id for rule in recipe.get("keep_out", [])):
                references.append(f"{family} recipe {target}, clearance")
    return sorted(set(references))


def _variant(v: Any) -> tuple[str, Any]:
    if isinstance(v, str):
        return v, None
    if isinstance(v, dict) and len(v) == 1:
        return next(iter(v.items()))
    raise KitError(f"not an enum value: {v!r}")


def shape_extent(shape: Any, offset: tuple[float, float, float] = (0.0, 0.0, 0.0)) -> tuple[float, float, float, float, float]:
    """(min_x, min_y, max_x, max_y, top) in local metres; offsets are the part's base centre."""
    name, body = _variant(shape)
    ox, oy, oz = offset
    if name == "Group":
        boxes = []
        for part in body:
            off = tuple(part.get("offset_m", (0.0, 0.0, 0.0)))
            boxes.append(shape_extent(part["shape"], (ox + off[0], oy + off[1], oz + off[2])))
        return (min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes),
                max(b[3] for b in boxes), max(b[4] for b in boxes))
    if name in ("Column", "Stack", "Sphere", "Dome", "Cone"):
        r = max(body["d"], body.get("top_d", 0.0)) / 2.0
        if name == "Column" and body.get("platforms", 0) > 0:
            # Match the platform rings in equipment_kits.rs.
            r = body["d"] * 0.65
        h = body["d"] + body.get("legs_m", 0.0) if name == "Sphere" else body["h"]
        return ox - r, oy - r, ox + r, oy + r, oz + h
    if name == "Drum":
        r, half = body["d"] / 2.0, body["l"] / 2.0
        hx, hy = (half, r) if body.get("axis", "X") == "X" else (r, half)
        return ox - hx, oy - hy, ox + hx, oy + hy, oz + body.get("lift_m", 0.0) + body["d"]
    if name in ("Box", "Lattice"):
        return ox - body["w"] / 2.0, oy - body["d"] / 2.0, ox + body["w"] / 2.0, oy + body["d"] / 2.0, oz + body["h"]
    raise KitError(f"unknown shape {name}")


def motion_problem(part: dict[str, Any], span_y: float) -> str | None:
    """Why a part's motion cannot be drawn, or None. Travel runs along the piece's +Y."""
    motion = part.get("motion")
    if motion is None:
        return None
    try:
        kind, travel, lift, rgb = (motion[k] for k in ("kind", "travel_m", "lift_m", "rgb"))
        if kind not in DRIVES:
            return f"drive {kind!r} is unknown"
        if not all(math.isfinite(v) for v in (travel, lift, *rgb)) or travel == 0 or lift < 0:
            return "needs a travel other than 0 and a lift of 0 or more"
        if lift and kind not in ("Rope", "Suspended"):
            return f"a {kind} drive cannot lift"
        if len(rgb) != 3 or not all(0 <= c <= 1 for c in rgb):
            return "needs a colour of three values from 0 to 1"
        _, y0, _, y1, _ = shape_extent(part["shape"], tuple(part.get("offset_m", (0.0, 0.0, 0.0))))
    except (KitError, KeyError, TypeError):
        return "needs kind, travel_m, lift_m and rgb"
    if y0 + min(travel, 0) < -0.01 or y1 + max(travel, 0) > span_y + 0.01:
        return "travels outside the footprint"
    return None


def finishes() -> frozenset[str]:
    """Material profiles with an albedo map: the finishes a piece may name."""
    path = repo_root() / "assets/materials/profiles/material_profiles_v1.json"
    textures = repo_root() / "assets/materials/textures"
    # Adding a profile changes the registry; adding its first map changes that profile's folder.
    stamp = tuple(p.stat().st_mtime_ns if p.exists() else 0
                  for p in (path, textures, *(sorted(textures.iterdir()) if textures.is_dir() else ())))
    return _finishes(path, stamp)


@lru_cache(maxsize=1)
def _finishes(path: Path, _stamp: tuple) -> frozenset[str]:
    try:
        rows = json.loads(path.read_text(encoding="utf-8"))["profiles"]
    except (OSError, ValueError, KeyError):
        return frozenset()
    return frozenset(pid for pid, row in rows.items()
                     if (repo_root() / row.get("textures", {}).get("albedo", "-")).is_file())


def validate(kits: dict[str, dict[str, Any]], catalog_ids: set[str] | None = None) -> list[str]:
    """Every problem in the library, as plain sentences. Empty = valid."""
    known = finishes()  # One look at the materials folder per check, not one per part.
    errors: list[str] = []
    pieces: dict[str, dict[str, Any]] = {}
    for fam, kit in kits.items():
        if not 0.05 <= float(kit.get("compression", 0)) <= 1.0:
            errors.append(f"{fam}: compression must be between 0.05 and 1")
        for p in kit.get("pieces", []):
            pid = p.get("piece_id", "?")
            if pid in pieces:
                errors.append(f"{pid}: piece id used twice")
            pieces[pid] = p
            w, d = p["footprint_bays"]
            if w < 1 or d < 1:
                errors.append(f"{pid}: footprint must be at least one bay")
            try:
                x0, y0, x1, y1, top = shape_extent(p["primitive"])
            except (KitError, KeyError, TypeError) as exc:
                errors.append(f"{pid}: primitive {exc}")
                continue
            span_x, span_y = w * BAY_M, d * BAY_M
            if x0 < -0.01 or y0 < -0.01 or x1 > span_x + 0.01 or y1 > span_y + 0.01:
                errors.append(f"{pid}: primitive spills outside its {w}x{d} bay footprint")
            for i, part in enumerate(_variant(p["primitive"])[1]):
                problem = motion_problem(part, span_y) if isinstance(part, dict) else None
                if problem:
                    errors.append(f"{pid}: part {i} motion {problem}")
            if abs(top - p["game_height_m"]) > max(0.5, 0.1 * p["game_height_m"]):
                errors.append(f"{pid}: game_height_m {p['game_height_m']} but primitive top is {top:.1f}")
            if len(p.get("reference_size_m", ())) != 3:
                errors.append(f"{pid}: reference_size_m needs width, depth, height")
            if not set(p.get("families", [])) or fam not in p["families"]:
                errors.append(f"{pid}: families must include {fam}")
            port_ids = set()
            for port in p.get("ports", []):
                port_id = port.get("id") if isinstance(port, dict) else None
                problem = port_problem(port, span_x, span_y, p["game_height_m"])
                if problem:
                    errors.append(f"{pid}: port {port_id!r}: {problem}")
                elif port_id in port_ids:
                    errors.append(f"{pid}: duplicate port ID {port_id}")
                else:
                    port_ids.add(port_id)
            for o in p.get("outlets", []):
                if o.get("kind") not in OUTLET_KINDS:
                    errors.append(f"{pid}: outlet kind {o.get('kind')} is unknown")
                lx, ly, lz = o["local_m"]
                if not (0 <= lx <= span_x and 0 <= ly <= span_y and lz <= p["game_height_m"] + 0.5):
                    errors.append(f"{pid}: outlet {o.get('outlet_id')} lies outside the piece")
                oid = str(o.get("outlet_id") or "")
                if "fan" in oid and o.get("kind") != "cooling_vapour":
                    errors.append(f"{pid}: fan outlet {oid} must be cooling_vapour")
            if "flare" in pid and not any(o.get("kind") == "flare" for o in p.get("outlets", [])):
                errors.append(f"{pid}: a flare piece must burn from a flare outlet")
            fired = {
                "fired_heater", "fcc_unit", "sulfur_recovery", "rotary_kiln", "kiln_line",
                "coke_ovens", "coke_battery", "blast_furnace", "blast_furnace_large",
                "calciner", "calciner_unit", "hot_blast_stoves", "stove_row", "casting_house",
                "hydrocracker", "hydrocracker_block", "reformer", "delayed_coker",
                "anode_plant", "sinter_plant", "converter_shop", "steel_shop",
            }
            if pid in fired and not any(o.get("kind") == "flare" for o in p.get("outlets", [])):
                errors.append(f"{pid}: a fired piece must show a flame from a flare outlet")
            if pid in {"cooling_cells", "cooling_cell_bank", "clinker_cooler"}:
                fans = [o for o in p.get("outlets", []) if "fan" in str(o.get("outlet_id") or "")]
                if not fans:
                    errors.append(f"{pid}: a fan bank must carry fan outlets")
            for li in p.get("lights", []):
                if li.get("kind") not in LIGHT_KINDS:
                    errors.append(f"{pid}: light kind {li.get('kind')} is unknown")
            if p.get("damage") not in DAMAGE:
                errors.append(f"{pid}: damage class {p.get('damage')} is unknown")
            if p.get("mount") not in MOUNTS:
                errors.append(f"{pid}: mount {p.get('mount')} is unknown")
            clearance = p.get("studio_clearance_bays")
            if clearance is not None and (type(clearance) is not int or clearance < 0):
                errors.append(f"{pid}: studio clearance must be a nonnegative bay count")
            variant_clearance = p.get("studio_variant_clearance_bays")
            if "studio_variant_clearance_bays" in p and (
                    not p.get("studio_variant_of") or type(variant_clearance) is not int
                    or not 0 <= variant_clearance <= MAX_VARIANT_CLEARANCE_BAYS):
                errors.append(f"{pid}: variant clearance needs a base piece and a radius from 0 to "
                              f"{MAX_VARIANT_CLEARANCE_BAYS} bays")
            backup = p.get("backup")
            if backup is not None and (not isinstance(backup, dict) or backup.get("fuel") not in BACKUP_FUELS
                    or type(backup.get("mw")) not in (int, float) or not 0 < backup["mw"] < float("inf")):
                errors.append(f"{pid}: backup needs a fuel (Diesel, LNG or Solar) and a positive rating in MW")
            capacity = p.get("studio_capacity")
            if capacity is not None and (not isinstance(capacity, dict)
                    or not isinstance(capacity.get("value"), (float, int))
                    or capacity["value"] <= 0 or not capacity.get("unit")):
                errors.append(f"{pid}: studio capacity needs a positive value and unit")
            # PK-9 finishes: body, trim and per-part materials name textured registry profiles.
            used = [("material", p.get("material")), ("trim_material", p.get("trim_material"))]
            used += [(f"part {i} material", part.get("material"))
                     for i, part in enumerate(_variant(p["primitive"])[1]) if isinstance(part, dict)]
            for where, mat in used:
                if mat is not None and mat not in known:
                    errors.append(f"{pid}: {where} {mat} is not a textured material profile")
    for pid, piece in pieces.items():
        root_id = piece.get("studio_variant_of")
        predecessor_id = piece.get("studio_predecessor_id")
        root = pieces.get(root_id) if isinstance(root_id, str) else None
        if root_id is not None and (
                root is None or root_id == pid or root.get("studio_variant_of")):
            errors.append(f"{pid}: studio variant root {root_id!r} must name an original kit")
        if predecessor_id is not None:
            predecessor = pieces.get(predecessor_id) if isinstance(predecessor_id, str) else None
            if (not root_id or predecessor is None or predecessor_id == pid
                    or (predecessor.get("studio_variant_of") or predecessor_id) != root_id):
                errors.append(f"{pid}: studio predecessor {predecessor_id!r} must share the variant root")
            else:
                seen = {pid}
                ancestor = predecessor_id
                while isinstance(ancestor, str) and ancestor in pieces and ancestor not in seen:
                    seen.add(ancestor)
                    ancestor = pieces[ancestor].get("studio_predecessor_id")
                if isinstance(ancestor, str) and ancestor in seen:
                    errors.append(f"{pid}: studio predecessor chain contains a cycle")
        for attachment in piece.get("studio_attachments", []):
            target = attachment.get("piece_id")
            if target not in pieces or target == pid:
                errors.append(f"{pid}: invalid studio attachment {target}")
    for fam, kit in kits.items():
        for r in kit.get("recipes", []):
            name, target = _variant(r["target"])
            label = f"{fam} recipe {target}"
            if name == "Catalog" and catalog_ids is not None and target not in catalog_ids:
                errors.append(f"{label}: no catalog row {target}")
            if name not in ("Catalog", "Subcategory"):
                errors.append(f"{label}: target must be Catalog or Subcategory")
            units = r.get("required", []) + r.get("optional", [])
            seen = set()
            for u in units:
                if u["name"] in seen:
                    errors.append(f"{label}: unit {u['name']} listed twice")
                seen.add(u["name"])
                for pid in u["pieces"]:
                    if pid not in pieces:
                        errors.append(f"{label}: unit {u['name']} names missing piece {pid}")
            for c in r.get("connectors_allowed", []):
                if c not in CONNECTORS:
                    errors.append(f"{label}: connector {c} is unknown")
            for k in r.get("keep_out", []):
                if k["piece_id"] not in pieces:
                    errors.append(f"{label}: keep-out names missing piece {k['piece_id']}")
    return errors


def catalog_ids(root: Path | None = None) -> set[str]:
    base = (root or repo_root()) / "assets/configs/buildings"
    return {p.stem for p in base.glob("*.json") if not p.name.startswith("_")}


def main(argv: list[str]) -> int:
    root = repo_root()
    if "--write" in argv:
        for p in write_mirrors(root):
            print(f"wrote {p.relative_to(root).as_posix()}")
    kits = load_kits(root)
    problems = validate(kits, catalog_ids(root))
    stale = stale_mirrors(root)
    problems += [f"{name}: mirror is stale, run with --write" for name in stale]
    n = sum(len(k.get("pieces", [])) for k in kits.values())
    r = sum(len(k.get("recipes", [])) for k in kits.values())
    print(f"{len(kits)} families, {n} pieces, {r} recipes, {len(problems)} problems")
    for line in problems:
        print("  " + line)
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
