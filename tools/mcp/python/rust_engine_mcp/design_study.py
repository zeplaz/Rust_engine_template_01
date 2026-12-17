"""Replayable Studio concept studies. These never write an assembly or a registry."""
from dataclasses import asdict, dataclass
import json
import math
from pathlib import Path
from uuid import uuid4

from PIL import Image, ImageDraw, ImageEnhance

from .paths import repo_root
from .study_geometry import (bays, openings, resolved_features, entrance_sides, DOOR_STYLES,
                             FEATURE_TYPES, emission_scale)
from .study_shapes import SHAPES, base_heights
from .study_preview import (PreviewState, check_lights, default_light, light_level, night_strength,
                            upgrade_light, light_heading, heading_vector, AIMED,
                            warning_on, broken_block_top, GONE_FRAC, LIGHT_TYPES)
from .surface_rules import Surface, generate_maps, relight

ZONES = ("Utility room", "Storage", "Workshop", "Reinforced")
POWER = ("Powered", "Brownout", "Off")
FACADES = ("Loft", "Arcade", "Ribbon", "Workshop")
BODIES = ("Box truck", "City bus", "Flatbed", "Van")
SKIES = ("Day", "Dusk", "Night")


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
    density: int = 10
    detail_seed: int = 42
    features: tuple[tuple[int, int, str], ...] = ()
    zones: tuple[tuple[int, int, str], ...] = ()
    edits: tuple[tuple[int, int, int], ...] = ()
    # Game catalog row this design is for (file stem under assets/configs/buildings).
    catalog_id: str = ""
    # Authored lights: (x, y, kind, colour, behaviour, pulse_chz, irregularity_pct, when).
    lights: tuple[tuple, ...] = ()

    def __post_init__(self):
        if not isinstance(self.shape_name,str) or len(self.shape_name)>100:
            raise ValueError("Invalid saved shape name")
        # The engine registers every non-underscore *.json stem, dots included (….example).
        if (not isinstance(self.catalog_id,str) or len(self.catalog_id)>80
                or any(not (c.isascii() and (c.isalnum() or c in "_.")) for c in self.catalog_id)
                or self.catalog_id.startswith(("_",".")) or ".." in self.catalog_id):
            raise ValueError("Catalog row must be a building file name such as abm_site_v1")
        check_lights(self.lights)
        for layer, names in ((self.features, FEATURE_TYPES), (self.zones, ZONES)):
            if len(layer) > 576:
                raise ValueError("Too many painted cells")
            for x,y,kind in layer:
                if (type(x) is not int or type(y) is not int or not 0 <= x < 24
                        or not 0 <= y < 24 or kind not in names):
                    raise ValueError("Invalid cell feature")
        if len(self.edits) > 576:
            raise ValueError("Too many plan edits")
        for x, y, h in self.edits:
            if any(type(v) is not int for v in (x,y,h)) or not (0 <= x < 24 and 0 <= y < 24 and 0 <= h <= 12):
                raise ValueError("Invalid plan edit")
        for key, choices in (("door", DOOR_STYLES), ("power", POWER), ("shape", SHAPES), ("facade", FACADES), ("body", BODIES),
                             ("stripe", ("Amber", "Ivory", "Coral", "None")), ("sky", SKIES)):
            if getattr(self, key) not in choices:
                raise ValueError(f"Invalid {key}")
        for key, lo, hi in (("density", 0, 100), ("detail_seed", 0, 999999),
                            ("width", 2, 24), ("depth", 2, 24), ("floors", 1, 12),
                            ("wing", 1, 5), ("setback", 0, 3), ("bays", 3, 9),
                            ("axles", 2, 3), ("azimuth", 0, 360), ("occupancy", 0, 100)):
            value = getattr(self, key)
            if type(value) is not int or not lo <= value <= hi:
                raise ValueError(f"{key} must be {lo}–{hi}")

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


def plan_image(study):
    result = Image.new("RGB", (640, 560), "#131d29")
    draw = ImageDraw.Draw(result)
    pitch = min(560//study.width, 480//study.depth)
    heights = study.heights()
    features = resolved_features(heights, asdict(study))
    doors = entrance_sides(heights, asdict(study))
    zones = {(x,y):name for x,y,name in study.zones}
    for x in range(study.width):
        for y in range(study.depth):
            i,j = 40+x*pitch,40+y*pitch
            h = heights.get((x,y),0)
            fill = (31,68+h*8,112+h*8) if h else "#263746"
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


def wall_bays(heights, rules, eff, broken):
    """Visible facade bays as (x, y, z, side, door, lit, torn) in draw order.

    A face shows where its neighbour stands lower. A face that only shows because the
    neighbour broke is torn: the scorched inner wall the blast exposed.
    """
    rooms = {(x,y,z,side): (door,lit) for x,y,z,side,door,lit in bays(heights, rules)}
    for x, y in sorted(heights, key=lambda p: sum(p)):
        if (x, y) in broken:
            continue
        h = heights[x, y]
        for side, (dx, dy) in enumerate(((1,0), (0,1))):
            nb = (x+dx, y+dy)
            for z in range(int(eff.get(nb, 0)), h):
                if (x, y, z, side) in rooms:
                    door, lit = rooms[x,y,z,side]
                else:
                    door, lit = False, False
                yield x, y, z, side, door, lit, z < heights.get(nb, 0)


def building_scene(s, maps, view=None):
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
    unit = min(1140/(s.width+s.depth), 960/((s.width+s.depth)*.5+floors*.8))
    ox = 640-(s.width-s.depth)*unit/2
    oy = 560+unit*(floors*.4-(s.width+s.depth)*.25)
    anchors = []

    def point(x, y, z):
        return (round(ox+unit*(x-y)), round(oy+unit*((x+y)*.5-z*.8)))

    def diamond(x, y, z):
        return [point(x+i, y+j, z) for i, j in ((0,0), (1,0), (1,1), (0,1))]

    def anchor(kind, x, y, z, **extra):
        px, py = point(x, y, z)
        # Screen step (640 px frame) for one bay along local +x and +y, to aim beams.
        anchors.append(dict(kind=kind, at=(px/2, py/2), unit=unit/2, ex=(unit/2, unit/4),
                            ey=(-unit/2, unit/4), **extra))

    for (x, y), height in eff.items():
        dist = min(2.6, height*(.65 if s.sky == "Dusk" else .34))
        base = diamond(x, y, 0)
        tip = diamond(x-sun[0]*dist, y-sun[1]*dist, 0)
        shadow = "#a2b3b9" if day else "#273347" if s.sky == "Dusk" else "#0c1524"
        draw.polygon(tip, fill=shadow)
        for i in range(4):
            draw.polygon([base[i-1], base[i], tip[i], tip[i-1]], fill=shadow)

    for cx, cy, radius in view.craters:
        # Impact: a scorched crater at the hit and the warhead's blast radius on the ground.
        def ring(scale):
            return [point(cx/4+math.cos(a)*radius/4*scale, cy/4+math.sin(a)*radius/4*scale, 0)
                    for a in (i*math.pi/18 for i in range(36))]
        draw.polygon(ring(1.0), outline="#b0453a")
        draw.polygon(ring(.32), fill="#2b2220", outline="#4a3528")
        draw.polygon(ring(.14), fill="#151110")

    def wall(side, door, lit, torn):
        # 4 x 3 metre facade bay, with 2 metre surface repeats.
        tile = maps["albedo"].resize((80, 80), Image.Resampling.LANCZOS)
        patch = Image.new("RGB", (160, 120))
        for i in (0, 80):
            for j in (0, 80):
                patch.paste(tile, (i, j))
        pen = ImageDraw.Draw(patch)
        pen.rectangle((0, 0, 159, 8), "#b6b4aa")
        pen.rectangle((0, 9, 159, 14), "#49474a")
        glass = "#41617a" if day else "#24374f"
        spans, top, bottom = openings(s.facade, door, s.door)
        for left, right in spans:
            pen.rectangle((left-5, top-5, right+5, bottom+4), "#242d36")
            pen.rectangle((left, top, right, bottom), glass)
            if s.facade == "Arcade" and not door:
                pen.pieslice((left, 16, right, 46), 180, 360, glass, "#313942", 4)
            pen.rectangle((left-6, bottom, right+6, bottom+5), "#d8d2bc")
        shade = ambient+key*max(0, sun[side])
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
            for i in range(left+25, right, 26):
                pen.line((i, top, i, bottom), "#28333c", 4)
            pen.line((left, top+18, right, top+18), "#28333c", 3)
        return patch

    def rubble(x, y, top):
        """Jagged masonry block, engine rubble colour, lit like a wall."""
        lo_x = min(eff.get((x+1, y), 0), top)
        lo_y = min(eff.get((x, y+1), 0), top)
        for side, lo, quad in ((0, lo_x, ((1,0),(1,1))), (1, lo_y, ((1,1),(0,1)))):
            shade = (ambient+key*max(0, sun[side]))*(.9 if side else .75)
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
    exposed = entrance_sides(heights, rules)
    cache = {}
    walls = {}
    for x, y, z, side, door, lit, torn in wall_bays(heights, rules, eff, broken):
        walls.setdefault((x, y), []).append((z, side, door, lit, torn))
    for x, y in sorted(heights, key=lambda p: sum(p)):
        if (x, y) in broken:
            rubble(x, y, eff[x, y])
            continue
        h = heights[x, y]
        for z, side, door, lit, torn in walls.get((x, y), ()):
            k = side, door, lit, torn
            if k not in cache:
                patch = wall(side, door, lit, torn).convert("RGBA")
                slope = -.5 if side == 0 else .5
                offset = -.5*unit if side == 0 else 0
                cache[k] = patch.transform((math.ceil(unit), math.ceil(1.3*unit)),
                    Image.Transform.AFFINE, (160/unit, 0, 0, -slope*150/unit, 150/unit, offset*150/unit),
                    Image.Resampling.BILINEAR)
            px, py = point(x, y, z+1)
            result.paste(cache[k], (px if side == 0 else px-round(unit), py+round(.5*unit)), cache[k])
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
        if feature in ("Vent","AC","Transformer"):
            def vent(z):
                return [point(x+i, y+j, h+z) for i,j in ((.2,.3),(.8,.3),(.8,.7),(.2,.7))]
            base, top = vent(0), vent(.24)
            draw.polygon([base[1],base[2],top[2],top[1]], "#394651")
            draw.polygon([base[2],base[3],top[3],top[2]], "#54636f")
            draw.polygon(top, "#c99047" if feature=="Transformer" else "#bbc4c5" if day else "#637385")
            if feature == "AC":
                for i in (.33, .67):
                    anchor("fan", x+i, y+.5, h+.24)
            else:
                for i in ((.35,.5,.65)):
                    draw.line((point(x+i,y+.36,h+.24),point(x+i,y+.64,h+.24)), "#364353", 2)
                anchor("steam" if feature == "Vent" else "hum", x+.5, y+.5, h+.3)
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
                # Wall lamps and signs hang on the visible street or east face of the bay.
                side = 1 if eff.get((x, y+1), 0) < 1 else 0 if eff.get((x+1, y), 0) < 1 else None
                if side is None:
                    side = exposed.get((x, y), 1)
                fx, fy = (x+.5, y+1) if side == 1 else (x+1, y+.5)
                z = .72 if kind == "Wall lamp" else max(.4, h-.35)
                if kind == "Sign":
                    span = ((x+.15, y+1), (x+.85, y+1)) if side == 1 else ((x+1, y+.15), (x+1, y+.85))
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
        x, y = max(clear, key=lambda p: (heights[p], p[0]+p[1]))
        anchor("warning", x+.5, y+.5, heights[x, y]+.35)
    return result.resize((640, 560), Image.Resampling.LANCZOS), anchors


def _glow(pen, at, radius, colour, level):
    """Soft additive-looking glow from stacked translucent discs."""
    x, y = at
    for k, share in ((3.2, .10), (2.2, .18), (1.4, .32)):
        r = radius*k*(.6+.4*level)
        pen.ellipse((x-r, y-r, x+r, y+r), fill=colour+(round(255*share*level),))


def building_frame(base, anchors, s, view=None, t=0.0):
    """Composite the animated layer (lights, warning lamp, smoke, steam, fans) at ``t`` seconds."""
    view = view or PreviewState()
    state = view.state
    frame = base.convert("RGBA")
    layer = Image.new("RGBA", frame.size, (0, 0, 0, 0))
    pen = ImageDraw.Draw(layer)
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
            if kind == "sign":
                (qx, qy) = item["to"]
                if level > 0:
                    pen.line((x, y, qx, qy), fill=colour+(round(70*level*night),), width=max(9, round(u*.6)))
                    pen.line((x, y, qx, qy), fill=colour+(round(150*level*night),), width=max(6, round(u*.32)))
                pen.line((x, y, qx, qy), fill=bulb+(255,), width=max(3, round(u*.14)))
                continue
            r = max(1.5, u*item.get("size", .06))
            beam = row[2] in AIMED and (row[2] != "Beacon" or row[9] != "Fixed")
            if beam and level > 0:
                # Beam along the heading: floodlights throw a short cone down to the ground,
                # beacons and lighthouses a long flat beam that sweeps or turns.
                dx, dy = heading_vector(light_heading(row, t))
                ex, ey = item["ex"], item["ey"]
                fx, fy = dx*ex[0]+dy*ey[0], dx*ex[1]+dy*ey[1]
                norm = max(1e-6, (fx*fx+fy*fy) ** .5)
                fx, fy = fx/norm*u, fy/norm*u
                flood = row[2] == "Floodlight"
                reach, spread, drop = (1.8, .42, .9) if flood else (4.5, .16, 0.0)
                tip = (x+fx*reach, y+fy*reach+u*drop)
                side = (-fy*spread*reach, fx*spread*reach)
                cone = [(x, y), (tip[0]+side[0], tip[1]+side[1]), (tip[0]-side[0], tip[1]-side[1])]
                pen.polygon(cone, fill=colour+(round((80 if flood else 95)*level*night),))
            if level > 0:
                _glow(pen, (x, y), r*1.6, colour, level*night)
            pen.ellipse((x-r, y-r, x+r, y+r), fill=bulb+(255,))
        elif kind == "warning":
            if state.warning and warning_on(t):
                r = max(2, u*.06)
                _glow(pen, (x, y), r*1.8, (255, 41, 25), max(.5, night))
                pen.ellipse((x-r, y-r, x+r, y+r), fill=(255, 60, 40, 255))
        elif not view.effects:
            continue
        elif kind == "smoke" and state.load > 0:
            # Symbolic plume (FB-3/FB-4 pending): count and opacity follow production load.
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


def read_project(path: Path):
    raw = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(raw, dict) or raw.get("schema") != "artist_study_v1":
        raise ValueError("Select an Artist Studio recipe.json")
    rules = dict(raw["rules"])
    rules["surface"] = Surface(**rules["surface"])
    for key in ("edits","features","zones","lights"):
        rules[key] = tuple(tuple(row) for row in rules.get(key, ()))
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
    write_study(s, size, out, asset)
    return out


def write_study(s: Study, size: int, out: Path, asset=None):
    maps = generate_maps(s.surface, size)
    for name, image in maps.items():
        image.save(out / f"{name}.png")
    if asset in (None, "Building"):
        state = {"Powered":"Powered · running","Brownout":"Brownout","Off":"Unpowered"}[s.power]
        building_image(s, maps, PreviewState(operating=state)).save(out / "building.png")
        plan_image(s).save(out / "plan.png")
    if asset in (None, "Vehicle"):
        vehicle_image(s, maps).save(out / "vehicle.png")
    relight(maps, s.azimuth, s.surface.relief_mm).save(out / "lit.png")
    manifest = dict(schema="artist_study_v1", asset=asset or "Building", rules=asdict(s), size=size, tile_m=2,
                    normal="OpenGL +Y", depth="white inward", height="white outward",
                    orm="R occlusion, G roughness, B metallic", srgb=["albedo"],
                    maps=list(maps), columns=[dict(x=x, y=y, floors=h) for (x,y), h in s.heights().items()])
    if asset in (None,"Building"):
        from .study_plan import export_plan
        manifest["rules"].pop("azimuth",None)
        manifest["building"] = export_plan(s, out)
    (out/"recipe.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    return out
