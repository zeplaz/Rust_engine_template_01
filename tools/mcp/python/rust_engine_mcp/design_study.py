"""Replayable Studio concept studies. These never write an assembly or a registry."""
from dataclasses import asdict, dataclass, replace
import json
import math
from pathlib import Path
from uuid import uuid4

from PIL import ImageFilter, Image, ImageDraw, ImageEnhance, ImageChops

from .paths import repo_root
from .study_geometry import (bays, resolved_features, entrance_sides, DOOR_STYLES,
                             FEATURE_TYPES, emission_scale, connector_kind)
from .study_shapes import SHAPES, base_heights
from .study_preview import (PreviewState, check_lights, default_light, light_level, night_strength,
                            upgrade_light, light_heading, light_scales, light_tuning, heading_vector, AIMED,
                            POWER_OPERATING, wall_light_slots, warning_on, broken_block_top, GONE_FRAC, LIGHT_TYPES)
from .surface_rules import Surface, generate_maps, relight
from .study_wall_finish import Finish, local_openings, read_finish, sign_patch, wall_texture

ZONES = ("Utility room", "Storage", "Workshop", "Reinforced")
POWER = ("Powered", "Brownout", "Off")
FACADES = ("Loft", "Arcade", "Ribbon", "Workshop")
BODIES = ("Box truck", "City bus", "Flatbed", "Van")
SKIES = ("Day", "Dusk", "Night")
# What fills an open bay inside the design grid (courtyards, gaps). Ground draws nothing: terrain shows.
# The engine draws these as a look only. A pool has no water simulation.
YARD_FILLS = ("Ground", "Grass", "Paved", "Trees", "Pool")


@dataclass(frozen=True)
class StudyAccess:
    # Coordinates remain in editable lot space until canonical export.
    doors: tuple = ()  # (id, x, y, face) at the existing door anchor
    primary_door_id: str = ""
    ties: tuple = ()  # (id, x, y, face, service, primary)
    routes: tuple = ()  # (id, tie_id, target_id, cells)
    pads: tuple = ()  # (id, kind, cells)
    reserved_open: tuple = ()

# studio_package_limits_v1.json: the total bay budget, and at least 2 bays on each side.
def _lot_limit() -> int:
    """Total bays from the limits file (the one source, SCALE-LIMIT); the fallback mirrors it."""
    try:
        path = repo_root() / "assets/configs/buildings/studio_package_limits_v1.json"
        return int(json.loads(path.read_text(encoding="utf-8"))["footprint"]["max_total_bays"])
    except (OSError, ValueError, KeyError, TypeError):
        return 65536


MAX_LOT_BAYS = _lot_limit()
MAX_AXIS_BAYS = MAX_LOT_BAYS // 2


@dataclass(frozen=True)
class Study:
    surface: Surface = Surface()
    shape: str = "Corner L"
    shape_name: str = ""
    width: int = 7
    depth: int = 6
    floors: int = 4
    wing: int = 2
    setback: int = 1
    facade: str = "Loft"
    body: str = "Box truck"
    bays: int = 6
    axles: int = 2
    stripe: str = "Amber"
    sky: str = "Day"
    azimuth: int = 245
    occupancy: int = 55
    power: str = "Powered"
    door: str = "Service"
    # Street door bay marked primary. None lets the engine pick the door nearest the facade centre.
    primary_door: tuple[int, int] | None = None
    density: int = 10
    detail_seed: int = 42
    features: tuple[tuple[int, int, str], ...] = ()
    zones: tuple[tuple[int, int, str], ...] = ()
    edits: tuple[tuple[int, int, int], ...] = ()
    # Game catalog row this design is for (file stem under assets/configs/buildings).
    catalog_id: str = ""
    # Studio design id this draft was forked from (CAT-5 records it on *Save copy* / *Copy into a
    # new design*; "" = an original, unforked design). Persists through save/load like any rule.
    forked_from: str = ""
    # Authored lights: (x, y, kind, colour, behaviour, pulse_chz, irregularity_pct, when,
    # aim_deg, swivel, arc_deg, rpm) and, once adjusted, (size, glow, brightness, reach).
    lights: tuple[tuple, ...] = ()
    # Fill for every open bay inside the grid, and per-bay overrides (x, y, fill).
    courtyard: str = "Ground"
    yard: tuple[tuple[int, int, str], ...] = ()
    # PK-2 process equipment: (x, y, piece_id, quarter turns clockwise). Pieces come from the kit library.
    equipment: tuple[tuple[int, int, str, int], ...] = ()
    # PK-9 finish overrides per placed piece: (x, y, piece_id, material profile id).
    finishes: tuple[tuple[int, int, str, str], ...] = ()
    # Local (x, y, storey, face), independent of camera and retained if a wall goes dormant.
    wall_finishes: tuple[tuple[int, int, int, int, Finish], ...] = ()
    # Bays the generator must leave exactly as authored (height, paint and any piece over them).
    locks: tuple[tuple[int, int], ...] = ()
    # C3 stable equipment identity: (instance id, x, y, piece_id, turn) per placed piece, and finish
    # overrides keyed by instance id. ``finishes`` stays the coordinate-keyed export mirror (study_instances).
    equipment_ids: tuple[tuple[str, int, int, str, int], ...] = ()
    instance_finishes: tuple[tuple[str, str], ...] = ()
    # Local (x, y, face). None keeps legacy automatic entrances, while () explicitly has none.
    doors: tuple[tuple[int, int, int], ...] | None = None
    access: StudyAccess | None = None
    # (kind, tier, points[, pins]); points are local bay coordinates and pins are ordered
    # (instance_id, piece_id, port_id) tuples. Older unpinned runs remain visual-only.
    connectors: tuple[tuple, ...] = ()
    # Half-open bay rectangles [x0, y0, x1, y1] where new equipment may be installed.
    expansion: tuple[tuple[int, int, int, int], ...] = ()

    def __post_init__(self):
        seen_walls = set()
        for x, y, z, side, finish in self.wall_finishes:
            key = (x,y,z,side)
            if (any(type(i) is not int for i in key) or not isinstance(finish, Finish)
                    or not (0 <= x < MAX_AXIS_BAYS and 0 <= y < MAX_AXIS_BAYS and 0 <= z < 12 and 0 <= side < 4)
                    or key in seen_walls):
                raise ValueError("Invalid or duplicate local wall finish")
            seen_walls.add(key)
        if not isinstance(self.shape_name,str) or len(self.shape_name)>100:
            raise ValueError("Invalid saved shape name")
        # The engine registers every non-underscore *.json stem, dots included (….example).
        if (not isinstance(self.catalog_id,str) or len(self.catalog_id)>80
                or any(not (c.isascii() and (c.isalnum() or c in "_.")) for c in self.catalog_id)
                or self.catalog_id.startswith(("_",".")) or ".." in self.catalog_id):
            raise ValueError("Catalog row must be a building file name such as abm_site_v1")
        check_lights(self.lights)
        for layer, names in ((self.features, FEATURE_TYPES), (self.zones, ZONES), (self.yard, YARD_FILLS)):
            if len(layer) > MAX_LOT_BAYS:
                raise ValueError("Too many painted cells")
            for x,y,kind in layer:
                if (type(x) is not int or type(y) is not int or not 0 <= x < MAX_AXIS_BAYS
                        or not 0 <= y < MAX_AXIS_BAYS or kind not in names):
                    raise ValueError("Invalid cell feature")
        if (len(self.locks) > MAX_LOT_BAYS or len(set(self.locks)) != len(self.locks)
                or any(not isinstance(p, tuple) or len(p) != 2 or any(type(v) is not int or not 0 <= v < MAX_AXIS_BAYS for v in p)
                       for p in self.locks)):
            raise ValueError("Invalid bay lock")
        if len(self.equipment) > 200:
            raise ValueError("Too many equipment pieces")
        for row in self.equipment:
            if (len(row) != 4 or any(type(v) is not int for v in (row[0], row[1], row[3]))
                    or not (0 <= row[0] < MAX_AXIS_BAYS and 0 <= row[1] < MAX_AXIS_BAYS and 0 <= row[3] < 4)
                    or not isinstance(row[2], str) or not 0 < len(row[2]) <= 64
                    or any(not (c.isascii() and (c.isalnum() or c == "_")) for c in row[2])):
                raise ValueError("Invalid equipment piece")
        from .study_instances import check_fields as _check_instances
        _check_instances(self)
        if len(self.finishes) > 200:
            raise ValueError("Too many equipment finishes")
        for row in self.finishes:
            if (len(row) != 4 or any(type(v) is not int for v in row[:2])
                    or any(not isinstance(v, str) or not 0 < len(v) <= 64
                           or any(not (c.isascii() and (c.isalnum() or c == "_")) for c in v) for v in row[2:])):
                raise ValueError("Invalid equipment finish")
        if len(self.connectors) > 200:
            raise ValueError("Too many connectors")
        for row in self.connectors:
            if (not isinstance(row, tuple) or len(row) not in (3, 4)
                    or not isinstance(row[0], str) or connector_kind(row[0]) is None
                    or type(row[1]) is not int or not 0 <= row[1] < 8
                    or not isinstance(row[2], tuple) or not 2 <= len(row[2]) <= 64):
                raise ValueError("Invalid connector")
            for point in row[2]:
                if (not isinstance(point, tuple) or len(point) != 2
                        or any(isinstance(v, bool) or not isinstance(v, (int, float)) for v in point)
                        or any(not math.isfinite(float(v)) for v in point)):
                    raise ValueError("Invalid connector point")
            if len(row) == 4:
                pins = row[3]
                if (not isinstance(pins, tuple) or len(pins) != 2
                        or any(not isinstance(pin, tuple) or len(pin) != 3
                               or any(not isinstance(value, str) or not value.strip() for value in pin)
                               for pin in pins)):
                    raise ValueError("Invalid connector pins")
        if len(self.edits) > MAX_LOT_BAYS:
            raise ValueError("Too many plan edits")
        for x, y, h in self.edits:
            if any(type(v) is not int for v in (x,y,h)) or x < 0 or y < 0 or not 0 <= h <= 12:
                raise ValueError("Invalid plan edit")
        if self.primary_door is not None:
            if (not isinstance(self.primary_door, tuple) or len(self.primary_door) != 2
                    or any(type(v) is not int for v in self.primary_door)):
                raise ValueError("Primary door must be a bay coordinate")
        if self.doors is not None:
            seen_doors = set()
            for x, y, face in self.doors:
                if (any(type(v) is not int for v in (x, y, face)) or x < 0 or y < 0
                        or not 0 <= face < 4 or (x, y) in seen_doors):
                    raise ValueError("An authored door needs a unique bay and a face from 0 to 3")
                seen_doors.add((x, y))
        for key, choices in (("door", DOOR_STYLES), ("power", POWER), ("shape", SHAPES), ("facade", FACADES), ("body", BODIES),
                             ("stripe", ("Amber", "Ivory", "Coral", "None")), ("sky", SKIES),
                             ("courtyard", YARD_FILLS)):
            if getattr(self, key) not in choices:
                raise ValueError(f"Invalid {key}")
        for key, lo, hi in (("density", 0, 100), ("detail_seed", 0, 999999),
                            ("floors", 1, 12), ("wing", 1, 5), ("setback", 0, 3),
                            ("bays", 3, 9), ("axles", 2, 3), ("azimuth", 0, 360),
                            ("occupancy", 0, 100)):
            value = getattr(self, key)
            if type(value) is not int or not lo <= value <= hi:
                raise ValueError(f"{key} must be {lo}–{hi}")
        # ART-TILE-LIMIT: the lot may exceed 24 bays per axis; the shared total-bay budget is
        # enforced at export. Keep only the 2-bay-per-axis minimum here.
        for key in ("width", "depth"):
            value = getattr(self, key)
            if type(value) is not int or value < 2:
                raise ValueError(f"{key} must be at least 2 bays")

    def heights(self):
        w, d = self.width, self.depth
        result = base_heights(self.shape, w, d, self.floors, self.wing, self.setback)
        for x, y, h in self.edits:
            if x < w and y < d:
                if h:
                    result[x,y] = h
                else:
                    result.pop((x,y), None)
        if not result:
            raise ValueError("Keep at least one occupied bay")
        return result

    def fork(self, *, from_id: str = "") -> "Study":
        """A forked draft recording its lineage. CAT-5's *Save copy* / *Copy into a new design*
        call this; ``from_id`` names the design this copy came from (a Studio design id)."""
        return replace(self, forked_from=from_id)


def yard_fills(study, heights=None):
    """Fill per open in-grid bay, as the engine draws it.

    Built bays and open bays that still carry a stale painted feature, tag or light are
    left out (they are listed as inactive in the export), as are bays left as Ground.
    """
    heights = study.heights() if heights is None else heights
    stale = {(r[0], r[1]) for r in (*study.features, *study.zones, *study.lights)}
    override = {(x, y): fill for x, y, fill in study.yard}
    out = {}
    for y in range(study.depth):
        for x in range(study.width):
            if (x, y) in heights or (x, y) in stale:
                continue
            fill = override.get((x, y), study.courtyard)
            if fill != "Ground":
                out[x, y] = fill
    return out


def yard_regions(yard):
    """Area in square metres for each edge-connected patch of the same finish."""
    remaining = set(yard)
    areas = {}
    while remaining:
        seed = remaining.pop()
        cells = [seed]
        for x, y in cells:
            for neighbour in ((x-1,y), (x+1,y), (x,y-1), (x,y+1)):
                if neighbour in remaining and yard[neighbour] == yard[seed]:
                    cells.append(neighbour)
                    remaining.remove(neighbour)
        areas.update(dict.fromkeys(cells, 16 * len(cells)))
    return areas


# Clockwise boundary edges (+y down) with the region on the right: top, right, bottom, left.
_EDGES = (((0, -1), (0, 0), (1, 0)), ((1, 0), (1, 0), (1, 1)),
          ((0, 1), (1, 1), (0, 1)), ((-1, 0), (0, 1), (0, 0)))


def _loops(cells):
    """Closed corner loops around an edge-connected cell set. Outer loops run clockwise."""
    out = {}
    for x, y in cells:
        for (dx, dy), a, b in _EDGES:
            if (x+dx, y+dy) not in cells:
                out.setdefault((x+a[0], y+a[1]), []).append((x+b[0], y+b[1]))
    loops = []
    while out:
        start = min(out)
        loop, here, prev = [start], start, None
        while True:
            options = out[here]
            if len(options) > 1 and prev is not None:
                # Diagonal contact: turn so cells touching only at a corner get separate loops.
                hx, hy = here[0]-prev[0], here[1]-prev[1]
                options.sort(key=lambda q: hx*(q[1]-here[1]) - hy*(q[0]-here[0]))
            nxt = options.pop(0)
            if not options:
                del out[here]
            prev, here = here, nxt
            if here == start:
                break
            loop.append(here)
        loops.append(loop)
    return loops


def _signed_area(loop):
    return sum(a[0]*b[1] - b[0]*a[1] for a, b in zip(loop, loop[1:] + loop[:1])) / 2


def yard_contours(yard):
    """Connected courtyard regions (same fill, edge contact) with outline and hole loops.

    Each row: dict(fill, cells, area_m2, outer=[loops], holes=[loops]). Loops are corner points
    in bay units. Diagonal contact makes separate regions. Cheap enough to run per plan draw.
    """
    remaining, regions = set(yard), []
    while remaining:
        seed = min(remaining)
        remaining.discard(seed)
        cells = [seed]
        for x, y in cells:
            for n in ((x-1, y), (x+1, y), (x, y-1), (x, y+1)):
                if n in remaining and yard[n] == yard[seed]:
                    cells.append(n)
                    remaining.discard(n)
        loops = _loops(set(cells))
        regions.append(dict(fill=yard[seed], cells=sorted(cells), area_m2=16*len(cells),
                            outer=[l for l in loops if _signed_area(l) > 0],
                            holes=[l for l in loops if _signed_area(l) < 0]))
    return regions


def yard_hash(seed, x, y, k=0):
    """Deterministic 0..1 value per bay from the detail seed (trees and grass speckle)."""
    n = (seed*73856093 ^ (x+101)*19349663 ^ (y+211)*83492791 ^ (k+1)*2654435761) & 0xFFFFFFFF
    n = (n ^ (n >> 13))*1274126177 & 0xFFFFFFFF
    return ((n ^ (n >> 16)) & 0xFFFF)/0xFFFF


def tree_spots(seed, x, y):
    """One to three tree positions (bay-local 0..1) and canopy radii for a Trees bay."""
    count = 1 + int(yard_hash(seed, x, y)*2.999)
    spots = []
    for k in range(count):
        u = .22 + .56*yard_hash(seed, x, y, 3*k+1)
        v = .22 + .56*yard_hash(seed, x, y, 3*k+2)
        r = .2 + .1*yard_hash(seed, x, y, 3*k+3)
        spots.append((u, v, r))
    return spots


YARD_PLAN = {"Grass":"#4f8a45", "Paved":"#8b9196", "Trees":"#2f6b35", "Pool":"#3f8fb8"}


def plan_image(study):
    result = Image.new("RGB", (640, 560), "#131d29")
    draw = ImageDraw.Draw(result)
    pitch = min(560//study.width, 480//study.depth)
    # Lots past about 190 m a side: bays shrink below 3 px, so draw them as a fractional grid
    # with no gap and no per-bay lettering (SCALE-LIMIT). Smaller lots draw exactly as before.
    small = pitch < 3
    if small:
        pitch = min(560/study.width, 480/study.depth)
    heights = study.heights()
    features = resolved_features(heights, asdict(study))
    doors = entrance_sides(heights, asdict(study))
    zones = {(x,y):name for x,y,name in study.zones}
    yard = yard_fills(study, heights)
    for x in range(study.width):
        for y in range(study.depth):
            i,j = 40+x*pitch,40+y*pitch
            h = heights.get((x,y),0)
            fill = (31,68+h*8,112+h*8) if h else YARD_PLAN.get(yard.get((x,y)),"#263746")
            if small:
                draw.rectangle((int(i),int(j),max(int(i),int(i+pitch)-1),max(int(j),int(j+pitch)-1)),fill=fill)
                continue
            draw.rectangle((i,j,i+pitch-2,j+pitch-2),fill=fill)
            if not h:
                continue
            draw.text((i+pitch/2,j+pitch/2),str(h),anchor="mm",font_size=min(18,pitch//2))
            feature = features.get((x,y))
            if feature:
                short = {"Transformer":"TR","AC":"AC"}.get(feature,feature[0])
                draw.text((i+2,j+1),short,fill="#ffdc83",font_size=min(13,pitch//2))
            if (x,y) in zones:
                draw.text((i+pitch-4,j+pitch-4),zones[x,y][0],anchor="rs",fill="#ffb4cf",font_size=min(13,pitch//2))
            if (x,y) in doors:
                a,b = pitch*.2,pitch*.8
                line = ((pitch-3,a,pitch-3,b),(a,pitch-3,b,pitch-3),(2,a,2,b),(a,2,b,2))[doors[x,y]]
                draw.line((i+line[0],j+line[1],i+line[2],j+line[3]),"#ffc353",3)
    draw.text((40,12), f"{study.width*4} m x {study.depth*4} m    /    {len(heights)*16} sq m footprint",font_size=16)
    draw.text((40,526),"STREET  /  4 m grid  /  D door   L lamp   S stack   V vent   T tank   TR transformer",font_size=13)
    draw.text((40,543),"Tags   U utility room     S storage     W workshop     R reinforced",fill="#ffb4cf",font_size=12)
    return result


RUBBLE = (107, 97, 84)  # Engine layers.rs rubble shade [0.42, 0.38, 0.33].


def standing_heights(heights, view):
    """Floors standing per bay (float) under the preview's damage, plus the broken bays.

    Mirrors layers.rs build_site: a broken 16 m column becomes four quarter blocks of jagged
    rubble (each quarter is 2 × 2 studio bays); a column worn to GONE_FRAC is gone.
    """
    fracs = view.fracs() if view else {}
    ox, oy = view.tile_offset if view else (0, 0)
    eff, broken = {}, set()
    for (x, y), h in heights.items():
        f = fracs.get((x//4, y//4), 1.0)
        if f >= 0.999:
            eff[x,y] = float(h)
            continue
        broken.add((x, y))
        if f <= GONE_FRAC:
            eff[x,y] = 0.12
            continue
        k = (x % 4)//2 + 2*((y % 4)//2)
        eff[x,y] = max(0.25, h*f*broken_block_top(x//4+ox, y//4+oy, k))
    return eff, broken


def view_xy(x, y, turns):
    """Rotate a local offset about the lot centre in plan coordinates (+y down)."""
    return ((x, y), (-y, x), (-x, -y), (y, -x))[turns % 4]


@dataclass(frozen=True)
class DraftView:
    """Forward and inverse projection of one rendered draft (640 px frame). View only, never saved."""
    ox: float
    oy: float
    unit: float
    turns: int
    width: int
    depth: int

    def project(self, x, y, z=0.0):
        """Frame pixel for plan point (x, y) in bays at z storeys."""
        sx, sy = view_xy(x, y, self.turns)
        return self.ox + self.unit*(sx-sy), self.oy + self.unit*((sx+sy)*.5 - z*.8)

    def ground(self, px, py, z=0.0):
        """Plan point (bays, unrounded) under a frame pixel on the plane z storeys up."""
        u = (px-self.ox) / (2*self.unit)
        v = (py-self.oy) / self.unit + z*.8
        return view_xy(v+u, v-u, -self.turns)

    def bay_at(self, px, py, heights):
        """The roof or ground bay under a pixel. The tallest surface covering the pixel wins."""
        for z in sorted({h for h in heights.values() if h > 0}, reverse=True):
            cell = tuple(map(math.floor, self.ground(px, py, z)))
            if heights.get(cell) == z:
                return cell
        cell = tuple(map(math.floor, self.ground(px, py)))
        return cell if 0 <= cell[0] < self.width and 0 <= cell[1] < self.depth else None

    def outline(self, x, y, z=0.0):
        return [self.project(x+i, y+j, z) for i, j in ((0, 0), (1, 0), (1, 1), (0, 1))]

    def extent_m(self):
        """(across, deep) metres as displayed: the lot dimensions swap on odd quarter turns."""
        w, d = self.width*4, self.depth*4
        return (d, w) if self.turns % 2 else (w, d)


@dataclass(frozen=True)
class YardProbe:
    """Inverse ground projection for a rendered draft. Never part of a saved Study."""
    ox: float
    oy: float
    unit: float
    turns: int
    yard: dict
    areas: dict
    covered: Image.Image

    def at(self, px, py):
        if not (0 <= px < self.covered.width and 0 <= py < self.covered.height):
            return None
        if self.covered.getpixel((int(px), int(py))):
            return None
        u = (px-self.ox) / (2*self.unit)
        v = (py-self.oy) / self.unit
        cell = tuple(map(math.floor, view_xy(v+u, v-u, -self.turns)))
        if cell in self.yard:
            return cell, self.yard[cell], self.areas[cell]
        return None


def wall_bays(heights, rules, eff, broken, turns=0):
    """Visible facade bays as (x, y, z, side, door, lit, torn) in draw order.

    A face shows where its neighbour stands lower. A face that only shows because the
    neighbour broke is torn: the scorched inner wall the blast exposed.
    """
    rooms = {(x,y,z,side): (door,lit) for x,y,z,side,door,lit in bays(heights, rules)}
    for x, y in sorted(heights, key=lambda p: sum(view_xy(*p, turns))):
        if (x, y) in broken:
            continue
        h = heights[x, y]
        for facing in (0, 1):
            side = (facing - turns) % 4
            dx, dy = view_xy(1, 0, side)
            nb = (x+dx, y+dy)
            for z in range(int(eff.get(nb, 0)), h):
                if (x, y, z, side) in rooms:
                    door, lit = rooms[x,y,z,side]
                else:
                    door, lit = False, False
                yield x, y, z, side, door, lit, z < heights.get(nb, 0)


def building_scene(s, maps, view=None, *, inspect_yard=False):
    """Static axonometric study plus anchors for the animated overlay. Draw far bays first."""
    view = view or PreviewState()
    state = view.state
    heights = s.heights()
    rules = dict(asdict(s), power=state.power)
    eff, broken = standing_heights(heights, view)
    features = resolved_features(heights, rules)
    emission = emission_scale(rules)
    day = s.sky == "Day"
    sky, ambient, key = {
        "Day": ("#d7e1e4", .67, .58), "Dusk": ("#586176", .44, .43),
        "Night": ("#121e31", .23, .17)
    }[s.sky]
    result = Image.new("RGB", (1280, 1120), sky)
    draw = ImageDraw.Draw(result)
    a = math.radians({"Day":245, "Dusk":220, "Night":290}[s.sky])
    sun = (math.cos(a), -math.sin(a))
    # Frame on the intact building so damage stages compare at the same scale.
    floors = max(heights.values()) + (2 if "Smokestack" in features.values() else 0)
    # Equipment can stand far above the roof (a 40 m column is 13 storeys).
    tops = [max(v[2] for _, q in quads for v in q) / 3 for _, quads in equipment_preview(s, heights) if quads]
    floors = max([floors, *tops])
    unit = min(1140/(s.width+s.depth), 960/((s.width+s.depth)*.5+floors*.8))
    turns = view.view_turns % 4
    mx, my = view_xy(s.width/2, s.depth/2, turns)
    ox = 640-(mx-my)*unit
    oy = 560+unit*(floors*.4-(mx+my)*.5)
    anchors = []

    def point(x, y, z):
        x, y = view_xy(x, y, turns)
        return (round(ox+unit*(x-y)), round(oy+unit*((x+y)*.5-z*.8)))

    def diamond(x, y, z):
        return [point(x+i, y+j, z) for i, j in ((0,0), (1,0), (1,1), (0,1))]

    def anchor(kind, x, y, z, **extra):
        px, py = point(x, y, z)
        # Screen step (640 px frame) for one bay along local +x and +y, to aim beams.
        def step(axis):
            dx, dy = view_xy(*axis, turns)
            return (dx-dy)*unit/2, (dx+dy)*unit/4
        anchors.append(dict(kind=kind, at=(px/2, py/2), unit=unit/2, ex=step((1,0)),
                            ey=step((0,1)), **extra))

    yard = yard_fills(s, heights)
    ground = draw_yard(yard, s, point, diamond, result.size) if yard else None
    shade_mask = Image.new("L", result.size, 0) if yard else None
    mask_pen = ImageDraw.Draw(shade_mask) if yard else None
    for (x, y), height in eff.items():
        dist = min(2.6, height*(.65 if s.sky == "Dusk" else .34))
        base = diamond(x, y, 0)
        tip = diamond(x-sun[0]*dist, y-sun[1]*dist, 0)
        shadow = "#a2b3b9" if day else "#273347" if s.sky == "Dusk" else "#0c1524"
        draw.polygon(tip, fill=shadow)
        for i in range(4):
            draw.polygon([base[i-1], base[i], tip[i], tip[i-1]], fill=shadow)
            if mask_pen:
                mask_pen.polygon([base[i-1], base[i], tip[i], tip[i-1]], fill=255)
        if mask_pen:
            mask_pen.polygon(tip, fill=255)
    if ground is not None:
        # Courtyard fills sit on the ground; building shadows darken them instead of covering them.
        lit = ground.convert("RGB")
        dim = ImageEnhance.Brightness(lit).enhance({"Day": .62, "Dusk": .55, "Night": .5}[s.sky])
        result.paste(Image.composite(dim, lit, shade_mask), mask=ground.getchannel("A"))
        if inspect_yard:
            before = result.resize((640, 560), Image.Resampling.NEAREST)

    for cx, cy, radius in view.craters:
        # Impact: a scorched crater at the hit and the warhead's blast radius on the ground.
        def ring(scale):
            return [point(cx/4+math.cos(a)*radius/4*scale, cy/4+math.sin(a)*radius/4*scale, 0)
                    for a in (i*math.pi/18 for i in range(36))]
        draw.polygon(ring(1.0), outline="#b0453a")
        draw.polygon(ring(.32), fill="#2b2220", outline="#4a3528")
        draw.polygon(ring(.14), fill="#151110")

    fixtures = wall_light_slots(heights, s.lights)

    def wall(side, door, lit, torn, plain=False, finish=None):
        # 4 x 3 metre facade bay, with 2 metre surface repeats.
        source = wall_texture(finish.surface) if finish and finish.surface != s.surface else maps["albedo"]
        tile = source.resize((80, 80), Image.Resampling.LANCZOS)
        patch = Image.new("RGB", (160, 120))
        for i in (0, 80):
            for j in (0, 80):
                patch.paste(tile, (i, j))
        pen = ImageDraw.Draw(patch)
        pen.rectangle((0, 0, 159, 8), "#b6b4aa")
        pen.rectangle((0, 9, 159, 14), "#49474a")
        glass = "#41617a" if day else "#24374f"
        spans, top, bottom = local_openings(s, finish, door)
        mode = finish.window if finish and not door else "Inherited"
        if plain:
            # A wall lamp or sign hangs here instead of a window.
            spans, lit = [], False
        for left, right in spans:
            pen.rectangle((left-5, top-5, right+5, bottom+4), "#242d36")
            pen.rectangle((left, top, right, bottom), glass)
            if mode == "Gabled":
                pen.polygon([(left,top),(80,14),(right,top)],glass,"#313942",width=3)
            if mode == "Inherited" and s.facade == "Arcade" and not door:
                pen.pieslice((left, 16, right, 46), 180, 360, glass, "#313942", 4)
            pen.rectangle((left-6, bottom, right+6, bottom+5), "#d8d2bc")
        if finish and (finish.sign or finish.pixels):
            patch.paste(sign_patch(finish).resize((114,12),Image.Resampling.LANCZOS),(23,1))
        shade = ambient+key*max(0, sun[side % 2] * (1 if side < 2 else -1))
        patch = ImageEnhance.Brightness(patch).enhance(shade)
        pen = ImageDraw.Draw(patch)
        if torn:
            # Studio cue: a blast-exposed inner wall. Soot, empty openings, cracked edge.
            soot = Image.new("RGB", patch.size, "#1d1a18")
            patch = Image.blend(patch, soot, .55)
            pen = ImageDraw.Draw(patch)
            for left, right in spans:
                pen.rectangle((left, top, right, bottom), "#0e0d0d")
            pen.line([(0, 4), (30, 18), (52, 9), (88, 26), (120, 12), (159, 30)], "#4b3b31", 5)
            return patch
        for left, right in spans:
            if mode == "Infill":
                pen.rectangle((left,top,right,bottom-1),"#887c70")
                continue
            if lit:
                pen.rectangle((left, top, right, bottom-1), "#936735" if emission<1 else "#ffd593")
            if door and s.door!="Shop":
                industrial = s.door in ("Garage","Warehouse","Industrial gate","Factory")
                tone = "#604834" if s.door in ("Residential","Brick entry") else "#43606c"
                pen.rectangle((left,top+17,right,bottom),tone,outline="#171e24",width=4)
                if industrial:
                    for v in range(top+22,bottom,9):
                        pen.line((left,v,right,v),"#28333c",3)
                else:
                    pen.line((80,top+18,80,bottom),"#24303a",4)
                    pen.ellipse((85,79,91,85),"#f3bd6b")
                pen.rectangle((left+5,top+8,right-5,top+23),
                              ("#936735" if emission<1 else "#ffd593") if lit else glass)
                pen.rectangle((left-6,top-9,right+6,top-2),"#c39158")
                continue
            if mode in ("Single","Paired","Gabled","Ribbon"):
                continue
            for i in range(left+25, right, 26):
                pen.line((i, top, i, bottom), "#28333c", 4)
            pen.line((left, top+18, right, top+18), "#28333c", 3)
        return patch

    def rubble(x, y, top):
        """Jagged masonry block, engine rubble colour, lit like a wall."""
        for facing in (0,1):
            side = (facing-turns) % 4
            dx, dy = view_xy(1,0,side)
            lo = min(eff.get((x+dx,y+dy),0),top)
            quad = (((1,0),(1,1)),((1,1),(0,1)),((0,1),(0,0)),((0,0),(1,0)))[side]
            shade = (ambient+key*max(0, sun[0]*dx+sun[1]*dy))*(.9 if side%2 else .75)
            colour = tuple(round(c*shade) for c in RUBBLE)
            (ax, ay), (bx, by) = quad
            draw.polygon([point(x+ax,y+ay,lo), point(x+bx,y+by,lo),
                          point(x+bx,y+by,top), point(x+ax,y+ay,top)], fill=colour)
        cap = tuple(round(c*(ambient+key*.6)) for c in RUBBLE)
        draw.polygon(diamond(x, y, top), fill=cap)
        # Loose blocks on the break so it reads as rubble, not a flat stub.
        rng = (x*92821 + y*68917) & 0xFFFF
        for k in range(3):
            i, j = ((rng >> (k*4)) & 7)/10+.1, ((rng >> (k*4+2)) & 7)/10+.1
            size = .14 + ((rng >> k) & 3)*.04
            draw.polygon([point(x+i, y+j, top), point(x+i+size, y+j, top+.08),
                          point(x+i+size, y+j+size, top), point(x+i, y+j+size, top+.12)],
                         fill=tuple(round(c*.7) for c in cap), outline=tuple(round(c*.5) for c in cap))

    lights_at = {}
    for row in s.lights:
        lights_at.setdefault((row[0], row[1]), []).append(row)
    cache = {}
    walls = {}
    overrides = {(x,y,z,side): finish for x,y,z,side,finish in s.wall_finishes}
    for x, y, z, side, door, lit, torn in wall_bays(heights, rules, eff, broken, turns):
        walls.setdefault((x, y), []).append((z, side, door, lit, torn))
    trees = [p for p, fill in yard.items() if fill == "Trees"]
    pieces = equipment_preview(s, heights, broken, turns=turns, craters=view.craters)
    order = [(sum(view_xy(*p, turns)), 0, p) for p in (*heights, *trees)] + [(key, 1, i) for i, (key, _) in enumerate(pieces)]
    for _, kind, item in sorted(order, key=lambda r: (r[0], r[1])):
        if kind == 1:
            draw_piece(draw, pieces[item][1], point, sun, ambient, key, turns)
            continue
        x, y = item
        if (x, y) not in heights:
            draw_trees(draw, s, x, y, point, unit)
            continue
        if (x, y) in broken:
            rubble(x, y, eff[x, y])
            continue
        h = heights[x, y]
        for z, side, door, lit, torn in walls.get((x, y), ()):
            plain = not door and not torn and (x, y, z, side) in fixtures
            finish = None if torn else overrides.get((x,y,z,side))
            k = side, door, lit, torn, plain, finish
            if k not in cache:
                patch = wall(*k).convert("RGBA")
                facing = (side+turns) % 4
                slope = -.5 if facing == 0 else .5
                offset = -.5*unit if facing == 0 else 0
                cache[k] = patch.transform((math.ceil(unit), math.ceil(1.3*unit)),
                    Image.Transform.AFFINE, (160/unit, 0, 0, -slope*150/unit, 150/unit, offset*150/unit),
                    Image.Resampling.BILINEAR)
            px, py = diamond(x, y, z+1)[-turns]
            result.paste(cache[k], (px if (side+turns)%4 == 0 else px-round(unit), py+round(.5*unit)), cache[k])
        roof = diamond(x, y, h)
        draw.polygon(roof, fill={"Day":"#939fa5","Dusk":"#69717c","Night":"#35445a"}[s.sky],
                     outline={"Day":"#88959b","Dusk":"#626b76","Night":"#303f55"}[s.sky])
        for i, neighbor in enumerate(((x,y-1),(x+1,y),(x,y+1),(x-1,y))):
            if eff.get(neighbor, 0) < h:
                draw.line((roof[i], roof[(i+1)%4]), "#ccd2cc" if day else "#697784", 4)
        feature = features.get((x,y))
        if feature in ("Smokestack","Tank","Lamp"):
            radius = unit*{"Smokestack":.19,"Tank":.39,"Lamp":.065}[feature]
            rise = {"Smokestack":1.65,"Tank":.68,"Lamp":.55}[feature]
            cx,cy = point(x+.5,y+.5,h+rise)
            _,by = point(x+.5,y+.5,h)
            draw.rectangle((cx-radius,cy,cx+radius,by),"#423c38" if feature=="Smokestack" else "#526575")
            draw.ellipse((cx-radius,cy-radius*.42,cx+radius,cy+radius*.42),"#242930" if feature=="Smokestack" else "#a6b7bd")
            if feature=="Lamp":
                r = max(3,radius*1.8)
                draw.ellipse((cx-r,cy-r,cx+r,cy+r),"#393e42" if not emission else "#fdd68a" if emission==1 else "#946e3b")
            if feature=="Smokestack":
                anchor("smoke", x+.5, y+.5, h+rise, radius=radius/2)
            if feature=="Tank":
                anchor("steam", x+.5, y+.5, h+rise)
        if feature in ("Vent","AC","Transformer"):
            def vent(z):
                return [point(x+i, y+j, h+z) for i,j in ((.2,.3),(.8,.3),(.8,.7),(.2,.7))]
            base, top = vent(0), vent(.24)
            for edge, colour in ((1, "#394651"), (2, "#54636f")):
                i, j = (edge-turns)%4, (edge+1-turns)%4
                draw.polygon([base[i],base[j],top[j],top[i]], colour)
            draw.polygon(top, "#c99047" if feature=="Transformer" else "#bbc4c5" if day else "#637385")
            if feature == "AC":
                for i in (.33, .67):
                    anchor("fan", x+i, y+.5, h+.24)
            else:
                for i in ((.35,.5,.65)):
                    draw.line((point(x+i,y+.36,h+.24),point(x+i,y+.64,h+.24)), "#364353", 2)
                if feature == "Vent":
                    anchor("steam", x+.5, y+.5, h+.3)
                elif feature == "Transformer":
                    anchor("hum", x+.5, y+.5, h+.3)
                    anchor("steam", x+.5, y+.5, h+.3)
                else:
                    anchor("hum", x+.5, y+.5, h+.3)
        for row in lights_at.get((x, y), ()):
            kind = row[2]
            index = s.lights.index(row)
            if kind == "Roof lamp":
                cx, cy = point(x+.5, y+.3, h+.55)
                _, by = point(x+.5, y+.3, h)
                draw.rectangle((cx-1, cy, cx+1, by), "#526575")
                anchor("light", x+.5, y+.3, h+.55, light=row, index=index, size=.07)
            elif kind == "Beacon":
                cx, cy = point(x+.75, y+.75, h+.95)
                _, by = point(x+.75, y+.75, h)
                draw.rectangle((cx-1, cy, cx+1, by), "#3d4650")
                anchor("light", x+.75, y+.75, h+.95, light=row, index=index, size=.06)
            elif kind == "Floodlight":
                cx, cy = point(x+.5, y+.5, h+.35)
                draw.rectangle((cx-4, cy-3, cx+4, cy+3), "#2c333b")
                anchor("flood", x+.5, y+.5, h+.35, light=row, index=index, size=.08)
            elif kind == "Lighthouse":
                # A short lantern tower; the beam turns around it.
                cx, cy = point(x+.5, y+.5, h+1.3)
                _, by = point(x+.5, y+.5, h)
                draw.polygon([(cx-unit*.12, by), (cx+unit*.12, by), (cx+unit*.07, cy), (cx-unit*.07, cy)], "#c9ccc4")
                draw.rectangle((cx-unit*.09, cy-unit*.16, cx+unit*.09, cy), "#2c333b")
                anchor("light", x+.5, y+.5, h+1.38, light=row, index=index, size=.07)
            else:
                from .study_preview import wall_light_face
                side = wall_light_face(heights, x, y)
                if (side+turns)%4 > 1:
                    continue
                dx, dy = view_xy(1,0,side)
                fx, fy = x+.5+dx*.5, y+.5+dy*.5
                z = .72 if kind == "Wall lamp" else max(.4, h-.35)
                if kind == "Sign":
                    span = [(fx+dy*t, fy-dx*t) for t in (-.35,.35)]
                    p, q = point(*span[0], z), point(*span[1], z)
                    draw.line((p, q), "#1e2329", max(4, round(unit*.12)))
                    anchors.append(dict(kind="sign", at=(p[0]/2, p[1]/2), to=(q[0]/2, q[1]/2),
                                        unit=unit/2, light=row, index=index))
                else:
                    cx, cy = point(fx, fy, z)
                    draw.rectangle((cx-3, cy-2, cx+3, cy+2), "#2c333b")
                    anchor("light", fx, fy, z, light=row, index=index, size=.05)
    standing = [p for p in heights if p not in broken]
    if standing:
        # The game's own red warning lamp (power_lights.rs): on a clear bay of the tallest part,
        # toward the viewer so equipment does not hide it.
        clear = [p for p in standing if p not in features and p not in lights_at] or standing
        x, y = max(clear, key=lambda p: (heights[p], sum(view_xy(*p, turns))))
        anchor("warning", x+.5, y+.5, heights[x, y]+.35)
    from .study_equipment import light_rows
    try:
        machine_lamps = light_rows(s)
    except Exception:  # A broken kit file must not stop the preview.
        machine_lamps = []
    for index, (row, (mx, my), height) in enumerate(machine_lamps, len(s.lights)):
        if (row[0], row[1]) not in broken:
            anchor("light", mx/4, my/4, height/3, light=row, index=index, size=.05)
    frame = result.resize((640, 560), Image.Resampling.LANCZOS)
    frame.info["draft_view"] = DraftView(ox/2, oy/2, unit/2, turns, s.width, s.depth)
    if inspect_yard and yard:
        # Reject hits hidden by walls, trees or equipment, before smoothing edge pixels.
        after = result.resize(frame.size, Image.Resampling.NEAREST)
        covered = ImageChops.difference(before, after).convert("L")
        frame.info["yard_probe"] = YardProbe(ox/2, oy/2, unit/2, turns, yard,
                                             yard_regions(yard), covered)
    return frame, anchors


def equipment_preview(s, heights, broken=(), turns=0, craters=()):
    """(depth key, quads) per placed piece that fits. Drawn after every bay it covers."""
    from .study_equipment import library, cells, piece_quads, review, STOREY_M, finish_for, looks_from_craters
    try:
        _, kit = library()
    except Exception:  # A broken kit file must not stop the preview.
        return []
    bad = {(r["x"], r["y"], r["piece_id"]) for r in review(s)}
    out = []
    for x, y, pid, turn in s.equipment:
        piece = kit.get(pid)
        if piece is None or (x, y, pid) in bad:
            continue
        covered = cells(piece, x, y, turn)
        # PK-0 removal follows the origin bay, even for a rotated multi-bay unit.
        if (x, y) in broken:
            continue
        built = [heights.get(c, 0) for c in covered]
        base = STOREY_M * max(built) if all(built) else 0.0
        far = max(sum(view_xy(cx,cy,turns)) for cx, cy in covered)
        finish = finish_for(s, x, y, pid)
        look = looks_from_craters(s, kit, craters).get((x, y, pid)) if craters else None
        out.append((far + .5, list(piece_quads(piece, x, y, turn, base, finish=finish or True, look=look))))
    out += connector_preview(s, turns)
    return out


# Boxes per run kind as the game draws them: (half width, bottom, top, material), metres over the tier.
CONNECTOR_BOXES = {
    "PipeRun": ((.16, 0, .5, "galvanized_steel_01"),),
    "PipeRack": ((.55, 0, .35, "steel_grating_01"), (.55, 4, 4.35, "steel_grating_01")),
    "Conveyor": ((.5, 0, .7, "steel_grating_01"), (.42, .7, .95, "galvanized_steel_01")),
    "RailSpur": ((.5, 0, .35, "weathered_steel_01"), (.05, .35, .42, "galvanized_steel_01")),
    "Cable": ((.07, 0, .22, "weathered_steel_01"),),
}


def connector_preview(s, turns=0):
    """(depth key, quads) per bay-long stretch of every run, so machines hide it correctly."""
    from .study_geometry import _box
    out = []
    for name, tier, points, *_ in s.connectors:
        for (ax, ay), (bx, by) in zip(points, points[1:]):
            steps = max(1, math.ceil(math.dist((ax, ay), (bx, by))))
            for i in range(steps):
                x0, y0 = ax+(bx-ax)*i/steps, ay+(by-ay)*i/steps
                x1, y1 = ax+(bx-ax)*(i+1)/steps, ay+(by-ay)*(i+1)/steps
                quads = []
                for half, low, high, mat in CONNECTOR_BOXES[connector_kind(name)]:
                    along_x = abs(x1-x0) >= abs(y1-y0)
                    hx, hy = (0, half) if along_x else (half, 0)
                    left, right = 4*min(x0, x1)-hx, 4*max(x0, x1)+hx
                    near, far = 4*min(y0, y1)-hy, 4*max(y0, y1)+hy
                    quads += _box(mat, left, -far, 4*tier+low, right-left, far-near, high-low)
                cell = (math.floor((x0+x1)/2-1e-6), math.floor((y0+y1)/2-1e-6))
                out.append((sum(view_xy(*cell, turns)) + .5, quads))
    return out


def draw_piece(draw, quads, point, sun, ambient, key, turns=0):
    """Flat-shaded quads in bay units (Blender metres / 4, storeys / 3), far faces first."""
    def project(v):
        return point(v[0] / 4, -v[1] / 4, v[2] / 3)
    faces = []
    for mat, quad in quads:
        (ax, ay, az), (bx, by, bz), (cx, cy, cz) = quad[0], quad[1], quad[2]
        nx = (by - ay) * (cz - az) - (bz - az) * (cy - ay)
        ny = (bz - az) * (cx - ax) - (bx - ax) * (cz - az)
        nz = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
        length = math.sqrt(nx * nx + ny * ny + nz * nz) or 1.0
        nx, ny, nz = nx / length, ny / length, nz / length
        # Winding is not guaranteed by the shape helpers, so light both sides alike.
        light = ambient + key * min(1.0, abs(nx * sun[0] - ny * sun[1]) * .8 + abs(nz) * .5)
        depth = sum(sum(view_xy(v[0],-v[1],turns)) + .01*v[2] for v in quad) / len(quad)
        if isinstance(mat, str):
            from .study_equipment import finish_rgb
            base = finish_rgb(mat)
        else:
            base = (150, 156, 160) if mat == 1 else (92, 98, 104)
        faces.append((depth, [project(v) for v in quad], tuple(min(255, round(c * light)) for c in base)))
    for _, poly, colour in sorted(faces, key=lambda f: f[0]):
        draw.polygon(poly, fill=colour, outline=tuple(round(c * .8) for c in colour))


YARD_TONES = {
    # (Day, Dusk, Night) ground colours per fill.
    "Grass": ("#7fa35a", "#4f6447", "#1f2c26"),
    "Paved": ("#b9b8b0", "#6e717a", "#2b3442"),
    "Coping": ("#d6d2c4", "#7d7f86", "#333d4b"),
    "Water": ("#4f9fc6", "#355f7d", "#16304a"),
    "Basin": ("#2f6f8f", "#26465e", "#0f2136"),
    "Canopy": ("#4c7d3a", "#33503a", "#15251d"),
    "Crown": ("#6e9f4c", "#46664a", "#1d3326"),
    "Trunk": ("#5a4636", "#3b3230", "#1a1716"),
}


def _tone(name, sky):
    return YARD_TONES[name][SKIES.index(sky)]


def draw_yard(yard, s, point, diamond, size):
    """Ground layer for open bays: grass, paving, tree ground and pool basins (RGBA)."""
    layer = Image.new("RGBA", size, (0, 0, 0, 0))
    pen = ImageDraw.Draw(layer)
    seed = s.detail_seed
    for (x, y), fill in sorted(yard.items(), key=lambda kv: sum(kv[0])):
        if fill in ("Grass", "Trees"):
            pen.polygon(diamond(x, y, 0), fill=_tone("Grass", s.sky))
            # Restrained mown-strip pattern instead of speckle dots; the phase follows the seed.
            dark = _tone("Canopy", s.sky)
            shift = .25 + .5*yard_hash(seed, x, y, 20)
            pen.line((point(x+shift, y+.08, 0), point(x+shift, y+.92, 0)), dark, 1)
            continue
        pen.polygon(diamond(x, y, 0), fill=_tone("Coping" if fill == "Pool" else "Paved", s.sky))
        if fill == "Paved":
            # 2 m paving joints.
            line = _tone("Coping", s.sky)
            pen.line((point(x+.5, y, 0), point(x+.5, y+1, 0)), line, 1)
            pen.line((point(x, y+.5, 0), point(x+1, y+.5, 0)), line, 1)
            continue
        # Pool: neighbouring pool bays share one basin; a 0.7 m coping rims the outer edge.
        rim = .18
        lo_x = 0 if yard.get((x-1, y)) == "Pool" else rim
        hi_x = 1 if yard.get((x+1, y)) == "Pool" else 1-rim
        lo_y = 0 if yard.get((x, y-1)) == "Pool" else rim
        hi_y = 1 if yard.get((x, y+1)) == "Pool" else 1-rim
        basin = [point(x+i, y+j, 0) for i, j in ((lo_x, lo_y), (hi_x, lo_y), (hi_x, hi_y), (lo_x, hi_y))]
        pen.polygon(basin, fill=_tone("Basin", s.sky))
        # Recess: the far basin walls show as a dark band above the water line.
        wx = lo_x + (.07 if lo_x else 0)
        wy = lo_y + (.07 if lo_y else 0)
        water = [point(x+i, y+j, 0) for i, j in ((wx, wy), (hi_x, wy), (hi_x, hi_y), (wx, hi_y))]
        pen.polygon(water, fill=_tone("Water", s.sky))
        if s.sky == "Day":
            u = yard_hash(seed, x, y, 7)
            a, b = point(x+lo_x+.2+.3*u, y+lo_y+.3, 0), point(x+lo_x+.45+.3*u, y+lo_y+.3, 0)
            pen.line((a, b), "#a9d7ea", 1)
    # Region contours (outlines and holes), the same loops the plan draws.
    for region in yard_contours(yard):
        for loop in (*region["outer"], *region["holes"]):
            pts = [point(x, y, 0) for x, y in loop]
            pen.line(pts + pts[:1], _tone("Coping", s.sky), 3, joint="curve")
    return layer


def draw_trees(draw, s, x, y, point, unit):
    """Seeded tree canopies (about 6 m tall) on one Trees bay, drawn in painter order."""
    for u, v, r in sorted(tree_spots(s.detail_seed, x, y), key=lambda t: t[0]+t[1]):
        bx, by = point(x+u, y+v, 0)
        cx, cy = point(x+u, y+v, 1.25)
        rr = unit*r
        draw.line((bx, by, cx, cy+rr*.3), _tone("Trunk", s.sky), max(2, round(unit*.04)))
        draw.ellipse((cx-rr, cy-rr*.85, cx+rr, cy+rr*.85), fill=_tone("Canopy", s.sky))
        draw.ellipse((cx-rr*.6, cy-rr*.75, cx+rr*.35, cy+rr*.1), fill=_tone("Crown", s.sky))


def _glow(pen, at, radius, colour, level, strength=1.0):
    """Soft additive-looking glow from stacked translucent discs."""
    x, y = at
    for k, share in ((3.2, .10), (2.2, .18), (1.4, .32)):
        r = radius*k*(.6+.4*level)
        pen.ellipse((x-r, y-r, x+r, y+r), fill=colour+(min(255, round(255*share*level*strength)),))


def building_frame(base, anchors, s, view=None, t=0.0):
    """Composite the animated layer (lights, warning lamp, smoke, steam, fans) at ``t`` seconds."""
    view = view or PreviewState()
    state = view.state
    frame = base.convert("RGBA")
    layer = Image.new("RGBA", frame.size, (0, 0, 0, 0))
    pen = ImageDraw.Draw(layer)
    beams = Image.new("RGBA", frame.size, (0, 0, 0, 0))
    soft = ImageDraw.Draw(beams)
    night = night_strength(s.sky)
    for item in anchors:
        kind = item["kind"]
        x, y = item["at"]
        u = item["unit"]
        if kind in ("light", "flood", "sign"):
            row = item["light"]
            colour = tuple(int(row[3][i:i+2], 16) for i in (1, 3, 5))
            level = light_level(row, state, t, item["index"])
            dark = tuple(round(c*.3) for c in colour)
            bulb = tuple(round(d+(c-d)*level) for c, d in zip(colour, dark))
            size, glow, bright, reach = light_scales(row)
            beam = row[2] in AIMED and (row[2] != "Beacon" or row[9] != "Fixed")
            # The halo stands in for thrown light where no pool is drawn. A Marker keeps its glow.
            halo = glow if beam or light_tuning(row)[0] == "Marker" else glow*bright
            if kind == "sign":
                (qx, qy) = item["to"]
                if level*halo > 0:
                    for share, least, wide in ((70, 9, .6), (150, 6, .32)):
                        pen.line((x, y, qx, qy), fill=colour+(min(255, round(share*level*night*halo)),),
                                 width=max(1, round(max(least, round(u*wide))*size*glow)))
                pen.line((x, y, qx, qy), fill=bulb+(255,), width=max(1, round(max(3, round(u*.14))*size)))
                continue
            r = max(1.5, u*item.get("size", .06))*size
            if beam and level*bright > 0:
                # Light, not a wedge: a soft pool where the beam lands, and for long beams a faint
                # haze shaft that fades out. Drawn on a blurred layer so nothing has a hard edge.
                dx, dy = heading_vector(light_heading(row, t))
                ex, ey = item["ex"], item["ey"]
                fx, fy = dx*ex[0]+dy*ey[0], dx*ex[1]+dy*ey[1]
                norm = max(1e-6, (fx*fx+fy*fy) ** .5)
                fx, fy = fx/norm*u, fy/norm*u
                strength = level*night*bright
                wide = size*glow
                if row[2] == "Floodlight":
                    # Lands on the surface 1.5 bays out, as an iso ellipse (twice as wide as deep).
                    px, py = x+fx*1.5*reach, y+fy*1.5*reach+u*.75
                    for k, share in ((1.0, .16), (.7, .22), (.42, .3)):
                        rx, ry = u*.9*k*wide, u*.45*k*wide
                        soft.ellipse((px-rx, py-ry, px+rx, py+ry), fill=colour+(min(255, round(255*share*strength)),))
                else:
                    # Long beam: a chain of widening, fading puffs along the heading.
                    for j in range(1, 15):
                        f = j/14
                        cx, cy = x+fx*4.2*f*reach, y+fy*4.2*f*reach
                        rr = u*(.08+.32*f)*wide
                        soft.ellipse((cx-rr, cy-rr*.6, cx+rr, cy+rr*.6),
                                     fill=colour+(min(255, round(120*strength*(1-f)**1.4)),))
            if level*halo > 0:
                _glow(pen, (x, y), r*1.6*glow, colour, level*night, halo)
            pen.ellipse((x-r, y-r, x+r, y+r), fill=bulb+(255,))
        elif kind == "warning":
            if state.warning and warning_on(t):
                r = max(2, u*.06)
                _glow(pen, (x, y), r*1.8, (255, 41, 25), max(.5, night))
                pen.ellipse((x-r, y-r, x+r, y+r), fill=(255, 60, 40, 255))
        elif not view.effects:
            continue
        elif kind == "smoke" and state.load > 0:
            # Count and opacity follow the chosen operating load.
            count = max(2, round(10*state.load))
            for j in range(count):
                age = (t*.35 + j/count) % 1.0
                drift = age*u*1.6 + math.sin((t+j)*1.3)*u*.08
                rise = age*u*2.4
                r = u*(.12+age*.45)
                alpha = round(150*state.load*(1-age))
                grey = round(120+age*60)
                pen.ellipse((x+drift-r, y-rise-r, x+drift+r, y-rise+r), fill=(grey, grey, grey+4, alpha))
        elif kind == "steam" and state.load > 0:
            count = max(2, round(6*state.load))
            for j in range(count):
                age = (t*.9 + j/count) % 1.0
                r = u*(.06+age*.22)
                alpha = round(170*state.load*(1-age)**2)
                pen.ellipse((x+age*u*.4-r, y-age*u*.9-r, x+age*u*.4+r, y-age*u*.9+r),
                            fill=(236, 242, 246, alpha))
        elif kind == "fan":
            angle = t*state.services*9.0
            r = u*.13
            for k in range(3):
                b = angle + k*2*math.pi/3
                pen.line((x, y, x+math.cos(b)*r, y+math.sin(b)*r*.5), fill=(40, 52, 64, 255), width=2)
        elif kind == "hum" and state.services > 0:
            pulse = .5+.5*math.sin(t*2*math.pi*2)
            r = u*(.2+.12*pulse)
            pen.ellipse((x-r, y-r*.5, x+r, y+r*.5), outline=(120, 220, 255, round(160*state.services*pulse)), width=2)
    if beams.getbbox():
        frame.alpha_composite(beams.filter(ImageFilter.GaussianBlur(5)))
    frame.alpha_composite(layer)
    return frame.convert("RGB")


def building_image(s, maps, view=None, t=0.0):
    """Axonometric study at time ``t`` with the preview's operating state and damage."""
    base, anchors = building_scene(s, maps, view)
    return building_frame(base, anchors, s, view, t)


def vehicle_image(s, maps):
    img = Image.new("RGB", (960, 520), "#d7e1e4" if s.sky == "Day" else "#263345")
    pen = ImageDraw.Draw(img)
    left = 480-(s.bays*70+140)//2
    right = 960-left
    cab = left+140
    roof = 154 if s.body == "Van" else 122
    pen.ellipse((left-38, 365, right+38, 406), "#475461")
    pen.rectangle((left, 270, right, 350), "#293540")
    tile = maps["albedo"].resize((144,144))
    top = 281 if s.body == "Flatbed" else roof
    body = Image.new("RGB", (right-cab, 318-top))
    for x in range(0, body.width, 144):
        for y in range(0, body.height, 144):
            body.paste(tile, (x,y))
    img.paste(body, (cab,top))
    pen.polygon([(left,321),(left,235),(left+48,roof+22),(cab-4,roof+22),(cab-4,321)], "#497882")
    pen.polygon([(left+13,232),(left+54,roof+34),(cab-18,roof+34),(cab-18,232)], "#20364c")
    for i in range(s.bays):
        x = cab+i*70
        pen.line((x, top, x, 318), "#364553", 3)
        if s.body == "City bus" or (s.body == "Van" and i == 0):
            pen.rounded_rectangle((x+5, roof+19, x+65, 231), 6,
                                  "#ffdb92" if s.sky != "Day" else "#2c485e")
    if s.stripe != "None":
        pen.rectangle((left, 288, right, 303), {"Amber":"#ffaf29","Coral":"#ed5747","Ivory":"#fff2ce"}[s.stripe])
    for x in [left+72]+[right-68-98*i for i in range(s.axles-1)]:
        for r, c in ((46,"#151e29"),(27,"#84939d"),(12,"#34465a")):
            pen.ellipse((x-r,343-r,x+r,343+r),c)
    pen.rectangle((left, 264, left+18, 284), "#fff1b5")
    pen.rectangle((right-10, 264 if top < 264 else 304, right, 317), "#ee4f41")
    return img


# ---- PK-8 house, flat and shop starters -----------------------------------------------------
# Plan north (y = 0) is the back of the lot; the street runs along the bottom (door face 1).
# Each starter is an ordinary editable plan. Export refuses anything in front of the street face,
# so the building front is the last row: porches, awnings and hedges go to the sides and back.
# Pieces are (piece, x, y, quarter turns) with (x, y) the corner bay.

def _row(piece, y, xs, turn=0):
    return tuple((piece, x, y, turn) for x in xs)


HOME_STARTERS = {
    # Six 4 x 8 m houses, two storeys, front doors on the street and a shared back yard.
    "Terrace": dict(
        lot=(8, 5), block=(1, 3, 6, 2), floors=2, doors=tuple((x, 4) for x in range(1, 7)), door="Residential",
        pieces=(*_row("dormer", 4, (1, 3, 5)), *_row("fence_panel", 0, range(8)), *_row("garden_shed", 1, (1, 4)),
                *_row("garden_bed", 2, (2, 5)), *_row("rain_tank", 2, (6,)),
                ("hedge", 0, 3, 3), ("hedge", 0, 4, 3), ("hedge", 7, 3, 1), ("hedge", 7, 4, 1))),
    # One 12 x 8 m house: side veranda, back porch, side bay window and a double garage.
    "Detached house": dict(
        lot=(8, 6), block=(2, 4, 3, 2), floors=2, doors=((3, 5),), door="Residential",
        pieces=(("dormer", 3, 5, 0), ("porch", 2, 3, 2), ("veranda", 1, 3, 0), ("bay_window", 5, 4, 3),
                ("garage", 6, 4, 0), *_row("fence_panel", 0, range(8)), ("garden_shed", 0, 1, 0),
                ("garden_bed", 2, 1, 0), ("garden_tree", 5, 1, 0), ("rain_tank", 5, 3, 0),
                *(("hedge", 0, y, 3) for y in range(2, 6))),
        paved=((6, 2), (7, 2), (6, 3), (7, 3))),
    # 16 x 12 m block, four storeys, one stair core beside it, rear balconies and roof plant.
    "Flat": dict(
        lot=(8, 6), block=(1, 3, 4, 3), floors=4, doors=((2, 5),), door="Residential",
        pieces=(("stair_core", 5, 4, 3), *_row("balcony_stack_4", 2, (1, 3, 4), 2), ("lift_overrun", 2, 3, 0),
                ("roof_water_tank", 3, 3, 0), *_row("fence_panel", 0, range(8)), *_row("garden_bed", 1, (1, 2)),
                ("garden_tree", 4, 1, 0), ("rain_tank", 6, 1, 0)),
        features=((1, 4, "AC"), (4, 4, "AC"))),
    # 12 x 12 m shop with a home above; the side street runs down the right edge.
    "Corner shop": dict(
        lot=(6, 5), block=(2, 2, 3, 3), floors=2, doors=((4, 4),), door="Shop",
        pieces=(("awning", 5, 4, 3), ("sign_band", 5, 3, 3), ("awning", 5, 2, 3),
                *_row("fence_panel", 0, range(6)), ("garden_shed", 1, 1, 0), ("rain_tank", 4, 1, 0)),
        features=((2, 2, "AC"), (3, 2, "Vent")),
        paved=tuple((5, y) for y in range(5))),
}


def home_starter(name: str, base: Study | None = None) -> Study:
    """The named house, flat or shop plan. Keeps the look and catalog link of ``base``."""
    from .study_equipment import place

    spec = HOME_STARTERS.get(name)
    if spec is None:
        raise ValueError(f"No home starter called {name}")
    base = base or Study()
    width, depth = spec["lot"]
    left, top, wide, deep = spec["block"]
    edits = tuple((x, y, spec["floors"] if left <= x < left + wide and top <= y < top + deep else 0)
                  for y in range(depth) for x in range(width))
    plan = Study(surface=base.surface, shape="Custom", shape_name=name, width=width, depth=depth,
                 floors=spec["floors"], facade="Arcade" if spec["door"] == "Shop" else "Loft", door=spec["door"],
                 sky=base.sky, azimuth=base.azimuth, detail_seed=base.detail_seed, density=0, edits=edits,
                 courtyard="Grass", yard=tuple((x, y, "Paved") for x, y in spec.get("paved", ())),
                 features=spec.get("features", ()), catalog_id=base.catalog_id, forked_from=base.forked_from,
                 doors=tuple((x, y, 1) for x, y in spec["doors"]), primary_door=spec["doors"][0])
    for piece, x, y, turn in spec["pieces"]:
        plan = place(plan, x, y, piece, turn)
    return plan


def home_hints(study: Study) -> list[str]:
    """Soft advice for homes and shops. It never blocks saving, export or placement."""
    heights = study.heights()
    if not heights:
        return []
    doors = entrance_sides(heights, asdict(study))
    hints = []
    if 1 not in doors.values():
        hints.append("No door faces the street (the bottom of the plan).")
    if not any((x, y + 1) not in heights and (floors > 1 or doors.get((x, y)) != 1)
               for (x, y), floors in heights.items()):
        hints.append("The street face has no room for windows.")
    if min(y for _, y in heights) == 0:
        hints.append("No back yard: the building reaches the back of the lot.")
    return hints


def read_project(path: Path):
    raw = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(raw, dict) or raw.get("schema") != "artist_study_v1":
        raise ValueError("Select an Artist Studio recipe.json")
    rules = dict(raw["rules"])
    rules["surface"] = Surface(**rules["surface"])
    rules["wall_finishes"] = tuple((x,y,z,side,read_finish(row))
                                   for x,y,z,side,row in rules.get("wall_finishes", ()))
    for key in ("edits","features","zones","lights","yard","equipment","finishes","locks",
                "equipment_ids","instance_finishes","expansion"):
        rules[key] = tuple(tuple(row) for row in rules.get(key, ()))
    connectors = []
    for row in rules.get("connectors", ()):
        if not isinstance(row, list) or len(row) not in (3, 4):
            raise ValueError("Invalid connector")
        kind, tier, points = row[:3]
        connector = (kind, tier, tuple(tuple(point) for point in points))
        if len(row) == 4:
            if not isinstance(row[3], list) or any(not isinstance(pin, list) for pin in row[3]):
                raise ValueError("Invalid connector pins")
            connector += (tuple(tuple(pin) for pin in row[3]),)
        connectors.append(connector)
    rules["connectors"] = tuple(connectors)
    if rules.get("primary_door") is not None:
        rules["primary_door"] = tuple(rules["primary_door"])
    if rules.get("doors") is not None:
        rules["doors"] = tuple(tuple(row) for row in rules["doors"])
    if rules.get("access") is not None:
        a = rules["access"]
        rules["access"] = StudyAccess(
            doors=tuple(tuple(r) for r in a.get("doors", ())),
            primary_door_id=a.get("primary_door_id", ""),
            ties=tuple(tuple(r) for r in a.get("ties", ())),
            routes=tuple((i,t,d,tuple(tuple(p) for p in cells)) for i,t,d,cells in a.get("routes", ())),
            pads=tuple((i,k,tuple(tuple(p) for p in cells)) for i,k,cells in a.get("pads", ())),
            reserved_open=tuple(tuple(p) for p in a.get("reserved_open", ())))
    rules["lights"] = tuple(upgrade_light(row) for row in rules["lights"])
    rules = migrate_lamps(rules)
    study = Study(**rules)
    study.heights()
    kind = raw.get("asset", "Building")
    if kind not in ("Building", "Texture", "Vehicle"):
        raise ValueError("Unknown asset type")
    return study, kind


def migrate_lamps(rules):
    """Older designs painted a roof Lamp as equipment. It is now an authored Roof lamp light."""
    lamps = [(x,y) for x,y,kind in rules.get("features",()) if kind=="Lamp"]
    if not lamps:
        return rules
    have = {(x,y,k) for x,y,k,*_ in rules.get("lights",())}
    added = tuple(default_light(x,y,"Roof lamp") for x,y in lamps if (x,y,"Roof lamp") not in have)
    return dict(rules, features=tuple(f for f in rules["features"] if f[2]!="Lamp"),
                lights=tuple(rules.get("lights",()))+added)


def load_study(path: Path):
    return read_project(path)[0]


def stage(s: Study, size: int, asset=None, project=None):
    root = project.parent / "exports" if project else repo_root() / "assets/staging"
    root.mkdir(parents=True, exist_ok=True)
    out = root / f"study_{s.surface.seed}_{uuid4().hex[:10]}"
    out.mkdir()
    try:
        write_study(s, size, out, asset)
    except Exception:
        if not any(out.iterdir()):
            out.rmdir()
        raise
    return out


def write_study(s: Study, size: int, out: Path, asset=None):
    bay_plan = None
    if asset in (None, "Building"):
        from .study_plan import export_plan
        bay_plan = export_plan(s, out)
    maps = generate_maps(s.surface, size)
    for name, image in maps.items():
        image.save(out / f"{name}.png")
    if asset in (None, "Building"):
        state = POWER_OPERATING[s.power]
        building_image(s, maps, PreviewState(operating=state)).save(out / "building.png")
        plan_image(s).save(out / "plan.png")
    if asset in (None, "Vehicle"):
        vehicle_image(s, maps).save(out / "vehicle.png")
    relight(maps, s.azimuth, s.surface.relief_mm).save(out / "lit.png")
    manifest = dict(schema="artist_study_v1", asset=asset or "Building", rules=asdict(s), size=size, tile_m=2,
                    normal="OpenGL +Y", depth="white inward", height="white outward",
                    orm="R occlusion, G roughness, B metallic", srgb=["albedo"],
                    maps=list(maps), columns=[dict(x=x, y=y, floors=h) for (x,y), h in s.heights().items()])
    if bay_plan is not None:
        manifest["rules"].pop("azimuth",None)
        manifest["building"] = bay_plan
    (out/"recipe.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    return out
