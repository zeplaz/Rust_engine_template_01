#!/usr/bin/env python3
"""CAT-2: every building role declares where it appears in the build menu.

Checks each ``assets/configs/buildings/*.json`` role (not ``_*`` or Studio package limits):
- ``library_visibility`` is ``player`` (default), ``dev`` or ``hidden``;
- a ``player`` row has ``library_subcategory``;
- any ``library_subcategory`` is listed in ``assets/configs/buildings/library_taxonomy.ron``.

The engine test ``player_roles_declare_a_known_subcategory`` checks the same rule in Rust.
Exit 1 on any failure. Stdlib only.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

_REPO = Path(__file__).resolve().parents[2]
_DIR = _REPO / "assets" / "configs" / "buildings"
_VIS = ("player", "dev", "hidden")


def main() -> int:
    taxonomy = (_DIR / "library_taxonomy.ron").read_text(encoding="utf-8")
    known = set(re.findall(r'id:\s*"([a-z0-9_]+\.[a-z0-9_]+)"', taxonomy))
    if not known:
        print("building_library: no subcategories in library_taxonomy.ron")
        return 1
    errors: list[str] = []
    rows = sorted(p for p in _DIR.glob("*.json") if not p.name.startswith("_"))
    role_count = 0
    for path in rows:
        try:
            row = json.loads(path.read_text(encoding="utf-8"))
        except ValueError as e:
            errors.append(f"{path.name}: not JSON ({e})")
            continue
        if row.get("schema") == "studio_package_limits_v1":
            continue
        role_count += 1
        vis = row.get("library_visibility", "player")
        sub = row.get("library_subcategory")
        if vis not in _VIS:
            errors.append(f"{path.stem}: library_visibility {vis!r} not in {_VIS}")
        if vis == "player" and not sub:
            errors.append(f"{path.stem}: player row without library_subcategory")
        if sub and sub not in known:
            errors.append(f"{path.stem}: library_subcategory {sub!r} not in library_taxonomy.ron")
    for e in errors:
        print(e)
    print(f"building_library: {role_count} rows, {len(known)} subcategories, {len(errors)} errors")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
