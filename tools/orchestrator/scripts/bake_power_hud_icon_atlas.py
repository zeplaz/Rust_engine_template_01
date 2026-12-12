#!/usr/bin/env python3
"""Bake power HUD icon atlas wireframes (DES-ART-HUD-POWER-ICONS-001).

Output: assets/textures/ui/power_hud_atlas.png (80×120, 20×20 cells). Cells are filled in
DRAWERS order, row-major; keep assets/configs/ui/power_hud.manifest.ron in step.
"""

from __future__ import annotations

from pathlib import Path

from PIL import Image, ImageDraw

REPO = Path(__file__).resolve().parents[3]
OUT = REPO / "assets" / "textures" / "ui" / "power_hud_atlas.png"
CELL = 20
COLS = 4
ROWS = 6
WHITE = (220, 220, 220, 255)


def cell_origin(col: int, row: int) -> tuple[int, int]:
    return col * CELL, row * CELL


def draw_line_tool(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    draw.line([(ox + 3, oy + 15), (ox + 8, oy + 8), (ox + 14, oy + 12), (ox + 17, oy + 5)], fill=WHITE, width=2)
    draw.ellipse([(ox + 2, oy + 14), (ox + 6, oy + 18)], outline=WHITE)
    draw.ellipse([(ox + 15, oy + 3), (ox + 19, oy + 7)], outline=WHITE)


def draw_volt(draw: ImageDraw.ImageDraw, ox: int, oy: int, bars: int) -> None:
    for i in range(bars):
        h = 6 + i * 3
        x = ox + 4 + i * 4
        draw.line([(x, oy + 17), (x, oy + 17 - h)], fill=WHITE, width=2)


def draw_curve(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    draw.arc([(ox + 3, oy + 5), (ox + 17, oy + 15)], 200, 340, fill=WHITE, width=2)


def draw_90(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    draw.line([(ox + 4, oy + 14), (ox + 4, oy + 6), (ox + 14, oy + 6)], fill=WHITE, width=2)


def draw_box_snap(draw: ImageDraw.ImageDraw, ox: int, oy: int, junction: bool) -> None:
    draw.rectangle([(ox + 5, oy + 5), (ox + 14, oy + 14)], outline=WHITE, width=1)
    if junction:
        draw.ellipse([(ox + 8, oy + 8), (ox + 12, oy + 12)], fill=WHITE)
    else:
        draw.line([(ox + 7, oy + 10), (ox + 13, oy + 10)], fill=WHITE, width=1)


def draw_substation(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    draw.rectangle([(ox + 4, oy + 6), (ox + 10, oy + 14)], outline=WHITE, width=1)
    draw.rectangle([(ox + 11, oy + 6), (ox + 17, oy + 14)], outline=WHITE, width=1)


def draw_transformer(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    draw.rectangle([(ox + 6, oy + 5), (ox + 14, oy + 15)], outline=WHITE, width=1)
    draw.line([(ox + 8, oy + 8), (ox + 12, oy + 12)], fill=WHITE, width=1)
    draw.line([(ox + 12, oy + 8), (ox + 8, oy + 12)], fill=WHITE, width=1)


def draw_diesel(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    draw.rectangle([(ox + 5, oy + 7), (ox + 15, oy + 13)], outline=WHITE, width=1)
    draw.line([(ox + 7, oy + 10), (ox + 13, oy + 10)], fill=WHITE, width=1)
    draw.arc([(ox + 12, oy + 8), (ox + 17, oy + 12)], 270, 30, fill=WHITE, width=1)


def draw_scram(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    draw.polygon([(ox + 10, oy + 5), (ox + 15, oy + 15), (ox + 5, oy + 15)], outline=WHITE)


def draw_island(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    draw.polygon([(ox + 10, oy + 4), (ox + 16, oy + 16), (ox + 4, oy + 16)], outline=WHITE)
    draw.line([(ox + 10, oy + 8), (ox + 10, oy + 12)], fill=WHITE, width=2)
    draw.point((ox + 10, oy + 14), fill=WHITE)


def draw_repair(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    for y in range(6, 15, 3):
        draw.line([(ox + 5, oy + y), (ox + 15, oy + y)], fill=WHITE, width=1)


# Build picker: one symbol per kind of power building (generation by fuel, dams, water works).
def draw_coal(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    # Boiler house with two stacks and a smoke puff.
    draw.rectangle([(ox + 3, oy + 11), (ox + 16, oy + 17)], outline=WHITE, width=1)
    draw.rectangle([(ox + 6, oy + 4), (ox + 8, oy + 11)], outline=WHITE, width=1)
    draw.rectangle([(ox + 11, oy + 6), (ox + 13, oy + 11)], outline=WHITE, width=1)
    draw.arc([(ox + 7, oy + 1), (ox + 12, oy + 5)], 180, 360, fill=WHITE, width=1)


def draw_nuclear(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    # Containment dome beside a cooling tower.
    draw.chord([(ox + 2, oy + 8), (ox + 10, oy + 20)], 180, 360, outline=WHITE)
    draw.line([(ox + 2, oy + 14), (ox + 10, oy + 14)], fill=WHITE, width=1)
    draw.polygon([(ox + 11, oy + 4), (ox + 17, oy + 4), (ox + 16, oy + 10), (ox + 18, oy + 16), (ox + 10, oy + 16), (ox + 12, oy + 10)], outline=WHITE)


def draw_gas(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    # Flame over a turbine casing.
    draw.polygon([(ox + 10, oy + 2), (ox + 14, oy + 8), (ox + 12, oy + 11), (ox + 8, oy + 11), (ox + 6, oy + 8)], outline=WHITE)
    draw.rectangle([(ox + 3, oy + 13), (ox + 17, oy + 17)], outline=WHITE, width=1)


def draw_solar(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    # Tilted panel grid with a sun.
    draw.polygon([(ox + 3, oy + 17), (ox + 7, oy + 9), (ox + 17, oy + 9), (ox + 14, oy + 17)], outline=WHITE)
    draw.line([(ox + 5, oy + 13), (ox + 16, oy + 13)], fill=WHITE, width=1)
    draw.line([(ox + 10, oy + 9), (ox + 9, oy + 17)], fill=WHITE, width=1)
    draw.ellipse([(ox + 2, oy + 2), (ox + 6, oy + 6)], outline=WHITE)


def draw_wind(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    # Tower and three blades.
    hub = (ox + 10, oy + 8)
    draw.line([hub, (ox + 10, oy + 18)], fill=WHITE, width=1)
    for tip in [(ox + 10, oy + 1), (ox + 4, oy + 12), (ox + 16, oy + 12)]:
        draw.line([hub, tip], fill=WHITE, width=1)


def draw_hydro(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    # Dam wall with water behind and a turbine bolt below.
    draw.polygon([(ox + 3, oy + 4), (ox + 8, oy + 4), (ox + 11, oy + 17), (ox + 3, oy + 17)], outline=WHITE)
    draw.line([(ox + 12, oy + 6), (ox + 18, oy + 6)], fill=WHITE, width=1)
    draw.line([(ox + 15, oy + 8), (ox + 13, oy + 12), (ox + 16, oy + 12), (ox + 14, oy + 16)], fill=WHITE, width=1)


def draw_dam(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    # Dam wall holding back water (waves on the upstream side).
    draw.polygon([(ox + 8, oy + 4), (ox + 12, oy + 4), (ox + 16, oy + 17), (ox + 8, oy + 17)], outline=WHITE)
    for y in (8, 12, 16):
        draw.arc([(ox + 1, oy + y - 2), (ox + 7, oy + y + 2)], 200, 340, fill=WHITE, width=1)


def draw_water(draw: ImageDraw.ImageDraw, ox: int, oy: int) -> None:
    # Water drop over a pipe.
    draw.polygon([(ox + 10, oy + 2), (ox + 14, oy + 9), (ox + 6, oy + 9)], outline=WHITE)
    draw.arc([(ox + 6, oy + 5), (ox + 14, oy + 13)], 0, 180, fill=WHITE, width=1)
    draw.line([(ox + 3, oy + 16), (ox + 17, oy + 16)], fill=WHITE, width=2)


DRAWERS = [
    draw_line_tool,
    lambda d, x, y: draw_volt(d, x, y, 1),
    lambda d, x, y: draw_volt(d, x, y, 2),
    lambda d, x, y: draw_volt(d, x, y, 3),
    draw_curve,
    draw_90,
    lambda d, x, y: draw_box_snap(d, x, y, False),
    lambda d, x, y: draw_box_snap(d, x, y, True),
    draw_substation,
    draw_transformer,
    draw_diesel,
    draw_scram,
    draw_island,
    draw_repair,
    draw_coal,
    draw_nuclear,
    draw_gas,
    draw_solar,
    draw_wind,
    draw_hydro,
    draw_dam,
    draw_water,
]


def main() -> None:
    img = Image.new("RGBA", (CELL * COLS, CELL * ROWS), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    for idx, drawer in enumerate(DRAWERS):
        col, row = idx % COLS, idx // COLS
        ox, oy = cell_origin(col, row)
        drawer(draw, ox, oy)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    img.save(OUT)
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
