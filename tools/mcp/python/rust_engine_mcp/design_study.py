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

    def __post_init__(self):
        if not isinstance(self.shape_name,str) or len(self.shape_name)>100:
            raise ValueError("Invalid saved shape name")
        if (not isinstance(self.catalog_id,str) or len(self.catalog_id)>80
                or any(not (c.isascii() and (c.isalnum() or c=="_")) for c in self.catalog_id)
                or self.catalog_id.startswith("_")):
            raise ValueError("Catalog row must be a building file name such as abm_site_v1")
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


def building_image(s, maps):
    """Axonometric study. Draw far bays first, culled against adjacent columns."""
    heights = s.heights()
    rooms = {(x,y,z,side): (door,lit) for x,y,z,side,door,lit in bays(heights, asdict(s))}
    features = resolved_features(heights, asdict(s))
    emission = emission_scale(asdict(s))
    day = s.sky == "Day"
    sky, ambient, key = {
        "Day": ("#d7e1e4", .67, .58), "Dusk": ("#586176", .44, .43),
        "Night": ("#121e31", .23, .17)
    }[s.sky]
    result = Image.new("RGB", (1280, 1120), sky)
    draw = ImageDraw.Draw(result)
    a = math.radians({"Day":245, "Dusk":220, "Night":290}[s.sky])
    sun = (math.cos(a), -math.sin(a))
    floors = max(heights.values()) + (2 if "Smokestack" in features.values() else 0)
    unit = min(1140/(s.width+s.depth), 960/((s.width+s.depth)*.5+floors*.8))
    ox = 640-(s.width-s.depth)*unit/2
    oy = 560+unit*(floors*.4-(s.width+s.depth)*.25)

    def point(x, y, z):
        return (round(ox+unit*(x-y)), round(oy+unit*((x+y)*.5-z*.8)))

    def diamond(x, y, z):
        return [point(x+i, y+j, z) for i, j in ((0,0), (1,0), (1,1), (0,1))]

    for (x, y), height in heights.items():
        dist = min(2.6, height*(.65 if s.sky == "Dusk" else .34))
        base = diamond(x, y, 0)
        tip = diamond(x-sun[0]*dist, y-sun[1]*dist, 0)
        shadow = "#a2b3b9" if day else "#273347" if s.sky == "Dusk" else "#0c1524"
        draw.polygon(tip, fill=shadow)
        for i in range(4):
            draw.polygon([base[i-1], base[i], tip[i], tip[i-1]], fill=shadow)

    def wall(side, door, lit):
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

    cache = {}
    for x, y in sorted(heights, key=lambda p: sum(p)):
        h = heights[x, y]
        for side, (dx, dy) in enumerate(((1,0), (0,1))):
            for z in range(heights.get((x+dx, y+dy), 0), h):
                door, lit = rooms[x,y,z,side]
                k = side, door, lit
                if k not in cache:
                    patch = wall(side, door, lit).convert("RGBA")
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
            if heights.get(neighbor, 0) < h:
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
        if feature in ("Vent","AC","Transformer"):
            def vent(z):
                return [point(x+i, y+j, h+z) for i,j in ((.2,.3),(.8,.3),(.8,.7),(.2,.7))]
            base, top = vent(0), vent(.24)
            draw.polygon([base[1],base[2],top[2],top[1]], "#394651")
            draw.polygon([base[2],base[3],top[3],top[2]], "#54636f")
            draw.polygon(top, "#c99047" if feature=="Transformer" else "#bbc4c5" if day else "#637385")
            for i in ((.28,.4,.52,.64,.76) if feature=="AC" else (.35,.5,.65)):
                draw.line((point(x+i,y+.36,h+.24),point(x+i,y+.64,h+.24)), "#364353", 2)
    return result.resize((640, 560), Image.Resampling.LANCZOS)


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
    for key in ("edits","features","zones"):
        rules[key] = tuple(tuple(row) for row in rules.get(key, ()))
    study = Study(**rules)
    study.heights()
    kind = raw.get("asset", "Building")
    if kind not in ("Building", "Texture", "Vehicle"):
        raise ValueError("Unknown asset type")
    return study, kind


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
        building_image(s, maps).save(out / "building.png")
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
