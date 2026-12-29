"""Chamfer cuts match the engine kernel and the Studio refusals."""
from __future__ import annotations

import pytest

from rust_engine_mcp import vehicle_chamfer as vc
from rust_engine_mcp import vehicle_document as vd


def test_full_face_wedge_and_refusals():
    size = [2.0, 1.0, 1.0]
    cut = [{"edge": "x+y+", "setback_m": [2.0, 1.0]}]
    assert vc.chamfer_problem(cut, size) is None
    assert not vc.chamfer_keeps([1.9, 0.9, 0.5], size, cut)
    assert vc.chamfer_keeps([0.1, 0.1, 0.5], size, cut)
    assert "Unknown" in vc.chamfer_problem([{"edge": "nope", "setback_m": [0.1, 0.1]}], size)
    assert "zero or more" in vc.chamfer_problem([{"edge": "x+y+", "setback_m": [-0.1, 0.1]}], size)
    assert "past" in vc.chamfer_problem([{"edge": "x+y+", "setback_m": [3.0, 0.1]}], size)
    twice = [{"edge": "x+y+", "setback_m": [0.1, 0.1]}, {"edge": "x+y+", "setback_m": [0.2, 0.2]}]
    assert "twice" in vc.chamfer_problem(twice, size)
    five = [{"edge": edge, "setback_m": [0.1, 0.1]} for edge in vc.EDGES[:5]]
    assert "four" in vc.chamfer_problem(five, size)


def test_kept_voxels_match_the_rust_count():
    size = [2.0, 1.0, 1.0]
    cut = [{"edge": "x+y+", "setback_m": [2.0, 1.0]}]
    kept = vc.chamfer_voxels(size, 0.1, cut)
    assert 0 < len(kept) < 20 * 10 * 10
    assert len(kept) == 1000


def test_studio_refuses_a_bad_chassis_chamfer():
    doc = vd.VehicleDocument.open("mbt_01")
    doc.value["schema_version"] = 2
    doc.value["chassis"]["chamfers"] = [{"edge": "nope", "setback_m": [0.2, 0.2]}]
    reasons = " ".join(p.text for p in doc.problems() if p.blocks)
    assert "nope" in reasons and ("Unknown chamfer edge" in reasons or "is not one of" in reasons)
    plain = vd.mesh({**doc.value, "chassis": {**doc.value["chassis"], "chamfers": []}, "schema_version": 1}, "empty")
    drawn = vd.mesh(doc.value, "empty")
    assert len(drawn) == len(plain)


def test_chamfered_implement_boxes_are_counted_and_a_chamfered_hull_is_one_shape():
    data = vd.parse((vd.grammar_dir() / "civ_truck_01.ron").read_text(encoding="utf-8"))
    row = next(r for r in data["implements"] if r["name"] != "cargo_load")
    data["schema_version"] = 2
    part = row["parts"][0]
    part["chamfers"] = [{"edge": "x+y+", "setback_m": [min(part["size_m"]) / 2] * 2}]
    counts = vd.implement_faces(data, "empty")[row["name"]]
    assert counts[0] > 6
    quads = vd.mesh(data, "empty")
    assert sum(q[3] == vd.IMPLEMENT + row["name"] for q in quads) == sum(counts)
    tank = vd.parse((vd.grammar_dir() / "mbt_01.ron").read_text(encoding="utf-8"))
    before = vd.gun_in_hull(vd.mesh(tank, "empty"))
    tank["schema_version"] = 2
    tank["chassis"]["chamfers"] = [{"edge": "x+y+", "setback_m": [0.2, 0.2]}]
    assert vd.gun_in_hull(vd.mesh(tank, "empty")) == before
