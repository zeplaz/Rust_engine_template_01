"""Scanned swatch sheets: finding, cutting, packs, edits from other programs, and the Studio dialog."""

import json
import time

import numpy as np
import pytest
from PIL import Image, ImageDraw

from rust_engine_mcp import dcc_bridge
from rust_engine_mcp import material_library as ml
from rust_engine_mcp import material_textures as mt
from rust_engine_mcp import texture_scan as ts

from test_material_library import disk, root  # noqa: F401
from test_study_equipment import lab, settle  # noqa: F401


def draw_sheet():
    """Paper on a black scanner bed: a framed swatch, a scribble with paper showing, a stain and a thin line."""
    image = Image.new("RGB", (1200, 1600), (20, 24, 24))
    pen = ImageDraw.Draw(image)
    pen.rectangle((0, 0, 900, 1400), fill=(244, 242, 238))
    pen.rectangle((300, 100, 620, 300), fill=(120, 60, 180), outline=(30, 30, 30), width=8)
    for i in range(300, 621, 20):
        pen.line((i, 400, i, 640), fill=(30, 130, 210), width=8)
    for j in range(400, 641, 20):
        pen.line((300, j, 620, j), fill=(30, 130, 210), width=8)
    pen.ellipse((700, 100, 820, 220), fill=(205, 225, 235))
    pen.line((100, 900, 800, 1200), fill=(200, 20, 20), width=6)
    return image


def test_only_the_swatches_are_found_and_boxes_stay_inside_them():
    (ax, ay, a), (bx, by, b) = ts.find_swatches(draw_sheet())
    assert 300 < ax and ax + a < 620 and 100 < ay and ay + a < 300 and a > 150
    assert 295 < bx and bx + b < 625 and 395 < by and by + b < 645 and b > 180
    assert ts.find_swatches(Image.new("RGB", (400, 400), "white")) == []


def test_tiles_meet_at_their_edges():
    ramp = np.linspace(0, 255, 400).astype(np.uint8)
    sheet = Image.fromarray(np.dstack([np.tile(ramp, (400, 1)), np.tile(ramp[:, None], (1, 400)),
                                       np.zeros((400, 400), np.uint8)]))
    tile = np.asarray(ts.cut_tile(sheet, (0, 0, 400), 128), int)
    assert tile.shape == (128, 128, 3)
    inside = max(abs(np.diff(tile, axis=a)).max() for a in (0, 1))
    assert abs(tile[0] - tile[-1]).max() <= inside and abs(tile[:, 0] - tile[:, -1]).max() <= inside
    with pytest.raises(ValueError):
        ts.cut_tile(sheet, (300, 0, 200))


def test_sixteen_bit_tiff_reads_and_a_broken_file_says_so(tmp_path):
    # Written by hand: Pillow reads 16-bit RGB TIFF but cannot save it.
    pixels = np.full((20, 30, 3), (0x4000, 0x8000, 0xC000), "<u2").tobytes()
    tags = [(256, 3, 1, 30), (257, 3, 1, 20), (258, 3, 3, 122), (259, 3, 1, 1), (262, 3, 1, 2), (273, 4, 1, 128),
            (277, 3, 1, 3), (278, 3, 1, 20), (279, 4, 1, len(pixels))]
    entries = b"".join(t.to_bytes(2, "little") + k.to_bytes(2, "little") + n.to_bytes(4, "little")
                       + v.to_bytes(4, "little") for t, k, n, v in tags)
    head = b"II*\0" + (8).to_bytes(4, "little") + len(tags).to_bytes(2, "little") + entries + bytes(4)
    path = tmp_path / "scan.tif"
    path.write_bytes(head.ljust(122, b"\0") + (16).to_bytes(2, "little") * 3 + pixels)
    sheet = ts.read_scan(path)
    assert sheet.mode == "RGB" and sheet.size == (30, 20) and sheet.getpixel((5, 5)) == (0x40, 0x80, 0xC0)
    path.write_bytes(b"II*\0 not a picture")
    with pytest.raises(ValueError, match="scan.tif"):
        ts.read_scan(path)


def test_a_pack_is_one_undo_step_and_keeps_only_the_file_name(root):  # noqa: F811
    lib, sheet, before = ml.MaterialLibrary(), draw_sheet(), disk(root)
    made = lib.import_pack("ink", sheet, ts.find_swatches(sheet), "C:/somewhere/ink sheet.tif")
    assert made == ["ink_01", "ink_02"] and lib.packs() == {"ink": made}
    assert lib._rows()["ink_01"]["source"] == "ink sheet.tif"
    assert all((mt.texture_dir(p) / f"{m}.png").is_file() for p in made for m in mt.MAPS)
    assert lib.outside_edits() == []
    lib.duplicate("ink_01", "ink_copy")
    lib.set_field("ink_copy", "label", "Copy")
    lib.save("ink_copy")
    assert lib.packs() == {"ink": [*made, "ink_copy"]}
    with pytest.raises(ValueError, match="already exists"):
        lib.import_pack("ink", sheet, [(300, 100, 100)])
    for _ in range(4):
        lib.travel()
    assert disk(root) == before


def test_an_edit_from_another_program_redraws_the_maps_and_can_be_undone(root):  # noqa: F811
    lib, sheet = ml.MaterialLibrary(), draw_sheet()
    lib.import_pack("ink", sheet, ts.find_swatches(sheet))
    folder = mt.texture_dir("ink_01")
    normal = (folder / "normal.png").read_bytes()
    edited = Image.effect_noise((64, 64), 90).convert("RGBA")
    edited.save(folder / "albedo.png")
    assert lib.outside_edits() == ["ink_01"]
    lib.follow_edits(["ink_01"])
    assert lib.outside_edits() == [] and (folder / "normal.png").read_bytes() != normal
    with Image.open(folder / "albedo.png") as saved:
        assert saved.mode == "RGB" and saved.tobytes() == edited.convert("RGB").tobytes()
    half = (folder / "albedo.png").read_bytes()[:200]
    (folder / "albedo.png").write_bytes(half)
    with pytest.raises(ValueError):
        lib.follow_edits(["ink_01"])
    assert (folder / "albedo.png").read_bytes() == half  # Still the other program's file.


def wait(page, done):
    end = time.time() + 30
    while not done() and time.time() < end:
        page.update()
        time.sleep(.01)
    assert done()


def test_the_dialog_adds_drops_and_imports_and_the_page_follows_edits(lab, root, monkeypatch):  # noqa: F811
    from art_pipeline_suite import material_workspace as mw

    monkeypatch.setattr(mw, "WATCH_MS", 50)
    path = root / "My Ink (1).png"
    draw_sheet().save(path)
    page = mw.open_materials(lab)
    monkeypatch.setattr(mw.filedialog, "askopenfilename", lambda **_k: str(path))
    page.scan()
    dialog = page.scan_dialog
    wait(page, lambda: dialog.sheet)
    assert dialog.name.get() == "my_ink_1" and len(dialog.boxes) == 2

    def mouse(name, x, y):
        event = type("Event", (), dict(x=x / dialog.scale, y=y / dialog.scale))
        getattr(dialog, name)(event)

    x, y, side = dialog.boxes[1]
    mouse("press", x + side / 2, y + side / 2), mouse("release", x + side / 2, y + side / 2)
    assert len(dialog.boxes) == 1
    mouse("press", 850, 700), mouse("drag", 700, 850), mouse("release", 700, 850)
    assert len(dialog.boxes) == 2
    dialog.name.set("Bad name")
    dialog.finish()
    assert dialog.winfo_exists() and "lower-case" in dialog.message["text"]
    dialog.name.set("ink")
    dialog.finish()
    wait(page, lambda: not page.busy)
    assert page.pid == "ink_01" and page.library.packs() == {"ink": ["ink_01", "ink_02"]}

    opened = []
    monkeypatch.setattr(dcc_bridge.subprocess, "Popen", lambda command, **_k: opened.append(command))
    monkeypatch.setattr(dcc_bridge, "gimp_exe", lambda: "gimp")
    monkeypatch.setattr(dcc_bridge, "blender_exe", lambda: "blender")
    page.gimp(), page.blender()
    assert opened[0][1].endswith("albedo.png") and opened[1][-2:] == ["ink_01", "ink_02"]

    Image.new("RGB", (64, 64), (9, 200, 9)).save(mt.texture_dir("ink_02") / "albedo.png")
    wait(page, lambda: "Read your changes to ink_02" in page.message["text"])
    assert page.library.outside_edits() == []
    settle(lab)


def test_the_gimp_plugin_is_installed_with_its_checkout(tmp_path, monkeypatch):
    monkeypatch.setenv("GIMP3_DIRECTORY", str(tmp_path))
    target = dcc_bridge.install_gimp()
    assert {p.name for p in target.iterdir()} == {"rust_engine_materials.py", "repo.txt"}
    assert (target / "repo.txt").read_text() == str(dcc_bridge.repo_root())
