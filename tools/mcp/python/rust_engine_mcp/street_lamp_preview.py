"""Street-lamp preview shared with the engine style pack and fixture states."""

from __future__ import annotations

import json
from pathlib import Path

from PIL import Image, ImageDraw

from .paths import repo_root

STYLE_PACK = "assets/config/infrastructure/street_lamp_styles_v1.json"
STATES = ("intact_night", "flooded", "damaged", "washed_out", "fallen", "burnt_out", "relit", "stripped")
TIERS = ("gravel", "paved", "concrete", "motorway")
STATE_WORDS = {"intact_night": "Lit at night", "flooded": "Flooded", "damaged": "Damaged",
               "washed_out": "Washed out", "fallen": "Fallen", "burnt_out": "Burnt out",
               "relit": "Lit again", "stripped": "Posts removed"}
TIER_WORDS = {"gravel": "Gravel road", "paved": "Paved road", "concrete": "Concrete road", "motorway": "Motorway"}


def load_styles() -> dict:
    path = repo_root() / STYLE_PACK
    data = json.loads(path.read_text(encoding="utf-8"))
    return data.get("styles") or {}


def fixture_for_state(state: str, index: int, punched: tuple[int, ...] = ()) -> str:
    if state in {"washed_out", "fallen", "stripped"} or index in punched:
        return "gone"
    if state == "burnt_out":
        return "burnt_out"
    if state == "damaged" and index % 2 == 1:
        return "standing_dark"
    if state == "flooded":
        return "standing_dark"
    return "standing_lit"


def _hex(colour: str) -> str:
    text = str(colour or "#ffd27a").strip()
    return text if text.startswith("#") else f"#{text}"


def preview_image(
    tier: str = "paved",
    state: str = "intact_night",
    punched: tuple[int, ...] = (),
    styles: dict | None = None,
) -> Image.Image:
    styles = load_styles() if styles is None else styles
    style = styles.get(tier) or styles.get("paved") or {}
    spacing = float(style.get("spacing_m") or 30.0)
    pole_h = float(style.get("pole_h_m") or 6.0)
    colour = _hex(style.get("colour") or "#ffd27a")
    img = Image.new("RGB", (640, 180), "#1a2430")
    draw = ImageDraw.Draw(img)
    road = "#6a5a40" if state in {"washed_out", "fallen"} else "#3a3d44"
    draw.rectangle((20, 78, 620, 118), fill=road)
    if state == "flooded":
        draw.rectangle((20, 78, 620, 118), fill="#2d5f9a")
    count = max(1, int(180 / max(spacing, 10.0) * 4))
    pole_px = max(16, int(pole_h * 4.2))
    bulb = max(3, min(12, round(float(style.get("bulb_half") or 0.07) / 0.07 * 6)))
    for i in range(count):
        x = 50 + i * int(540 / max(count - 1, 1))
        fixture = fixture_for_state(state, i, punched)
        if fixture == "gone":
            continue
        height = int(pole_px * 0.72) if fixture == "burnt_out" else pole_px
        top = 78 - height
        pole = "#3a2c24" if fixture == "burnt_out" else "#8a8d93"
        draw.rectangle((x - 2, top, x + 2, 78), fill=pole)
        if fixture == "standing_lit" or state == "relit":
            draw.ellipse((x - bulb, top - bulb - 2, x + bulb, top + bulb - 2), fill=colour)
            draw.ellipse((x - 16, 108, x + 16, 128), outline=colour)
        else:
            draw.ellipse((x - 5, top - 6, x + 5, top + 4), fill="#2a2c30")
    draw.text((24, 12), f"{TIER_WORDS.get(tier, tier)} · {STATE_WORDS.get(state, state)} · posts {spacing:.0f} m apart · "
                         f"{pole_h:.1f} m tall", fill="#edf3fc")
    draw.text((24, 150), "gap = missing · short dark post = burnt-out · flooded/damaged = dark bulb", fill="#aab9cc")
    return img


def save_preview(path: Path, tier: str, state: str) -> Path:
    preview_image(tier, state).save(path)
    return path
