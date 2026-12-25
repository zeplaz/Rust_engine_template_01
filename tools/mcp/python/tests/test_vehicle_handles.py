"""STU-VEH-PARTS pieces 8 to 10: picture handles and the pose strip."""

import json
from copy import deepcopy

import numpy as np
import pytest

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp.undo_document import UndoDocument

tk = pytest.importorskip("tkinter")

from art_pipeline_suite import vehicle_handles as vh  # noqa: E402
from art_pipeline_suite import vehicle_pose_strip as vp  # noqa: E402


def box(f, u, r=0.0):
    return dict(size_m=[1.0, 0.3, 0.3], center_m=[f, u, r])


def machine():
    """Boom on a turning upper body, stick on the boom, bucket on the stick."""
    def arm(name, parent, at, rest, low, high):
        return dict(name=name, parent=parent, pivot_m=[at, 2.0, 0.2], rest_deg=rest, range_deg=[low, high],
                    parts=[box(at + 1.0, 2.0, 0.2)])
    return dict(
        kind="excavator", turret=dict(size_m=[2, 1, 2], center_m=[0, 1.5, 0], pivot_m=[0, 1.0, 0]),
        chassis=dict(size_m=[3, 0.5, 2], center_m=[0, 0.5, 0]),
        implements=[arm("boom", "house", 0.5, 20.0, -10.0, 60.0), arm("stick", "boom", 2.5, -100.0, -150.0, -20.0),
                    arm("bucket", "stick", 4.5, -15.0, -120.0, 60.0)],
        sockets=[dict(name="work_tip", translation_m=[6.0, 2.0, 0.2])],
        ground_contact_y=0.0, voxel_resolution_m=0.1, proportions=dict(length_m=7, width_m=3, height_m=3),
        livery=dict(body=[1, 1, 0, 1], trim=[0, 0, 0, 1]),
        state_rules=dict(empty=dict(parts=["chassis", "turret"])))


@pytest.fixture
def root():
    try:
        window = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    errors = []
    window.report_callback_exception = lambda _t, value, _tb: errors.append(value)
    yield window
    window.destroy()
    assert not errors


def handles(root):
    canvas = tk.Canvas(root, width=600, height=400)
    log = []
    made = vh.Handles(canvas, on_preview=lambda c: log.append(("preview", c)),
                      on_commit=lambda c: log.append(("commit", c)),
                      on_cancel=lambda: log.append(("cancel", None)),
                      on_click=lambda x, y: log.append(("click", (x, y))))
    return made, log


def committed(log):
    return [c for kind, c in log if kind == "commit"]


def test_view_matches_the_renderer():
    point = np.array([2.0, 1.0, -0.5])
    for facing in range(8):
        quad = (np.array([point] * 4), (0, 1, 0), (0, 0, 0), "chassis")
        assert np.allclose(vd.project([quad], facing)[0][0][0][:2], vh.view_point(point, facing))


@pytest.mark.parametrize("facing", range(8))
def test_a_drag_along_an_arrow_changes_only_that_value_at_every_angle(root, facing):
    made, log = handles(root)
    data = machine()
    for axis, name in enumerate(vh.AXES):
        log.clear()
        made.show(vh.target(data, "chassis"), facing, 50.0, (300, 200))
        start = vh.to_screen(data["chassis"]["center_m"], facing, 50.0, (300, 200))
        step = vh.view_point(np.eye(3)[axis], facing)
        tip = start + step * vh.ARROW_PX
        assert made.press(*tip), name
        assert made.hit(*tip) == name
        end = tip + step * 50.0 * 0.7
        made.drag(*end)
        made.release()
        want = list(data["chassis"]["center_m"])
        want[axis] = round(want[axis] + 0.7, 3)
        assert committed(log)[0].value == pytest.approx(tuple(want)), (facing, name)


@pytest.mark.parametrize("facing", range(8))
def test_a_posed_drag_stores_the_zero_degree_value(facing):
    data = machine()
    angles, yaw = {"boom": 40.0, "stick": -60.0}, 0.9
    moves = vh.carriers(data, "implement:bucket", angles, yaw, own=False)
    assert len(moves) == 3
    pivot = data["implements"][2]["pivot_m"]
    for axis in range(3):
        moved = list(pivot)
        moved[axis] += 0.6
        screen = vh.view_point(vh.posed(moved, moves), facing) - vh.view_point(vh.posed(pivot, moves), facing)
        if np.linalg.norm(screen) > 0.2:
            assert vh.axis_drag(screen * 40, facing, 40, axis, moves) == pytest.approx(0.6)
    # the carriers agree with the mesh the picture is drawn from
    quads = vp.posed_mesh(data, "empty", {"implement:boom": 40.0, "implement:stick": -60.0, "turret": np.degrees(yaw)})
    drawn = np.concatenate([q[0] for q in quads if q[3] == "implement:bucket"]).mean(0)
    centre = data["implements"][2]["parts"][0]["center_m"]
    own = vh.carriers(data, "implement:bucket", angles, yaw)
    assert vh.posed(centre, own) == pytest.approx(drawn, abs=0.11)
    back = vh.turn_back(vh.turn_forward((1, 2, 3), own), own)
    assert back == pytest.approx((1, 2, 3))


def test_body_drag_carries_children_and_alt_moves_one(root):
    data = machine()
    for alone, moved in ((False, {"stick", "bucket"}), (True, {"stick"})):
        out = deepcopy(data)
        vh.apply(out, vh.Change("implement:stick", None, "body", (0.5, 0.0, 0.0), alone))
        now = {r["name"] for r, old in zip(out["implements"], data["implements"]) if r != old}
        assert now == moved
        assert (out["sockets"] != data["sockets"]) is not alone
    out = deepcopy(data)
    vh.apply(out, vh.Change("implement:stick", None, "move", (3.0, 2.0, 0.2)))
    assert out["implements"][1]["parts"] == data["implements"][1]["parts"]
    made, log = handles(root)
    made.show(vh.target(data, "implement:stick"), 2, 50.0, (100, 200))
    assert made.press(500, 50, body=True)
    made.release()
    assert log == [("click", (500, 50))]


def test_limits_snap_and_cannot_cross_rest():
    swing = (-10.0, 22.5, 60.0)
    assert vh.limit(swing, "low", 40.0) == (22.5, 22.5, 60.0)
    assert vh.limit(swing, "high", -90.0) == (-10.0, 22.5, 22.5)
    assert vh.limit(swing, "rest", 90.0) == (-10.0, 60.0, 60.0)
    assert vh.limit(swing, "low", -33.4) == (-33.0, 22.5, 60.0)
    assert vh.limit(swing, "high", 71.0, 5.0) == (-10.0, 22.5, 70.0)
    assert vh.limit(swing, "high", 999.0) == (-10.0, 22.5, 180.0)


def test_dragging_a_square_is_one_undo_step(root):
    made, log = handles(root)
    doc = UndoDocument(machine())
    target = vh.target(doc.value, "implement:boom")
    made.show(target, 2, 50.0, (300, 200))
    pivot = vh.to_screen(vh.posed(target.at, target.moves), 2, 50.0, (300, 200))

    def at(deg):
        return vh.to_screen(vh.posed(made._spoke(target, deg, vh.ARC_PX), target.moves), 2, 50.0, (300, 200))

    assert made.hit(*at(60)) == "high" and made.press(*at(60))
    for deg in (70, 85, 90):
        made.drag(*at(deg))
    made.release()
    assert [c.value for c in committed(log)] == [(-10.0, 20.0, 90.0)]
    doc.change(lambda d: vh.apply(d, committed(log)[0]))
    assert doc.value["implements"][0]["range_deg"] == [-10.0, 90.0]
    assert doc.undo() and doc.value == machine() and not doc.can_undo
    # past rest it stops at rest
    log.clear()
    made.show(target, 2, 50.0, (300, 200))
    made.press(*at(60))
    made.drag(*(pivot + (0, 60)))
    made.release()
    assert committed(log)[0].value == (-10.0, 20.0, 20.0)
    assert made.hit(*at(0)) != "low"
    made.show(target, 0, 50.0, (300, 200))
    facing_front = vh.carriers(machine(), "implement:boom", own=False)
    assert vh.arc_width(0, facing_front) < vh.FLAT_PX and "Side view" in made.hint


def test_escape_restores(root):
    made, log = handles(root)
    target = vh.target(machine(), "implement:boom")
    made.show(target, 2, 50.0, (300, 200))
    card = made.card()
    tip = vh.to_screen(vh.posed(target.at, target.moves), 2, 50.0, (300, 200)) + (vh.ARROW_PX, 0)
    made.press(*tip)
    made.drag(tip[0] + 80, tip[1])
    assert made.card() != card
    assert made.cancel()
    made.release()
    assert made.card() == card and made.target == target
    assert not committed(log) and log[-1][0] == "cancel" and not made.cancel()


def test_keys_nudge_and_commit_once_on_release(root):
    made, log = handles(root)
    made.show(vh.target(machine(), "implement:boom"), 2, 50.0, (300, 200))
    for _ in range(3):
        assert made.key("Right")
    made.key_release("Right")
    assert [c.value for c in committed(log)] == [pytest.approx((0.8, 2.0, 0.2))]
    log.clear()
    assert made.key("h") and made.picked == "low"
    made.key("Down", shift=True)
    made.key_release("Down")
    assert committed(log)[0].value == (-15.0, 20.0, 60.0)
    assert not made.key("n")


def strip(root, reduced=False, poses=None):
    made = vp.PoseStrip(root, lambda p, moving: poses is not None and poses.append((p, moving)),
                        reduced=lambda: reduced)
    made.pack()
    made.load(machine())
    root.update()
    return made


def test_posing_reads_the_vehicle_only(root):
    data = machine()
    doc = vd.VehicleDocument.__new__(vd.VehicleDocument)
    UndoDocument.__init__(doc, data)
    before = json.dumps(doc.value)
    poses = []
    made = strip(root, poses=poses)
    made.load(doc.value)
    assert [j.key for j in made.joints] == ["turret", "implement:boom", "implement:stick", "implement:bucket"]
    assert not poses  # loading alone turns nothing
    made.set("implement:boom", 500)
    assert made.pose() == {"implement:boom": 60.0}
    made.straight()
    root.update()
    assert made.pose()["implement:stick"] == 0.0, "0 lies outside the stick's range and stays"
    assert vp.posed_mesh(doc.value, "empty", made.pose())
    made.rest()
    assert made.pose() == {} and json.dumps(doc.value) == before and not doc.can_undo


def test_sweep_returns_to_the_pose_before(root):
    poses = []
    made = strip(root, poses=poses)
    made.set("turret", 30)
    now = [0.0]
    made.clock = lambda: now[0]
    made.sweep()
    now[0] = 1.5
    made._tick()
    assert made.sweeping and made.pose() == {"turret": -180.0}
    made.after_cancel(made._job)
    now[0] = 99.0
    made._tick()
    assert not made.sweeping and made.pose() == {"turret": 30.0} and poses[-1] == ({"turret": 30.0}, False)
    made.select("implement:boom")
    made.sweep()
    now[0] += 2.0
    made._tick()
    assert list(made.pose()) == ["implement:boom"]
    made._interrupt(type("E", (), {"widget": root})())
    assert not made.sweeping and made.pose() == {"turret": 30.0}


def test_reduced_motion_steps_through_limits(root):
    made = strip(root, reduced=True)
    assert made.buttons["sweep"].cget("text") == "Next limit"
    made.select("implement:boom")
    made.set("turret", 30)
    seen = []
    for _ in range(4):
        made.sweep()
        seen.append(made.pose().get("implement:boom"))
    assert seen == [None, -10.0, 60.0, 20.0] and made._job is None
    made.sweep()
    assert not made.sweeping and made.pose() == {"turret": 30.0}


def test_reduced_motion_follows_pause_motion_and_the_game_option(tmp_path, monkeypatch, root):
    monkeypatch.setenv("APPDATA", str(tmp_path))
    lab = type("Lab", (), {})()
    lab.animate = tk.BooleanVar(root, True)
    assert not vp.reduced_motion(lab)
    lab.animate.set(False)
    assert vp.reduced_motion(lab)
    (tmp_path / "proc_A_dine01").mkdir()
    (tmp_path / "proc_A_dine01" / "reduced_motion.ron").write_text("(enabled: true)", encoding="utf-8")
    assert vp.reduced_motion()
