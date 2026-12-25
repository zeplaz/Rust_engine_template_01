"""Deterministic tileable PBR texture generation for module material profiles."""

from __future__ import annotations

import hashlib
import json
import math
import os
import random
import re
import tempfile
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

from .paths import repo_root


def _category_for_profile(profile_id: str) -> str:
    if profile_id in EQUIPMENT_FINISHES:
        return "industrial/equipment"
    tokens = {part for part in re.split(r"[^a-z0-9]+", profile_id.lower()) if part}
    if tokens & {"steel", "metal"}:
        return "industrial/steel"
    if "brick" in tokens:
        return "residential/brick"
    if tokens & {"wood", "plank"}:
        return "residential/wood"
    if "glass" in tokens:
        return "glass"
    if "roof" in tokens:
        return "roof"
    if "concrete" in tokens:
        return "industrial/concrete"
    return "other"

try:
    from PIL import Image
except ImportError as exc:  # pragma: no cover
    raise ImportError("Install Pillow: pip install Pillow") from exc

SIZE = 512
NORMAL_FLAT = (128, 128, 255)


@dataclass(frozen=True)
class ProfileDef:
    profile_id: str
    generator: str
    seed: int
    metallic: float = 0.0
    roughness_base: float = 0.65
    # Base colour for generators that take one (paint, cladding, weathered); None = generator default.
    tint: tuple[float, float, float] | None = None


PILOT_PROFILES: dict[str, ProfileDef] = {
    "brick_red_01": ProfileDef("brick_red_01", "brick", 42, 0.0, 0.82),
    "concrete_grey_01": ProfileDef("concrete_grey_01", "concrete", 42, 0.0, 0.88),
    "wood_plank_01": ProfileDef("wood_plank_01", "wood", 42, 0.0, 0.72),
    "steel_door_01": ProfileDef("steel_door_01", "steel", 42, 0.85, 0.35),
    "steel_door_warehouse_01": ProfileDef("steel_door_warehouse_01", "steel", 42012, 0.88, 0.32),
    "steel_corner_01": ProfileDef("steel_corner_01", "steel", 42013, 0.85, 0.4),
    "roof_tile_01": ProfileDef("roof_tile_01", "concrete", 44, 0.0, 0.75),
    "glass_panel_01": ProfileDef("glass_panel_01", "steel", 45, 0.1, 0.15),
    "steel_panel_01": ProfileDef("steel_panel_01", "steel", 42010, 0.85, 0.42),
    "roof_metal_01": ProfileDef("roof_metal_01", "steel", 42011, 0.9, 0.38),
    "metal_roof_01": ProfileDef("metal_roof_01", "steel", 42011, 0.9, 0.38),
    "galvanized_steel_01": ProfileDef("galvanized_steel_01", "steel", 43001, 0.82, 0.42),
    "gravel_yard_01": ProfileDef("gravel_yard_01", "concrete", 43002, 0.0, 0.92),
    "warning_paint_yellow_01": ProfileDef("warning_paint_yellow_01", "concrete", 43003, 0.0, 0.55),
    "concrete_pad_01": ProfileDef("concrete_pad_01", "concrete", 43004, 0.0, 0.86),
    "ceramic_insulator_01": ProfileDef("ceramic_insulator_01", "concrete", 43005, 0.0, 0.35),
    # Process equipment finishes (PK-9). One tile covers 4 m x 4 m, the engine's repeat.
    "insulation_cladding_01": ProfileDef("insulation_cladding_01", "cladding", 51001, 0.7, 0.35),
    "paint_white_vessel_01": ProfileDef("paint_white_vessel_01", "paint", 51002, 0.2, 0.5, (0.86, 0.86, 0.83)),
    "paint_grey_vessel_01": ProfileDef("paint_grey_vessel_01", "paint", 51003, 0.25, 0.5, (0.58, 0.6, 0.62)),
    "paint_oxide_red_01": ProfileDef("paint_oxide_red_01", "paint", 51004, 0.15, 0.6, (0.52, 0.22, 0.16)),
    "paint_machinery_green_01": ProfileDef("paint_machinery_green_01", "paint", 51005, 0.15, 0.55, (0.3, 0.44, 0.34)),
    "refractory_casing_01": ProfileDef("refractory_casing_01", "paint", 51006, 0.3, 0.7, (0.26, 0.26, 0.27)),
    "weathered_steel_01": ProfileDef("weathered_steel_01", "weathered", 51007, 0.5, 0.75),
    "steel_grating_01": ProfileDef("steel_grating_01", "grating", 51008, 0.8, 0.45),
    "concrete_shell_01": ProfileDef("concrete_shell_01", "formwork", 51009, 0.0, 0.9),
}

EQUIPMENT_FINISHES = (
    "insulation_cladding_01", "paint_white_vessel_01", "paint_grey_vessel_01", "paint_oxide_red_01",
    "paint_machinery_green_01", "refractory_casing_01", "weathered_steel_01", "steel_grating_01",
    "concrete_shell_01",
)


def profiles_registry_path() -> Path:
    return repo_root() / "assets" / "materials" / "profiles" / "material_profiles_v1.json"


def texture_dir(profile_id: str) -> Path:
    return repo_root() / "assets" / "materials" / "textures" / profile_id


def save_registry(path: Path, payload: dict) -> None:
    """Replace the registry in one step, so an interrupted write leaves the old file whole."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile("w", encoding="utf-8", newline="\n", dir=path.parent,
                                     suffix=".tmp", delete=False) as handle:
        staged = Path(handle.name)
        handle.write(json.dumps(payload, indent=2) + "\n")
    try:
        os.replace(staged, path)
    finally:
        staged.unlink(missing_ok=True)


def write_registry() -> Path:
    """Add missing built-in profiles. Rows already saved, custom or edited, are kept.

    A registry that cannot be parsed raises instead of being replaced.
    """
    out = profiles_registry_path()
    payload = {
        "schema_version": 1,
        "generator": "procedural_tile_v1",
        "note": "Deterministic tileable sets — replace with Material Maker CLI when Tier 3 ships",
        "profiles": {
            pid: {
                "generator": p.generator,
                "seed": p.seed,
                "metallic": p.metallic,
                "roughness_base": p.roughness_base,
                **({"tint": list(p.tint)} if p.tint else {}),
                "category": _category_for_profile(pid),
                "label": pid.replace("_", " ").title(),
                "textures": {
                    "albedo": f"assets/materials/textures/{pid}/albedo.png",
                    "normal": f"assets/materials/textures/{pid}/normal.png",
                    "roughness": f"assets/materials/textures/{pid}/roughness.png",
                },
            }
            for pid, p in PILOT_PROFILES.items()
        },
    }
    if out.is_file():
        saved = json.loads(out.read_text(encoding="utf-8"))
        merged = {**payload, **saved, "profiles": {**payload["profiles"], **saved.get("profiles", {})}}
        if merged == saved:
            return out
        payload = merged
    save_registry(out, payload)
    return out


def _noise(rng: random.Random, x: int, y: int) -> float:
    return rng.random()


def _gen_brick(rng: random.Random, size: int) -> Image.Image:
    img = Image.new("RGB", (size, size))
    px = img.load()
    mortar = (0.58, 0.55, 0.52)
    brick_w, brick_h = size // 4, size // 8
    mortar_px = max(2, size // 64)
    for y in range(size):
        row = y // brick_h
        offset = (brick_w // 2) if row % 2 else 0
        for x in range(size):
            bx = (x + offset) % brick_w
            by = y % brick_h
            if bx < mortar_px or by < mortar_px:
                c = mortar
            else:
                n = _noise(rng, x, y) * 0.12
                c = (0.62 + n, 0.28 + n * 0.5, 0.22 + n * 0.3)
            px[x, y] = (int(c[0] * 255), int(c[1] * 255), int(c[2] * 255))
    return img


def _gen_concrete(rng: random.Random, size: int) -> Image.Image:
    img = Image.new("RGB", (size, size))
    px = img.load()
    base = (0.52, 0.52, 0.50)
    for y in range(size):
        for x in range(size):
            n = (_noise(rng, x, y) - 0.5) * 0.18
            speck = 0.04 if rng.random() > 0.97 else 0.0
            c = (base[0] + n + speck, base[1] + n + speck, base[2] + n + speck * 0.5)
            px[x, y] = tuple(int(max(0, min(1, v)) * 255) for v in c)
    return img


def _gen_wood(rng: random.Random, size: int) -> Image.Image:
    img = Image.new("RGB", (size, size))
    px = img.load()
    plank_h = max(8, size // 16)
    for y in range(size):
        plank = y // plank_h
        base = 0.42 + (plank % 3) * 0.04
        for x in range(size):
            grain = (_noise(rng, x // 2, y) - 0.5) * 0.08
            ring = 0.03 * ((y % plank_h) / plank_h - 0.5)
            c = (base + grain + ring, base * 0.75 + grain, base * 0.45 + grain * 0.5)
            px[x, y] = tuple(int(max(0, min(1, v)) * 255) for v in c)
    return img


def _gen_steel(rng: random.Random, size: int) -> Image.Image:
    """Industrial cladding — horizontal corrugation + soft grain (readable at iso; not salt-pepper)."""
    img = Image.new("RGB", (size, size))
    px = img.load()
    # ~0.5 m ribs on a 4 m bay when UV'd 1:1 on a wall module.
    rib_h = max(8, size // 10)
    seam = max(1, size // 256)
    for y in range(size):
        rib = y // rib_h
        rib_phase = (y % rib_h) / float(rib_h)
        # Soft corrugation: dark troughs, brighter crowns (no high-freq speck field).
        corrug = 0.05 * math.sin(rib_phase * math.pi * 2.0)
        panel_band = 0.015 if rib % 2 else -0.01
        for x in range(size):
            # Low-frequency brushed grain only (coherent at city-sim distance).
            along = (_noise(rng, x // 8, y // 4) - 0.5) * 0.05
            brush = (_noise(rng, x // 2, y // 10) - 0.5) * 0.03
            seam_dark = -0.08 if (y % rib_h) < seam else 0.0
            base_r, base_g, base_b = 0.48, 0.54, 0.58
            r = base_r + along + brush + seam_dark + corrug + panel_band
            g = base_g + along * 0.9 + brush + seam_dark + corrug + panel_band
            b = base_b + along * 1.05 + brush * 0.7 + seam_dark + corrug + panel_band + 0.02
            px[x, y] = tuple(int(max(0, min(1, v)) * 255) for v in (r, g, b))
    return img


def _tile_noise(rng: random.Random, size: int, cells: int) -> list[list[float]]:
    """Smooth value noise in [0, 1] that wraps at the tile edge (``cells`` lattice steps per tile)."""
    grid = [[rng.random() for _ in range(cells)] for _ in range(cells)]
    step = size / cells
    out = []
    for y in range(size):
        gy, fy = divmod(y / step, 1.0)
        y0, y1 = int(gy) % cells, (int(gy) + 1) % cells
        sy = fy * fy * (3 - 2 * fy)
        row = []
        for x in range(size):
            gx, fx = divmod(x / step, 1.0)
            x0, x1 = int(gx) % cells, (int(gx) + 1) % cells
            sx = fx * fx * (3 - 2 * fx)
            top = grid[y0][x0] + (grid[y0][x1] - grid[y0][x0]) * sx
            bottom = grid[y1][x0] + (grid[y1][x1] - grid[y1][x0]) * sx
            row.append(top + (bottom - top) * sy)
        out.append(row)
    return out


def _put(px, x: int, y: int, c) -> None:
    px[x, y] = tuple(int(max(0.0, min(1.0, v)) * 255) for v in c)


def _gen_cladding(rng: random.Random, size: int, tint=None) -> Image.Image:
    """Aluminium insulation jacket: 1 m lap bands with a strap at each seam, one vertical overlap."""
    base = tint or (0.74, 0.76, 0.78)
    img = Image.new("RGB", (size, size))
    px = img.load()
    sheen = _tile_noise(rng, size, 4)
    band = size // 4
    shade = [rng.uniform(-0.03, 0.03) for _ in range(4)]
    lap_x = int(size * 0.37)
    line = max(1, size // 256)
    for y in range(size):
        k, v = divmod(y, band)
        for x in range(size):
            d = (sheen[y][x] - 0.5) * 0.08 + shade[k]
            if v < 3 * line:
                d -= 0.22  # strap and lap shadow
            elif v < 5 * line:
                d += 0.08  # lit lap edge
            if abs(x - lap_x) <= line:
                d -= 0.07
            _put(px, x, y, (base[0] + d, base[1] + d, base[2] + d))
    return img


def _gen_paint(rng: random.Random, size: int, tint=None) -> Image.Image:
    """Painted plate: 2 m courses with weld beads, staggered vertical welds, faint run streaks."""
    base = tint or (0.6, 0.6, 0.6)
    img = Image.new("RGB", (size, size))
    px = img.load()
    mottle = _tile_noise(rng, size, 8)
    course = size // 2
    line = max(1, size // 200)
    streaks = [(rng.randrange(size), rng.randrange(size), rng.randrange(size // 10, size // 4)) for _ in range(10)]
    streak = [[0.0] * size for _ in range(size)]
    for sx, sy, n in streaks:
        for dy in range(n):
            for dx in (-1, 0, 1):
                streak[(sy + dy) % size][(sx + dx) % size] += 0.05 * (1 - dy / n)
    for y in range(size):
        k, v = divmod(y, course)
        seam_x = (0.25 if k % 2 else 0.75) * size
        for x in range(size):
            d = (mottle[y][x] - 0.5) * 0.06
            if v < line:
                d -= 0.12
            elif v < 2 * line:
                d += 0.06
            if abs(x - seam_x) <= line:
                d -= 0.08
            r = streak[y][x]
            _put(px, x, y, (base[0] + d - r * 0.6, base[1] + d - r, base[2] + d - r * 1.3))
    return img


def _gen_weathered(rng: random.Random, size: int, tint=None) -> Image.Image:
    """Weathered steel: rust blotches over dark plate, vertical streaking, 2 m plate seams."""
    rust = tint or (0.46, 0.27, 0.16)
    steel = (0.24, 0.23, 0.22)
    img = Image.new("RGB", (size, size))
    px = img.load()
    blot = _tile_noise(rng, size, 6)
    fine = _tile_noise(rng, size, 24)
    streak_x = [rng.random() * 0.1 - 0.05 for _ in range(size)]
    line = max(1, size // 200)
    for y in range(size):
        for x in range(size):
            t = max(0.0, min(1.0, (blot[y][x] - 0.35) * 2.2 + (fine[y][x] - 0.5) * 0.4 + streak_x[x]))
            c = [steel[i] + (rust[i] - steel[i]) * t for i in range(3)]
            if y % (size // 2) < line:
                c = [v - 0.08 for v in c]
            _put(px, x, y, c)
    return img


def _gen_grating(rng: random.Random, size: int, tint=None) -> Image.Image:
    """Galvanised grating and frame steel: bearing bars every 1/32 tile, cross bars every 1/8."""
    bar = tint or (0.62, 0.64, 0.66)
    gap = (0.16, 0.17, 0.18)
    img = Image.new("RGB", (size, size))
    px = img.load()
    sheen = _tile_noise(rng, size, 4)
    pitch, cross = max(4, size // 32), max(8, size // 8)
    thick = max(1, pitch // 3)
    for y in range(size):
        for x in range(size):
            on = x % pitch < thick or y % cross < thick
            d = (sheen[y][x] - 0.5) * 0.06
            c = bar if on else gap
            _put(px, x, y, (c[0] + d, c[1] + d, c[2] + d))
    return img


def _gen_formwork(rng: random.Random, size: int, tint=None) -> Image.Image:
    """Cast concrete shell: 1.33 m lift lines, panel seams every 2 m, tie holes, soft staining."""
    base = tint or (0.6, 0.6, 0.57)
    img = Image.new("RGB", (size, size))
    px = img.load()
    stain = _tile_noise(rng, size, 5)
    lift, panel = size // 3, size // 2
    line = max(1, size // 256)
    hole = max(1, size // 160)
    for y in range(size):
        for x in range(size):
            d = (stain[y][x] - 0.5) * 0.1 + (rng.random() - 0.5) * 0.04
            if y % lift < line:
                d -= 0.1
            if x % panel < line:
                d -= 0.05
            if (y % lift - lift // 2) ** 2 + (x % (panel // 2) - panel // 4) ** 2 <= hole * hole:
                d -= 0.18
            _put(px, x, y, (base[0] + d, base[1] + d, base[2] + d))
    return img


def _normal_from_albedo(albedo: Image.Image, *, strength: float = 2.2) -> Image.Image:
    """Lightweight height-from-luminance normal map (Tier-2; replace with authored maps later)."""
    grey = albedo.convert("L")
    w, h = grey.size
    px = grey.load()
    out = Image.new("RGB", (w, h), NORMAL_FLAT)
    po = out.load()

    def lum(x: int, y: int) -> float:
        x = max(0, min(w - 1, x))
        y = max(0, min(h - 1, y))
        return px[x, y] / 255.0

    for y in range(h):
        for x in range(w):
            dx = (lum(x + 1, y) - lum(x - 1, y)) * strength
            dy = (lum(x, y + 1) - lum(x, y - 1)) * strength
            nx = max(-1.0, min(1.0, -dx))
            ny = max(-1.0, min(1.0, -dy))
            nz = max(0.35, min(1.0, 1.0 - abs(dx) * 0.25 - abs(dy) * 0.25))
            po[x, y] = (
                int((nx * 0.5 + 0.5) * 255),
                int((ny * 0.5 + 0.5) * 255),
                int(nz * 255),
            )
    return out


def _gen_weave(rng, size, tint=None):
    """Alternating warp and weft, with a whole number of threads across the tile."""
    import numpy as np

    y, x = np.indices((size, size)) * (24 / size)
    warp = (x.astype(int) + y.astype(int)) % 2 == 0
    yarn = np.where(warp, x, y)
    light = .88 - .20 * np.cos(2 * np.pi * yarn) + .05 * np.sin(2 * np.pi * (x + y))
    light += np.array([rng.uniform(-.065, .065) for _ in range(24)])[y.astype(int) % 24]
    return _colour_tile(light, tint or (.68, .52, .35))


def _gen_ripples(rng, size, tint=None):
    """A repeating ripple source. Motion comes from the game water field."""
    import numpy as np

    y, x = np.indices((size, size)) * (2 * np.pi / size)
    phase = rng.random() * 2 * np.pi
    bands = np.sin(7 * y + 2 * np.sin(3 * x + phase) + np.cos(x + 2 * y))
    light = .84 + .14 * bands + .28 * np.maximum(0, bands) ** 8 + .08 * np.cos(4 * x - y + phase)
    return _colour_tile(light, tint or (.17, .56, .76))


def _colour_tile(light, tint):
    import numpy as np

    pixels = light[:, :, None] * np.asarray(tint) * 255
    return Image.fromarray(np.clip(pixels, 0, 255).astype(np.uint8))


_GENERATORS: dict[str, Callable[[random.Random, int], Image.Image]] = {
    "brick": _gen_brick,
    "concrete": _gen_concrete,
    "wood": _gen_wood,
    "steel": _gen_steel,
}
# Generators that take a base colour (``ProfileDef.tint``).
_TINTED: dict[str, Callable[..., Image.Image]] = {
    "weave": _gen_weave,
    "ripples": _gen_ripples,
    "cladding": _gen_cladding,
    "paint": _gen_paint,
    "weathered": _gen_weathered,
    "grating": _gen_grating,
    "formwork": _gen_formwork,
}

# Every generator a profile may name.
GENERATOR_NAMES = (*_GENERATORS, *_TINTED)


def _roughness_map(albedo: Image.Image, base: float, rng: random.Random) -> Image.Image:
    grey = albedo.convert("L")
    out = Image.new("L", grey.size)
    px_in = grey.load()
    px_out = out.load()
    for y in range(grey.size[1]):
        for x in range(grey.size[0]):
            v = px_in[x, y] / 255.0
            r = base + (0.5 - v) * 0.15 + (rng.random() - 0.5) * 0.04
            px_out[x, y] = int(max(0, min(255, r * 255)))
    return out


MAPS = ("albedo", "normal", "roughness")


def _digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def hand_made_maps(profile_id: str) -> tuple[str, ...]:
    """Maps on disk that the generator did not write, or that were changed after it wrote them."""
    folder = texture_dir(profile_id)
    try:
        written = json.loads((folder / "manifest.json").read_text(encoding="utf-8")).get("sha256") or {}
    except (OSError, ValueError, AttributeError):
        written = {}
    return tuple(name for name in MAPS if (folder / f"{name}.png").is_file()
                 and written.get(name) != _digest(folder / f"{name}.png"))


def draw_profile(profile: ProfileDef, *, size: int = SIZE, albedo: Image.Image | None = None) -> dict[str, Image.Image]:
    """The three maps, in memory. A given ``albedo`` is kept and the other maps follow it."""
    rng = random.Random(profile.seed)
    gen = _GENERATORS.get(profile.generator)
    if gen is None and profile.generator in _TINTED:
        tinted = _TINTED[profile.generator]
        gen = lambda r, n: tinted(r, n, profile.tint)  # noqa: E731
    if gen is None:
        raise ValueError(f"Unknown generator {profile.generator!r}")
    if albedo is None:
        albedo = gen(rng, size)
    strength = 1.8 if profile.generator in ("steel", "cladding", "grating") else 1.6
    return {"albedo": albedo, "normal": _normal_from_albedo(albedo, strength=strength),
            "roughness": _roughness_map(albedo, profile.roughness_base, rng)}


def generate_profile(profile: ProfileDef, *, size: int = SIZE, replace_hand_made: bool = False) -> dict:
    """Write the maps. Hand-made maps stay unless ``replace_hand_made``; the result lists them as ``kept``."""
    out_dir = texture_dir(profile.profile_id)
    kept = () if replace_hand_made else hand_made_maps(profile.profile_id)
    own = None
    if "albedo" in kept:
        with Image.open(out_dir / "albedo.png") as image:
            own = image.convert("RGB")
    maps = draw_profile(profile, size=size, albedo=own)
    out_dir.mkdir(parents=True, exist_ok=True)
    written = {}
    for name in MAPS:
        if name in kept:
            continue
        staged = out_dir / f".{name}.tmp"
        try:
            maps[name].save(staged, format="PNG")
            written[name] = _digest(staged)
            os.replace(staged, out_dir / f"{name}.png")
        finally:
            staged.unlink(missing_ok=True)

    folder = f"assets/materials/textures/{profile.profile_id}"
    manifest = {
        "profile_id": profile.profile_id,
        "seed": profile.seed,
        "generator": profile.generator,
        "size": size,
        "paths": {name: f"{folder}/{name}.png" for name in MAPS},
        "sha256": written,
        "follows": _digest(out_dir / "albedo.png"),  # The albedo the other maps were made from.
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return {**manifest, "kept": list(kept)}


def generate_pilot_profiles(profile_ids: list[str] | None = None) -> list[dict]:
    """Generate built-in profiles with their saved settings."""
    from .material_profiles import profile_def_for_id

    write_registry()
    ids = profile_ids or list(PILOT_PROFILES)
    for pid in ids:
        if pid not in PILOT_PROFILES:
            raise KeyError(f"Unknown profile {pid}")
    return [generate_profile(profile_def_for_id(pid)) for pid in ids]


def load_profile_manifest(profile_id: str) -> dict | None:
    path = texture_dir(profile_id) / "manifest.json"
    if not path.is_file():
        return None
    return json.loads(path.read_text(encoding="utf-8"))
