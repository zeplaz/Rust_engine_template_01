"""Local facade studies. Face IDs stay in model coordinates, independent of camera yaw."""
from dataclasses import asdict, dataclass
from functools import lru_cache
import hashlib
import json

from PIL import Image, ImageDraw, ImageFont
from .study_geometry import bays, openings
from .surface_rules import Surface, generate_maps, is_library, library_albedo, relight, source_stamp

WINDOWS = ("Inherited", "Blank", "Single", "Paired", "Divided", "Ribbon", "Gabled", "Infill")
SIDES = ("East", "South", "West", "North")
SCOPES = ("Section", "Brush", "Elevation", "Building")


def sign_stroke(start, end):
    """Rasterize a stroke between two grid indices on the 16 by 8 sign."""
    if any(type(i) is not int or not 0 <= i < 128 for i in (start, end)):
        raise ValueError("Sign pixels outside 16 x 8")
    x, y = start % 16, start // 16
    ex, ey = end % 16, end // 16
    steps = max(abs(ex - x), abs(ey - y))
    if not steps:
        return (start,)
    return tuple(round(x + (ex - x) * n / steps) + 16 * round(y + (ey - y) * n / steps)
                 for n in range(steps + 1))


@dataclass(frozen=True)
class Finish:
    surface: Surface
    window: str = "Inherited"
    sign: str = ""
    pixels: tuple[int, ...] = ()

    def __post_init__(self):
        if self.window not in WINDOWS or not isinstance(self.sign, str) or len(self.sign) > 16:
            raise ValueError("Choose an opening and at most 16 characters of sign text")
        if not self.sign.isascii() or (self.sign and not self.sign.isprintable()):
            raise ValueError("The built-in sign font supports printable ASCII")
        if any(type(i) is not int or not 0 <= i < 128 for i in self.pixels):
            raise ValueError("Sign pixels outside 16 x 8")


def faces(study):
    return {(x, y, z, side): door for x, y, z, side, door, _ in bays(study.heights(), asdict(study))}


def targets(keys, key, scope):
    """An elevation is coplanar. A parallel courtyard wall is a separate elevation."""
    if key not in keys or scope not in SCOPES:
        raise ValueError("Choose an exposed wall")
    if scope == "Building":
        return set(keys)
    if scope == "Elevation":
        axis = key[3] % 2
        return {k for k in keys if k[3] == key[3] and k[axis] == key[axis]}
    return {key}


def encode(layers):
    return json.dumps({"format": "studio.wall-study.v1", "faces": [
        {"key": k, **asdict(v)} for k, v in sorted(layers.items())
    ]}, indent=2)


def decode(text):
    data = json.loads(text)
    if not isinstance(data, dict) or data.get("format") != "studio.wall-study.v1":
        raise ValueError("Select a Studio wall study")
    result = {}
    for row in data["faces"]:
        key = tuple(row["key"])
        if (len(key) != 4 or any(type(i) is not int or i < 0 for i in key)
                or key[3] >= 4 or key in result):
            raise ValueError("Invalid or duplicate wall")
        result[key] = read_finish(row)
    return result


def read_finish(row):
    return Finish(Surface(**row["surface"]), row["window"], row["sign"], tuple(row["pixels"]))


def wall_texture(surface):
    return _maps(surface)["albedo"]


def local_openings(study, finish, door):
    if door or not finish or finish.window == "Inherited":
        return openings(study.facade, door, study.door)
    spans = {"Blank": [], "Single": [(46,114)], "Paired": [(16,70),(90,144)],
             "Divided": [(22,138)], "Ribbon": [(0,160)], "Gabled": [(38,122)],
             "Infill": [(36,124)]}[finish.window]
    top, bottom = (48,81) if finish.window == "Ribbon" else (34,96)
    return spans, top, bottom


def sign_patch(finish):
    panel = Image.new("RGB", (229,23), "#14262c")
    draw = ImageDraw.Draw(panel)
    draw.rectangle((0,0,228,22),outline="#d7c4a4")
    draw.text((55,4),finish.sign,"#ffdb82",font=ImageFont.load_default())
    for i in finish.pixels:
        x,y = 9+i%16*2, 3+i//16*2
        draw.rectangle((x,y,x+1,y+1),"#ffdb82")
    return panel


def _maps(surface):
    return _maps_at(surface, source_stamp(surface.material))


@lru_cache(maxsize=12)
def _maps_at(surface, _stamp):
    return generate_maps(surface, 256)


def _lit(surface, azimuth):
    return _lit_at(surface, azimuth, source_stamp(surface.material))


@lru_cache(maxsize=12)
def _lit_at(surface, azimuth, _stamp):
    return relight(_maps(surface), azimuth, surface.relief_mm).resize((320, 240)).convert("RGB")


def sample(study, finish, door, channel="Lit"):
    """Openings and graphics only affect Lit. Other channels show source maps."""
    if channel != "Lit":
        return _maps(finish.surface)[channel.lower()].convert("RGB").resize((320, 240))
    img = _lit(finish.surface, study.azimuth).copy()
    draw = ImageDraw.Draw(img)
    mode = finish.window
    spans, top, bottom = local_openings(study, finish, door)
    trim, glass = "#d7c4a4", "#233f50"
    for a,b in spans:
        left, right = 2*a, 2*b
        fill = "#39404a" if door else "#887c70" if mode == "Infill" else glass
        draw.rectangle((left,2*top,right,2*bottom), fill, trim, 4)
        if not door and mode == "Gabled":
            draw.polygon([(left,70),(160,26),(right,70)], glass)
            draw.line([(left,70),(160,26),(right,70)],trim,5)
        if not door and mode == "Divided":
            for x in range(left+58, right, 58):
                draw.line((x,68,x,192),trim,4)
            draw.line((left,125,right,125),trim,4)
    if finish.sign or finish.pixels:
        img.paste(sign_patch(finish),(46,2))
    return img


def orphaned_walls(study):
    """Local wall finishes whose face no longer exists after a geometry change, sorted.

    They stay in the draft (a regrown wall picks them up again) but do not render or export.
    """
    live = faces(study)
    return sorted(row[:4] for row in study.wall_finishes if row[:4] not in live)


def orphan_note(study, limit=4):
    rows = orphaned_walls(study)
    if not rows:
        return ""
    where = ", ".join(f"bay {x+1},{y+1} storey {z+1} {SIDES[side]}" for x, y, z, side in rows[:limit])
    more = f" and {len(rows) - limit} more" if len(rows) > limit else ""
    return (f"{len(rows)} local wall finish{'es' if len(rows) != 1 else ''} no longer "
            f"match a wall: {where}{more}. Restore the wall or reset them.")


# ---- game export (ART-WALL-WRITE) ---------------------------------------------------------------

# Studio surface material -> engine finish profile id (assets/materials/textures/<id>/albedo.png).
# The game reader (studio_package.rs parse_wall_sections -> finish_albedo) accepts only these
# folder-safe ids; the albedo itself lives in the engine's material tree, not in the Studio draft.
SURFACE_PROFILES = {
    "Kiln brick": "brick_red_01",
    "Limestone": "concrete_grey_01",
    "Cast concrete": "concrete_shell_01",
    "Oak boards": "wood_plank_01",
    "Painted steel": "steel_panel_01",
    "Bare alloy": "galvanized_steel_01",
}


def material_id(surface: Surface) -> str:
    """Engine finish profile id for a Studio surface material, or raise for an unknown one."""
    if is_library(surface.material):
        if not library_albedo(surface.material).is_file():
            raise ValueError(f"Wall material {surface.material} has no albedo in the library")
        return surface.material
    if surface.material not in SURFACE_PROFILES:
        raise ValueError(f"Wall material {surface.material!r} has no engine finish profile")
    return SURFACE_PROFILES[surface.material]


def sign_reference(finish: Finish) -> str | None:
    """Stable baked sign atlas reference for a Finish, or None when it carries no sign.

    The Studio bakes the sign (text plus the 16 x 8 pixel grid) into one deterministic atlas id;
    the game applies that reference, never a runtime font.
    """
    if not (finish.sign or finish.pixels):
        return None
    payload = f"{finish.sign}\x00{','.join(map(str, finish.pixels))}".encode("ascii")
    return "sign_" + hashlib.sha1(payload).hexdigest()


SIGN_PANEL_W, SIGN_PANEL_H = 229, 23
SIGN_ATLAS_NAME = "signs.png"


def sign_finishes(study):
    """Unique sign finishes keyed by their baked ``sign_ref``, ascending by reference.

    The game reader slices the baked strip by the same sorted reference list, so the bake order
    here is the contract: one panel per distinct sign content, never per wall face.
    """
    unique = {}
    for _x, _y, _z, _side, finish in study.wall_finishes:
        ref = sign_reference(finish)
        if ref:
            unique.setdefault(ref, finish)
    return sorted(unique.items())


def sign_atlas(study):
    """Bake the shared sign atlas for a draft: one horizontal strip of unique panels, ascending by
    ``sign_ref``, or None when the draft carries no sign.

    Each panel is the exact ``sign_patch`` raster (``SIGN_PANEL_W`` x ``SIGN_PANEL_H`` px). The
    game reader (``studio_package.rs``) slices this strip into one panel per unique sign reference
    and packs each into its own shared-atlas slot; the sign is never re-rasterised with a runtime
    font.
    """
    rows = sign_finishes(study)
    if not rows:
        return None
    atlas = Image.new("RGB", (SIGN_PANEL_W * len(rows), SIGN_PANEL_H))
    for i, (_ref, finish) in enumerate(rows):
        panel = sign_patch(finish)
        assert panel.size == (SIGN_PANEL_W, SIGN_PANEL_H)
        atlas.paste(panel, (i * SIGN_PANEL_W, 0))
    return atlas


def wall_section_rows(study):
    """The ``wall_sections`` block for a Studio draft (lot coordinates), or None when empty.

    One row per local wall finish: canonical (x, y, storey, face) key, ``style`` from
    ``Finish.window``, the engine material id, and a baked ``sign_ref`` when the finish carries a
    sign. An orphaned face or an unknown material raises ValueError, so an invalid explicit row
    blocks export instead of silently disappearing.
    """
    if not study.wall_finishes:
        return None
    live = faces(study)
    rows = []
    for x, y, z, side, finish in study.wall_finishes:
        if (x, y, z, side) not in live:
            raise ValueError(f"Local wall finish at bay {x + 1},{y + 1} storey {z + 1} "
                             f"{SIDES[side]} no longer matches an exposed wall")
        row = dict(x=x, y=y, storey=z, face=side)
        if finish.window != "Inherited":
            row["style"] = finish.window
        row["material"] = material_id(finish.surface)
        sign = sign_reference(finish)
        if sign:
            row["sign_ref"] = sign
        rows.append(row)
    return sorted(rows, key=lambda r: (r["x"], r["y"], r["storey"], r["face"]))
