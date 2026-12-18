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
