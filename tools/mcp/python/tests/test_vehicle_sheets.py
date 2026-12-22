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
