"""Study mesh contracts shared between the Studio canvas and Blender."""
import math
import pytest

from rust_engine_mcp.study_geometry import (
    DOOR_STYLES, bays, emission_scale, entrance_sides, openings, resolved_features, study_quads,
    connector_kind, snap_port, connector_refusal, connector_problem,
    assign_tiers, polylines_cross, connector_rows, snap_endpoint,
)

RULES = dict(surface={"seed": 42}, detail_seed=17, density=30, power="Powered",
             facade="Loft", sky="Night", occupancy=60)
HEIGHTS = {(x,y): 2 for x in range(4) for y in range(3)}
COLUMNS = [dict(x=x,y=y,floors=h) for (x,y),h in HEIGHTS.items()]


def test_painted_details_survive_seed_changes():
    features = [(0,0,"Vent"),(2,0,"Lamp"),(2,1,"Clear")]
    recipes = [dict(RULES,features=features,density=100,detail_seed=i) for i in (0,1)]
    a,b = [resolved_features(HEIGHTS,r) for r in recipes]
    assert a != b
    assert a == resolved_features(dict(reversed(list(HEIGHTS.items()))),recipes[0])
    for plan in (a,b):
        assert plan[0,0] == "Vent"
        assert plan[2,0] == "Lamp"
        assert (2,1) not in plan


def test_painted_entrances_face_exposed_ground_and_keep_street_access():
    rules = dict(RULES,features=[(0,1,"Door"),(3,1,"Door"),(2,0,"Door"),(1,1,"Door")])
    entries = entrance_sides(HEIGHTS,rules)
    assert entries == {(0,1):2,(3,1):0,(2,0):3,(0,2):1}
    assert {(x,y,z,side) for x,y,z,side,door,_ in bays(HEIGHTS,rules) if door} == {
        (x,y,0,side) for (x,y),side in entries.items()}
    assert len({repr(openings("Loft",True,s)) for s in DOOR_STYLES}) == 8
    assert len({repr(list(study_quads(COLUMNS,dict(rules,door=s)))) for s in DOOR_STYLES}) == 8


def test_power_only_changes_emission():
    rules = dict(RULES,features=[(2,0,"Lamp")])
    reference = list(study_quads(COLUMNS,rules))
    assert {index for index,_ in reference} == set(range(6))
    for sky,power,expected in (("Night","Powered",1),("Dusk","Brownout",.35),
                               ("Night","Off",0),("Day","Powered",0)):
        settings = dict(rules,sky=sky,power=power)
        assert emission_scale(settings) == expected
        assert any(row[-1] for row in bays(HEIGHTS,settings)) == bool(expected)
        assert list(study_quads(COLUMNS,settings)) == reference


@pytest.mark.parametrize("kind",["Vent","Smokestack","Tank","Transformer","AC","Lamp"])
def test_prop_adds_geometry(kind):
    base = dict(RULES,density=0)
    props = list(study_quads(COLUMNS,dict(base,features=[(0,0,kind)])))
    assert len(props) > len(list(study_quads(COLUMNS,base)))
    assert all(len(set(points)) == 4 for _,points in props)


def test_max_grid_support_and_bounds():
    grid = [dict(x=x,y=y,floors=1) for x in range(24) for y in range(24)]
    assert len(list(study_quads(grid,RULES))) > 576
    with pytest.raises(ValueError):
        list(study_quads([dict(x=24,y=0,floors=1)],RULES))


# ---------------------------------------------------------------------------
# PK-3 connector runs (pipe run, pipe rack, conveyor, rail spur, cable).
# ---------------------------------------------------------------------------

def _parse_connectors(rows, width, depth):
    """Faithful mirror of studio_package.rs ``parse_connectors``: keep valid rows only."""
    valid = {"PipeRun", "PipeRack", "Conveyor", "RailSpur", "Cable"}

    def num(v):
        return isinstance(v, (int, float)) and not isinstance(v, bool)

    kept = []
    for row in rows:
        kind = row.get("kind")
        tier = row.get("tier", 0)
        points = row.get("points")
        if kind not in valid or not num(tier) or not isinstance(tier, int) or not 0 <= tier < 8:
            continue
        if not isinstance(points, list) or not 2 <= len(points) <= 64:
            continue
        if all(isinstance(p, list) and len(p) == 2 and num(p[0]) and num(p[1])
               and math.isfinite(float(p[0])) and math.isfinite(float(p[1]))
               and 0.0 <= float(p[0]) <= float(width) and 0.0 <= float(p[1]) <= float(depth)
               for p in points):
            kept.append(row)
    return kept


def test_connector_kind_and_snap_to_matching_ports():
    assert connector_kind("PipeRun") == "PipeRun"
    assert connector_kind("pipe_run") == "PipeRun"
    assert connector_kind("PIPE RACK") == "PipeRack"
    assert connector_kind("rail spur") == "RailSpur"
    assert connector_kind("Rocket") is None and connector_kind(None) is None

    ports = [("Pipe", 1.0, 2.0), ("Rail", 5.0, 5.0), ("Pipe", 6.5, 2.0)]
    assert snap_port("PipeRun", (1.2, 2.1), ports) == [1.0, 2.0]
    assert snap_port("pipe run", (6.4, 2.0), ports) == [6.5, 2.0]
    # A cable run never snaps to a pipe port.
    assert snap_port("Cable", (1.0, 2.0), ports) is None
    # Too far from any matching port.
    assert snap_port("PipeRun", (9.0, 9.0), ports) is None


def test_connector_refusal_over_door_approach_and_truck_lane():
    door = {(3, 1)}
    lane = {(1, 2)}
    assert connector_refusal([(0.5, 1.5), (5.5, 1.5)], door_approaches=door) == \
        "This run crosses the approach in front of a door at bay 4,2."
    assert connector_refusal([(1.5, 0.0), (1.5, 4.0)], truck_lanes=lane) == \
        "This run crosses the truck lane at bay 2,3."
    assert connector_refusal([(0.5, 3.5), (5.5, 3.5)], door_approaches=door, truck_lanes=lane) is None


def test_connector_problem_reports_snap_and_refusal_reasons():
    ports = [("Pipe", 1.0, 2.0), ("Pipe", 6.0, 2.0)]
    # An end that cannot snap to a matching port is refused.
    assert "snap to a matching" in connector_problem("PipeRun", [[0.0, 0.0], [6.0, 2.0]],
                                                     ports=ports, width=8, depth=6)
    # Valid ends crossing a door approach are refused with the reason.
    assert "door" in connector_problem("PipeRun", [[1.0, 2.0], [6.0, 2.0]], ports=ports,
                                       door_approaches={(3, 2)}, width=8, depth=6)
    # Valid ends crossing a truck lane are refused with the reason.
    assert "truck lane" in connector_problem("PipeRun", [[1.0, 2.0], [6.0, 2.0]], ports=ports,
                                             truck_lanes={(3, 2)}, width=8, depth=6)
    # A clean run between two matching ports passes.
    assert connector_problem("PipeRun", [[1.0, 2.0], [6.0, 2.0]], ports=ports,
                             width=8, depth=6) is None


def test_crossing_runs_rise_a_tier_and_clamp():
    rows = [
        dict(kind="PipeRun", tier=0, points=[[0.5, 1.5], [5.5, 1.5]]),
        dict(kind="Cable", tier=0, points=[[2.5, 0.0], [2.5, 3.0]]),
    ]
    out = assign_tiers(rows)
    assert out[0]["tier"] == 0  # the earlier run keeps grade
    assert out[1]["tier"] == 1  # the crossing run rises one tier

    # Joined end-to-end (a shared endpoint) is not a crossing.
    joined = [
        dict(kind="PipeRun", tier=2, points=[[0.0, 0.0], [4.0, 0.0]]),
        dict(kind="PipeRun", tier=0, points=[[4.0, 0.0], [4.0, 4.0]]),
    ]
    assert not polylines_cross(joined[0]["points"], joined[1]["points"])
    assert assign_tiers(joined)[1]["tier"] == 0

    # Rising above a tier-7 run clamps at 7 instead of overflowing.
    capped = [
        dict(kind="PipeRun", tier=7, points=[[0.0, 1.0], [4.0, 1.0]]),
        dict(kind="Cable", tier=0, points=[[2.0, 0.0], [2.0, 2.0]]),
    ]
    assert assign_tiers(capped)[1]["tier"] == 7


def test_connector_export_round_trips_through_engine_parse():
    # The engine's own fixture (studio_package.rs connectors_parse_keep_valid_rows_...).
    fixture = [
        {"kind": "PipeRack", "tier": 1, "points": [[0.0, 0.0], [5.0, 0.0]]},
        {"kind": "no_such_kind", "tier": 0, "points": [[0.0, 0.0], [1.0, 0.0]]},
        {"kind": "PipeRun", "tier": 9, "points": [[0.0, 0.0], [1.0, 0.0]]},
        {"kind": "Cable", "tier": 0, "points": [[0.0, 0.0]]},
        {"kind": "Conveyor", "tier": 0, "points": [[0.0, 0.0], [9.0, 0.0]]},
        {"kind": "RailSpur", "tier": 0, "points": [[0.0, 0.0], [0.0, 3.0]]},
    ]
    kept = _parse_connectors(fixture, 6, 4)
    assert [r["kind"] for r in kept] == ["PipeRack", "RailSpur"]

    # A Studio-authored set with one crossing: export, then round-trip.
    authored = assign_tiers([
        dict(kind="PipeRun", tier=0, points=[[1.0, 2.0], [6.0, 2.0]]),
        dict(kind="Conveyor", tier=0, points=[[3.0, 1.0], [3.0, 5.0]]),
        dict(kind="RailSpur", tier=0, points=[[1.0, 5.5], [6.5, 5.5]]),
    ])
    rows = connector_rows(authored, width=8, depth=6)
    assert [r["kind"] for r in rows] == ["PipeRun", "Conveyor", "RailSpur"]
    assert rows[1]["tier"] == 1  # the crossing run rose a tier
    # Every exported row survives the engine's parse (nothing skipped).
    assert _parse_connectors(rows, 8, 6) == rows
    # Shape matches ConnectorRow {kind, tier, points} exactly.
    for r in rows:
        assert set(r) == {"kind", "tier", "points"}
        assert isinstance(r["tier"], int) and 0 <= r["tier"] < 8
        for p in r["points"]:
            assert isinstance(p[0], float) and isinstance(p[1], float)

    # Rows the engine would skip never leave the export.
    mixed = [
        dict(kind="PipeRun", tier=0, points=[[0.0, 0.0], [1.0, 1.0]]),
        dict(kind="Bogus", tier=0, points=[[0.0, 0.0], [1.0, 1.0]]),
        dict(kind="Cable", tier=9, points=[[0.0, 0.0], [1.0, 1.0]]),
        dict(kind="PipeRack", tier=0, points=[[0.0, 0.0]]),
        dict(kind="Conveyor", tier=0, points=[[0.0, 0.0], [99.0, 1.0]]),
    ]
    assert [r["kind"] for r in connector_rows(mixed, width=8, depth=6)] == ["PipeRun"]


def test_pinned_connector_round_trip_and_atomic_refusal(tmp_path, monkeypatch):
    from dataclasses import replace
    import json

    from rust_engine_mcp.design_study import Study, load_study, write_study
    from rust_engine_mcp import study_equipment as se
    from rust_engine_mcp.study_export_extent import canonical_layout, extent_from_layout, extent_from_study
    from rust_engine_mcp.study_plan import export_plan, place_connector, validate_layout_connector_pins

    pid = "reactor_stirred"
    _, kits = se.library()
    piece = kits[pid]
    feed, out = piece["ports"]
    typed = {**piece, "ports": [dict(feed, direction="input"), dict(out, direction="output")]}
    monkeypatch.setattr(se, "library", lambda: ({}, {pid: typed}))
    study = Study(shape="Custom", width=8, depth=6, edits=((1, 1, 1),), doors=())
    study = se.place(study, 2, 2, pid, 1)
    study = se.place(study, 5, 2, pid)
    endpoints = se.connector_endpoints(study.equipment_ids, {pid: typed})
    start = snap_endpoint("PipeRun", (3.0, 2.5), endpoints)
    end = snap_endpoint("PipeRun", (5.0, 2.5), endpoints)
    assert start[2] == (3.0, 2.5) and end[2] == (5.0, 2.5)
    points, pins = (start[2], end[2]), (start[0], end[0])
    legacy = place_connector(study, "Cable", ((4, 1), (4, 3)))
    pinned = place_connector(legacy, "PipeRun", points, pins)
    expected = {"kind": "PipeRun", "tier": 1, "points": [list(p) for p in points],
                "pins": [dict(instance_id=iid, piece_id=piece_id, port_id=port_id)
                         for iid, piece_id, port_id in pins]}
    write_study(pinned, 256, tmp_path, "Building")
    reopened = load_study(tmp_path / "recipe.json")
    assert reopened.connectors == pinned.connectors
    package = tmp_path / "building_bays.json"
    layout = json.loads(package.read_text())
    assert "pins" not in layout["connectors"][0]
    assert layout["connectors"][1] == expected
    assert extent_from_layout(layout, {pid: typed}) == extent_from_study(pinned)
    extent = extent_from_layout(layout, {pid: typed})
    canonical, _ = canonical_layout(layout, extent)
    assert extent.origin != (0, 0)
    assert canonical["connectors"][1]["pins"] == expected["pins"]
    ox, oy = extent.origin
    assert canonical["connectors"][1]["points"] == [[x-ox, y-oy] for x, y in points]
    validate_layout_connector_pins(canonical)
    export_plan(reopened, tmp_path)
    assert json.loads(package.read_text())["connectors"][1] == expected

    with pytest.raises(ValueError, match="directions are incompatible"):
        place_connector(legacy, "PipeRun", points[::-1], pins[::-1])
    refused = tmp_path / "refused"
    refused.mkdir()
    moved = se.move(pinned, 1, 6, 2)
    with pytest.raises(ValueError, match="no longer snapped"):
        write_study(moved, 256, refused, "Building")
    stale = se.remove(pinned, 1)
    stale = se.place(stale, 5, 2, pid)
    with pytest.raises(ValueError, match="stale or ambiguous"):
        export_plan(stale, refused)
    with pytest.raises(ValueError, match="stale or ambiguous"):
        export_plan(replace(pinned, equipment_ids=()), refused)
    with pytest.raises(ValueError, match="Multiple matching"):
        snap_endpoint("PipeRun", points[0], [*endpoints, start])
    typed["ports"].append(typed["ports"][1])
    with pytest.raises(ValueError, match="stale or ambiguous"):
        export_plan(pinned, refused)
    assert not list(refused.iterdir())

