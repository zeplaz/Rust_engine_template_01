"""PLAN-ARTIST-STUDIO-VEHICLE-REFINE-v1 V1 — spec ⇄ engine catalog ⇄ atlas_meta ⇄ PNG on disk."""

from __future__ import annotations

import hashlib
import json
import re

import jsonschema
from PIL import Image

from rust_engine_mcp.paths import repo_root, schemas_dir
from rust_engine_mcp.validators.atlas_meta import validate_atlas_meta_v2

SPEC_REL = "assets/configs/vehicles/vehicle_family_spec_v1.json"


def _spec() -> dict:
    return json.loads((repo_root() / SPEC_REL).read_text(encoding="utf-8"))


def _catalog_sheets() -> dict[str, dict[tuple[str, str], str]]:
    """Parse vehicle_atlas_catalog.ron → {family: {(load, lighting): path}} (no RON dep)."""
    text = (repo_root() / _spec()["engine_catalog"]).read_text(encoding="utf-8")
    text = "\n".join(ln for ln in text.splitlines() if not ln.strip().startswith("//"))
    out: dict[str, dict[tuple[str, str], str]] = {}
    for block in re.split(r"\(\s*id:\s*", text)[1:]:
        fid = re.match(r'"([a-z0-9_]+)"', block).group(1)
        rows = re.findall(
            r'\(load:\s*"(\w+)",\s*lighting:\s*"(\w+)",\s*path:\s*"([^"]+)"\)', block
        )
        out[fid] = {(load, light): path for load, light, path in rows}
    return out


def test_spec_matches_schema():
    schema = json.loads((schemas_dir() / "vehicle_family_spec_v1.schema.json").read_text(encoding="utf-8"))
    jsonschema.validate(instance=_spec(), schema=schema)


def test_sheets_on_disk_match_pinned_sha_and_grid():
    root = repo_root()
    for fam in _spec()["families"]:
        g = fam["grid"]
        want = (g["columns"] * g["tile_px"], g["rows"] * g["tile_px"])
        for sh in fam["sheets"]:
            p = root / sh["path"]
            assert p.is_file(), f"missing sheet {sh['path']}"
            assert hashlib.sha256(p.read_bytes()).hexdigest() == sh["sha256"], f"sha drift {sh['path']}"
            with Image.open(p) as im:
                assert im.size == want, f"{sh['path']} is {im.size}, grid wants {want}"
                assert im.mode == "RGBA", f"{sh['path']} must be RGBA"


def test_every_used_cell_has_pixels():
    root = repo_root()
    for fam in _spec()["families"]:
        g = fam["grid"]
        used = g["columns"] * g["rows"] - len(g.get("unused_cells", []))
        assert used == g["facings"], f"{fam['family_id']}: used cells {used} != facings"
        for sh in fam["sheets"]:
            with Image.open(root / sh["path"]) as im:
                alpha = im.convert("RGBA").getchannel("A")
            for cell in range(g["columns"] * g["rows"]):
                x, y = (cell % g["columns"]) * g["tile_px"], (cell // g["columns"]) * g["tile_px"]
                has = alpha.crop((x, y, x + g["tile_px"], y + g["tile_px"])).getbbox() is not None
                assert has == (cell not in g.get("unused_cells", [])), f"{sh['path']} cell {cell}"


VEHICLES_TEX = "assets/textures/vehicles/"


def test_ural_and_bus_are_spec_families():
    fams = {f["family_id"]: f for f in _spec()["families"]}
    assert {"civ_truck_01", "ural_01", "bus_01"} <= set(fams)
    assert fams["ural_01"]["kind"] == "truck"
    assert fams["bus_01"]["kind"] == "bus"


def test_civ_night_e16_stays_off_catalog():
    civ = next(f for f in _spec()["families"] if f["family_id"] == "civ_truck_01")
    e16 = [s for s in civ["sheets"] if s["variant"].endswith("_e16")]
    assert {s["variant"] for s in e16} == {"empty_night_e16", "full_night_e16"}
    assert all(not s["engine_catalog"] for s in e16)
    shipped = {p for rows in _catalog_sheets().values() for p in rows.values()}
    for s in e16:
        assert s["path"].removeprefix("assets/") not in shipped, f"{s['path']} leaked into engine catalog"


def test_catalog_only_families_are_declared_stand_ins():
    """Engine families without a spec entry (MP-6 military placeholders) must borrow pinned spec art only.

    Mirrors the engine rule in vehicle_atlas.rs: own art = every sheet path names the family folder.
    """
    spec = _spec()
    spec_ids = {f["family_id"] for f in spec["families"]}
    pinned = {
        s["path"] for f in spec["families"] for s in f["sheets"] if s["engine_catalog"]
    }
    extra = set(_catalog_sheets()) - spec_ids
    for fid in sorted(extra):
        paths = ["assets/" + p for p in _catalog_sheets()[fid].values()]
        assert not any(p.startswith(f"{VEHICLES_TEX}{fid}/") for p in paths), (
            f"{fid} has own art in the engine catalog — add it to the family spec"
        )
        assert set(paths) <= pinned, f"{fid} stand-in uses sheets not pinned in the spec"
        assert any(fid in gap for gap in spec.get("gaps", [])), f"{fid} stand-in not declared in spec gaps"


def test_engine_catalog_agrees_with_spec():
    cat = _catalog_sheets()
    spec = _spec()
    assert {f["family_id"] for f in spec["families"]} <= set(cat)
    for fam in spec["families"]:
        fid = fam["family_id"]
        engine_rows = {(s["load"], s["lighting"]): s["path"] for s in fam["sheets"] if s["engine_catalog"]}
        reuse = {
            (r["load"], r["lighting"]): next(s["path"] for s in fam["sheets"] if s["variant"] == r["reuses_variant"])
            for r in fam["engine_reuse"]
        }
        expected = {**engine_rows, **reuse}
        assert set(expected) == {("empty", "midday"), ("empty", "night"), ("full", "midday"), ("full", "night")}, fid
        for key, path in expected.items():
            # catalog paths are AssetServer-relative (no assets/ prefix)
            assert "assets/" + cat[fid][key] == path, f"{fid} {key}: catalog {cat[fid][key]} vs spec {path}"


def test_reuse_is_declared_not_hidden():
    for fam in _spec()["families"]:
        have = {(s["load"], s["lighting"]) for s in fam["sheets"] if s["engine_catalog"]}
        declared = {(r["load"], r["lighting"]) for r in fam["engine_reuse"]}
        assert have.isdisjoint(declared)
        assert len(have | declared) == 4, f"{fam['family_id']} engine states not fully accounted"


def test_atlas_meta_covers_every_spec_sheet():
    root = repo_root()
    for fam in _spec()["families"]:
        meta_path = root / fam["atlas_meta"]
        rep = validate_atlas_meta_v2(meta_path)
        assert rep.status == "passed", (fam["family_id"], rep.summary)
        meta = json.loads(meta_path.read_text(encoding="utf-8"))
        g = fam["grid"]
        assert (meta["columns"], meta["rows"], meta["tile_px"]) == (g["columns"], g["rows"], g["tile_px"])
        # Meta (gen_vehicle_atlas_meta.py) indexes the engine-catalog sheets; off-catalog sheets
        # (e.g. civ night_e16) stay pinned in the spec only.
        in_meta = [s for s in fam["sheets"] if s["engine_catalog"]]
        got = {(r["variant"], r["facing"]) for r in meta["lookups"]}
        for sh in in_meta:
            for facing in range(g["facings"]):
                assert (sh["variant"], facing) in got, f"{fam['family_id']} {sh['variant']} f{facing}"
        sheet_by_variant = {s["variant"]: s["path"] for s in in_meta}
        assert len(meta["lookups"]) == len(in_meta) * g["facings"]
        for r in meta["lookups"]:
            col, row = r["facing"] % g["columns"], r["facing"] // g["columns"]
            assert r["grid"] == [col, row]
            assert r["png"] == sheet_by_variant[r["variant"]], f"{fam['family_id']} {r['variant']} png"
