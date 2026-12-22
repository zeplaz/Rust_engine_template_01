"""Periodic material rules. Every channel samples the same relief and wear masks."""
import json
import re
from dataclasses import dataclass

import numpy as np
from PIL import Image, ImageOps

from .paths import repo_root


# Base pigment, joint colour, perceptual roughness
PALETTES = {
    "Kiln brick": ((168, 78, 53), (166, 154, 132), .78),
    "Limestone": ((203, 185, 151), (97, 90, 80), .72),
    "Cast concrete": ((154, 153, 145), (75, 76, 76), .86),
    "Oak boards": ((164, 112, 67), (62, 41, 28), .61),
    "Painted steel": ((44, 116, 129), (39, 48, 54), .34),
    "Bare alloy": ((155, 166, 179), (46, 54, 62), .28),
}
_LIBRARY_ID = re.compile(r"[a-z0-9_]{1,64}")


def is_library(material: str) -> bool:
    """A material library ID rather than one of the Studio's own patterns."""
    return material not in PALETTES and bool(_LIBRARY_ID.fullmatch(material))


def library_albedo(material: str):
    return repo_root() / "assets/materials/textures" / material / "albedo.png"


def source_stamp(material: str) -> int:
    """Changes when the pixels behind a library material change. 0 for patterns and missing files."""
    path = library_albedo(material)
    return path.stat().st_mtime_ns if is_library(material) and path.is_file() else 0


@dataclass(frozen=True)
class Surface:
    """``material`` is a pattern name or a material library ID. Pattern settings do not affect library art."""
    material: str = "Kiln brick"
    seed: int = 42
    columns: int = 4
    rows: int = 8
    joint: int = 7
    relief_mm: int = 12
    wear: int = 28
    stagger: int = 50

    def __post_init__(self):
        if self.material not in PALETTES and not is_library(self.material):
            raise ValueError("Unknown material")
        for key, minimum, maximum in (
            ("seed", 0, 999999), ("columns", 1, 16), ("rows", 1, 24),
            ("joint", 1, 25), ("relief_mm", 0, 50), ("wear", 0, 100), ("stagger", 0, 100)
        ):
            value = getattr(self, key)
            if type(value) is not int or not minimum <= value <= maximum:
                raise ValueError(f"{key} must be {minimum}–{maximum}")


def _noise(rng, u, v, width, height):
    """Smooth value noise with a toroidal lattice."""
    lattice = rng.uniform(-1, 1, (height, width)).astype('f')

    def axis(coord, count):
        scaled = coord * count
        i = scaled.astype('i')
        t = scaled - i.astype('f')
        return i % count, (i + 1) % count, t*t*(3-2*t)

    x, xx, a = axis(u, width)
    y, yy, b = axis(v, height)
    return ((1-b)*((1-a)*lattice[y, x] + a*lattice[y, xx])
            + b*((1-a)*lattice[yy, x] + a*lattice[yy, xx]))


def _unit(x):
    return np.clip(x, 0, 1)


def _image(values):
    return Image.fromarray(np.rint(_unit(values)*255).astype('uint8'))


def _library_maps(material, size):
    folder = library_albedo(material).parent
    if not (folder / "albedo.png").is_file():
        raise ValueError(f"Material {material} has no albedo in the library")

    def load(name, mode, fallback):
        path = folder / f"{name}.png"
        if not path.is_file():
            return Image.new(mode, (size, size), fallback)
        with Image.open(path) as image:
            return image.convert(mode).resize((size, size), Image.Resampling.LANCZOS)

    try:
        rows = json.loads((repo_root() / "assets/materials/profiles/material_profiles_v1.json")
                          .read_text(encoding="utf-8"))["profiles"]
        metal = float(rows.get(material, {}).get("metallic", 0))
    except (OSError, ValueError, KeyError):
        metal = 0.0
    flat, white = Image.new("L", (size, size), 128), Image.new("L", (size, size), 255)
    roughness, metallic = load("roughness", "L", 180), Image.new("L", (size, size), round(255 * metal))
    return {"albedo": load("albedo", "RGB", 0), "normal": load("normal", "RGB", (128, 128, 255)),
            "height": flat, "depth": ImageOps.invert(flat), "bump": flat, "roughness": roughness,
            "metallic": metallic, "ao": white, "orm": Image.merge("RGB", (white, roughness, metallic))}


def generate_maps(rule: Surface, size=512):
    if size not in (256, 512, 1024):
        raise ValueError("Choose 256, 512 or 1024 pixels")
    if is_library(rule.material):
        return _library_maps(rule.material, size)
    rng = np.random.default_rng(rule.seed)
    axis = (np.arange(size, dtype='f') + .5) / size
    u, v = axis[None, :], axis[:, None]
    base, grout, rough = PALETTES[rule.material]
    metal = rule.material in ("Painted steel", "Bare alloy")
    wood = rule.material == "Oak boards"
    cloud = _noise(rng, u, v, 6, 6)
    grit = sum(_noise(rng, u, v, n, n)*w for n, w in
               ((24, .38), (59, .29), (127, .21), (241, .12)))
    grain = _noise(rng, u, v, 31, 237)
    row = (v * rule.rows).astype('i')
    x = u * rule.columns + (row % 2).astype('f') * rule.stagger / 100
    variation = rng.uniform(-1, 1, (rule.rows, rule.columns)).astype('f')[
        row, x.astype('i') % rule.columns]
    dx = .5 - abs(x % 1 - .5)
    dy = .5 - abs(v * rule.rows % 1 - .5)
    edge = np.minimum(dx / rule.columns, dy / rule.rows) * max(rule.rows, rule.columns)
    wear = rule.wear / 100
    distance = edge - rule.joint / 200 + grit * wear * (.035 if metal else .14)
    face = _unit(distance * 18)
    face = face*face*(3-2*face)
    chips = _unit((grit + .24*cloud + wear*.6 - .91 + .25*(1-face))*9) * wear
    detail = grit
    if wood:
        rings = np.sin(2*np.pi*(v*71 + .9*cloud + .25*grit + variation))
        detail = .48*grain + .34*rings + .18*grit
    if metal:
        detail = grain*.36 + grit*.22
        radius = np.hypot(dx / rule.columns, dy / rule.rows)*max(rule.rows, rule.columns)
        detail += 1.6*_unit(1-abs(radius-.145)*35)
    height = _unit(.13 + .61*face + .09*variation*face + .13*detail
                   + .04*cloud - .19*chips)
    pigment = np.array(base, 'f') / 255
    joint = np.array(grout, 'f') / 255
    color = joint + (pigment-joint)*_unit(face*2)[..., None]
    color *= (1 + .13*variation*face + .21*detail + .09*cloud - .15*wear*grit)[..., None]
    color += ((np.array([.55, .31, .16]) if metal else .68)-color)*chips[..., None]
    roughness = rough + detail*.16 + .17*(1-face) + chips*.24 + cloud*.06
    metallic = np.zeros_like(height)
    if metal:
        metallic = (1-chips) * (1 if rule.material == "Bare alloy" else 1-face)
    # Two metre tile, OpenGL +Y. Image rows run opposite texture V.
    scale = size * rule.relief_mm / 4000
    nx = (np.roll(height, 1, 1)-np.roll(height, -1, 1))*scale
    ny = (np.roll(height, -1, 0)-np.roll(height, 1, 0))*scale
    normal = np.stack([nx, ny, np.ones_like(height)], -1)
    normal /= np.linalg.norm(normal, axis=-1, keepdims=True)
    cavity = np.zeros_like(height)
    for radius in (1, size//128, size//32):
        for axis in (0, 1):
            for offset in (-radius, radius):
                cavity += np.maximum(0, np.roll(height, offset, axis)-height)
    ao = _unit(1 - cavity*rule.relief_mm/95)
    height_image = _image(height)
    return {
        "albedo": _image(color), "normal": _image(.5+.5*normal),
        "height": height_image, "depth": ImageOps.invert(height_image),
        "bump": _image(_unit(.5+(height-.74*face-.1)*2)),
        "roughness": _image(roughness), "metallic": _image(metallic),
        "ao": _image(ao), "orm": _image(np.stack([ao, roughness, metallic], -1))
    }


def relight(maps, angle=315, relief_mm=12):
    """Oblique preview with wrapped parallax offset and a movable key light."""
    def data(name):
        return np.asarray(maps[name], dtype='f')/255

    radians = np.deg2rad(angle)
    light = np.array([.8*np.cos(radians), -.8*np.sin(radians), .6], 'f')
    normal = 2*data("normal")-1
    diffuse = _unit(normal @ light)
    half = light + np.array([.75, 0, .6614], 'f')
    half /= np.linalg.norm(half)
    gloss = _unit(normal @ half)**(4 + 96*(1-data("roughness")))
    metal = data("metallic")[..., None]
    base = data("albedo")**2.2
    lit = base * ((.28 + diffuse)*data("ao"))[..., None]*(1-.55*metal)
    lit += (.06*(1-metal)+base*metal)*gloss[..., None]
    size = len(normal)
    offset = np.rint(data("depth") * relief_mm * size * 1.134 / 2000).astype(int)
    return _image(lit[np.arange(size)[:, None], (np.arange(size)+offset) % size]**(1/2.2))
