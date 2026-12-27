"""Implements in the vehicle format and the four construction machines."""

import numpy as np
import pytest

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_geometry as vg
from rust_engine_mcp.paths import repo_root

MACHINES = ("dozer_01", "excavator_01", "loader_01", "grader_01")
MILITARY = "aa_01 ifv_01 mbt_01 recon_01 spg_01".split()
PLAIN = "bus_01 train_engine_01 train_wagon_01".split()


def load(family):
    return vd.parse((vd.grammar_dir() / f"{family}.ron").read_text(encoding="utf-8"))


def of(quads, name):
    return np.concatenate([q[0] for q in quads if q[3] == vd.IMPLEMENT + name]).astype(float)


def boxes(quads):
    for i in range(0, len(quads), 6):
        six = quads[i:i + 6]
        points = np.concatenate([q[0] for q in six]).astype(float)
        yield six, points


@pytest.mark.parametrize("family", MILITARY)
def test_military_fittings_follow_their_parent_and_leave_the_wreck(family):
    data = load(family)
    assert vd.to_ron(data) == (vd.grammar_dir() / f"{family}.ron").read_text(encoding="utf-8")
    assert not vd.VehicleDocument.open(family).problems()
    rest = vd.mesh(data, "empty")
    turned = vd.pose(data, rest, np.pi / 2)
    wreck = vd.mesh(data, "wreck")
    for row in data["implements"]:
        name = row["name"]
        assert np.array_equal(of(rest, name), of(turned, name)) == (row.get("parent") != "house")
        assert not any(q[3] == vd.IMPLEMENT + name for q in wreck)
    if family == "aa_01":
        assert {r["name"] for r in data["implements"] if r["name"].startswith("missile_")} == {
            f"missile_{i}" for i in range(4)
        }


@pytest.mark.parametrize("family", ["ural_01", "civ_truck_01"])
def test_truck_shapes_follow_the_original_sprite_silhouettes(family):
    data = load(family)
    assert vd.to_ron(data) == (vd.grammar_dir() / f"{family}.ron").read_text(encoding="utf-8")
    fittings = {r["name"] for r in data["implements"]}
    assert {"bonnet", "grille", "cab_glass"} <= fittings
    assert not any(q[3].startswith(vd.IMPLEMENT) for q in vd.mesh(data, "wreck"))
    wheels = data["wheels"]
    if family == "ural_01":
        assert {"canvas", "hoops", "sideboards"} <= fittings
        assert wheels["count"] == 6 and wheels["middle_fraction"] < .35
    else:
        assert {"pickup_box", "bed_ribs", "cargo_load"} <= fittings
        assert wheels["count"] == 4
        assert not any(q[3] == "cargo" for q in vd.mesh(data, "empty"))
        assert sum(q[3] == "cargo" for q in vd.mesh(data, "full")) > 6


@pytest.mark.parametrize("family", PLAIN)
def test_vehicles_without_implements_stay_as_they_were(family):
    data = load(family)
    assert vd.to_ron(data) == (vd.grammar_dir() / f"{family}.ron").read_text(encoding="utf-8")
    assert not [q for state in vd.STATES for q in vd.mesh(data, state) if q[3].startswith(vd.IMPLEMENT)]


@pytest.mark.parametrize("family", MACHINES)
def test_a_machine_validates_round_trips_and_plans(family):
    data = load(family)
    text = (vd.grammar_dir() / f"{family}.ron").read_text(encoding="utf-8")
    assert vd.to_ron(data) == text
    assert vd.VehicleDocument(data, source="").problems() == []
    plan = vg.plan_vehicle(dict(grammar=f"{vg.GRAMMAR_DIR}/{family}.ron", seed=data["seed"]), repo_root())
    assert plan["bounds_m"][0][1] == pytest.approx(0, abs=1e-6)
    names = [p["name"] for p in plan["parts"]]
    assert len(names) == len(set(names)) and any(n.startswith("implement_") for n in names)
    mesh = np.concatenate([q[0] for q in vd.mesh(data, "empty")])
    size = np.ptp([[p["origin"][k] + v[k] for k in range(3)] for p in plan["parts"] for v in p["verts"]], axis=0)
    assert np.allclose(np.ptp(mesh, axis=0), size, atol=.15)
    for state in vd.STATES:
        assert vd.mesh(data, state)


@pytest.mark.parametrize("family", MACHINES)
def test_nothing_is_below_ground_floating_or_flickering(family):
    data = load(family)
    rest = vd.mesh(data, "empty")
    solids = list(boxes(rest))
    assert min(points[:, 1].min() for _six, points in solids) > -.001

    def meets(a, b):
        return bool(np.all(np.minimum(a.max(0), b.max(0)) - np.maximum(a.min(0), b.min(0)) > -.011))

    reached, queue = {0}, [0]
    while queue:
        at = queue.pop()
        for i, (_six, points) in enumerate(solids):
            if i not in reached and meets(solids[at][1], points):
                reached.add(i)
                queue.append(i)
    assert len(reached) == len(solids), sorted({solids[i][0][0][3] for i in set(range(len(solids))) - reached})

    faces = [(q[0].astype(float), np.asarray(q[1], float), list(q[2]), q[3], i)
             for i, (six, _points) in enumerate(solids) for q in six]
    bad = []
    for i, (p, n, colour, part, box) in enumerate(faces):
        for q, m, other, part_b, box_b in faces[i + 1:]:
            if box == box_b or colour == other or n @ m < .9999 or abs(n @ (p[0] - q[0])) > .004:
                continue
            if n[1] < -.99 and abs(p[0][1]) < .001:
                continue  # Undersides on the ground are never seen.
            axes = [np.cross(n, shape[k] - shape[0]) for shape in (p, q) for k in (1, 3)]
            if all(min((p @ a).max(), (q @ a).max()) - max((p @ a).min(), (q @ a).min()) > 1e-3 * np.linalg.norm(a)
                   for a in axes):
                bad.append((part, part_b, n.round(2).tolist(), p.mean(0).round(2).tolist()))
    assert bad == []


def test_a_parent_implement_carries_its_child():
    data = load("excavator_01")
    rest, raised = vd.mesh(data, "empty"), vd.mesh(data, "empty", dict(boom=40.0))
    for name in ("boom", "stick", "bucket"):
        assert of(raised, name)[:, 1].mean() > of(rest, name)[:, 1].mean() + .2, name
    assert np.array_equal(of(raised, "upperworks"), of(rest, "upperworks"))
    stick_only = vd.mesh(data, "empty", dict(stick=-60.0))
    assert np.array_equal(of(stick_only, "boom"), of(rest, "boom"))
    assert not np.allclose(of(stick_only, "bucket"), of(rest, "bucket"))
    assert vd.work_tip(data, dict(boom=40.0))[1] > vd.work_tip(data)[1] + .5


def test_positive_raises_the_forward_end_and_the_upper_body_slews():
    data = load("loader_01")
    assert of(vd.mesh(data, "empty", dict(lift_arms=20.0)), "bucket")[:, 1].min() > 1.5
    digger = load("excavator_01")
    rest = vd.mesh(digger, "empty")
    turned = vd.pose(digger, rest, np.pi / 2)
    assert of(turned, "bucket")[:, 2].min() < -3  # Left is -Z.
    assert np.array_equal(of(turned, "track_pads"), of(rest, "track_pads"))
    assert not [q for q in vd.mesh(digger, "wreck") if q[3].startswith(vd.IMPLEMENT)]


@pytest.mark.parametrize("change, message", [
    (lambda rows: rows["stick"].update(parent="jib"), "unknown parent"),
    (lambda rows: rows["boom"].update(parent="bucket"), "loop"),
    (lambda rows: rows["boom"].update(parent="boom"), "loop"),
    (lambda rows: rows["upperworks"].update(parent="boom"), "come first"),
    (lambda rows: rows["stick"].update(rest_deg=0.0), "outside its range"),
    (lambda rows: rows["stick"].update(name="boom"), "used twice"),
    (lambda rows: rows["boom"].update(parts=[]), "implements"),
])
def test_a_wrong_implement_is_refused(change, message):
    data = load("excavator_01")
    change({row["name"]: row for row in data["implements"]})
    found = [p.text for p in vd.VehicleDocument(data, source="").problems() if p.blocks]
    assert any(message in text for text in found), found


def test_an_angle_outside_the_range_is_refused():
    data = load("dozer_01")
    with pytest.raises(ValueError, match="outside"):
        vd.mesh(data, "empty", dict(blade=80.0))
    with pytest.raises(ValueError, match="No implement"):
        vd.mesh(data, "empty", dict(jib=1.0))
