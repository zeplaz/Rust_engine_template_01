"""Dependency-free facade rules shared with Blender's embedded Python."""
import math
import random


DOOR_STYLES = ("Service", "Residential", "Shop", "Warehouse", "Garage",
               "Factory", "Industrial gate", "Brick entry")
FEATURE_TYPES = ("Vent", "Smokestack", "Tank", "Transformer", "AC", "Lamp", "Door", "Clear")
SIDES = ((1,0), (0,1), (-1,0), (0,-1))


def emission_scale(rules):
    """Power is a preview state, separate from the occupancy pattern."""
    if rules["sky"] == "Day":
        return 0.0
    return {"Powered": 1.0, "Brownout": .35, "Off": 0.0}[rules.get("power", "Powered")]


def entrance_sides(heights, rules):
    """Doorways require an exposed ground-level wall. Side 1 faces the street."""
    if not heights:
        return {}
    explicit = rules.get("doors")
    if explicit is not None:
        return {(x, y): face for x, y, face in explicit if (x, y) in heights
                and (x + SIDES[face][0], y + SIDES[face][1]) not in heights}
    painted = {(x,y): kind for x,y,kind in rules.get("features", ()) if (x,y) in heights}
    entrances = {}
    for (x,y), kind in painted.items():
        if kind != "Door":
            continue
        for side in (1,0,2,3):
            dx,dy = SIDES[side]
            if (x+dx,y+dy) not in heights:
                entrances[x,y] = side
                break
    street = max(y for x,y in heights)
    if not any(y == street for x,y in entrances):
        # A roof feature and the mandatory entrance can share a bay.
        entry = min((p for p in heights if p[1] == street), key=lambda p: (p in painted,p[0]))
        entrances[entry] = 1
    return entrances


def resolved_features(heights, rules):
    """Manual edits supersede the local seeded detail pass, including explicit clears."""
    features = {p:"Door" for p in entrance_sides(heights, rules)}
    painted = {(x,y): kind for x,y,kind in rules.get("features", ()) if (x,y) in heights}
    for x,y in heights:
        p = x,y
        if p in painted:
            kind = painted[p]
            if kind not in FEATURE_TYPES:
                raise ValueError(f"Unknown feature {kind}")
            if kind not in ("Clear","Door"):
                features[p] = kind
            continue
        if p in features:
            continue
        if "density" not in rules:
            if has_vent(x,y,rules["surface"]["seed"]):
                features[p] = "Vent"
            continue
        rng = random.Random(f"{rules.get('detail_seed', 0)}/{x}/{y}")
        if rng.randrange(100) < rules["density"]:
            features[p] = rng.choice(("Vent","AC","Vent","Tank","Smokestack","Transformer"))
    return features


def bays(heights, rules):
    """Yield each exposed face once, with a persistent room occupancy decision."""
    entries = entrance_sides(heights, rules)
    active = emission_scale(rules) > 0
    for x, y in sorted(heights, key=lambda p: (sum(p), p)):
        for side, (dx, dy) in enumerate(SIDES):
            for z in range(heights.get((x+dx, y+dy), 0), heights[x,y]):
                door = z == 0 and side == entries.get((x,y))
                rng = random.Random(f"{rules['surface']['seed']}/{x}/{y}/{z}/{side}")
                lit = active and (door or rng.randrange(100) < rules["occupancy"])
                yield x, y, z, side, door, lit


def openings(facade, door, style="Service"):
    """Window extents in the 160 × 120 design grid, origin at top left."""
    if door:
        return {
            "Service": ([(54,106)], 30,119),
            "Residential": ([(60,100)], 34,119),
            "Shop": ([(16,76),(84,144)], 22,119),
            "Warehouse": ([(14,146)], 16,119),
            "Garage": ([(22,138)], 24,119),
            "Factory": ([(28,78),(82,132)], 18,119),
            "Industrial gate": ([(6,78),(82,154)], 14,119),
            "Brick entry": ([(44,116)], 26,119),
        }[style]
    spans = {"Loft": [(18,70), (90,142)], "Arcade": [(20,140)],
             "Workshop": [(12,148)], "Ribbon": [(2,158)]}[facade]
    bottom = 62 if facade == "Workshop" else 94
    top = 30 if facade != "Ribbon" else 43
    return spans, top, bottom


def has_vent(x, y, seed):
    return (x*7+y*13+seed) % 11 == 0


# ---------------------------------------------------------------------------
# PK-3 connector runs between equipment ports (presentation only, no flow).
#
# Runs are decorative polylines with a tier height. Ordered pins record which
# ports were selected without creating a simulation connection.
# ---------------------------------------------------------------------------

# The five run kinds the engine's ``ConnectorKind`` accepts. The Studio also
# matches these case/spacing-insensitively (see ``connector_kind``).
CONNECTOR_KINDS = ("PipeRun", "PipeRack", "Conveyor", "RailSpur", "Cable")

# Which equipment port kind each run's ends attach to (the kit's PORT_KINDS).
CONNECTOR_PORT = {
    "PipeRun": "Pipe",
    "PipeRack": "Pipe",
    "Conveyor": "Conveyor",
    "RailSpur": "Rail",
    "Cable": "Power",
}

# ``tier`` in ConnectorRow: 0 = grade, each step = one 4 m pipe tier. The engine
# keeps tier < 8, so the Studio clamps to 0..7.
TIER_MAX = 7
PIN_KEYS = ("instance_id", "piece_id", "port_id")
PIN_SNAP_EPSILON = 1e-4  # bays, for serializing and rotating float32 kit coordinates

_CONNECTOR_NAMES = {
    "pipe run": "PipeRun",
    "pipe rack": "PipeRack",
    "conveyor": "Conveyor",
    "rail spur": "RailSpur",
    "cable": "Cable",
}


def connector_kind(name):
    """Canonical run kind for a case/spacing-insensitive name, else None."""
    if not isinstance(name, str):
        return None
    if name in CONNECTOR_KINDS:
        return name
    return _CONNECTOR_NAMES.get(" ".join(name.strip().lower().replace("_", " ").split()))


def snap_port(kind, point, ports, snap=0.5):
    """Snap one endpoint to the nearest matching port within ``snap`` bays, else None.

    ``ports`` is an iterable of ``(port_kind, x, y)`` in bay coordinates. The run kind picks
    the port kind through ``CONNECTOR_PORT``, so a PipeRun never snaps to a rail port.
    """
    want = CONNECTOR_PORT.get(connector_kind(kind))
    if want is None:
        return None
    px, py = point
    best, best_d = None, snap * snap
    for pk, qx, qy in ports:
        if pk != want:
            continue
        d = (px - qx) * (px - qx) + (py - qy) * (py - qy)
        if d <= best_d:
            best_d, best = d, [float(qx), float(qy)]
    return best


def snap_endpoint(kind, point, endpoints, snap=0.5):
    """Return the unique nearest matching endpoint, or None outside snap range."""
    want = CONNECTOR_PORT.get(connector_kind(kind))
    candidates = sorted((math.dist(point, anchor), i)
                        for i, (_, port, anchor) in enumerate(endpoints)
                        if want is not None and port.get("kind") == want)
    if not candidates or candidates[0][0] > snap:
        return None
    distance, index = candidates[0]
    if len(candidates) > 1 and abs(candidates[1][0] - distance) <= PIN_SNAP_EPSILON:
        raise ValueError("Multiple matching equipment ports are at the snap point.")
    return endpoints[index]


def pinned_connector_problem(kind, points, pins, endpoints):
    """Validate the ordered identities against the exact authored endpoints."""
    from .port_semantics import port_pair_problem

    if len(pins) != 2 or pins[0] == pins[1]:
        return "A connector needs two distinct equipment ports."
    want = CONNECTOR_PORT[connector_kind(kind)]
    pair = []
    for endpoint, (pin, point) in enumerate(zip(pins, (points[0], points[-1])), 1):
        matches = [(port, anchor) for key, port, anchor in endpoints if key == pin]
        if len(matches) != 1:
            return f"Connector endpoint {endpoint} has a stale or ambiguous port pin {pin!r}."
        port, anchor = matches[0]
        if port.get("kind") != want:
            return f"Connector endpoint {endpoint} requires a {want} port."
        if math.dist(anchor, point) > PIN_SNAP_EPSILON:
            return f"Connector endpoint {endpoint} is no longer snapped to its pinned port."
        pair.append(port)
    return port_pair_problem(*pair)


def connector_row(row):
    kind, tier, points = row[:3]
    result = dict(kind=kind, tier=tier, points=[list(point) for point in points])
    if len(row) == 4:
        result["pins"] = [dict(zip(PIN_KEYS, pin)) for pin in row[3]]
    return result


def segment_bays(a, b):
    """Integer bay cells a straight segment between two bay points passes through."""
    ax, ay = a
    bx, by = b
    cells = {(int(math.floor(ax)), int(math.floor(ay)))}
    dx, dy = bx - ax, by - ay
    steps = max(1, int(math.ceil(max(abs(dx), abs(dy)) * 4.0)))
    for i in range(1, steps + 1):
        t = i / steps
        cells.add((int(math.floor(ax + dx * t)), int(math.floor(ay + dy * t))))
    return cells


def run_bays(points):
    """Every bay cell a connector polyline passes through (used for refusal checks)."""
    out = set()
    for a, b in zip(points, points[1:]):
        out |= segment_bays(a, b)
    return out


def connector_refusal(points, door_approaches=(), truck_lanes=()):
    """Reason a run crosses a door approach or truck lane, else None.

    ``door_approaches`` and ``truck_lanes`` are iterables of ``(x, y)`` integer bay cells
    a connector never stands over.
    """
    doors = set(door_approaches)
    lanes = set(truck_lanes)
    for a, b in zip(points, points[1:]):
        for cx, cy in segment_bays(a, b):
            if (cx, cy) in doors:
                return f"This run crosses the approach in front of a door at bay {cx + 1},{cy + 1}."
            if (cx, cy) in lanes:
                return f"This run crosses the truck lane at bay {cx + 1},{cy + 1}."
    return None


def connector_problem(kind, points, *, ports=(), snap=0.5,
                      door_approaches=(), truck_lanes=(), width=24, depth=24):
    """First authoring refusal for a prospective run, or None when it may be placed.

    Checks, in order: known kind; 2..=64 in-grid points; each end snaps to a matching port;
    no segment crosses a door approach or a truck lane.
    """
    if connector_kind(kind) is None:
        return "Choose one of the five connector kinds: pipe run, pipe rack, conveyor, rail spur or cable."
    if not (2 <= len(points) <= 64):
        return "A connector needs between 2 and 64 points."
    for x, y in points:
        if not (0.0 <= x <= float(width) and 0.0 <= y <= float(depth)):
            return "A connector must stay inside the plot."
    for end in (points[0], points[-1]):
        if snap_port(kind, end, ports, snap) is None:
            return "Each end of a connector must snap to a matching equipment port."
    return connector_refusal(points, door_approaches, truck_lanes)


def _orient(a, b, c):
    return (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])


def _between(a, b, c):
    return (min(a[0], b[0]) - 1e-9 <= c[0] <= max(a[0], b[0]) + 1e-9
            and min(a[1], b[1]) - 1e-9 <= c[1] <= max(a[1], b[1]) + 1e-9)


def segments_cross(a, b, c, d):
    """True when segments a-b and c-d meet anywhere except a shared endpoint.

    A shared endpoint (two runs joined at one port) is not a crossing; a run passing through
    the middle of another is.
    """
    if a == c or a == d or b == c or b == d:
        return False
    o1, o2 = _orient(a, b, c), _orient(a, b, d)
    o3, o4 = _orient(c, d, a), _orient(c, d, b)
    if o1 * o2 < 0 and o3 * o4 < 0:
        return True
    if o1 == 0 and _between(a, b, c) and c not in (a, b):
        return True
    if o2 == 0 and _between(a, b, d) and d not in (a, b):
        return True
    if o3 == 0 and _between(c, d, a) and a not in (c, d):
        return True
    if o4 == 0 and _between(c, d, b) and b not in (c, d):
        return True
    return False


def polylines_cross(pa, pb):
    """True when two connector polylines cross (any segment pair meets beyond a shared endpoint)."""
    for i in range(len(pa) - 1):
        for j in range(len(pb) - 1):
            if segments_cross(tuple(pa[i]), tuple(pa[i + 1]), tuple(pb[j]), tuple(pb[j + 1])):
                return True
    return False


def _clamp_tier(value):
    try:
        value = int(value)
    except (TypeError, ValueError):
        return 0
    return max(0, min(value, TIER_MAX))


def assign_tiers(connectors):
    """Resolve each run's tier: a run rises one tier above every run it crosses.

    Runs keep their authored tier otherwise; tiers are clamped to ``0..TIER_MAX``. The list is
    processed in order, so an earlier run keeps its tier and a later run rises above it.
    """
    out = [dict(c) for c in connectors]
    for i, run in enumerate(out):
        tier = _clamp_tier(run.get("tier", 0))
        for j in range(i):
            other = out[j]
            if polylines_cross(run["points"], other["points"]):
                tier = max(tier, _clamp_tier(other.get("tier", 0)) + 1)
        run["tier"] = min(tier, TIER_MAX)
    return out


def connector_rows(connectors, width=24, depth=24):
    """Normalize authored runs to the engine's ``ConnectorRow`` shape.

    Each row has PascalCase kind, integer tier 0..7, optional ordered pins, and a list
    of ``[x, y]`` bay points in ``0..width`` x ``0..depth``. Rows the engine's
    ``parse_connectors`` would skip are dropped, so the export round-trips with nothing skipped.
    """
    rows = []
    for c in connectors:
        kind = connector_kind(c.get("kind"))
        if kind is None:
            continue
        tier = c.get("tier", 0)
        if isinstance(tier, bool) or not isinstance(tier, int):
            continue
        if not 0 <= tier < TIER_MAX + 1:
            continue
        points = c.get("points")
        if not isinstance(points, (list, tuple)) or not (2 <= len(points) <= 64):
            continue
        pts, ok = [], True
        for p in points:
            if not isinstance(p, (list, tuple)) or len(p) != 2:
                ok = False
                break
            x, y = p
            if (isinstance(x, bool) or isinstance(y, bool)
                    or not isinstance(x, (int, float)) or not isinstance(y, (int, float))):
                ok = False
                break
            x, y = float(x), float(y)
            if not (math.isfinite(x) and math.isfinite(y)
                    and 0.0 <= x <= float(width) and 0.0 <= y <= float(depth)):
                ok = False
                break
            pts.append([x, y])
        if not ok:
            continue
        row = dict(kind=kind, tier=tier, points=pts)
        if "pins" in c:
            row["pins"] = c["pins"]
        rows.append(row)
    return rows


def _box(material, x, y, z, width, depth, height):
    bottom = [(x+i, y+j, z) for i,j in ((0,0),(width,0),(width,depth),(0,depth))]
    top = [(i,j,z+height) for i,j,_ in bottom]
    yield material, top
    yield material, bottom[::-1]
    for i in range(4):
        yield material, [bottom[i-1], bottom[i], top[i], top[i-1]]


def _round_body(material, x, y, z, radius, height, taper=1):
    """Twelve-sided cylinder, with its top made of six quads."""
    ring = [(math.cos(i*math.pi/6),math.sin(i*math.pi/6)) for i in range(12)]
    low = [(x+a*radius,y+b*radius,z) for a,b in ring]
    high = [(x+a*radius*taper,y+b*radius*taper,z+height) for a,b in ring]
    for i in range(12):
        yield material, [low[i-1],low[i],high[i],high[i-1]]
    for i in range(0,12,2):
        yield material, [(x,y,z+height),high[i-1],high[i],high[i+1]]


def _rooftop(kind, x, y, z):
    if kind == "Vent":
        yield from _box(1,x+.8,y+1.2,z,2.4,1.6,.72)
        for i in (.35,.5,.65):
            yield from _box(2,x+4*i,y+1.44,z+.72,.13,1.12,.04)
    elif kind == "Smokestack":
        yield from _round_body(1,x+2,y+2,z,.84,4.4,.64)
        yield from _round_body(2,x+2,y+2,z+4.4,.6,.2)
        yield from _round_body(1,x+2,y+2,z+3,.7,.16)
    elif kind == "Tank":
        yield from _round_body(1,x+2,y+2,z,1.28,2.1)
        yield from _round_body(2,x+2,y+2,z+2.1,1.33,.22,.72)
        yield from _round_body(1,x+2,y+2,z+2.32,.28,.16)
    elif kind == "Transformer":
        yield from _box(1,x+.85,y+1.2,z,2.3,1.6,1.25)
        for i in range(8):
            yield from _box(2,x+1+.26*i,y+1,z+.12,.12,.2,1)
        for i in range(3):
            yield from _round_body(2,x+1.3+i*.7,y+2,z+1.25,.16,.54)
    elif kind == "AC":
        yield from _box(1,x+.6,y+1.15,z,2.8,1.7,.8)
        for i in (1.34,2.66):
            yield from _round_body(2,x+i,y+2,z+.8,.57,.05)
            yield from _round_body(1,x+i,y+2,z+.85,.17,.06)
    elif kind == "Lamp":
        yield from _box(2,x+1.91,y+.52,z,.18,.18,1.55)
        yield from _box(5,x+1.71,y+.32,z+1.55,.58,.58,.45)
        yield from _box(2,x+1.63,y+.24,z+2,.74,.74,.13)


def study_quads(columns, rules):
    """Blender Z-up quads with material indices for wall, cap, trim, glass and light."""
    if not isinstance(columns, list) or not 1 <= len(columns) <= 576:
        raise ValueError("Expected 1–576 study columns")
    heights = {}
    for row in columns:
        x, y, h = row["x"], row["y"], row["floors"]
        if (any(type(v) is not int for v in (x,y,h)) or not
                (0 <= x < 24 and 0 <= y < 24 and 1 <= h <= 12) or (x,y) in heights):
            raise ValueError("Invalid or duplicate study column")
        heights[x,y] = h
        yield 1, [(4*(x+i), -4*(y+j), 3*h) for i,j in ((0,1),(1,1),(1,0),(0,0))]
        yield 1, [(4*(x+i), -4*(y+j), 0) for i,j in ((0,0),(1,0),(1,1),(0,1))]
    features = resolved_features(heights,rules)
    # Authored lights are not in this mesh: study_rig builds every type with its own colour and lamp.
    for (x,y), h in heights.items():
        X, Y, Z = 4*x, -4*y-4, 3*h
        for dx,dy in ((1,0),(-1,0),(0,1),(0,-1)):
            if heights.get((x+dx,y+dy), 0) < h:
                yield from _box(1, X+(3.84 if dx==1 else 0), Y+(3.84 if dy==-1 else 0),
                                Z, .16 if dx else 4, .16 if dy else 4, .28)
        yield from _rooftop(features.get((x,y)),X,Y,Z)
    # PK-2 process equipment from the kit library's primitive recipes.
    from .study_equipment import equipment_quads
    yield from equipment_quads(rules, heights)
    # Always keep the same emissive faces across power states. The shader controls intensity.
    style = rules.get("door","Service")
    from .study_preview import wall_light_slots
    # A wall lamp or sign takes its bay's window: plain wall there, the fixture comes from study_rig.
    fixtures = wall_light_slots(heights, rules.get("lights", ()))
    for x,y,z,side,door,lit in bays(heights, dict(rules,sky="Night",power="Powered")):
        dx, dy = ((1,0), (0,-1), (-1,0), (0,1))[side]

        def panel(left, top, right, bottom, offset):
            return [(4*x+2+(2+offset)*dx-(u-80)*dy/40,
                     -4*y-2+(2+offset)*dy+(u-80)*dx/40,
                     3*z+3-v/40)
                    for u,v in ((left,bottom),(right,bottom),(right,top),(left,top))]

        yield 0, panel(0,0,160,120,0)
        yield 1, panel(0,0,160,8,.05)
        if not door and (x,y,z,side) in fixtures:
            continue
        spans, top, bottom = openings(rules["facade"], door, style)
        if door:
            width = (spans[-1][1]-spans[0][0])/40+.28
            w,d = (1,width) if dx else (width,1)
            yield from _box(2,4*x+2+dx*2.5-w/2,-4*y-2+dy*2.5-d/2,
                            (120-top)/40+.11,w,d,.15)
        for left,right in spans:
            yield 2, panel(max(0,left-4),top-4,min(160,right+4),min(120,bottom+4),.025)
            if door and style != "Shop":
                yield 1, panel(left,top,right,bottom,.03)
                if style in ("Warehouse","Garage","Industrial gate","Factory"):
                    for i in range(top+10,bottom-3,12):
                        yield 2, panel(left,i,right,i+1,.04)
                yield 4, panel(left+5,top+8,right-5,top+23,.05)
                yield 2, panel(right-9,75,right-5,88,.05)
                continue
            yield 4 if lit else 3, panel(left,top,right,bottom,.03)
            for i in range(left+25,right-2,26):
                yield 2, panel(i,top,i+2,bottom,.04)
            yield 2, panel(left,top+17,right,top+20,.04)
