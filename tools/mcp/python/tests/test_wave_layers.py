"""Regression checks for wave recovery, editable paths, transparent masks and layer isolation."""
import io
import json
import math
import time
import zipfile
from xml.etree import ElementTree as ET

import numpy as np
import pytest
from PIL import Image, ImageDraw

from rust_engine_mcp import wave_layers as wl
from test_material_workspace import lab, page, root  # noqa: F401


def sheet():
    image = Image.new("RGB", (200, 104), "#50709a")
    pen = ImageDraw.Draw(image)
    for y, colour in ((27, "#122348"), (76, "#f1f5ff")):
        pen.line([(x, y + round(7 * math.sin(x / 22))) for x in range(200)], fill=colour, width=7)
    return image


@pytest.mark.parametrize("vertical", [False, True])
def test_traces_recover_crests_and_highlights(vertical):
    image = sheet()
    if vertical:
        image = image.transpose(Image.Transpose.TRANSPOSE)
    layers = wl.extract(image, wl.Settings(9, 60, 45, vertical))
    for name, y in (("waves", 27), ("highlights", 76)):
        path = max(layers[name].paths, key=len)
        assert len(path) > 35
        for point in path:
            u, v = point[::-1] if vertical else point
            assert abs(v - y - 7 * math.sin(u/22)) < 5
    blank = wl.extract(Image.new("RGB", (100, 100), "blue"))
    assert not any(layer.paths for layer in blank.values())


def test_isolated_layers_masks_and_editable_paths(tmp_path):
    source = sheet()
    before = source.tobytes()
    options = wl.Settings(9, 60, 45)
    layers = wl.extract(source, options)
    hidden = {("waves", i) for i in range(len(layers["waves"].paths))}
    selected = wl.selection(source, layers, options, hidden)
    assert selected["waves"].image.getbbox() is None
    assert selected["highlights"].image.tobytes() == layers["highlights"].image.tobytes()
    out = wl.export(tmp_path, "water", source, layers, options)
    for name, layer in layers.items():
        svg = ET.parse(out / f"{name}.svg")
        paths = svg.findall(".//{*}path")
        assert len(paths) == len(layer.paths) and "Q " in paths[0].get("d")
        with Image.open(out / f"{name}.png") as picture:
            assert picture.size == source.size and picture.mode == "RGBA"
            assert picture.getchannel("A").getextrema()[0] == 0
    with zipfile.ZipFile(out / "layers.ora") as archive:
        tree = ET.fromstring(archive.read("stack.xml"))
        assert [layer.get("name") for layer in tree.iter("layer")] == ["highlights", "waves", "source"]
        assert Image.open(io.BytesIO(archive.read("data/source.png"))).tobytes() == before
    single = wl.export(tmp_path, "water", source, {"waves": layers["waves"]}, options, pixels=False)
    assert single != out and not (single / "highlights.svg").exists() and not (single / "layers.ora").exists()
    assert source.tobytes() == before
    with pytest.raises(ValueError):
        wl.export(tmp_path, "../escape", source, layers, options)


def test_wave_dialog_exports_only_enabled_paths(page, root, monkeypatch):
    from art_pipeline_suite import wave_dialog
    from rust_engine_mcp import water_motion as wm
    monkeypatch.setattr(wm, "repo_root", lambda: root)
    original = sheet()
    def until(condition):
        end = time.time() + 10
        while not condition() and time.time() < end:
            page.update()
            time.sleep(.01)
        assert condition()
    page.open_section("Water")
    monkeypatch.setattr(page.library, "albedo", lambda _pid: original)
    page.waves()
    until(lambda: hasattr(page, "wave_dialog") and page.wave_dialog.layers)
    dialog = page.wave_dialog
    assert dialog.lines
    assert all(set(dialog.controls[key]) == set(wm.LIMITS) for key in wl.COLOURS)
    assert dialog.frame(1).tobytes() != dialog.frame(1.3).tobytes()
    assert set(dialog.live) == {"waves", "highlights"}
    dialog.controls["highlights"]["speed"].set(1.25)
    before = dialog.live["highlights"].tobytes()
    dialog.sliders["minimum"].set(120)
    dialog.recover()
    until(lambda: dialog.settings.minimum == 120 and dialog.settings.gap == 22)
    assert dialog.settings.follow == 25
    dialog.hidden.add(("waves", 0))
    dialog.sliders["thickness"].set(7)
    dialog.request()
    until(lambda: dialog.settings.thickness == 7)
    assert ("waves", 0) in dialog.hidden
    dialog.masks.set(True)
    dialog.enabled["waves"].set(False)
    dialog.draw()
    assert list(dialog.live) == ["highlights"]
    assert dialog.live["highlights"].tobytes() != before
    assert dialog.controls["highlights"]["speed"].get() == 1.25
    dialog.save_motion()
    assert wm.Motion().config["highlights"]["speed"] == 1.25
    monkeypatch.setattr(wave_dialog.filedialog, "askdirectory", lambda **kw: str(root))
    dialog.export()
    until(lambda: dialog.note["text"].startswith("Saved in "))
    record = next(root.glob("*/extraction.json"))
    assert list(json.loads(record.read_text())["counts"]) == ["highlights"]
    dialog.destroy()


def test_gap_threshold_and_thickness():
    from dataclasses import replace
    image = Image.new("L", (240, 96), 160)
    pen = ImageDraw.Draw(image)
    pen.line((0, 48, 92, 48), fill=30, width=6)
    pen.line((111, 48, 239, 48), fill=148, width=6)
    settings = wl.Settings(9, 80, 210, thickness=3, follow=12, gap=30)
    def waves(**changes):
        return wl.extract(image, replace(settings, **changes))["waves"]
    thin = waves()
    assert thin.paths and not waves(gap=0).paths and not waves(follow=100).paths
    wide = waves(thickness=14)
    assert wide.paths == thin.paths
    assert wide.image.getchannel("A").getbbox()[3] > thin.image.getchannel("A").getbbox()[3]
    assert not waves(maximum=220).paths


def test_independent_masks(tmp_path, monkeypatch):
    from rust_engine_mcp import water_motion as wm
    monkeypatch.setattr(wm, "repo_root", lambda: tmp_path)
    settings = wl.Settings(9, 60, 45)
    layers = {k: wl.tile_mask(v, settings) for k, v in wl.extract(sheet(), settings).items()}
    initial = wm.Motion("scan", layers)
    initial.save()
    stale = wm.Motion()
    next_edit = wm.Motion("other", {"waves": layers["waves"]})
    next_edit.config["waves"].update(speed=0, strength=0, direction=90)
    next_edit.save()
    loaded = wm.Motion()
    assert loaded.config["highlights"] == initial.config["highlights"]
    assert loaded.config["waves"]["source"] == "other"
    assert loaded.masks["waves"].tobytes() == layers["waves"].tobytes()
    with pytest.raises(ValueError, match="changed elsewhere"):
        stale.save()


@pytest.mark.parametrize("angle", [0, 30, 45, 90, 135])
def test_curve_angle_follows_strokes_at_that_angle(angle):
    """The compass angle is clockwise on screen, and traced points stay on the drawn stroke."""
    image = Image.new("RGB", (200, 140), "#50709a")
    x, y = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    ImageDraw.Draw(image).line((100-55*x, 70-55*y, 100+55*x, 70+55*y), fill="#122348", width=7)
    settings = wl.Settings(9, 60, 60, angle=angle)
    paths = wl.extract(image, settings)["waves"].paths
    assert paths
    for px, py in max(paths, key=len):
        assert abs((px-100)*y - (py-70)*x) < 4
    assert not wl.extract(image, wl.Settings(9, 60, 60, angle=(angle+90) % 180))["waves"].paths


def test_compasses_are_independent(page, root, monkeypatch):
    from art_pipeline_suite.wave_dialog import WaveDialog
    from rust_engine_mcp import water_motion as wm
    monkeypatch.setattr(wm, "repo_root", lambda: root)
    dialog = WaveDialog(page, "scan", sheet())

    def settle():
        end = time.time() + 10
        while (not dialog.layers or dialog.settings != dialog.options()) and time.time() < end:
            page.update()
            time.sleep(.01)
        assert dialog.layers and dialog.settings == dialog.options()
    settle()
    waves, highlights = (dialog.controls[k]["direction"] for k in ("waves", "highlights"))
    layers, serial = dialog.layers, dialog.serial
    waves.set(0)
    highlights.set(300)
    waves.reverse()
    assert (waves.get(), highlights.get(), dialog.direction.get()) == (180, 300, 0)
    assert dialog.layers is layers and dialog.serial == serial  # motion never retraces
    waves.reverse()
    assert waves.get() == 0

    dialog.direction.set(90)
    settle()
    assert dialog.settings.angle == 90 and dialog.layers is not layers
    assert (waves.get(), highlights.get()) == (0, 300)
    dialog.direction.set(270)  # an axis has no front or back
    assert dialog.direction.get() == 90

    waves.set(180)
    calm = dialog.frame(2).tobytes()
    dialog.river.set(True)
    assert dialog.frame(2).tobytes() != calm
    dialog.river.set(False)

    dialog.direction.set(0)
    settle()
    dialog.save_motion()
    saved = wm.Motion().config
    assert (saved["waves"]["direction"], saved["highlights"]["direction"]) == (180, 300)
    dialog.destroy()


def seam_step(mask, axis):
    """Biggest change across the repeat, against the biggest between neighbours inside the tile."""
    a = np.moveaxis(np.asarray(mask, int), axis, 0)
    return abs(a[0] - a[-1]).max(), abs(np.diff(a, axis=0)).max()


@pytest.mark.parametrize("angle", [0, 25, 90])
def test_repeating_mask_has_no_cut_edges(angle):
    """Strokes at different heights on each side, one without a partner, and one along the top edge."""
    image = Image.new("RGB", (240, 200), "#50709a")
    pen = ImageDraw.Draw(image)
    for line in ((0, 60, 110, 66), (140, 80, 239, 84), (0, 140, 90, 140), (60, 3, 190, 3),
                 (60, 0, 66, 90), (150, 110, 156, 199)):
        pen.line(line, fill="#122348", width=7)
    settings = wl.Settings(9, 60, 30, thickness=10, angle=angle)
    layer = wl.extract(image, settings)["waves"]
    assert layer.paths
    before = [list(p) for p in layer.paths]
    mask = wl.tile_mask(layer, settings)
    assert mask.size == image.size and layer.paths == before
    for axis in (0, 1):
        seam, inside = seam_step(mask, axis)
        assert seam <= inside
    if angle == 0:
        assert seam_step(layer.image.getchannel("A"), 1)[0] > 100  # The plain mask is cut.
        # Partners at y 60 and 84 meet; the lone stroke at y 140 runs on into the far side.
        column = np.asarray(mask)[:, 0]
        assert column[72] > 100 and np.asarray(mask)[140, -12] > 100


def test_a_closed_pattern_stays_as_drawn():
    """Marks that touch no edge keep their shape."""
    image = Image.new("RGB", (200, 200), "#50709a")
    ImageDraw.Draw(image).line((60, 100, 140, 100), fill="#122348", width=7)
    settings = wl.Settings(9, 60, 30, thickness=8)
    layer = wl.extract(image, settings)["waves"]
    plain, mask = (np.asarray(m, int) for m in (layer.image.getchannel("A"), wl.tile_mask(layer, settings)))
    assert abs(plain - mask)[80:120, 75:125].max() <= 1 and mask[:, :30].max() == 0


def moved(before, after):
    """Tiles the pattern moved, right and down, from the best match of two pictures."""
    a, b = (np.fft.fft2(m - m.mean()) for m in (before, after))
    match = np.fft.fftshift(np.fft.ifft2(b * a.conj()).real)
    row, column = np.unravel_index(match.argmax(), match.shape)
    return (column - match.shape[1] // 2) / 8, (row - match.shape[0] // 2) / 8


@pytest.mark.parametrize("flow, toward", [((0, 0), (1, 0)), ((0, .3), (0, 1)), ((0, -.3), (0, -1)),
                                          ((-.3, 0), (-1, 0)), ((.2, .2), (.707, .707))])
def test_layers_follow_the_current_and_the_compass_only_in_still_water(flow, toward):
    """The compass points right throughout."""
    from rust_engine_mcp.wave_flow import drift
    settings = wl.Settings(9, 60, 45)
    mask = wl.tile_mask(wl.extract(sheet().resize((208, 208)), settings)["waves"], settings)
    noisy = np.asarray(Image.effect_noise((128, 128), 90).resize((256, 256)))  # Detail in both directions.
    y, x = np.mgrid[:256, :256] / 8
    steps = [moved(drift(noisy, x, y, t, (1.5, 0), 16, flow), drift(noisy, x, y, t + .5, (1.5, 0), 16, flow))
             for t in (3, 11, 20)]
    right, down = np.median(steps, 0)
    assert right == pytest.approx(toward[0] * .75, abs=.26) and down == pytest.approx(toward[1] * .75, abs=.26)
    assert drift(mask, x, y, 3, (1, 0), 16, flow).max() <= 1


def test_the_tile_does_not_show_as_a_repeat_and_curves_change():
    from rust_engine_mcp.wave_flow import drift
    settings = wl.Settings(9, 60, 45)
    mask = wl.tile_mask(wl.extract(sheet().resize((208, 208)), settings)["waves"], settings)
    y, x = np.mgrid[:256, :512] / 8
    now = drift(mask, x, y, 7, (.5, 0), 16)
    like = lambda a, b: np.corrcoef(a.ravel(), b.ravel())[0, 1]
    assert like(now[:, :128], now[:, 128:256]) < .6  # One repeat further on.
    assert like(now, drift(mask, x, y, 7.04, (.5, 0), 16)) > .95  # Smooth from frame to frame.
    assert like(now, drift(mask, x, y, 22, (0, 0), 16)) < .6
