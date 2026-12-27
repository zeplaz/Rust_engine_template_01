"""Copying a vehicle, and the parts tree's edits."""

import json

import pytest

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_tree as vt
from rust_engine_mcp.vehicle_geometry import implement_errors

ARM = vt.Ref("moving", "boom")
STICK = vt.Ref("moving", "stick")


def box(size, centre):
    return dict(size_m=size, center_m=centre, color_slot="body")


def machine():
    """A small digger: upper body, then boom > stick, and a lamp post on the hull."""
    livery = {name: [.5, .4, .2, 1.0] for name in ("body", "trim", "glass", "cargo", "charred")}
    parts = ["chassis", "tracks", "turret"]
    rules = {state: dict(parts=parts) for state in ("empty", "full", "night", "damaged", "burning", "wreck")}
    points = ("headlights", "taillights", "fire_plume", "smoke_exhaust", "wreck_pivot", "antenna", "hatch", "work_tip")
    return dict(
        schema_version=1, family_id="digger_01", kind="excavator", seed=7,
        proportions=dict(length_m=4.0, width_m=2.0, height_m=2.5),
        chassis=box([3.0, .5, 1.8], [0.0, .85, 0.0]),
        turret=dict(box([2.0, .8, 1.6], [0.0, 1.5, 0.0]), pivot_m=[0.0, 1.1, 0.0]),
        tracks=dict(run_length_m=3.6, road_wheels=5, height_m=.8, track_width_m=.9, color_slot="trim"),
        implements=[
            dict(name="post", pivot_m=[-1.0, 1.0, 0.0], rest_deg=0.0, range_deg=[0.0, 0.0],
                 parts=[box([.2, 1.0, .2], [-1.0, 1.5, .5]), box([.2, 1.0, .2], [-1.0, 1.5, -.5])]),
            dict(name="boom", parent="house", pivot_m=[.5, 1.6, .25], rest_deg=20.0, range_deg=[-10.0, 60.0],
                 parts=[box([2.0, .3, .3], [1.5, 1.6, .25])]),
            dict(name="stick", parent="boom", pivot_m=[2.5, 1.6, .25], rest_deg=-90.0, range_deg=[-150.0, -20.0],
                 parts=[box([1.0, .2, .2], [3.0, 1.6, .25]), box([.3, .3, .3], [3.5, 1.6, 0.0])]),
        ],
        ground_contact_y=0.0, voxel_resolution_m=.1,
        sockets=[dict(name=n, translation_m=[1.0 if n == "headlights" else -1.0, 1.0, 0.0]) for n in points],
        livery=livery, state_rules=rules)


@pytest.fixture
def doc(tmp_path, monkeypatch):
    (tmp_path / "grammar").mkdir()
    (tmp_path / "grammar/digger_01.ron").write_text(vd.to_ron(machine()), encoding="utf-8", newline="\n")
    monkeypatch.setattr(vd, "grammar_dir", lambda: tmp_path / "grammar")
    monkeypatch.setattr(vd, "drafts_root", lambda: tmp_path / "drafts")
    return vd.VehicleDocument.open("digger_01")


def names(doc):
    return [row["name"] for row in doc.value.get("implements", [])]


def one_step(doc, edit, *args):
    """Run an edit; the result passes the shape checks and one undo restores the vehicle."""
    before = json.dumps(doc.value)
    result = edit(doc, *args)
    after = json.dumps(doc.value)
    assert after != before and implement_errors(doc.value) == [] and [p for p in doc.problems() if p.blocks] == []
    assert doc.undo() and json.dumps(doc.value) == before
    assert doc.redo() and json.dumps(doc.value) == after
    return result


def refused(doc, words, edit, *args):
    before, could = json.dumps(doc.value), doc.can_undo
    with pytest.raises(ValueError, match=words):
        edit(doc, *args)
    assert json.dumps(doc.value) == before and doc.can_undo is could


# ---- copy a vehicle ------------------------------------------------------------------------


def test_a_copy_is_a_draft_that_publishes_and_reads_back(doc):
    doc.set_part("chassis", "size_m", 3.2, 0)
    twin = doc.copy("Long digger")
    assert twin.family == "long_digger_01" and twin.new_file and not twin.changed_elsewhere
    assert "long_digger_01" in vd.families() and not twin.path.exists()
    assert twin.changes() == ["New vehicle: long_digger_01"] and not twin.can_undo
    again = vd.VehicleDocument.open("long_digger_01")
    assert again.new_file and again.value == {**doc.value, "family_id": "long_digger_01"}
    again.publish()
    assert not again.new_file and not again.draft_path.exists()
    back = vd.VehicleDocument.open("long_digger_01")
    assert back.value["chassis"]["size_m"][0] == 3.2 and back.value["seed"] == 7 and names(back) == names(doc)


def test_names_are_numbered_or_refused(doc):
    assert vd.proposed_name("digger_01") == "Digger" and vd.copy_id("Digger") == "digger_02"
    assert vd.copy_id("  2 Long--truck! ") == "long_truck_01" and len(vd.copy_id("x" * 60)) == 32
    doc.copy("Long truck")
    assert vd.copy_id("long TRUCK") == "long_truck_02"
    for text, words in (("", "letter"), ("123", "letter"), ("Digger 01", "already"), ("long_truck_01", "already"),
                        ("CON", "device"), ("com1", "device"), ("nul 02", "device")):
        with pytest.raises(ValueError, match=words):
            doc.copy(text)


def test_discarding_a_new_copy_deletes_it_and_a_file_made_meanwhile_is_kept(doc):
    twin = doc.copy("Other")
    assert twin.discard_draft() is None and "other_01" not in vd.families()
    twin = doc.copy("Other")
    twin.path.write_text(vd.to_ron(twin.value), encoding="utf-8")
    assert twin.changed_elsewhere
    with pytest.raises(ValueError, match="changed"):
        twin.publish()


# ---- tree ----------------------------------------------------------------------------------


def test_rows_put_parents_first_and_keys_follow_rename_and_undo(doc):
    keys = vt.TreeKeys()
    rows = vt.rows(doc, keys)
    seen = []
    for row in rows:
        assert row.parent is None or row.parent in seen
        seen.append(row.key)
    assert len(set(seen)) == len(seen)
    shown = [("  " * r.depth) + r.label for r in rows]
    assert shown[:8] == ["Chassis", "Upper body", "  Boom", "    Box 1", "    Stick", "      Box 1",
                         "      Box 2", "Post"]
    assert {r.label: r.mark for r in rows}["Post"] == "does not move"
    assert "Attach points (8)" in shown and "Colours (5)" in shown
    key = {r.ref.name: r.key for r in rows if r.ref.kind == "moving"}
    now = lambda: {r.ref.name: r.key for r in vt.rows(doc, keys) if r.ref.kind == "moving"}
    vt.rename(doc, ARM, "Long arm")
    assert now()["long_arm"] == key["boom"] and now()["stick"] == key["stick"]
    doc.undo()
    assert now() == key
    vt.remove(doc, STICK)
    assert "stick" not in now()
    doc.undo()
    assert now() == key


def test_add_rename_and_nest_are_single_steps(doc):
    assert one_step(doc, vt.add_moving, ARM) == ("moving", "arm", None)
    arm = next(r for r in doc.value["implements"] if r["name"] == "arm")
    assert arm["parent"] == "boom" and arm["range_deg"] == [-45.0, 45.0] and arm["pivot_m"] == [2.5, 1.6, .25]
    assert names(doc) == ["post", "boom", "arm", "stick"]  # A sibling does not take the dust point.
    assert one_step(doc, vt.add_box, vt.Ref("moving", "arm")).index == 1
    one_step(doc, vt.rename, ARM, "Jib")
    assert [r.get("parent") for r in doc.value["implements"]] == [None, "house", "jib", "jib"]
    one_step(doc, vt.nest, vt.Ref("moving", "post"), "arm")
    assert names(doc) == ["jib", "arm", "post", "stick"]
    vt.add_moving(doc, STICK, "teeth")
    assert names(doc)[-1] == "teeth"  # Carried by the last part: the dust point goes with it.


def test_nesting_reorders_and_the_last_part_keeps_the_work_tip(doc):
    vt.add_moving(doc, None, "blade")
    assert names(doc)[-1] == "stick"  # A part elsewhere does not take the dust point.
    one_step(doc, vt.nest, vt.Ref("moving", "post"), "blade")
    assert names(doc).index("blade") < names(doc).index("post") and names(doc)[-1] == "stick"
    assert vt.step_carrier(doc, STICK, -1) == "house"
    vt.nest(doc, vt.Ref("moving", "post"), None)
    assert vt.step_carrier(doc, vt.Ref("moving", "post"), 1) == "blade"
    assert [c for c, _ in vt.carriers(doc, ARM)] == [None, "house", "blade", "post"]


def test_bad_names_and_loops_are_refused(doc):
    for text, words in (("house", "upper body"), ("2nd", "letter"), ("a-b", "letter"), ("stick", "already")):
        refused(doc, words, vt.rename, ARM, text)
    refused(doc, "carried by itself", vt.nest, ARM, "stick")
    refused(doc, "the game names them", vt.rename, vt.Ref("point", "hatch"), "lid")


def test_copy_takes_children_and_stops_at_the_limit(doc):
    assert one_step(doc, vt.copy, ARM).name == "boom_2"
    by = {r["name"]: r for r in doc.value["implements"]}
    assert by["stick_2"]["parent"] == "boom_2" and by["boom_2"]["parent"] == "house"
    assert by["stick_2"]["parts"] == by["stick"]["parts"] and names(doc)[-1] == "stick"
    one_step(doc, vt.copy, vt.Ref("box", "stick", 0))
    vt.copy(doc, ARM)
    for _ in range(2):
        vt.copy(doc, ARM)
    refused(doc, "at most 12", vt.copy, ARM)
    refused(doc, "one chassis", vt.copy, vt.Ref("part", "chassis"))
    assert vt.refusal(doc, "copy", ARM) and not vt.refusal(doc, "remove", ARM)


def test_remove_takes_what_is_carried(doc):
    assert vt.removal_takes(doc, ARM) == ["Stick"] and vt.removal_takes(doc, STICK) == []
    assert vt.removal_takes(doc, vt.Ref("part", "turret")) == ["Boom", "Stick"]
    assert one_step(doc, vt.remove, ARM) == ("part", "turret", None)
    assert names(doc) == ["post"]
    doc.undo()
    one_step(doc, vt.remove, vt.Ref("part", "turret"))
    assert doc.value["turret"] is None and names(doc) == ["post"]
    vt.remove(doc, vt.Ref("moving", "post"))
    assert "implements" not in doc.value
    refused(doc, "keeps its chassis", vt.remove, vt.Ref("part", "chassis"))


def test_the_last_box_stays(doc):
    refused(doc, "keeps one box", vt.remove, vt.Ref("box", "boom", 0))


# ---- mirror --------------------------------------------------------------------------------


def test_a_mirrored_box_and_part_change_only_right(doc):
    one_step(doc, vt.mirror, vt.Ref("box", "stick", 0))
    a, b = doc.value["implements"][-1]["parts"][:2]
    assert b == {**a, "center_m": [3.0, 1.6, -.25]}
    doc.undo()
    assert one_step(doc, vt.mirror, ARM).name == "boom_2"
    by = {r["name"]: r for r in doc.value["implements"]}
    assert by["boom_2"]["pivot_m"] == [.5, 1.6, -.25] and by["stick_2"]["parts"][0]["center_m"] == [3.0, 1.6, -.25]
    assert [by["boom_2"][k] for k in ("rest_deg", "range_deg", "parent")] == [20.0, [-10.0, 60.0], "house"]


def test_a_fixed_part_flips_in_place_and_the_middle_line_is_refused(doc):
    doc.set_part("chassis", "center_m", .2, 2)
    one_step(doc, vt.mirror, vt.Ref("part", "chassis"))
    assert doc.value["chassis"]["center_m"] == [0.0, .85, -.2]
    for ref in (vt.Ref("part", "turret"), vt.Ref("part", "tracks"), vt.Ref("moving", "post"),
                vt.Ref("box", "stick", 1)):
        refused(doc, "middle line", vt.mirror, ref)
