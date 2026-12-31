"""Run python -m rust_engine_mcp.machine_review for a non-publishing machine comparison."""

from copy import deepcopy

from PIL import Image, ImageDraw, ImageFont

from . import vehicle_document as vd
from . import vehicle_sheets as sheets
from .paths import repo_root


POSES = {
    "dozer_01": ("Dozer", dict(blade_arms=16, blade=-10, ripper=10)),
    "excavator_01": ("Excavator", dict(boom=40, stick=-85, bucket=-35)),
    "loader_01": ("Loader", dict(lift_arms=20, bucket=5)),
    "grader_01": ("Grader", dict(drawbar=-8, moldboard=10)),
}


def trial_blade(data):
    """Keep the accepted machine intact while comparing a pale bevel at play scale."""
    trial = deepcopy(data)
    trial["schema_version"] = 2
    # Match the light steel of the staged blade alternative on the current grammar.
    trial["livery"]["cargo"] = [.92, .93, .95, 1.0]
    blade = next(row for row in trial["implements"] if row["name"] == "moldboard")
    for panel in blade["parts"]:
        if panel["color_slot"] == "body":
            panel["color_slot"] = "cargo"
            panel["chamfers"] = [dict(edge="x+y+", setback_m=[.20, .25])]
    return trial


def poses():
    def load(family):
        return vd.parse((vd.grammar_dir() / f"{family}.ron").read_text(encoding="utf-8"))

    yield "Ural", "Scale reference", load("ural_01"), None
    for family, (label, angles) in POSES.items():
        data = load(family)
        yield label, "Rest", data, None
        yield label, "Working", data, angles
        if family == "grader_01":
            trial = trial_blade(data)
            yield "Blade trial", "Rest", trial, None
            yield "Blade trial", "Working", trial, angles


def comparison(state, ppm):
    rows = list(poses())
    width, height = 16 * ppm, 12 * ppm
    left, top = 152, 64
    board = Image.new("RGB", (left + sheets.FACINGS * width, top + len(rows) * height), "#14202b")
    draw = ImageDraw.Draw(board)
    title, detail = ImageFont.load_default(17), ImageFont.load_default(13)
    lighting = "day" if state == "empty" else state
    draw.text((12, 9), f"Construction fleet   /   {lighting}   /   {ppm} px per metre", "#ffffff", title)
    for facing in range(sheets.FACINGS):
        draw.text((left + (facing + .5) * width, 43), f"{45 * facing}°", "#b3cdda", detail, anchor="mt")
    for row, (label, action, data, angles) in enumerate(rows):
        y = top + row * height
        ground = "#303c46" if state == "night" else "#858979"
        draw.rectangle((left, y, board.width, y + height - 2), ground)
        draw.text((12, y + height // 2 - 20), label, "#ffffff", title)
        draw.text((12, y + height // 2 + 3), action, "#9fced6", detail)
        quads = sheets.shaded(data, state, angles=angles)
        for facing in range(sheets.FACINGS):
            pixels, _ = vd.render(vd.project(quads, facing), (width * 2, height * 2),
                                  (width, height + 4 * ppm), ppm * 2)
            tile = Image.fromarray(pixels)
            bounds = tile.getbbox()
            if not bounds or min(bounds[:2]) == 0 or bounds[2] == tile.width or bounds[3] == tile.height:
                raise ValueError(f"{label} {action} facing {facing} exceeds the comparison cell")
            tile = tile.resize((width, height), Image.Resampling.LANCZOS)
            board.paste(tile, (left + facing * width, y), tile)
    return board


if __name__ == "__main__":
    output = repo_root() / "debug_runs/studio_agents"
    output.mkdir(parents=True, exist_ok=True)
    for lighting in ("empty", "night"):
        for scale in (5, 14):
            path = output / f"machines_{lighting}_{scale}.png"
            comparison(lighting, scale).save(path)
            print(path)
