"""Studio preview: operating states mirror the sim, damage shows on facades, authored lights."""
from dataclasses import replace
import re

import numpy as np
import pytest

from art_pipeline_suite import study_damage as dmg
from rust_engine_mcp import design_study as lab
from rust_engine_mcp import study_preview as pv
from rust_engine_mcp.paths import repo_root
from rust_engine_mcp.study_plan import export_lights, paint_bay, tag_note, tag_review, power_review, power_note
from rust_engine_mcp.surface_rules import generate_maps


def _rust(path):
    return (repo_root()/path).read_text(encoding="utf-8")


def test_draft_camera_preserves_model_and_reprojects_yard_and_lamps():
    from dataclasses import asdict
    s = lab.Study(shape="Custom", width=7, depth=5, edits=((0, 0, 2),),
                  courtyard="Paved", lights=(pv.default_light(0, 0, "Floodlight"),))
    before = asdict(s)
    maps = generate_maps(s.surface, 256)
    frames = []
    for turns in range(5):
        state = pv.PreviewState(view_turns=turns)
        frame, anchors = lab.building_scene(s, maps, state, inspect_yard=True)
        frames.append(frame.tobytes())
        lamp = next(a for a in anchors if a["kind"] == "flood")
        probe = frame.info["yard_probe"]
        u = probe.unit
        for axis, vector in (("ex", (1,0)), ("ey", (0,1))):
            x, y = lab.view_xy(*vector, turns)
            assert lamp[axis] == pytest.approx(((x-y)*u, (x+y)*u/2))
        x, y = lab.view_xy(5.5, 3.5, turns)
        assert probe.at(probe.ox+(x-y)*u, probe.oy+(x+y)*u/2) == ((5,3), "Paved", 34*16)
        assert probe.at(-2, 0) is None
        assert asdict(s) == before
    assert len(set(frames)) == 4
    assert frames[0] == frames[4]


def test_yard_components_exclude_holes_and_diagonal_contacts():
    yard = {(x, y): "Paved" for x in range(3) for y in range(3) if (x, y) != (1, 1)}
    yard[3,3] = "Paved"
    yard[1,1] = "Grass"
    areas = lab.yard_regions(yard)
    assert areas[0,0] == 8 * 16
    assert areas[1,1] == areas[3,3] == 16


def test_operating_states_reuse_engine_states_and_constants():
    lights = _rust("src/render/pixel_world/power_lights.rs")
    assert re.search(rf"WARNING_BLINK_PERIOD_S: f32 = {pv.WARNING_BLINK_PERIOD_S}", lights)
    assert re.search(rf"Self::Short => {pv.SHORT_WINDOW_OUTPUT}", lights)
    operating = _rust("src/presentation/site_operating.rs")
    assert f"MFG_WORK_THRESHOLD: f32 = {pv.WORK_THROUGHPUT}" in operating
    asm = _rust("src/presentation/visual_asm.rs")
    inputs = _rust("src/economy/facility_inputs.rs")
    flow = _rust("src/economy/resource_flow.rs")
    assert "pub output_full: bool" in flow
    for state in pv.OPERATING_STATES:
        assert re.search(rf"\b{state.light},", lights), state.light
        assert re.search(rf"\b{state.phase},", asm), state.phase
        for name in re.findall(r"PowerState::(\w+)", state.sim):
            assert re.search(rf"\b{name},", inputs), name
    names = set(pv.OPERATING_NAMES)
    assert {"Unpowered", "Powered · idle", "Powered · running", "Powered · paused"} <= names
    # Unpowered and brownout blink the game's warning lamp; running alone makes smoke at full load.
    assert pv.OPERATING["Unpowered"].warning and pv.OPERATING["Brownout"].warning
    assert pv.OPERATING["Powered · running"].load == 1.0
    assert pv.OPERATING["Powered · paused"].load == 0.0 == pv.OPERATING["Powered · idle"].load


def test_broken_block_constants_match_engine():
    layers = _rust("src/render/pixel_world/layers.rs")
    body = layers.split("fn broken_block_top(", 1)[1].split("\n}\n", 1)[0]
    for const in ("73_856_093", "19_349_663", "83_492_791", "2_654_435_761"):
        assert const in body
    assert "1.0 - 0.6 * r" in body
    assert re.search(rf"BROKEN_COLUMN_GONE_FRAC: f32 = {pv.GONE_FRAC}", layers)
    assert all(0.4 <= pv.broken_block_top(x, y, k) <= 1.0 for x in range(4) for y in range(4) for k in range(4))


def test_light_behaviours():
    running = pv.OPERATING["Powered · running"]
    off = pv.OPERATING["Unpowered"]
    idle = pv.OPERATING["Powered · idle"]
    steady = pv.default_light(0, 0, "Roof lamp")
    assert pv.light_level(steady, running, 0.0) == 1.0
    assert pv.light_level(steady, off, 0.0) == 0.0
    flood = pv.default_light(0, 0, "Floodlight")
    assert pv.light_level(flood, running, 0) > 0 and pv.light_level(flood, idle, 0) == 0
    beacon = pv.default_light(0, 0, "Beacon")
    assert beacon[5] == round(100/1.2)
    assert pv.light_level(beacon, running, 0.0) == 0.0, "warning beacons stay dark while powered"
    blink = [pv.light_level(beacon, off, t/20) for t in range(48)]
    assert set(blink) == {0.0, 1.0}
    pulse = replace_light(steady, behaviour="Pulse", chz=200)
    levels = [pv.light_level(pulse, running, t/50) for t in range(50)]
    assert min(levels) < 0.05 and max(levels) > 0.95
    jitter = replace_light(pulse, irregular=80)
    a = [pv.light_level(jitter, running, t/50, 0) for t in range(200)]
    b = [pv.light_level(jitter, running, t/50, 1) for t in range(200)]
    assert a != b and a == [pv.light_level(jitter, running, t/50, 0) for t in range(200)], "seeded"
    flicker = replace_light(steady, irregular=100)
    assert min(pv.light_level(flicker, running, t/12) for t in range(400)) < 1.0
    assert pv.light_level(steady, pv.OPERATING["Brownout"], 0) == pytest.approx(0.35)


def replace_light(row, *, behaviour=None, chz=None, irregular=None):
    x, y, kind, colour, b, c, i, when = row[:8]
    return (x, y, kind, colour, behaviour or b, chz or c, i if irregular is None else irregular, when) + row[8:]


def test_lights_validate_and_paint():
    s = lab.Study(shape="Block", width=4, depth=4)
    s = paint_bay(s, 1, 1, "Beacon")
    s = paint_bay(s, 1, 1, "Roof lamp")
    s = paint_bay(s, 1, 1, "Roof lamp")  # repaint keeps one per type and bay
    assert [r[2] for r in s.lights] == ["Beacon", "Roof lamp"]
    s = paint_bay(s, 1, 1, "Beacon", remove=True)
    assert [r[2] for r in s.lights] == ["Roof lamp"]
    with pytest.raises(ValueError):
        lab.Study(lights=((0, 0, "Roof lamp", "red", "Steady", 100, 0, "Powered"),))
    with pytest.raises(ValueError):
        lab.Study(lights=((0, 0, "Roof lamp", "#ffffff", "Steady", 9999, 0, "Powered"),))
    with pytest.raises(ValueError):
        lab.Study(lights=(pv.default_light(0, 0, "Sign"),)*2)
    # Removing the bay removes its lights.
    s = paint_bay(paint_bay(paint_bay(s, 1, 1, "Height", True), 1, 1, "Height", True), 1, 1, "Height", True)
    s = paint_bay(s, 1, 1, "Height", True)
    assert s.lights == ()


def test_legacy_lamp_feature_becomes_a_roof_lamp_light(tmp_path):
    import json
    from dataclasses import asdict
    old = lab.Study(features=((2, 1, "Lamp"), (3, 1, "Vent")))
    rules = asdict(old)
    rules.pop("lights")
    path = tmp_path/"project.json"
    path.write_text(json.dumps(dict(schema="artist_study_v1", asset="Building", rules=rules)), encoding="utf-8")
    study, _ = lab.read_project(path)
    assert study.features == ((3, 1, "Vent"),)
    assert study.lights == (pv.default_light(2, 1, "Roof lamp"),)


def test_damage_changes_facades_and_drops_equipment():
    s = lab.Study(shape="Block", width=12, depth=8, floors=5, features=((9, 6, "Smokestack"),),
                  lights=(pv.default_light(9, 5, "Roof lamp"),))
    maps = generate_maps(s.surface, 256)
    heights = s.heights()
    intact = np.asarray(lab.building_image(s, maps))
    _, anchors = lab.building_scene(s, maps)
    assert {"smoke", "light", "warning"} <= {a["kind"] for a in anchors}
    for stage in ("Scarred", "Compromised", "Collapsed"):
        offset = dmg.breaking_offset(heights, stage)
        fracs = dmg.tile_fractions(heights, stage, offset)
        assert any(f < 0.999 for f in fracs.values()), stage
        view = pv.PreviewState(damage=stage, tile_fracs=tuple(fracs.items()), tile_offset=offset)
        eff, broken = lab.standing_heights(heights, view)
        assert broken and all(eff[p] < heights[p] for p in broken)
        hurt = np.asarray(lab.building_image(s, maps, view))
        assert np.abs(hurt.astype(int) - intact).mean() > 1.0, stage
        # Equipment and lights on broken bays are lost with the bay.
        _, anchors = lab.building_scene(s, maps, view)
        if (9, 6) in broken:
            assert "smoke" not in {a["kind"] for a in anchors}
    collapsed = pv.PreviewState(damage="Collapsed",
                                tile_fracs=tuple(dmg.tile_fractions(heights, "Collapsed").items()))
    _, anchors = lab.building_scene(s, maps, collapsed)
    assert not anchors, "a collapsed building keeps no lamps, stacks or warning lamp"


def test_operating_state_changes_the_frame():
    s = lab.Study(shape="Block", width=6, depth=6, sky="Night", features=((2, 2, "Smokestack"),),
                  lights=(pv.default_light(4, 4, "Roof lamp"),))
    maps = generate_maps(s.surface, 256)
    frames = {name: np.asarray(lab.building_image(s, maps, pv.PreviewState(operating=name), t=0.1))
              for name in pv.OPERATING_NAMES}
    # The game draws paused exactly like idle (both VisualActionPhase::Idle); only the info card differs.
    assert frames["Powered · paused"].tobytes() == frames["Powered · idle"].tobytes()
    assert len({f.tobytes() for f in frames.values()}) == len(frames) - 1
    base, anchors = lab.building_scene(s, maps)
    moving = [lab.building_frame(base, anchors, s, pv.PreviewState(), t).tobytes() for t in (0.0, 0.4, 0.8)]
    assert len(set(moving)) == 3, "smoke moves over time"


def test_export_carries_lights_and_tag_areas(tmp_path):
    s = lab.Study(shape="Block", width=8, depth=4, floors=2,
                  zones=((0, 0, "Workshop"), (1, 0, "Workshop"), (2, 0, "Reinforced")),
                  lights=(pv.default_light(3, 1, "Beacon"),))
    lights = export_lights(s)
    assert lights[0]["pulse_hz"] == pytest.approx(0.83) and lights[0]["active_when"] == "Warning"
    tags = tag_review(s)
    assert tags["Workshop"]["floor_area_m2"] == 2*2*16 and tags["Workshop"]["read_by_game"] is False
    assert "Role & Game Link" in tag_note(s)
    assert "promotion" in tag_note(s)
    path = tmp_path/"pkg"
    path.mkdir()
    lab.write_study(s, 256, path, "Building")
    import json
    layout = json.loads((path/"building_bays.json").read_text(encoding="utf-8"))
    assert layout["lights"][0]["kind"] == "Beacon" and "Workshop" in layout["usage_tags"]


def test_game_link_reads_every_engine_row():
    """Every row the engine registers can be linked, including dotted .example stems."""
    from rust_engine_mcp.study_plan import catalog_rows
    for row in catalog_rows():
        note = power_note(power_review(lab.Study(catalog_id=row)))
        assert note and "not found" not in note, row
    plant = power_note(power_review(lab.Study(catalog_id="utilities_coal_plant")))
    assert "Generates 650 MW" in plant
    assert "Not linked" in power_note(power_review(lab.Study()))
    with pytest.raises(ValueError):
        lab.Study(catalog_id="../secrets")


def test_strike_breaks_columns_near_the_impact_not_at_random():
    """blast.rs carve: loss falls with distance from the impact; the far corner stands."""
    from art_pipeline_suite.study_damage import strike_fractions, ragged_unit, integrity_stage
    heights = lab.Study(shape="Block", width=24, depth=8, floors=4).heights()   # 6 x 2 tiles
    fr, read = strike_fractions(heights, [(4, 4, "small")])
    assert fr[(0, 0)] < fr[(1, 0)] < 1.0, fr
    assert fr[(5, 1)] == 1.0 and fr[(5, 0)] == 1.0
    fr2, _ = strike_fractions(heights, [(92, 28, "small")])     # other end of the building
    assert fr2[(5, 1)] < 1.0 and fr2[(0, 0)] == 1.0
    # Same impact, same carve: seeded, not random.
    assert strike_fractions(heights, [(4, 4, "small")])[0] == fr
    assert 0.0 <= ragged_unit(-3, 7, 12.5, -40.0) <= 1.0
    # A large warhead on the middle levels the whole site, as the game's collapse gate does.
    _, big = strike_fractions(heights, [(48, 16, "large")])
    assert big["collapse"] and big["stage"] == "Collapsed"
    assert read["stage"] in ("Scarred", "Compromised") and not read["collapse"]
    assert integrity_stage(1.0) == "Intact" and integrity_stage(0.9) == "Scarred"


def test_strike_preview_draws_crater_and_rubble_where_hit():
    s = lab.Study(shape="Block", width=16, depth=8, floors=4)
    maps = lab.generate_maps(s.surface, 256)
    from art_pipeline_suite.study_damage import strike_fractions
    fr, _ = strike_fractions(s.heights(), [(4, 4, "medium")])
    view = pv.PreviewState(operating="Powered · idle", damage="Strikes", tile_fracs=tuple(fr.items()),
                           craters=((4, 4, 40.0),), effects=False)
    hit = lab.building_image(s, maps, view)
    intact = lab.building_image(s, maps, pv.PreviewState(operating="Powered · idle", effects=False))
    assert hit.tobytes() != intact.tobytes()


def test_light_aim_sweep_and_rotate():
    row = pv.default_light(1, 1, "Lighthouse")
    assert row[9] == "Rotate" and len(row) == len(pv.LIGHT_FIELDS)
    assert pv.light_heading(row, 0) == 0
    assert pv.light_heading(row, 60 / row[11] / 4) == pytest.approx(90)   # quarter turn
    flood = pv.default_light(0, 0, "Floodlight")
    fixed = flood[:8] + (135, "Fixed", 90, 6)
    assert pv.light_heading(fixed, 3.7) == 135
    sweep = flood[:8] + (0, "Sweep", 120, 30)
    swings = [pv.light_heading(sweep, t / 10) for t in range(40)]
    assert max(min(h, 360 - h) for h in swings) == pytest.approx(60, abs=1)
    # 0 is the street (+y on the plan), 90 points to -x.
    assert pv.heading_vector(0) == pytest.approx((0, 1))
    assert pv.heading_vector(90) == pytest.approx((-1, 0))
    # Old eight-field lights load with defaults; bad aim is refused.
    assert pv.upgrade_light(row[:8]) == row
    with pytest.raises(ValueError):
        pv.check_lights((fixed[:8] + (360, "Fixed", 90, 6),))
    with pytest.raises(ValueError):
        pv.check_lights((fixed[:8] + (0, "Spin", 90, 6),))
    s = lab.Study(shape="Block", width=6, depth=6, sky="Night", lights=(row,))
    maps = lab.generate_maps(s.surface, 256)
    frames = [lab.building_image(s, maps, t=t) for t in (0, 2.5)]
    assert frames[0].tobytes() != frames[1].tobytes()
    from rust_engine_mcp.study_plan import export_lights
    out = export_lights(s)[0]
    assert out["swivel"] == "Rotate" and out["turn_rpm"] == row[11] and out["aim_deg"] == 0


def _saved(tmp_path, study):
    import json
    from dataclasses import asdict
    path = tmp_path/"project.json"
    path.write_text(json.dumps(dict(schema="artist_study_v1", asset="Building", rules=asdict(study))),
                    encoding="utf-8")
    return path, json.loads(path.read_text(encoding="utf-8"))["rules"]


def test_old_lights_round_trip_without_size_fields(tmp_path):
    s = lab.Study(shape="Block", width=6, depth=6,
                  lights=tuple(pv.default_light(i, 0, k) for i, k in enumerate(pv.LIGHT_KINDS)))
    path, rules = _saved(tmp_path, s)
    assert all(len(row) == 12 for row in rules["lights"])
    again = lab.read_project(path)[0]
    assert again == s and _saved(tmp_path, again)[1] == rules
    for row in export_lights(s):
        assert not {"size", "glow", "brightness", "reach"} & set(row)
    # Setting a value and setting it back leaves the original row.
    row = s.lights[0]
    assert pv.tune_light(pv.tune_light(row, pv.GLOW_SLOT, 40), pv.GLOW_SLOT, 100) == row
    assert pv.upgrade_light([*row, *pv.TUNING_DEFAULT]) == row


@pytest.mark.parametrize("slot, value, field, exported, low, high", [
    (pv.GLOW_SLOT, 50, "glow", .5, 0, 300),
    (pv.BRIGHTNESS_SLOT, 220, "brightness", 2.2, 0, 300),
    (pv.REACH_SLOT, 150, "reach", 1.5, 25, 300),
])
def test_light_factors_export_reload_and_clamp(tmp_path, slot, value, field, exported, low, high):
    base = pv.default_light(1, 1, "Roof lamp")
    s = lab.Study(shape="Block", width=6, depth=6, lights=(pv.tune_light(base, slot, value),))
    again = lab.read_project(_saved(tmp_path, s)[0])[0]
    assert again == s
    row = export_lights(again)[0]
    assert row[field] == exported
    assert {"size", "glow", "brightness", "reach"} & set(row) == {field}
    assert pv.tune_light(base, slot, -999)[slot] == low
    assert pv.tune_light(base, slot, 9999)[slot] == high
    for bad in (low-1, high+1, 50.5):
        tail = list(pv.TUNING_DEFAULT)
        tail[slot-12] = bad
        with pytest.raises(ValueError):
            pv.check_lights((base + tuple(tail),))


@pytest.mark.parametrize("size", [k for k in pv.LIGHT_SIZES if k != "Normal"])
def test_light_size_exports_and_reloads(tmp_path, size):
    base = pv.default_light(1, 1, "Floodlight")
    s = lab.Study(shape="Block", width=6, depth=6, lights=(pv.tune_light(base, pv.SIZE_SLOT, size),))
    again = lab.read_project(_saved(tmp_path, s)[0])[0]
    assert again == s and export_lights(again)[0]["size"] == size
    with pytest.raises(ValueError):
        pv.check_lights((pv.tune_light(base, pv.SIZE_SLOT, "Huge"),))
    with pytest.raises(ValueError):
        pv.check_lights((base + (size,),))


@pytest.mark.parametrize("kind", pv.LIGHT_KINDS)
def test_preview_shows_light_size_glow_and_brightness(kind):
    base = pv.default_light(1, 1, kind)[:7] + ("Powered",) + pv.default_light(1, 1, kind)[8:]
    s = lab.Study(shape="Block", width=6, depth=6, sky="Night", lights=(base,))
    still, anchors = lab.building_scene(s, generate_maps(s.surface, 256))

    def frame(*changes):
        row = base
        for slot, value in changes:
            row = pv.tune_light(row, slot, value)
        items = [dict(a, light=row) if "index" in a else a for a in anchors]
        return lab.building_frame(still, items, replace(s, lights=(row,)))

    def lit(image):
        dark = lab.building_frame(still, [a for a in anchors if "index" not in a], s)
        return int(np.abs(np.asarray(image, dtype=int)-np.asarray(dark, dtype=int)).sum())
    if not any("index" in a for a in anchors):
        pytest.skip("fixture hidden from this side")
    normal = lit(frame())
    assert lit(frame((pv.SIZE_SLOT, "Marker"))) < normal < lit(frame((pv.SIZE_SLOT, "Flood")))
    for slot in (pv.GLOW_SLOT, pv.BRIGHTNESS_SLOT):
        assert lit(frame((slot, 20))) < normal < lit(frame((slot, 250)))
    # A Marker throws no light, so its brightness changes nothing.
    marker = (pv.SIZE_SLOT, "Marker")
    assert frame(marker).tobytes() == frame(marker, (pv.BRIGHTNESS_SLOT, 300)).tobytes()


def test_machine_lamps_are_exported_turn_with_the_piece_and_stay_inside_the_light_pool():
    from rust_engine_mcp import study_equipment
    from rust_engine_mcp.design_study import Study
    from rust_engine_mcp.study_plan import export_lights

    def lamps(turn, count=1):
        rows = tuple((x, 0, "pan_mixer", turn) for x in range(count))
        s = Study(width=40, depth=4, edits=((39, 3, 1),), shape="Custom", equipment=rows)
        return [r for r in export_lights(s) if r["engine"] == "machine lamp"]

    piece = study_equipment.library()[1]["pan_mixer"]
    x, y, z = next(li for li in piece["lights"] if li["kind"] == "Flood")["local_m"]
    assert (lamps(0)[0]["local_m"], lamps(0)[0]["height_m"]) == ([x, y], z)
    assert lamps(2)[0]["local_m"] == pytest.approx([4 - x, 4 - y])
    many = lamps(0, 30)
    assert len(many) == 30 and sum(r.get("size") != "Marker" for r in many) == 24


def test_conveyors_show_in_the_preview_where_they_were_placed():
    from rust_engine_mcp.design_study import Study, connector_preview
    s = Study(connectors=(("Conveyor", 0, ((1.5, 1.0), (1.5, 3.0))),))
    corners = [v for _, quads in connector_preview(s) for _, quad in quads for v in quad]
    assert (min(v[0] for v in corners), max(v[0] for v in corners)) == pytest.approx((5.5, 6.5))
    assert (min(v[1] for v in corners), max(v[1] for v in corners)) == pytest.approx((-12, -4))
    assert max(v[2] for v in corners) == pytest.approx(.95)
