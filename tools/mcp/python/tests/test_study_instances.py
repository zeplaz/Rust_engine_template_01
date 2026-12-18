"""C3: stable equipment instance ids, separate from coordinate keys; export format unchanged."""
from dataclasses import asdict, replace
import json

from rust_engine_mcp import study_equipment as se
from rust_engine_mcp.design_study import read_project
from rust_engine_mcp.study_instances import finish_of, index_of_id, instances, reconcile, row_of
from rust_engine_mcp.study_plan import catalog_building

REFINERY = "industrial_fuel_refinery"


def draft():
    _, base, _ = catalog_building(REFINERY)
    open_rows = tuple((x, y, 0) for y in range(5, base.depth) for x in range(base.width))
    s = replace(base, edits=open_rows)
    s = se.place(s, 6, 7, "cdu_column")
    return se.place(s, 0, 7, "fired_heater")


def test_ids_survive_move_turn_and_sort():
    s = draft()
    ids = dict((row[2], iid) for iid, row in instances(s))
    cdu = ids["cdu_column"]
    finish = se.finish_choices()[0]
    s = se.set_finish(s, *row_of(s, cdu)[:3], finish)
    # Move the CDU left of the heater: the equipment rows re-sort, the id stays.
    moved = se.move(s, index_of_id(s, cdu), 3, 9)
    assert moved.equipment[0][2] == "fired_heater"
    assert row_of(moved, cdu) == (3, 9, "cdu_column", 0)
    turned = se.revise(moved, index_of_id(moved, cdu), 3, 9, "cdu_column", 1, finish)
    assert row_of(turned, cdu)[3] == 1
    assert finish_of(turned, cdu) == finish
    assert dict(turned.instance_finishes) == {cdu: finish}
    assert turned.finishes == ((3, 9, "cdu_column", finish),)
    assert dict((r[2], i) for i, r in instances(turned))["fired_heater"] == ids["fired_heater"]


def test_remove_drops_identity_and_finish_without_resurrection():
    s = draft()
    heater = dict((r[2], i) for i, r in instances(s))["fired_heater"]
    s = se.set_finish(s, 0, 7, "fired_heater", se.finish_choices()[0])
    gone = se.remove(s, index_of_id(s, heater))
    assert heater not in {r[0] for r in gone.equipment_ids}
    assert gone.instance_finishes == () and gone.finishes == ()
    again = se.place(gone, 0, 7, "fired_heater")
    new = dict((r[2], i) for i, r in instances(again))["fired_heater"]
    assert finish_of(again, new) is None and again.finishes == ()


def test_shift_outside_equipment_module_keeps_id():
    s = draft()
    cdu = dict((r[2], i) for i, r in instances(s))["cdu_column"]
    shifted = replace(s, equipment=tuple(sorted((x, y + 1, p, t) for x, y, p, t in s.equipment)))
    assert dict((r[2], i) for i, r in instances(shifted))["cdu_column"] == cdu


def test_legacy_coordinate_finishes_resolve_on_load_and_migrate_on_first_edit(tmp_path):
    s = draft()
    finish = se.finish_choices()[0]
    legacy = replace(s, equipment_ids=(), instance_finishes=(), finishes=((6, 7, "cdu_column", finish),))
    rules = asdict(legacy)
    rules.pop("equipment_ids")
    rules.pop("instance_finishes")
    path = tmp_path / "project.json"
    path.write_text(json.dumps(dict(schema="artist_study_v1", asset="Building", rules=rules)), encoding="utf-8")
    loaded, _ = read_project(path)
    assert loaded == legacy  # loading never rewrites the draft
    cdu = dict((r[2], i) for i, r in instances(loaded))["cdu_column"]
    assert finish_of(loaded, cdu) == finish
    migrated = reconcile(loaded)
    assert dict(migrated.instance_finishes) == {cdu: finish}
    assert len(migrated.equipment_ids) == 2 and migrated.finishes == legacy.finishes
    moved = se.move(loaded, index_of_id(loaded, cdu), 3, 9)  # first edit persists ids
    assert finish_of(moved, cdu) == finish and moved.finishes == ((3, 9, "cdu_column", finish),)
    rules = asdict(moved)
    path.write_text(json.dumps(dict(schema="artist_study_v1", asset="Building", rules=rules)), encoding="utf-8")
    assert read_project(path)[0] == moved  # ids round-trip through the project file


def test_export_rows_carry_instance_ids():
    # PK-7 first pass: rows gain instance_id; the other columns are unchanged.
    s = draft()
    s = se.set_finish(s, 6, 7, "cdu_column", se.finish_choices()[0])
    rows = se.export_rows(s, {})
    assert {tuple(sorted(r)) for r in rows} == {("instance_id", "material", "piece_id", "turn", "variant", "x", "y")}
    assert [r["material"] for r in rows if r["piece_id"] == "cdu_column"] == [se.finish_choices()[0]]


def test_stale_record_never_resurrects_a_finish():
    s = draft()
    s = se.set_finish(s, 0, 7, "fired_heater", se.finish_choices()[0])
    cleared = replace(s, equipment=(), finishes=())   # e.g. a generator clearing all pieces
    again = se.place(cleared, 2, 9, "fired_heater")
    new = dict((r[2], i) for i, r in instances(again))["fired_heater"]
    assert finish_of(again, new) is None and again.finishes == () and again.instance_finishes == ()


def test_install_report_lists_instance_ids_in_row_order():
    from rust_engine_mcp.studio_promote import equipment_instance_ids
    layout = dict(equipment=[dict(x=6, y=7, piece_id="cdu_column", turn=0, instance_id="eq001"),
                             dict(x=0, y=7, piece_id="fired_heater", turn=0, instance_id="paint_0_7")])
    assert equipment_instance_ids(layout["equipment"], strict=True) == ["eq001", "paint_0_7"]


def test_duplicate_instance_id_refuses_variant_install():
    import pytest
    from rust_engine_mcp.studio_promote import equipment_instance_ids
    rows = [dict(x=6, y=7, piece_id="cdu_column", turn=0, instance_id="eq001"),
            dict(x=0, y=7, piece_id="fired_heater", turn=0, instance_id="eq001")]
    with pytest.raises(ValueError, match="Re-export the design: equipment rows need unique instance IDs."):
        equipment_instance_ids(rows, strict=True)
