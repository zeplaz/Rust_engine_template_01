"""Review pictures for MACH-ART and APS-VEH-SHEETS, from the staged sheets. Never installs.

From the repository root: python assets/staging/vehicle_sheets/machines_review/make_review.py
"""

import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "tools/mcp/python"))

from rust_engine_mcp import vehicle_document as vd  # noqa: E402
from rust_engine_mcp import vehicle_sheets as vs  # noqa: E402

OUT = ROOT / "debug_runs/studio_agents"
GROUND = (96, 104, 88, 255)
MACHINES = ("dozer_01", "excavator_01", "loader_01", "grader_01")
NEAR, PLAY = 16, 4  # pixels per metre
LABEL = 190


def cells(folder: str, family: str, variant: str) -> list[Image.Image]:
    """Eight directions of one staged sheet. A turret vehicle is layered as the game does it."""
    meta = json.loads((vs.staging() / folder / "atlas_meta.json").read_text(encoding="utf-8"))
    turret = meta.get("turret")
    name = f"hull_{variant.split('_')[1]}" if turret else variant
    sheet = Image.open(vs.staging() / folder / f"tile_map_{family}_{name}.png").convert("RGBA")
    out = [sheet.crop((f % 3 * 512, f // 3 * 512, f % 3 * 512 + 512, f // 3 * 512 + 512)) for f in range(8)]
    if turret:
        # Every turret here turns about the vehicle's middle, so aim = heading lays straight on.
        assert turret["forward"] == 0.0, family
        light = variant.split("_")[1]
        upper = Image.open(vs.staging() / folder / f"tile_map_{family}_turret_{light}.png").convert("RGBA")
        for f, cell in enumerate(out):
            aim = f * 2
            x, y = aim % 4 * 256, aim // 4 * 256
            cell.alpha_composite(upper.crop((x, y, x + 256, y + 256)).resize((512, 512), Image.Resampling.LANCZOS))
    return out


def metres(family: str) -> float:
    """The ground one sheet cell covers in the game (vehicle_atlas.rs sprite_size_for_family)."""
    size = vd.parse((vd.grammar_dir() / f"{family}.ron").read_text(encoding="utf-8"))["proportions"]
    return max(size["length_m"], size["width_m"]) * vs.PAD


def board(rows: list[tuple], path: Path, ppm: int = NEAR, play: int = PLAY) -> None:
    """``rows`` of (label, folder, family, variant): large on the left scale, then the same at play size."""
    font = ImageFont.load_default(15)
    widest = max(metres(family) for _, _, family, _ in rows)
    step, small = round(widest * ppm * .9), round(widest * play)
    out = Image.new("RGBA", (LABEL + 8 * step, len(rows) * (step * 3 // 4) + len(rows) * small + 50), GROUND)
    draw = ImageDraw.Draw(out)
    top = len(rows) * (step * 3 // 4) + 40
    draw.text((8, top - 24), f"same rows at {play} px per metre (above: {ppm} px per metre)", fill="white", font=font)
    for n, (label, folder, family, variant) in enumerate(rows):
        for scale, column, mid in ((ppm, step, n * (step * 3 // 4) + step * 3 // 8),
                                   (play, small, top + n * small + small // 2)):
            size = round(metres(family) * scale)
            for f, cell in enumerate(cells(folder, family, variant)):
                tile = cell.resize((size, size), Image.Resampling.LANCZOS)
                box = (LABEL + f * column + (column - size) // 2, mid - size // 2)
                layer = Image.new("RGBA", out.size)
                layer.paste(tile, box)
                out.alpha_composite(layer)
            draw.text((8, mid - 8), label, fill="white", font=font)
    path.parent.mkdir(parents=True, exist_ok=True)
    out.save(path, optimize=True)


if __name__ == "__main__":
    fleet = [("truck (Ural draft)", "ural_01", "ural_01", "empty_midday")]
    fleet += [(f, f, f, "empty_midday") for f in MACHINES]
    fleet += [(f"{f[:-3]} {v.replace('_', ' ')}", f, f, v) for f in ("ural_01", "bus_01")
              for v in ("empty_midday", "full_midday", "empty_night", "full_night")]
    board(fleet, OUT / "vehicle_review.png")
    board([("grader as shipped", "grader_01", "grader_01", "empty_midday"),
           ("grader trial: light blade", "grader_01_blade_alt", "grader_01", "empty_midday"),
           ("as shipped, night", "grader_01", "grader_01", "empty_night"),
           ("trial, night", "grader_01_blade_alt", "grader_01", "empty_night")],
          OUT / "grader_blade_compare.png", ppm=24, play=5)
    print(OUT / "vehicle_review.png", OUT / "grader_blade_compare.png", sep="\n")
