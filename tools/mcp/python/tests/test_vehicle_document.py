"""Vehicle document: file round trip, edits, checks, publishing and the shared mesh fixture."""

import json
from pathlib import Path

import numpy as np
import pytest

from rust_engine_mcp import vehicle_document as vd

FIXTURE = Path(__file__).parent / "fixtures/vehicle_mesh_v1.json"


def mesh_facts(data, state):
    """What the Rust test ``studio_vehicles_mesh_like_the_studio_preview`` measures too."""
    quads = vd.mesh(data, state)
    points = np.concatenate([q[0] for q in quads]).astype(float)
    colours = np.array([list(q[2])[:3] for q in quads], float)
    show = lambda row: [round(float(v), 4) for v in row]
    return dict(quads=len(quads), low=show(points.min(0)), high=show(points.max(0)), mean=show(points.mean(0)),
                colour=show(colours.mean(0)))


@pytest.fixture
def garage(tmp_path, monkeypatch):
    """The shipped vehicles in a private folder."""
    folder = tmp_path / "grammar"
    folder.mkdir()
    for path in vd.grammar_dir().glob("*.ron"):
        (folder / path.name).write_bytes(path.read_bytes())
    monkeypatch.setattr(vd, "grammar_dir", lambda: folder)
    monkeypatch.setattr(vd, "drafts_root", lambda: tmp_path / "drafts")
    return folder


def test_shipped_vehicles_round_trip_and_have_no_problems(garage):
    for family in vd.families():
        doc = vd.VehicleDocument.open(family)
        assert vd.to_ron(doc.value) == doc.path.read_text(encoding="utf-8"), family
        assert doc.problems() == [] and doc.changes() == [], family


def test_the_preview_mesh_matches_the_shared_fixture():
    for row in json.loads(FIXTURE.read_text(encoding="utf-8"))["vehicles"]:
        data = vd.parse(row["ron"])
        assert vd.to_ron(data) == row["ron"]
        for state in vd.STATES:
            assert mesh_facts(data, state) == row["states"][state], (data["family_id"], state)


def test_resize_moves_parts_and_running_gear_in_one_step(garage):
    doc = vd.VehicleDocument.open("ural_01")
    cab, gap = doc.value["cab"]["center_m"][0], doc.value["wheels"]["axle_spacing_m"]
    length = doc.value["proportions"]["length_m"]
    doc.resize("length_m", length * 1.5)
    assert doc.value["cab"]["center_m"][0] == pytest.approx(cab * 1.5, abs=.001)
    assert doc.value["wheels"]["axle_spacing_m"] == pytest.approx(gap * 1.5, abs=.001)
    assert not [p for p in doc.problems() if p.blocks]
    assert doc.undo() and not doc.dirty and not doc.can_undo


def test_publish_writes_the_game_file_and_clears_the_draft(garage):
    doc = vd.VehicleDocument.open("civ_truck_01")
    doc.set_part("cab", "size_m", 1.9, 1)
    doc.save_draft()
    doc = vd.VehicleDocument.open("civ_truck_01")
    assert doc.from_draft and doc.changes() == ["Cab size: 1.6 × 1.5 × 2.16 → 1.6 × 1.9 × 2.16"]
    doc.publish()
    assert not doc.draft_path.exists() and not doc.dirty and doc.changes() == []
    assert vd.VehicleDocument.open("civ_truck_01").value["cab"]["size_m"][1] == 1.9


def test_publish_refuses_a_file_that_changed_and_a_broken_vehicle(garage):
    doc = vd.VehicleDocument.open("bus_01")
    doc.set_part("cab", "size_m", 2.0, 1)
    before = doc.path.read_text(encoding="utf-8")
    doc.path.write_text(before.replace("faction_tint_mask: 0.35", "faction_tint_mask: 0.4"), encoding="utf-8")
    with pytest.raises(ValueError, match="changed after"):
        doc.publish()
    doc.publish(replace_newer=True)
    doc.remove_part("wheels")
    with pytest.raises(ValueError, match="wheels or tracks"):
        doc.publish()
    assert "wheels: Some" in doc.path.read_text(encoding="utf-8")


def test_a_vehicle_facing_backwards_is_refused(garage):
    doc = vd.VehicleDocument.open("mbt_01")
    doc.set_socket("headlights", 0, -1.0)
    assert any(p.blocks and "backwards" in p.text for p in doc.problems())


def test_parts_can_be_removed_and_added_back(garage):
    doc = vd.VehicleDocument.open("recon_01")
    doc.remove_part("cab")
    assert not [p for p in doc.problems() if p.blocks]
    doc.add_part("cab")
    assert not [p for p in doc.problems() if p.blocks]
    with pytest.raises(ValueError):
        doc.add_part("cab")
    with pytest.raises(ValueError):
        doc.remove_part("chassis")


def test_a_damaged_draft_is_named(garage):
    doc = vd.VehicleDocument.open("aa_01")
    doc.save_draft().write_text("{}", encoding="utf-8")
    with pytest.raises(ValueError, match="aa_01"):
        vd.VehicleDocument.open("aa_01")


def test_lamps_show_at_night_and_follow_their_point(garage):
    doc = vd.VehicleDocument.open("civ_truck_01")
    lights = lambda state: [q for q in vd.mesh(doc.value, state) if q[3] == "lights"]
    assert not lights("empty") and not lights("full")
    assert len(lights("night")) == len(lights("night_full")) == 24
    before = max(q[0][:, 0].max() for q in lights("night"))
    doc.set_socket("headlights", 0, 4.0)
    assert max(q[0][:, 0].max() for q in lights("night")) == pytest.approx(4.0) and before < 4
    assert not [q for q in vd.mesh(vd.VehicleDocument.open("train_wagon_01").value, "night") if q[3] == "lights"]
