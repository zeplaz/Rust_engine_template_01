"""Trace dark wave marks and bright highlights on a single tile, independently of game assignments."""
from __future__ import annotations

import io
import math
import json
import re
import shutil
import uuid
import zipfile
from dataclasses import dataclass
from pathlib import Path
from xml.etree import ElementTree as ET

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

Point = tuple[float, float]
Trace = list[Point]
COLOURS = {"waves": "#00e6fc", "highlights": "#ffcd50"}


@dataclass(frozen=True)
class Settings:
    width: int = 18
    contrast: int = 28
    minimum: int = 38
    vertical: bool = False
    thickness: int = 18
    highlight: int | None = None
    follow: int = 65
    gap: int = 4
    reach: int = 6
    maximum: int = 0
    angle: int = 0


@dataclass
class Layer:
    paths: list[Trace]
    image: Image.Image
    score: np.ndarray
    longest: int = 0


def _tracks(values, settings):
    """Link nearby maxima in adjacent cross sections, giving each crest one path."""
    angle = 90 if settings.vertical else settings.angle % 180
    width = settings.width
    h, w = values.shape
    if angle == 90:
        values = values.T
    elif angle:
        # Rotate the score field only. The output curves, masks and source stay in tile space.
        values = np.asarray(Image.fromarray(values).rotate(
            angle, resample=Image.Resampling.BILINEAR, expand=True))
        sine, cosine = math.sin(math.radians(angle)), math.cos(math.radians(angle))

    def tile_point(x, y):
        if angle == 90:
            return y + .5, x + .5
        if not angle:
            return x + .5, y + .5
        u, v = x + .5 - values.shape[1]/2, y + .5 - values.shape[0]/2
        return (round(min(w-.5, max(.5, w/2 + cosine*u - sine*v)), 2),
                round(min(h-.5, max(.5, h/2 + sine*u + cosine*v)), 2))
    active, complete = [], []
    reach = settings.reach
    for x, column in enumerate(values.T):
        peaks = np.flatnonzero((column >= settings.follow / 100) & (column > np.r_[-1, column[:-1]]) &
                              (column >= np.r_[column[1:], -1])).tolist()
        # Assign nearest candidates first so that close parallel lines remain separate.
        candidates = []
        for i, path in enumerate(active):
            last, y0 = path[-1]
            dx = x - last
            old, y1 = path[max(0, len(path)-6)]
            slope = (y0 - y1) / max(1, last - old)
            expected = y0 + slope * min(dx, 6)
            for y in peaks:
                error = abs(y - expected)
                if error <= reach and abs(y-y0) <= reach * dx:
                    candidates.append((error + (dx-1)*.6, i, y))
        candidates.sort()
        used, linked = set(), set()
        for _, i, y in candidates:
            if i not in linked and y not in used:
                active[i].append((x, y))
                used.add(y)
                linked.add(i)
        keep = []
        for path in active:
            if x - path[-1][0] > settings.gap:
                complete.append(path)
            else:
                keep.append(path)
        active = keep + [[(x, y)] for y in peaks if y not in used]

    for path in complete + active:
        if len(path) < 2 or not any(values[y, x] >= 1 for x, y in path):
            continue
        # Preserve both endpoints, with a smoothed knot about every half brush width.
        step = max(2, width // 2)
        knots = [path[0]]
        for i in range(step, len(path)-1, step):
            local = path[i-step//2:i+step//2+1]
            knots.append((path[i][0], round(sum(y for _, y in local) / len(local), 2)))
        knots.append(path[-1])
        yield [tile_point(x, y) for x, y in knots]


def _layer(score, source, settings, bright, paths=None):
    longest = 0
    if paths is None:
        paths = []
        for path in _tracks(score, settings):
            length = sum(math.dist(a,b) for a,b in zip(path, path[1:]))
            longest = max(longest, round(length))
            if settings.minimum <= length and (not settings.maximum or length <= settings.maximum):
                paths.append(path)
    mask = Image.new("L", source.size)
    draw = ImageDraw.Draw(mask)
    for path in paths:
        draw.line(path, fill=255, width=settings.thickness, joint="curve")
    feather = np.asarray(mask.filter(ImageFilter.GaussianBlur(settings.thickness / 5)))
    alpha = (feather * np.clip(score / 1.6, .35, 1)).round().astype(np.uint8)
    image = Image.new("RGB", source.size, "white") if bright else source.convert("RGB")
    image.putalpha(Image.fromarray(alpha))
    return Layer(paths, image, score, longest)


def _join_edges(paths, size, thickness):
    """Carry strokes across the edges of a repeating tile, first left and right, then top and bottom.

    A stroke cut by one edge bends to meet the nearest one cut by the opposite edge. One without a
    partner runs on through the edge and ends in the next tile.
    """
    paths = [np.asarray(path, float) for path in paths]
    near, bend = max(4., thickness / 3), 4. * thickness
    for axis in (0, 1):
        across, far = 1 - axis, size[axis]
        ends = {0: [], 1: []}
        for i, path in enumerate(paths):
            for at, inner in ((0, min(2, len(path)-1)), (-1, max(-3, -len(path)))):
                out = path[at] - path[inner]
                length = math.hypot(*out)
                for side, gap in ((0, path[at][axis]), (1, far - path[at][axis])):
                    heading = out[axis] * (1 if side else -1)
                    if gap <= near and length and heading > .3 * length:
                        ends[side].append((i, at, out / length))
        def offset(a, b):
            """From a to b along the edge, the short way round the tile."""
            step = paths[b[0]][b[1]][across] - paths[a[0]][a[1]][across]
            return (step + size[across]/2) % size[across] - size[across]/2
        pairs = sorted((abs(offset(a, b)), m, n) for m, a in enumerate(ends[0]) for n, b in enumerate(ends[1]))
        shifts, used = [], (set(), set())
        for gap, m, n in pairs:
            if gap > 2.5 * thickness or m in used[0] or n in used[1]:
                continue
            used[0].add(m)
            used[1].add(n)
            step = offset(ends[0][m], ends[1][n]) / 2
            shifts += [(ends[0][m], 0., step), (ends[1][n], float(far), -step)]
        new = [path.copy() for path in paths]
        for (i, at, _), edge, step in shifts:
            weight = np.clip(1 - abs(paths[i][:, axis] - edge) / bend, 0, 1)
            # Only the run that leads to this end, so a stroke that doubles back keeps its other half.
            order = np.arange(len(weight)) if at == 0 else np.arange(len(weight))[::-1]
            weight[order] = np.minimum.accumulate(weight[order])
            new[i][:, across] += step * weight * weight * (3 - 2*weight)
        extra = {}
        for (i, at, _), edge, _step in shifts:
            point = new[i][at].copy()
            point[axis] = edge
            extra[i, at] = point
        for side in (0, 1):
            for n, (i, at, out) in enumerate(ends[side]):
                if n not in used[side]:
                    extra[i, at] = new[i][at] + out * 1.2 * thickness
        for (i, at), point in extra.items():
            new[i] = np.vstack([point, new[i]] if at == 0 else [new[i], point])
        paths = new
    return paths


def tile_mask(layer, settings):
    """The layer's soft mask as a repeating tile, without cut strokes along its edges."""
    w, h = layer.image.size
    thick = settings.thickness
    pad = min(4 * thick, w, h)
    sheet = Image.new("L", (w + 2*pad, h + 2*pad))
    draw = ImageDraw.Draw(sheet)
    for path in _join_edges(layer.paths, (w, h), thick):
        points = [(x + pad, y + pad) for x, y in path]
        draw.line(points, fill=255, width=thick, joint="curve")
        for x, y in (points[0], points[-1]):  # Round ends.
            draw.ellipse((x - thick/2, y - thick/2, x + thick/2, y + thick/2), fill=255)
    ink = np.asarray(sheet.filter(ImageFilter.GaussianBlur(thick / 5)))
    # Fold what crosses an edge onto the opposite side.
    for size in (h, w):
        folded = ink[pad:pad+size].copy()
        folded[-pad:] = np.maximum(folded[-pad:], ink[:pad])
        folded[:pad] = np.maximum(folded[:pad], ink[pad+size:])
        ink = folded.T
    # The scan's own light and dark stops at its edge, so ease it to an even strength there.
    x, y = (np.minimum(np.arange(n) + .5, n - .5 - np.arange(n)) for n in (w, h))
    even = np.clip(1 - np.minimum(x[None], y[:, None]) / max(8, 2 * thick), 0, 1)
    strength = np.clip(layer.score / 1.6, .35, 1)
    return Image.fromarray((ink * (strength + (.8 - strength) * even)).round().astype(np.uint8))


def selection(source, layers, settings, hidden):
    """Rebuild the soft masks as well as the vector paths after an artist excludes a mark."""
    result = {}
    for name, layer in layers.items():
        keep = [path for i, path in enumerate(layer.paths) if (name, i) not in hidden]
        result[name] = layer if len(keep) == len(layer.paths) else _layer(
            layer.score, source, settings, name == "highlights", keep)
    return result


def extract(source: Image.Image, settings=Settings()):
    """Band-pass luminance separates the ink from broad lighting gradients and fine paper grain."""
    if not (2 <= settings.width <= 64 and 1 <= settings.contrast <= 100 and 3 <= settings.minimum <= 4096
            and 1 <= settings.thickness <= 128 and 1 <= settings.follow <= 100
            and 0 <= settings.gap <= 64 and 1 <= settings.reach <= 32
            and 0 <= settings.maximum <= 4096 and 1 <= (settings.highlight or settings.contrast) <= 100):
        raise ValueError("Check width, contrast and minimum length.")
    if max(source.size) > 2048:
        raise ValueError("Choose a material tile up to 2048 px. Import a scan first for a full sheet.")
    grey = source.convert("L")
    def blur(radius):
        return np.asarray(grey.filter(ImageFilter.GaussianBlur(radius)), dtype=np.float32)
    detail = blur(settings.width / 5) - blur(settings.width * 1.25)
    if settings.maximum and settings.maximum < settings.minimum:
        raise ValueError("Raise the maximum length or set it to zero for no limit.")
    reference = float(np.percentile(abs(detail), 95)) / 100
    threshold = max(1., reference * settings.contrast)
    bright = max(1., reference * (settings.highlight or settings.contrast))
    return {"waves": _layer(-detail / threshold, source, settings, False),
            "highlights": _layer(detail / bright, source, settings, True)}


def overlay(source, layers):
    result = source.convert("RGBA")
    for name, layer in layers.items():
        tint = Image.new("RGBA", source.size, COLOURS[name])
        tint.putalpha(layer.image.getchannel("A"))
        result = Image.alpha_composite(result, tint)
    return result


def _curve(path):
    """Midpoint quadratic splines with exact open endpoints for SVG curve editors."""
    first, last = path[0], path[-1]
    parts = [f"M {first[0]:g} {first[1]:g}"]
    for (x, y), (a, b) in zip(path[1:-1], path[2:]):
        parts.append(f"Q {x:g} {y:g} {(x+a)/2:g} {(y+b)/2:g}")
    parts.append(f"L {last[0]:g} {last[1]:g}")
    return " ".join(parts)


def _svg(size, layers, width):
    w, h = size
    svg = ET.Element("svg", xmlns="http://www.w3.org/2000/svg", width=str(w), height=str(h),
                     viewBox=f"0 0 {w} {h}", fill="none")
    for name, layer in layers.items():
        group = ET.SubElement(svg, "g", id=name, stroke=COLOURS[name],
                              attrib={"stroke-linecap": "round", "stroke-width": str(width)})
        for i, path in enumerate(layer.paths, 1):
            ET.SubElement(group, "path", id=f"{name}_{i}", d=_curve(path))
    return ET.tostring(svg, encoding="utf-8", xml_declaration=True)


def _png(image):
    out = io.BytesIO()
    image.save(out, format="PNG")
    return out.getvalue()


def _ora(path, source, layers):
    """OpenRaster stores topmost first. The original is a separate untouched bottom layer."""
    w, h = source.size
    doc = ET.Element("image", w=str(w), h=str(h), version="0.0.3")
    stack = ET.SubElement(doc, "stack")
    merged = source.convert("RGBA")
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("mimetype", "image/openraster")
        for name, image in reversed([("source", source), *((k, v.image) for k, v in layers.items())]):
            member = f"data/{name}.png"
            archive.writestr(member, _png(image))
            ET.SubElement(stack, "layer", name=name, src=member, x="0", y="0", opacity="1.0")
        for layer in layers.values():
            merged = Image.alpha_composite(merged, layer.image)
        archive.writestr("stack.xml", ET.tostring(doc, encoding="utf-8"))
        archive.writestr("mergedimage.png", _png(merged))
        merged.thumbnail((256, 256))
        archive.writestr("Thumbnails/thumbnail.png", _png(merged))


def export(folder: Path, pid: str, source, layers, settings, curves=True, pixels=True):
    if not re.fullmatch(r"[a-zA-Z0-9_]{1,64}", pid) or not layers or not set(layers) <= COLOURS.keys():
        raise ValueError("Select waves or highlights and a valid material.")
    if not (curves or pixels) or not any(layer.paths for layer in layers.values()):
        raise ValueError("Choose an export format and a layer with visible marks.")
    # Inherit the artist folder's permissions so external editors can read the exports.
    target = Path(folder) / f"{pid}_waves_{uuid.uuid4().hex[:8]}"
    target.mkdir()
    try:
        for name, layer in layers.items():
            if pixels:
                layer.image.save(target / f"{name}.png")
            if curves:
                (target / f"{name}.svg").write_bytes(_svg(source.size, {name: layer}, settings.thickness))
        if curves:
            (target / "curves.svg").write_bytes(_svg(source.size, layers, settings.thickness))
        if pixels:
            _ora(target / "layers.ora", source, layers)
        recipe = dict(material=pid, size=source.size, **vars(settings),
                      counts={k: len(v.paths) for k, v in layers.items()})
        (target / "extraction.json").write_text(json.dumps(recipe, indent=2), encoding="utf-8")
    except Exception:
        shutil.rmtree(target)
        raise
    return target
