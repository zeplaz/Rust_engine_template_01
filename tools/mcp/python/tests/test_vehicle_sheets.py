"""Sheets baked from the game's vehicle files: layout, angles, light and repeatability."""

import sys
from pathlib import Path

import numpy as np
import pytest

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_sheets as vs

sys.path.insert(0, str(Path(__file__).parents[2]))
from art_pipeline_suite.vehicle_families_panel import vehicle_massing_qc  # noqa: E402


def cells(picture):
    return [np.asarray(picture.crop((f % 3 * 512, f // 3 * 512, f % 3 * 512 + 512, f // 3 * 512 + 512)), float)
            for f in range(9)]


@pytest.mark.parametrize("family", vs.MILITARY)
def test_a_baked_sheet_fills_its_grid_and_repeats(family, tmp_path, monkeypatch):
    monkeypatch.setattr(vs, "staging", lambda: tmp_path)
    meta = vs.bake(family)
    assert meta["status"] == "staged" and meta["seed"] == vd.VehicleDocument.open(family).value["seed"]
    row = dict(family_id=family, grid=meta["grid"],
               sheets=[dict(variant=s["variant"], path=f"{family}/{s['file']}") for s in meta["sheets"]])
    checked = vehicle_massing_qc(row, repo=tmp_path)
    assert checked["status"] != "fail", checked["issues"]
    assert vs.bake(family) == meta


def test_angles_follow_the_hand_drawn_sheets_and_lamps_stay_bright():
    """Cell 1 drives up the map, cell 3 right, cell 5 toward the viewer: tail lamps show, then headlamps."""
    night = cells(vs.sheet(vd.VehicleDocument.open("recon_01").value, "night"))
    red = [int(((c[..., 0] > 100) & (c[..., 1] < 60)).sum()) for c in night]
    white = [int((c[..., :3].min(-1) > 100).sum()) for c in night]
    assert red[0] > 100 and white[0] == 0 and white[4] > 100 and red[4] < red[0] / 5
    lit = np.argwhere(night[2][..., :3].min(-1) > 100)[:, 1].mean()
    assert lit > 256 and not night[8].any()


def test_install_pins_accepted_sheets_and_refuses_stale_or_edited_ones(tmp_path, monkeypatch):
    import json
    import shutil
    from rust_engine_mcp.paths import repo_root
    staged = tmp_path / "staged"
    shutil.copytree(repo_root() / "assets/staging/vehicle_sheets/mbt_01", staged / "mbt_01")
    monkeypatch.setattr(vs, "staging", lambda: staged)
    grammar = tmp_path / "assets/configs/vehicles/grammar/mbt_01.ron"
    grammar.parent.mkdir(parents=True)
    shutil.copyfile(repo_root() / "assets/configs/vehicles/grammar/mbt_01.ron", grammar)
    spec = tmp_path / vs.SPEC
    spec.write_text(json.dumps({"families": [{"family_id": "bus_01"}]}), encoding="utf-8")
    entry = vs.install("mbt_01", tmp_path)
    assert vs.install("mbt_01", tmp_path) == entry
    assert json.loads(spec.read_text(encoding="utf-8"))["families"] == [{"family_id": "bus_01"}, entry]
    assert all((tmp_path / row["path"]).is_file() for row in entry["sheets"])

    picture = staged / "mbt_01" / "tile_map_mbt_01_empty_night.png"
    good = picture.read_bytes()
    picture.write_bytes(good + b"x")
    with pytest.raises(ValueError, match="not the sheet that was reviewed"):
        vs.install("mbt_01", tmp_path)
    picture.write_bytes(good)
    grammar.write_bytes(grammar.read_bytes() + b"\n")
    with pytest.raises(ValueError, match="Bake and review"):
        vs.install("mbt_01", tmp_path)


def test_shipped_military_sheets_match_todays_vehicle_files():
    """Fails when a vehicle's shape changes and its 2D sheet was not baked again."""
    import hashlib
    import json
    from rust_engine_mcp.paths import repo_root
    rows = json.loads((repo_root() / vs.SPEC).read_text(encoding="utf-8"))["families"]
    baked = {row["family_id"]: row["bake"] for row in rows if "bake" in row}
    assert set(baked) == set(vs.MILITARY)
    for family, bake in baked.items():
        text = (repo_root() / bake["grammar"]).read_text(encoding="utf-8")
        assert vd.parse(text)["seed"] == bake["seed"]
        staged = json.loads((vs.repo_root() / "assets/staging/vehicle_sheets" / family / "atlas_meta.json").read_text(encoding="utf-8"))
        assert staged["grammar_sha256"] == bake["grammar_sha256"]
        assert hashlib.sha256((repo_root() / bake["grammar"]).read_bytes()).hexdigest() == bake["grammar_sha256"], (
            f"{family}: bake, review and install its sheets again")
