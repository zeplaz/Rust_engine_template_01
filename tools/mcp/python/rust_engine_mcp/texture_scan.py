"""Cut a scanned sheet of drawn swatches into repeating tiles.

``read_scan`` opens the sheet as 8-bit sRGB. ``find_swatches`` proposes one square inside each coloured
patch, away from outlines and ragged edges. ``cut_tile`` crops a square and blends its edges so it repeats.
Boxes are ``(left, top, side)`` in sheet pixels, so a person can add, drop or move them before the cut.
"""

from __future__ import annotations

import io
from pathlib import Path

import numpy as np
from PIL import Image, ImageCms

Box = tuple[int, int, int]
TYPES = "*.tif *.tiff *.png *.jpg *.jpeg *.tga *.bmp"
WORK = 1000  # Longest side while searching.
COLOUR = 0.36  # Saturation that separates ink from paper and stains of stray light.
DARK = 60  # Scanner bed and black outlines are below this.
MIN_SIDE = 64  # Sheet pixels.


def read_scan(path: Path) -> Image.Image:
    """The first page in sRGB. 16-bit channels keep their high byte: the game reads 8-bit pictures."""
    try:
        with Image.open(path) as image:
            image.load()
            profile = image.info.get("icc_profile")
            picture = image.convert("RGB")
    except (Image.DecompressionBombError, OSError, SyntaxError) as err:
        raise ValueError(f"{Path(path).name} could not be read: {err}") from err
    if profile and image.mode in ("RGB", "RGBA"):
        try:
            picture = ImageCms.profileToProfile(picture, ImageCms.ImageCmsProfile(io.BytesIO(profile)),
                                                ImageCms.createProfile("sRGB"), outputMode="RGB")
        except ImageCms.PyCMSError:
            pass  # A damaged profile: use the numbers as they are.
    return picture


def _regions(mask: np.ndarray) -> np.ndarray:
    """Label 4-connected regions, 1 upward. Runs per row are joined, so large sheets stay quick."""
    labels, parent = np.zeros(mask.shape, np.int32), [0]

    def top(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for y, row in enumerate(mask):
        edges = np.flatnonzero(np.diff(np.concatenate(([0], row.astype(np.int8), [0]))))
        for a, b in zip(edges[::2], edges[1::2]):
            above = np.unique(labels[y - 1, a:b]) if y else ()
            roots = {top(i) for i in above if i}
            if roots:
                root = min(roots)
                for i in roots:
                    parent[i] = root
            else:
                root = len(parent)
                parent.append(root)
            labels[y, a:b] = root
    return np.array([top(i) for i in range(len(parent))], np.int32)[labels]


def _fill_holes(mask: np.ndarray) -> np.ndarray:
    outside = _regions(~np.pad(mask, 1))
    return (outside != outside[0, 0])[1:-1, 1:-1]


def _largest_square(mask: np.ndarray) -> Box:
    best, before = (0, 0, 0), [0] * (mask.shape[1] + 1)
    for y, row in enumerate(mask.tolist()):
        now = [0] * len(before)
        for x, on in enumerate(row, 1):
            if on:
                now[x] = side = 1 + min(before[x], before[x - 1], now[x - 1])
                if side > best[2]:
                    best = (x - side, y - side + 1, side)
        before = now
    return best


def find_swatches(sheet: Image.Image) -> list[Box]:
    """Squares inside the coloured patches, top to bottom. Stains and thin drawings are left out."""
    scale = max(1.0, max(sheet.size) / WORK)
    small = sheet.resize((round(sheet.width / scale), round(sheet.height / scale)), Image.Resampling.BOX)
    rgb = np.asarray(small, np.float32)
    high, low = rgb.max(2), rgb.min(2)
    ink = (high > DARK) & (high - low > COLOUR * high)
    labels, boxes = _regions(ink), []
    for label, area in zip(*np.unique(labels, return_counts=True)):
        if not label or area * scale * scale < MIN_SIDE ** 2:
            continue
        rows, columns = np.nonzero(labels == label)
        y, x = rows.min(), columns.min()
        # Paper showing between strokes belongs to the texture, so holes count as inside.
        patch = _fill_holes(labels[y:rows.max() + 1, x:columns.max() + 1] == label)
        left, top, side = _largest_square(patch)
        # A swatch is a mostly full patch. A stain, a letter or a ring holds only a small square.
        if side < 0.55 * min(patch.shape) or patch.mean() < 0.6:
            continue
        inset = max(1, side * 0.04)
        box = tuple(int(v * scale) for v in (x + left + inset, y + top + inset, side - 2 * inset))
        if box[2] >= MIN_SIDE:
            boxes.append(box)
    return sorted(boxes, key=lambda b: (b[1], b[0]))


def cut_tile(sheet: Image.Image, box: Box, size: int = 512, blend: float = 0.15) -> Image.Image:
    """A square that repeats. The far edges fade into the picture that continues past them."""
    left, top, side = box
    if side < 16 or left < 0 or top < 0 or left + side > sheet.width or top + side > sheet.height:
        raise ValueError("The swatch must be at least 16 pixels wide and lie inside the sheet.")
    band = max(1, round(size * blend))
    full = size + band
    crop = sheet.resize((full, full), Image.Resampling.LANCZOS, box=(left, top, left + side, top + side))
    pixels = np.asarray(crop, np.float32)
    fade = ((np.arange(band) + 0.5) / band)[:, None, None]
    pixels = np.concatenate((pixels[size:] * (1 - fade) + pixels[:band] * fade, pixels[band:size]))
    pixels = pixels.transpose(1, 0, 2)
    pixels = np.concatenate((pixels[size:] * (1 - fade) + pixels[:band] * fade, pixels[band:size]))
    return Image.fromarray(pixels.transpose(1, 0, 2).round().clip(0, 255).astype(np.uint8))
