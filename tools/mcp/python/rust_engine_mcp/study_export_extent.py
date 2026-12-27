"""Canonical game export extent, game limits and Studio-only slots (artist parity v2, pass C).

Four layers stay separate (plan_artist_parity_v2.md, "Draft → package"):

* **Editable lot**: the Studio grid, ``width × depth`` bays. Its empty margins carry no meaning.
* **Occupied bays**: built bays plus every bay under an exported equipment row.
* **Reserved open areas**: painted yard fills, enclosed courts and the open bay in front of each
  entrance. They are reported, never counted as occupied.
* **Playable tile mask**: 16 m tiles holding at least one occupied bay. A mixed tile is reserved
  whole (conservative rule for current placement); a fully empty tile stays ``0``.

The canonical extent is the occupied bounding box, padded once to whole tiles. Padding goes on the
far ``+x`` edge and on the rear ``-y`` edge, so the street row (``+y``) stays the last package row:
``DoorLayout::parse`` (src/construction/studio_entrance.rs) only reads street doors on
``y + 1 == depth``. Coordinates written to the package are canonical, so moving the building inside
the lot or enlarging an empty margin leaves cost basis, IDs, doors and outlets unchanged.

Limits mirror ``read_studio_variant`` / ``studio_variant_mask_error``
(src/construction/building_definitions.rs) and ``StudioPackage::load``
(src/render/pixel_world/studio_package.rs). PAR-PKG moves them into
``assets/configs/buildings/studio_package_limits_v1.json``; until then they live here once.
Verdict ids are stable (PAR-SCHEMA rule 4).
"""
from __future__ import annotations

import copy
from dataclasses import dataclass, field, replace
from typing import Any, Iterable

# ---- limits (PAR-PKG: the single limits file is read for display only; the crate enforces it) --
BAYS_PER_TILE = 4
BAY_M = 4
FACE_NAMES = ("East", "South", "West", "North")
SIDES = ((1, 0), (0, 1), (-1, 0), (0, -1))   # study_geometry.SIDES (face 1 faces the street)

_LIMITS_REL = "assets/configs/buildings/studio_package_limits_v1.json"


def _limits_file() -> dict:
    """The single limits file, read only for display (PAR-SCHEMA rule 3).

    The fallback mirrors the crate's ``Limits::default()`` so tests that monkeypatch the repo
    root still get the same values; the file is authoritative in production.
    """
    from .paths import repo_root
    path = repo_root() / _LIMITS_REL
    if path.is_file():
        try:
            import json as _json
            return _json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            pass
    return dict(storeys=12, light_pool=24, spot_slots=4, spot_shadowed=2, bay_m=4, storey_m=3,
                tile_m=16, footprint=dict(min_bays_per_axis=2, bays_per_tile=4, max_total_bays=65536),
                masks=dict(rule="row-major, cells 0 or 1, at least one occupied"),
                accepted_schemas=["artist_bays_v1"])


def game_limits() -> dict:
    """Exact limits the game applies to a Studio variant, for display before export."""
    limits = _limits_file()
    fp = limits["footprint"]
    return dict(min_bays_per_axis=fp["min_bays_per_axis"], bays_per_tile=fp["bays_per_tile"],
                max_total_bays=fp["max_total_bays"], storeys=limits["storeys"],
                light_pool=limits["light_pool"], spot_slots=limits["spot_slots"],
                bay_m=limits["bay_m"], tile_m=limits["bay_m"] * fp["bays_per_tile"],
                mask=limits["masks"]["rule"], base_catalog="known catalog row",
                street_row="street doors only on the last package row")


def _ceil_tiles(n: int) -> int:
    return -(-n // BAYS_PER_TILE)


# ---- extent -----------------------------------------------------------------------------------

@dataclass(frozen=True)
class ExportExtent:
    lot: tuple[int, int]
    origin: tuple[int, int]          # lot bay of canonical (0, 0); may be negative (rear padding)
    occupied_size: tuple[int, int]   # bounding box of occupied bays, in bays
    size: tuple[int, int]            # padded package size, in bays (whole tiles)
    padding: dict                    # bays added: {"x_far": n, "y_rear": n}
    tiles: tuple[int, int]
    mask: tuple[int, ...]            # row-major, index = tz * tiles_w + tx
    occupied: frozenset              # canonical bays
    built: frozenset                 # canonical bays
    reserved: dict                   # name -> sorted canonical bays inside the extent
    outside: dict                    # name -> sorted LOT bays outside the extent
    street_row: int | None           # canonical y of the street row (built max y)
    mixed_tiles: tuple = ()
    empty_tiles: tuple = ()
    interior_empty_tiles: tuple = ()
    beyond_street: tuple = field(default=())   # canonical bays occupied past the street row

    @property
    def occupied_tiles(self) -> int:
        """Reserved tiles. Authored construction uses actual bay floors."""
        return sum(self.mask)

    def to_lot(self, x: int, y: int) -> tuple[int, int]:
        return x + self.origin[0], y + self.origin[1]

    def to_canonical(self, x: int, y: int) -> tuple[int, int]:
        return x - self.origin[0], y - self.origin[1]

    def inside(self, x: int, y: int) -> bool:
        """``(x, y)`` in canonical bays."""
        return 0 <= x < self.size[0] and 0 <= y < self.size[1]

    def to_dict(self) -> dict:
        return dict(lot=list(self.lot), origin=list(self.origin), occupied_size=list(self.occupied_size),
                    size=list(self.size), padding=dict(self.padding), tiles=list(self.tiles),
                    mask=list(self.mask), occupied_tiles=self.occupied_tiles,
                    occupied_bays=len(self.occupied), built_bays=len(self.built),
                    reserved={k: [list(p) for p in v] for k, v in self.reserved.items()},
                    outside={k: [list(p) for p in v] for k, v in self.outside.items()},
                    street_row=self.street_row,
                    mixed_tiles=[list(t) for t in self.mixed_tiles],
                    empty_tiles=[list(t) for t in self.empty_tiles],
                    interior_empty_tiles=[list(t) for t in self.interior_empty_tiles])


def _courts(occupied: set, x0: int, y0: int, x1: int, y1: int) -> set:
    """Open bays inside the box that cannot reach its outside through open 4-neighbours."""
    reach = set()
    stack = [(x, y) for x in range(x0 - 1, x1 + 2) for y in (y0 - 1, y1 + 1)]
    stack += [(x, y) for y in range(y0, y1 + 1) for x in (x0 - 1, x1 + 1)]
    reach.update(stack)
    while stack:
        x, y = stack.pop()
        for dx, dy in SIDES:
            p = (x + dx, y + dy)
            if x0 <= p[0] <= x1 and y0 <= p[1] <= y1 and p not in occupied and p not in reach:
                reach.add(p)
                stack.append(p)
    return {(x, y) for x in range(x0, x1 + 1) for y in range(y0, y1 + 1)
            if (x, y) not in occupied and (x, y) not in reach}


def compute_extent(lot: tuple[int, int], built: Iterable, equipment_cells: Iterable = (),
                   entrances: dict | None = None, yard: Iterable = (), access_cells: Iterable = ()) -> ExportExtent:
    """Canonical extent from lot-space layers. ``entrances`` maps built bay -> face (0..3)."""
    built = {tuple(p) for p in built}
    if not built:
        raise ValueError("limit.masks: the plan has no occupied bay")
    occupied = built | {tuple(p) for p in equipment_cells}
    bounds = occupied | {tuple(p) for p in access_cells}
    xs, ys = [p[0] for p in bounds], [p[1] for p in bounds]
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    bound_w, bound_d = x1 - x0 + 1, y1 - y0 + 1
    occ_w = max(p[0] for p in occupied) - min(p[0] for p in occupied) + 1
    occ_d = max(p[1] for p in occupied) - min(p[1] for p in occupied) + 1
    tiles = (_ceil_tiles(bound_w), _ceil_tiles(bound_d))
    size = (tiles[0] * BAYS_PER_TILE, tiles[1] * BAYS_PER_TILE)
    origin = (x0, y1 + 1 - size[1])
    canon = lambda p: (p[0] - origin[0], p[1] - origin[1])

    approaches = set()
    for (x, y), face in sorted((entrances or {}).items()):
        dx, dy = SIDES[face]
        approaches.add((x + dx, y + dy))
    reserved_lot = dict(yard={tuple(p) for p in yard} - occupied,
                        court=_courts(occupied, x0, y0, x1, y1),
                        door_approach=approaches - occupied)
    reserved, outside = {}, {}
    for name, bays in reserved_lot.items():
        inner = sorted((canon(p) for p in bays if 0 <= canon(p)[0] < size[0] and 0 <= canon(p)[1] < size[1]),
                       key=lambda p: (p[1], p[0]))
        outer = sorted((p for p in bays if not (0 <= canon(p)[0] < size[0] and 0 <= canon(p)[1] < size[1])),
                       key=lambda p: (p[1], p[0]))
        reserved[name] = inner
        outside[name] = outer

    occ_c = {canon(p) for p in occupied}
    mask, mixed, empty = [], [], []
    for tz in range(tiles[1]):
        for tx in range(tiles[0]):
            bays = {(tx * 4 + i, tz * 4 + j) for j in range(4) for i in range(4)}
            n = len(bays & occ_c)
            mask.append(1 if n else 0)
            if 0 < n < 16:
                mixed.append((tx, tz))
            elif not n:
                empty.append((tx, tz))
    courts_c = set(reserved["court"])
    interior = [t for t in empty
                if all((t[0] * 4 + i, t[1] * 4 + j) in courts_c for j in range(4) for i in range(4))]
    street = max(p[1] for p in built)
    beyond = sorted((canon(p) for p in occupied if p[1] > street), key=lambda p: (p[1], p[0]))
    return ExportExtent(lot=tuple(lot), origin=origin, occupied_size=(occ_w, occ_d), size=size,
                        padding=dict(x_far=size[0] - bound_w, y_rear=size[1] - bound_d), tiles=tiles,
                        mask=tuple(mask), occupied=frozenset(occ_c), built=frozenset(canon(p) for p in built),
                        reserved=reserved, outside=outside, street_row=street - origin[1],
                        mixed_tiles=tuple(mixed), empty_tiles=tuple(empty), interior_empty_tiles=tuple(interior),
                        beyond_street=tuple(beyond))


def _piece_cells(pieces: dict, row: dict) -> list[tuple[int, int]]:
    piece = pieces.get(row["piece_id"])
    if piece is None:
        return [(row["x"], row["y"])]
    w, d = piece["footprint_bays"]
    if row.get("turn", 0) % 2:
        w, d = d, w
    return [(row["x"] + i, row["y"] + j) for j in range(d) for i in range(w)]


def _pieces() -> dict:
    from . import study_equipment
    try:
        return study_equipment.library()[1]
    except (OSError, ValueError, KeyError):
        return {}


def extent_from_layout(layout: dict, pieces: dict | None = None) -> ExportExtent:
    """Extent of an ``artist_bays_v1`` export (``building_bays.json``)."""
    pieces = _pieces() if pieces is None else pieces
    built = [(c["x"], c["y"]) for c in layout["cells"]]
    equipment = [cell for row in layout.get("equipment") or () for cell in _piece_cells(pieces, row)]
    entrances = {(c["x"], c["y"]): c["entrance_face"] for c in layout["cells"] if c.get("entrance_face") is not None}
    yard = [(x, y) for x, y, fill in (layout.get("yard") or {}).get("cells", ()) if fill != "ground"]
    edges = connector_extent_cells(layout.get("connectors") or (), layout["width"], layout["depth"])
    return compute_extent((layout["width"], layout["depth"]), built, equipment, entrances, yard,
                          set(access_extent_cells(layout.get("access"))) | edges)


def connector_extent_cells(rows, width, depth):
    """Include pinned run bounds without counting their points as occupied floor cells."""
    from math import ceil, floor

    points = [point for row in rows if isinstance(row, dict) and "pins" in row for point in row["points"]]
    if not points:
        return set()
    xs, ys = zip(*points)
    return {(min(width - 1, floor(min(xs))), min(depth - 1, floor(min(ys)))),
            (max(0, ceil(max(xs)) - 1), max(0, ceil(max(ys)) - 1))}


def access_extent_cells(access):
    if not access:
        return ()
    cells = {tuple(p) for p in access["reserved_open"]}
    for row in (*access["routes"], *access["pads"]):
        cells.update(tuple(p) for p in row["cells"])
    for d in access["doors"]:
        dx, dy = SIDES[d["face"]]
        tx, ty = (0, 1) if dx else (1, 0)
        cells.update((d["x"] + i*tx + dx, d["y"] + i*ty + dy) for i in range(d["span"]))
    for t in access["ties"]:
        # Only the on-lot anchor bay belongs in the extent. The outward bay faces the road and
        # lies off the lot (a valid tie always has ``x+dx, y+dy`` outside the lot), so adding it
        # would shift the canonical origin off a tile boundary and smear an adjacent open
        # courtyard onto mixed tiles. The engine derives the road-side bay from the anchor + face.
        cells.add((t["x"], t["y"]))
    return cells


def extent_from_study(study) -> ExportExtent:
    """Same extent as ``extent_from_layout(export_plan(study))``, without writing files."""
    from dataclasses import asdict
    from . import study_equipment
    from .design_study import yard_fills
    from .study_geometry import connector_row, entrance_sides
    from .study_plan import PROP_MODULES, access_layout

    heights = study.heights()
    _, pieces = study_equipment.library()
    rows = study_equipment.export_rows(study, PROP_MODULES)
    equipment = [cell for row in rows for cell in _piece_cells(pieces, row)]
    entrances = entrance_sides(heights, asdict(study))
    edges = connector_extent_cells(map(connector_row, study.connectors), study.width, study.depth)
    return compute_extent((study.width, study.depth), heights, equipment, entrances,
                          yard_fills(study, heights), set(access_extent_cells(access_layout(study))) | edges)


# ---- canonical package ------------------------------------------------------------------------

def canonical_layout(layout: dict, extent: ExportExtent | None = None) -> tuple[dict, dict]:
    """Rewrite a lot-space export into canonical package coordinates.

    Returns ``(layout, notes)``. Emission columns keep their order (a shift preserves the (x, y)
    sort), so the PNG masks stay valid. Rows outside the extent (stale inactive paint, yard fill in
    the lot margin) are dropped and listed in ``notes["dropped"]`` with lot coordinates.
    """
    from .study_geometry import connector_rows
    from .study_instances import ensure_export_ids

    extent = extent or extent_from_layout(layout)
    ox, oy = extent.origin
    out = copy.deepcopy(layout)
    dropped = []
    out["width"], out["depth"] = extent.size
    access = out.get("access")
    if access:
        access["lot"][0] -= ox
        access["lot"][1] -= oy
        for row in (*access["doors"], *access["ties"]):
            row["x"] -= ox
            row["y"] -= oy
        for row in (*access["routes"], *access["pads"]):
            row["cells"] = [[x-ox, y-oy] for x, y in row["cells"]]
        access["reserved_open"] = [[x-ox, y-oy] for x, y in access["reserved_open"]]
    for c in out["cells"]:
        c["x"] -= ox
        c["y"] -= oy
        c["local_tile"] = [c["x"] // BAYS_PER_TILE, c["y"] // BAYS_PER_TILE]
        c["bay_in_tile"] = [c["x"] % BAYS_PER_TILE, c["y"] % BAYS_PER_TILE]
    for row in out.get("wall_sections") or ():
        row["x"] -= ox
        row["y"] -= oy
    inactive = []
    for row in out.get("inactive") or ():
        x, y = row[0] - ox, row[1] - oy
        if extent.inside(x, y):
            inactive.append([x, y, *row[2:]])
        else:
            dropped.append(dict(layer="inactive", lot=[row[0], row[1]], value=row[2] if len(row) > 2 else None))
    if "inactive" in out:
        out["inactive"] = inactive
    review = out.get("entrance_review")
    if isinstance(review, dict):
        for key in ("blocked", "street"):
            if isinstance(review.get(key), list):
                review[key] = [[x - ox, y - oy] for x, y in review[key]]
        if review.get("primary"):
            review["primary"] = [review["primary"][0] - ox, review["primary"][1] - oy]
        for row in review.get("spans", ()):
            row["anchor"] = [row["anchor"][0]-ox, row["anchor"][1]-oy]
            row["cells"] = [[x-ox,y-oy] for x,y in row["cells"]]
    for light in out.get("lights") or ():
        light["x"] -= ox
        light["y"] -= oy
        light["local_m"] = [light["local_m"][0] - BAY_M * ox, light["local_m"][1] - BAY_M * oy]
    prefixes = {}
    equipment = out.get("equipment") or ()
    ensure_export_ids(equipment)
    for row in equipment:
        old = f"{row['piece_id']}_{row['x']:02d}_{row['y']:02d}_"
        row["x"] -= ox
        row["y"] -= oy
        prefixes[old] = f"{row['piece_id']}_{row['x']:02d}_{row['y']:02d}_"
    if isinstance(out.get("connectors"), list):
        shifted = []
        for row in out["connectors"]:
            if not isinstance(row, dict):
                continue
            if "pins" not in row and not connector_rows([row], layout["width"], layout["depth"]):
                continue
            row["points"] = [[x - ox, y - oy] for x, y in row["points"]]
            if "pins" in row or connector_rows([row], *extent.size):
                shifted.append(row)
        out["connectors"] = shifted
    for row in out.get("equipment_review") or ():
        row["x"] -= ox
        row["y"] -= oy
    unmapped = []
    for outlet in out.get("outlets") or ():
        old_id = outlet["outlet_id"]
        m = outlet["local_m"]
        bx, by = int(m[0] // BAY_M), int(m[2] // BAY_M)
        outlet["local_m"] = [round(m[0] - BAY_M * ox, 3), m[1], round(m[2] - BAY_M * oy, 3)]
        prefix = next((p for p in prefixes if old_id.startswith(p)), None)
        if prefix is not None:
            outlet["outlet_id"] = prefixes[prefix] + old_id[len(prefix):]
        elif old_id == f"{outlet['kind']}_{bx:02d}_{by:02d}":
            outlet["outlet_id"] = f"{outlet['kind']}_{bx - ox:02d}_{by - oy:02d}"
        else:
            unmapped.append(old_id)
    yard = out.get("yard")
    if isinstance(yard, dict):
        cells = []
        for x, y, fill in yard.get("cells", ()):
            cx, cy = x - ox, y - oy
            if extent.inside(cx, cy):
                cells.append([cx, cy, fill])
            elif fill != "ground":
                dropped.append(dict(layer="yard", lot=[x, y], value=fill))
        if any(fill != "ground" for _, _, fill in cells):
            yard["cells"] = cells
        else:
            out.pop("yard")
    notes = dict(dropped=dropped, unmapped_outlets=unmapped)
    return out, notes


# ---- limits report (C2) -----------------------------------------------------------------------

def _violation(vid: str, reason: str, at=None, *, blocks: bool = True, frame: str = "tile") -> dict:
    """``at`` coordinates are in ``frame``: "tile" (canonical tiles) or "lot bay" (Studio grid)."""
    return dict(id=vid, reason=reason, at=[list(p) for p in at] if at else [], frame=frame, blocks_export=blocks)


def variant_mask_problems(w: int, d: int, cells, bays: tuple[int, int]) -> list[dict]:
    """``studio_variant_mask_error`` in Python: same order, same coordinates.

    The fixed 6-tile-per-axis cap is gone (ART-TILE-LIMIT); the four-bays-per-tile invariant, the
    mask-vs-cells length check and a total-bay budget remain.
    """
    fp = _limits_file()["footprint"]
    if w < 1 or d < 1:
        return [_violation("limit.footprint", f"footprint {w}x{d} tiles has a non-positive axis")]
    total_bays = w * d * fp["bays_per_tile"] * fp["bays_per_tile"]
    if total_bays > fp["max_total_bays"]:
        return [_violation("limit.footprint",
                           f"footprint {w}x{d} tiles ({total_bays} bays) exceeds the "
                           f"{fp['max_total_bays']}-bay budget")]
    if (w * 4, d * 4) != tuple(bays):
        bw, bd = bays
        at, edges = [], []
        if bw != w * 4:
            edges.append(f"bay column x={min(bw, w * 4)} (tile x={min(bw, w * 4) // 4})")
            at.append((min(bw, w * 4), 0))
        if bd != d * 4:
            edges.append(f"bay row z={min(bd, d * 4)} (tile z={min(bd, d * 4) // 4})")
            at.append((0, min(bd, d * 4)))
        return [_violation("limit.footprint_bays",
                           f"footprint {w}x{d} tiles needs {w * 4}x{d * 4} bays, package has {bw}x{bd}; "
                           f"first mismatch at {', '.join(edges)}", at)]
    expected = w * d
    if len(cells) != expected:
        i = min(len(cells), expected)
        return [_violation("limit.masks", f"footprint {w}x{d} needs {expected} cells, mask has {len(cells)}; "
                                          f"first mismatch at tile ({i % w},{i // w})", [(i % w, i // w)])]
    bad = [(i % w, i // w, c) for i, c in enumerate(cells) if c not in (0, 1)]
    if bad:
        return [_violation("limit.masks", "mask cells must be 0 or 1: " + " ".join(f"({x},{z})={c}" for x, z, c in bad),
                           [(x, z) for x, z, _ in bad])]
    if 1 not in cells:
        return [_violation("limit.masks", f"footprint {w}x{d} has no occupied tile")]
    return []


def limits_report(extent: ExportExtent | None, *, base_catalog_id: str | None = None,
                  known_rows: Iterable[str] | None = None, equipment_review: Iterable[dict] = (),
                  bays: tuple[int, int] | None = None) -> dict:
    """Exact game limits and every violation, with offending coordinates (canonical bays/tiles).

    ``bays`` defaults to the canonical padded size; pass a package's own size to check an existing
    package. Invalid equipment placements (``study_equipment.review``) join the same list as
    non-blocking rows: export already leaves them out of the package.
    """
    violations = []
    if extent is None:
        violations.append(_violation("limit.masks", "The plan has no occupied bay. Build at least one bay."))
    else:
        violations += variant_mask_problems(extent.tiles[0], extent.tiles[1], list(extent.mask),
                                            bays or extent.size)
        if extent.beyond_street:
            violations.append(_violation(
                "limit.street_row",
                "Equipment stands in front of the street face. The game reads street doors only on the "
                "last package row. Move it behind the street face or onto the roof.",
                [extent.to_lot(*p) for p in extent.beyond_street], frame="lot bay"))
    if base_catalog_id is not None:
        rows = set(known_rows or ())
        if base_catalog_id not in rows:
            violations.append(_violation("catalog.base", f"unknown base catalog ID {base_catalog_id!r}"))
    for row in equipment_review:
        violations.append(_violation("equipment.placement", row["reason"], [(row["x"], row["y"])], blocks=False,
                                     frame="lot bay"))
    blocking = [v for v in violations if v["blocks_export"]]
    return dict(limits=game_limits(), ok=not blocking, violations=violations,
                tiles=list(extent.tiles) if extent else None,
                occupied_tiles=extent.occupied_tiles if extent else 0,
                reason=blocking[0]["reason"] if blocking else "")


def study_limits(study, *, base_catalog_id: str | None = None, known_rows=None) -> dict:
    """Studio entry point before export: limits for the draft as it would be exported."""
    from . import study_equipment
    try:
        extent = extent_from_study(study)
    except ValueError:
        extent = None
    review = study_equipment.review(study) if study.equipment else []
    return limits_report(extent, base_catalog_id=base_catalog_id, known_rows=known_rows, equipment_review=review)


# ---- variant (what read_studio_variant accepts) ------------------------------------------------

def variant_base_id(variant_id: str) -> str | None:
    """``studio_variant_base_id``: ``<base>.<suffix>``, both alphanumeric/_/- starting alphanumeric."""
    base, sep, suffix = variant_id.partition(".")
    ok = lambda s: bool(s) and s[0].isascii() and s[0].isalnum() and all(
        c.isascii() and (c.isalnum() or c in "_-") for c in s)
    return base if sep and ok(base) and ok(suffix) else None


def variant_library(extent: ExportExtent, variant_id: str, base_catalog_id: str, display_name: str,
                    height_m: float) -> dict:
    """The ``library.json`` row read_studio_variant expects for this extent (no new keys)."""
    return dict(variant_id=variant_id, base_catalog_id=base_catalog_id, display_name=display_name,
                footprint=dict(w=extent.tiles[0], d=extent.tiles[1], cells=list(extent.mask)),
                height_m=height_m)


def variant_problems(library: dict, package_name: str, bays: tuple[int, int], known_rows: Iterable[str]) -> list[dict]:
    """Emulate read_studio_variant's accept/reject order. Empty list = the engine registers it."""
    vid, base = library.get("variant_id", ""), library.get("base_catalog_id", "")
    if package_name != vid or variant_base_id(vid) != base:
        return [_violation("variant.id", "invalid or duplicate variant ID")]
    if base not in set(known_rows):
        return [_violation("catalog.base", "unknown base catalog ID")]
    fp = library.get("footprint") or {}
    problems = variant_mask_problems(fp.get("w", 0), fp.get("d", 0), fp.get("cells", []), bays)
    if problems:
        return problems
    height = library.get("height_m")
    if not isinstance(height, (int, float)) or not height > 0 or not str(library.get("display_name", "")).strip():
        return [_violation("variant.meta", "invalid display name or height")]
    return []


def rotated_tiles(extent_or_mask, turns: int, tiles: tuple[int, int] | None = None) -> dict:
    """Occupied tiles after ``transform_footprint_cell`` (src/construction/parametric_commit.rs)."""
    if isinstance(extent_or_mask, ExportExtent):
        mask, (w, d) = extent_or_mask.mask, extent_or_mask.tiles
    else:
        mask, (w, d) = extent_or_mask, tiles
    out = []
    for z in range(d):
        for x in range(w):
            if not mask[z * w + x]:
                continue
            out.append({0: (x, z), 1: (d - 1 - z, x), 2: (w - 1 - x, d - 1 - z), 3: (z, w - 1 - x)}[turns % 4])
    dims = (w, d) if turns % 2 == 0 else (d, w)
    return dict(turns=turns % 4, dims=list(dims), tiles=sorted([list(t) for t in out], key=lambda t: (t[1], t[0])))


# ---- facade, sign and wall-finish slots (C4) ----------------------------------------------------

# Slot -> (export key, engine reader). None = Studio-only: no package key and no engine reader.
SLOT_READERS = {
    "facade": ("emission_*.png window channel", "studio_package.rs StudioPackage::load emission masks"),
    "door": ("cells[].door_hint, entrance_review.span, frontage.json",
             "studio_entrance.rs DoorLayout::parse"),
    "equipment_finish": ("equipment[].material", "studio_package.rs parse_equipment (valid_finish_id)"),
    "wall_surface": ("wall_sections[].material", "studio_package.rs parse_wall_sections (finish_albedo)"),
    "wall_opening": ("wall_sections[].style", "studio_facade.rs draw_wall_style"),
    "sign_text": ("wall_sections[].sign_ref", "studio_package.rs parse_wall_sections (baked sign reference)"),
    "sign_pixels": ("wall_sections[].sign_ref", "studio_package.rs parse_wall_sections (baked sign reference)"),
}
_SLOT_PREVIEW = dict(wall_surface="local wall texture", wall_opening="window opening override",
                     sign_text="sign lettering", sign_pixels="sign pixel drawing")


def _finish_fields(finish) -> dict:
    if isinstance(finish, dict):
        return dict(window=finish.get("window", "Inherited"), sign=finish.get("sign", ""),
                    pixels=tuple(finish.get("pixels", ())))
    return dict(window=finish.window, sign=finish.sign, pixels=tuple(finish.pixels))


def wall_finish_slots(rows: Iterable) -> list[dict]:
    """Every slot a local wall finish uses. ``rows`` are Study tuples or recipe.json lists."""
    out = []
    for x, y, z, side, finish in rows:
        f = _finish_fields(finish)
        used = ["wall_surface"]
        if f["window"] != "Inherited":
            used.append("wall_opening")
        if f["sign"]:
            used.append("sign_text")
        if f["pixels"]:
            used.append("sign_pixels")
        where = dict(x=x, y=y, storey=z, face=FACE_NAMES[side])
        label = f"bay {x + 1},{y + 1} storey {z + 1} {FACE_NAMES[side]}"
        for slot in used:
            key, reader = SLOT_READERS[slot]
            out.append(dict(slot=slot, status="Reads", location=where, label=label,
                            preview=_SLOT_PREVIEW[slot], export_key=key, reader=reader))
    return out


def slot_trace(study) -> list[dict]:
    """Trace each facade, door, finish, sign and wall slot through promotion to its game reader."""
    rows = []
    for slot in ("facade", "door"):
        key, reader = SLOT_READERS[slot]
        rows.append(dict(slot=slot, status="Reads", location=None, label=getattr(study, slot),
                         preview=None, export_key=key, reader=reader))
    key, reader = SLOT_READERS["equipment_finish"]
    for x, y, pid, material in study.finishes:
        rows.append(dict(slot="equipment_finish", status="Reads", location=dict(x=x, y=y),
                         label=f"{pid} at bay {x + 1},{y + 1}: {material}", preview=None,
                         export_key=key, reader=reader))
    rows += wall_finish_slots(study.wall_finishes)
    return rows


def studio_only(rows: Iterable[dict]) -> list[dict]:
    return [r for r in rows if r["status"] == "Studio-only"]


def studio_only_reason(rows: Iterable[dict], limit: int = 6) -> str:
    """One sentence naming each unsupported location, or "" when every slot has a reader."""
    rows = studio_only(rows)
    if not rows:
        return ""
    places = sorted({r["label"] for r in rows})
    kinds = sorted({r["preview"] for r in rows})
    shown = "; ".join(places[:limit]) + (f"; and {len(places) - limit} more" if len(places) > limit else "")
    return (f"Studio-only: {', '.join(kinds)} at {shown}. The game has no reader for these. "
            "Prepare a compatible copy (keeps this draft) and export the copy.")


def _valid_finish_id(id) -> bool:
    """``equipment_kits::valid_finish_id`` in Python: folder-safe, at most 64 chars."""
    return (isinstance(id, str) and bool(id) and len(id) <= 64
            and all(c.isascii() and (c.isalnum() or c == "_") for c in id))


def wall_section_problems(layout: dict) -> list[dict]:
    """Blocking problems in an ``artist_bays_v1`` ``wall_sections`` block, mirroring the Rust reader.

    ``layout`` may be in lot or canonical coordinates (exposure is shift-invariant). The material's
    albedo file is confirmed by the game reader at load, not here.
    """
    from .study_wall_finish import WINDOWS

    rows = layout.get("wall_sections")
    if rows is None:
        return []
    if not isinstance(rows, list):
        return [_violation("wall_sections", "wall_sections must be a list", blocks=True)]
    floors = {(c["x"], c["y"]): c.get("floors", 0) for c in layout.get("cells", ())}
    if len(rows) > sum(4 * f for f in floors.values()):
        return [_violation("wall_sections", "wall_sections has more rows than exposed faces", blocks=True)]
    seen, problems = set(), []
    allowed = {"x", "y", "storey", "face", "style", "material", "sign_ref"}
    for i, row in enumerate(rows):
        def bad(reason, at=None):
            return _violation("wall_sections", f"row {i}: {reason}", at, blocks=True)
        if not isinstance(row, dict):
            problems.append(bad("not an object"))
            continue
        extra = set(row) - allowed
        if extra:
            problems.append(bad(f"unknown field {sorted(extra)[0]!r}"))
            continue
        key_fields = ("x", "y", "storey", "face")
        if any(k not in row or not isinstance(row[k], int) or isinstance(row[k], bool) or row[k] < 0
               for k in key_fields):
            problems.append(bad("x, y, storey, face must be non-negative integers"))
            continue
        x, y, z, side = (row[k] for k in key_fields)
        key = (x, y, z, side)
        if side >= 4:
            problems.append(bad(f"face {side} is outside 0..3", [list(key)]))
            continue
        dx, dy = SIDES[side]
        height = floors.get((x, y), 0)
        if not height or not (z < height and z >= floors.get((x + dx, y + dy), 0)):
            problems.append(bad(f"{list(key)} is not an exposed wall", [list(key)]))
            continue
        if "style" in row and row["style"] is not None and row["style"] not in WINDOWS:
            problems.append(bad(f"invalid style {row['style']!r}", [list(key)]))
            continue
        if "material" in row and row["material"] is not None and not _valid_finish_id(row["material"]):
            problems.append(bad(f"invalid material id {row['material']!r}", [list(key)]))
            continue
        if "sign_ref" in row and row["sign_ref"] is not None:
            sign = row["sign_ref"]
            if not isinstance(sign, str) or not sign.strip() or len(sign) > 128:
                problems.append(bad("invalid sign reference", [list(key)]))
                continue
        if key in seen:
            problems.append(bad(f"duplicate wall {list(key)}", [list(key)]))
            continue
        seen.add(key)
    return problems


def wall_section_problems_for_study(study) -> list[dict]:
    """Blocking wall-finish problems for a Study: orphaned faces and unknown materials."""
    if not study.wall_finishes:
        return []
    from .study_wall_finish import faces, material_id

    live = faces(study)
    problems = []
    for x, y, z, side, finish in study.wall_finishes:
        if (x, y, z, side) not in live:
            problems.append(_violation("wall.orphaned",
                f"Local wall finish at bay {x + 1},{y + 1} storey {z + 1} {FACE_NAMES[side]} "
                f"no longer matches an exposed wall", [[x, y, z, side]], blocks=True, frame="bay"))
        else:
            try:
                material_id(finish.surface)
            except ValueError as exc:
                problems.append(_violation("wall.material", str(exc), [[x, y, z, side]],
                                           blocks=True, frame="bay"))
    return problems


def compatible_copy(study):
    """Explicit fallback: a copy without Studio-only slots, plus the list that was stripped.

    The original draft is a frozen dataclass and stays unchanged. Wall finishes now export through
    ``wall_sections``, so with no Studio-only slots the copy is the study itself.
    """
    stripped = studio_only(slot_trace(study))
    if not stripped:
        return study, stripped
    return replace(study, wall_finishes=()), stripped


def export_gate(study, *, base_catalog_id: str | None = None, known_rows=None) -> dict:
    """Enable or disable game export with one reason. Studio-only slots and blocking limits disable it."""
    from dataclasses import replace
    if base_catalog_id is not None and study.catalog_id != base_catalog_id:
        study = replace(study, catalog_id=base_catalog_id)
    trace = slot_trace(study)
    limits = study_limits(study, base_catalog_id=base_catalog_id, known_rows=known_rows)
    # Local drafts may retain unresolved edits. Game variants must include every installed row.
    for issue in limits["violations"]:
        if issue["id"] == "equipment.placement":
            issue["blocks_export"] = True
            limits["ok"] = False
            limits["reason"] = limits["reason"] or issue["reason"]
    wall_problems = wall_section_problems_for_study(study)
    reason = studio_only_reason(trace) or limits["reason"]
    if wall_problems and not reason:
        reason = wall_problems[0]["reason"]
    try:
        extent = extent_from_study(study).to_dict()
    except ValueError:
        extent = None
    return dict(enabled=not reason, reason=reason, studio_only=studio_only(trace), limits=limits,
                extent=extent, wall_problems=wall_problems)


def recipe_studio_only(recipe: dict) -> list[dict]:
    """Studio-only slots recorded in an export's recipe.json (``rules.wall_finishes``)."""
    rules = recipe.get("rules") or {}
    return wall_finish_slots(rules.get("wall_finishes") or ())


def promotion_summary(extent: ExportExtent, notes: dict | None = None) -> dict:
    """Exported origin and padding for the promotion result."""
    d = extent.to_dict()
    d["dropped"] = list((notes or {}).get("dropped", ()))
    return d
