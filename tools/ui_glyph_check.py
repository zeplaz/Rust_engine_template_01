"""List characters in UI string literals that the HUD font cannot draw.

Bevy UI has no font fallback: a glyph missing from `assets/fonts/FiraMono-Medium.ttf` renders as
an empty box. Run after adding symbols to HUD text:

    python tools/ui_glyph_check.py            # report, exit 1 if any
"""

from __future__ import annotations

import collections
import glob

import sys

from fontTools.ttLib import TTFont

FONT = "assets/fonts/FiraMono-Medium.ttf"
SOURCES = [
    "src/gui/**/*.rs",
    "src/render/pipelines/power_night.rs",
    "src/sim/effects/*.rs",
    "src/economy/activation/grid_overload_ux.rs",
]
BACKSLASH = chr(92)


def literals(line: str) -> list[str]:
    """String literal bodies on one line (escapes skipped; enough for a glyph scan)."""
    out, cur, inside, i = [], [], False, 0
    while i < len(line):
        c = line[i]
        if inside and c == BACKSLASH:
            i += 2
            continue
        if c == '"':
            if inside:
                out.append("".join(cur))
                cur = []
            inside = not inside
        elif inside:
            cur.append(c)
        i += 1
    if inside and cur:
        out.append("".join(cur))  # literal continues on the next line
    return out


def main() -> int:
    cmap = TTFont(FONT).getBestCmap()
    bad: dict[str, set[str]] = collections.defaultdict(set)
    for pattern in SOURCES:
        for path in glob.glob(pattern, recursive=True):
            with open(path, encoding="utf-8") as fh:
                for n, line in enumerate(fh, 1):
                    if line.lstrip().startswith("//"):
                        continue
                    for lit in literals(line):
                        for ch in lit:
                            if ord(ch) > 127 and ord(ch) not in cmap:
                                bad[ch].add(f"{path}:{n}")
    for ch, where in sorted(bad.items(), key=lambda kv: -len(kv[1])):
        print(f"U+{ord(ch):04X} {ch!r} x{len(where)}  {', '.join(sorted(where)[:3])}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
