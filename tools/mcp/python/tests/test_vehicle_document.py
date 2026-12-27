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
        assert [p for p in doc.problems() if p.blocks] == [] and doc.changes() == [], family


def test_posing_follows_the_game_and_leaves_the_vehicle_alone(garage):
    doc = vd.VehicleDocument.open("mbt_01")
    before = json.dumps(doc.value)
    rest = vd.mesh(doc.value, "empty")
    quarter = vd.pose(doc.value, rest, np.pi / 2, 0)
    raised = vd.pose(doc.value, rest, 0, .3)
    pivot = doc.value["turret"]["pivot_m"]
    tip = lambda quads, axis, pick: pick(q[0][:, axis].max() if pick is max else q[0][:, axis].min()
                                         for q in quads if q[3] == "barrel")
    reach = tip(rest, 0, max) - pivot[0]
    assert tip(quarter, 2, min) == pytest.approx(pivot[2] - reach, abs=1e-3)  # Left is -Z.
    assert tip(raised, 1, max) > tip(rest, 1, max) + .5
    for posed in (quarter, raised):
        for old, new in zip(rest, posed):
            if old[3] == vd.IMPLEMENT + "turret_fittings":
                assert np.array_equal(old[0], new[0]) == (posed is raised)
            elif old[3] not in ("turret", "barrel"):
                assert np.array_equal(old[0], new[0])
    assert all(np.array_equal(o[0], n[0]) for o, n in zip(rest, raised) if o[3] == "turret")
    assert json.dumps(doc.value) == before and not doc.dirty


def test_a_gun_through_the_hull_is_warned_and_raising_it_clears_the_warning(garage):
    doc = vd.VehicleDocument.open("ifv_01")
    warned = lambda: [p for p in doc.problems() if "passes through the hull" in p.text]
    assert not warned()
    doc.set_part("barrel", "center_m", 1.2, 1)
    assert warned() and not warned()[0].blocks
    doc.set_part("barrel", "center_m", 2.4, 1)
    assert not warned()
    assert doc.undo() and warned()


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


def test_a_wheel_seen_from_the_side_is_a_full_disc(garage):
    """No gaps in the face and no lines across it."""
    data = vd.VehicleDocument.open("ural_01").value
    tread = 2 * vd.TYRE_SIDES - 2
    wheel = tread + 3 * (2 * 8 - 2)
    first = [q for q in vd.mesh(data, "empty") if q[3] == "wheels"][wheel:wheel + tread]  # The right front of the first axle.
    centre = np.concatenate([q[0] for q in first]).mean(0)
    quads = [(q[0] - centre, *q[1:]) for q in first if q[1] == (0, 0, 1)]
    assert len(quads) == vd.TYRE_SIDES // 2 - 1
    # Look straight at the face: right is +X, down is -Y.
    faces = [(np.stack([p[:, 0], -p[:, 1], p[:, 2]], 1).astype(float), (100, 100, 100), part) for p, _n, _c, part in quads]
    pixels, _ = vd.render(faces, (200, 200), (100, 100), 160)
    y, x = np.mgrid[:200, :200] + .5
    away = np.hypot(x - 100, y - 100) / (160 * data["wheels"]["diameter_m"])
    assert (pixels[..., 3][away < .47] == 255).all() and not pixels[..., 3][away > .51].any()
    assert (pixels[..., 0][away < .45] == 100).all()


@pytest.mark.parametrize("family", ["aa_01", "recon_01", "ifv_01", "mbt_01", "spg_01"])
def test_equipment_round_trip_and_motion(garage, family):
    from rust_engine_mcp.vehicle_equipment import fit
    doc = vd.VehicleDocument.open(family)
    before = vd.to_ron(doc.value)
    gear = "tracks" if doc.value.get("wheels") else "wheels"
    assert fit(doc, {"Running gear": "Tracks" if gear == "tracks" else "6 wheels",
                     "Sensor": "Radar", "Armor": "Reactive", "Barrel": "Long", "Motor": "Turbine"})
    data = vd.parse(vd.to_ron(doc.value))
    for rule in data["state_rules"].values():
        assert set(rule["parts"]) & {"wheels", "tracks"} == {gear}
    gun = data["barrel"]
    muzzle = next(s for s in data["sockets"] if s["name"] == "muzzle")
    assert muzzle["translation_m"][0] == pytest.approx(gun["center_m"][0] + gun["size_m"][0] / 2, abs=.001)
    if family == "aa_01":
        assert sum(r["name"].startswith("missile_") for r in data["implements"]) == 4
    def points(distance):
        return np.concatenate([q[0] for q in vd.mesh(data, "empty", travel_m=distance) if q[3] == gear])
    rest = points(0.)
    assert not np.allclose(rest, points(.12))
    assert not np.allclose(points(.12), points(-.12))
    assert rest[:, 1].min() == pytest.approx(data["ground_contact_y"], abs=.001)
    assert doc.undo() and vd.to_ron(doc.value) == before
