"""Blender preview rig: every light type, operating states and animation frames."""
from dataclasses import asdict

from rust_engine_mcp.design_study import Study
from rust_engine_mcp import study_preview as pv
from rust_engine_mcp.study_preview import LIGHT_KINDS, default_light
from rust_engine_mcp.study_rig import FPS, LOOP_S, beam_direction, study_rig


def make(lights, features=((1, 1, "Smokestack"), (5, 1, "Vent"), (3, 3, "AC"))):
    s = Study(shape="Block", width=8, depth=6, floors=3, sky="Night", features=features, lights=tuple(lights))
    return [dict(x=x, y=y, floors=h) for (x, y), h in s.heights().items()], asdict(s)


def test_every_light_type_gets_a_fixture_lamp_and_colour():
    spots = ((0, 0), (7, 0), (4, 2), (2, 1), (2, 5), (5, 5))
    cols, rules = make(default_light(x, y, k) for (x, y), k in zip(spots, LIGHT_KINDS))
    rig = study_rig(cols, rules)
    assert [f["kind"] for f in rig["fixtures"]] == list(LIGHT_KINDS)
    for f in rig["fixtures"]:
        assert f["body"] and f["bulb"] and f["lamp"]["energy"] > 0 and len(f["colour"]) == 3
    # The beacon is built even while it is dark (its default is Warning only).
    beacon = next(f for f in rig["fixtures"] if f["kind"] == "Beacon")
    assert beacon["levels"] == [0.0]
    lit = study_rig(cols, rules, "Unpowered")
    assert next(f for f in lit["fixtures"] if f["kind"] == "Beacon")["levels"] == [1.0]
    assert {f["kind"] for f in rig["fixtures"] if "beam" in f} == {"Floodlight", "Lighthouse"}


def test_animation_frames_follow_the_operating_state():
    house = default_light(2, 1, "Lighthouse")
    sign = default_light(5, 5, "Sign")
    cols, rules = make((house, sign))
    run = study_rig(cols, rules, "Powered · running", animated=True)
    assert len(run["times"]) == int(LOOP_S * FPS)
    heads = next(f for f in run["fixtures"] if f["kind"] == "Lighthouse")["beam"]["headings"]
    assert len(set(heads)) == len(heads)                       # the beam turns every frame
    assert len(set(next(f for f in run["fixtures"] if f["kind"] == "Sign")["levels"])) > 2   # pulses
    kinds = {e["kind"] for e in run["effects"]}
    assert {"smoke", "steam", "fan"} <= kinds
    assert not any(run["warning"]["levels"])
    idle = study_rig(cols, rules, "Powered · idle", animated=True)
    assert not {e["kind"] for e in idle["effects"]} & {"smoke", "steam"}
    brown = study_rig(cols, rules, "Brownout", animated=True)
    assert any(brown["warning"]["levels"]) and not all(brown["warning"]["levels"])
    assert max(next(f for f in brown["fixtures"] if f["kind"] == "Sign")["levels"]) <= 0.35
    off = study_rig(cols, rules, "Unpowered", animated=True)
    assert all(max(f["levels"]) == 0 for f in off["fixtures"])
    assert all(e["kind"] == "fan" and set(e["angles"]) == {0.0} for e in off["effects"])


def test_beam_direction_matches_plan_headings():
    # 0 faces the street (plan +y = Blender -Y), 90 the plan's left (-X), tilt points down.
    x, y, z = beam_direction(0, 0)
    assert (round(x, 6), round(y, 6), round(z, 6)) == (0, -1, 0)
    x, y, z = beam_direction(90, 30)
    assert round(x, 3) < 0 and abs(y) < 1e-6 and z < 0


def test_wall_lights_take_the_window_in_their_bay():
    from rust_engine_mcp.study_geometry import study_quads
    from rust_engine_mcp.study_preview import wall_light_slots
    from rust_engine_mcp import design_study as lab
    base = Study(shape="Block", width=4, depth=3, floors=3, occupancy=100)
    lamp = default_light(1, 2, "Wall lamp")
    sign = default_light(3, 1, "Sign")
    with_lights = base.__class__(**{**base.__dict__, "lights": (lamp, sign)})
    heights = base.heights()
    slots = wall_light_slots(heights, with_lights.lights)
    # Wall lamp: street face (side 1), ground floor. Sign: east face (side 0), top floor.
    assert slots == {(1, 2, 0, 1): "Wall lamp", (3, 1, 2, 0): "Sign"}
    cols = [dict(x=x, y=y, floors=h) for (x, y), h in heights.items()]
    glass = lambda study: sum(1 for m, _ in study_quads(cols, asdict(study)) if m in (3, 4))
    assert glass(with_lights) < glass(base)
    # The 2D preview draws plain wall there too (different image, same footprint).
    maps = lab.generate_maps(base.surface, 256)
    assert lab.building_image(with_lights, maps).tobytes() != lab.building_image(base, maps).tobytes()


def test_light_size_and_factors_reach_the_blender_lamp():
    base = default_light(2, 1, "Floodlight")

    def fixture(*changes):
        row = base
        for slot, value in changes:
            row = pv.tune_light(row, slot, value)
        return study_rig(*make([row]))["fixtures"][0]
    normal = fixture()
    marker = fixture((pv.SIZE_SLOT, "Marker"))
    assert marker["lamp"]["energy"] == 0 and marker["bulb"] and marker["levels"] == [1.0]
    assert fixture((pv.SIZE_SLOT, "Flood"))["lamp"]["energy"] > normal["lamp"]["energy"]
    assert fixture((pv.BRIGHTNESS_SLOT, 50))["lamp"]["energy"] == normal["lamp"]["energy"]/2
    assert fixture((pv.REACH_SLOT, 200))["beam"]["length"] == 2*normal["beam"]["length"]
