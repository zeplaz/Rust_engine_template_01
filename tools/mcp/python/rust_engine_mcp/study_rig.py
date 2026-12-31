"""Lights and moving effects for the Blender preview, as plain data (no bpy).

``study_rig`` turns a recipe's authored lights, equipment and a preview operating state into
fixtures (meshes in metres, Blender Z-up, +Y north = away from the street), real Blender lamps
and per-frame values: lamp level, beam heading, warning blink, smoke and steam puffs, fan angle.
The values come from the same functions as the Studio's 2D preview (``study_preview``), so a
blinking beacon or a turning lighthouse reads the same in both. The Blender add-on only builds
what this returns; nothing here is saved in a design.
"""
from __future__ import annotations

import math

from .study_geometry import _box, _round_body, resolved_features
from .study_preview import (AIMED, OPERATING, heading_vector, light_heading, light_level, light_scales, upgrade_light,
                            warning_on, night_strength)

BAY_M, STOREY_M = 4.0, 3.0
FPS = 8
LOOP_S = 3.0


def frame_times(animated: bool, t0: float = 0.0) -> list[float]:
    """One still at ``t0`` or a LOOP_S second loop at FPS."""
    if not animated:
        return [t0]
    return [i / FPS for i in range(int(LOOP_S * FPS))]


def _rgb(hex_colour: str) -> tuple:
    return tuple(int(hex_colour[i:i+2], 16)/255 for i in (1, 3, 5))


def _plan(bx: float, by: float, z: float) -> tuple:
    """Plan bay units (x right, y toward street) to Blender metres."""
    return (BAY_M*bx, -BAY_M*by, z)


def _face(heights, x, y):
    """Street (+y) or east (+x) face a wall-hung light goes on, as in the 2D preview."""
    if heights.get((x, y+1), 0) < 1:
        return "street"
    if heights.get((x+1, y), 0) < 1:
        return "east"
    return "street"


def _fixture(row, heights):
    """Body quads, bulb quads, lamp origin (metres) and beam setup for one authored light."""
    x, y, kind = row[0], row[1], row[2]
    roof = STOREY_M*heights[x, y]
    body, bulb = [], []
    beam = None
    if kind == "Roof lamp":
        X, Y, _ = _plan(x+.5, y+.3, 0)
        body += _box(0, X-.09, Y-.09, roof, .18, .18, 1.55)
        bulb += _box(0, X-.29, Y-.29, roof+1.55, .58, .58, .45)
        origin = (X, Y, roof+1.78)
    elif kind == "Beacon":
        X, Y, _ = _plan(x+.75, y+.75, 0)
        body += _box(0, X-.07, Y-.07, roof, .14, .14, 2.4)
        bulb += _round_body(0, X, Y, roof+2.4, .32, .42, .55)
        origin = (X, Y, roof+2.62)
        beam = dict(length=26.0, spread_deg=14, tilt_deg=4)
    elif kind == "Floodlight":
        X, Y, _ = _plan(x+.5, y+.5, 0)
        body += _box(0, X-.08, Y-.08, roof, .16, .16, .9)
        bulb += _box(0, X-.35, Y-.35, roof+.9, .7, .7, .45)
        origin = (X, Y, roof+1.12)
        beam = dict(length=14.0, spread_deg=38, tilt_deg=32)
    elif kind == "Lighthouse":
        X, Y, _ = _plan(x+.5, y+.5, 0)
        body += _round_body(0, X, Y, roof, .55, 3.4, .62)
        body += _round_body(0, X, Y, roof+4.15, .48, .3, .4)
        bulb += _round_body(0, X, Y, roof+3.4, .42, .75)
        origin = (X, Y, roof+3.78)
        beam = dict(length=40.0, spread_deg=9, tilt_deg=3)
    else:
        face = _face(heights, x, y)
        z = 2.2 if kind == "Wall lamp" else roof-1.0
        if face == "street":
            X, Y, _ = _plan(x+.5, y+1, 0)
            if kind == "Sign":
                body += _box(0, X-1.5, Y-.12, z-.5, 3.0, .12, 1.0)
                bulb += _box(0, X-1.35, Y-.2, z-.38, 2.7, .08, .76)
            else:
                body += _box(0, X-.2, Y-.3, z-.2, .4, .3, .4)
                bulb += _box(0, X-.14, Y-.36, z-.14, .28, .06, .28)
            origin = (X, Y-.6, z)
        else:
            X, Y, _ = _plan(x+1, y+.5, 0)
            if kind == "Sign":
                body += _box(0, X, Y-1.5, z-.5, .12, 3.0, 1.0)
                bulb += _box(0, X+.12, Y-1.35, z-.38, .08, 2.7, .76)
            else:
                body += _box(0, X, Y-.2, z-.2, .3, .4, .4)
                bulb += _box(0, X+.3, Y-.14, z-.14, .06, .28, .28)
            origin = (X+.6, Y, z)
    return [q for _, q in body], [q for _, q in bulb], origin, beam


def _beam_quads(length, spread_deg):
    """Beam cone along local +X from the origin (a square pyramid, open at the far end)."""
    half = length*math.tan(math.radians(spread_deg/2))
    tip = [(length, -half, -half), (length, half, -half), (length, half, half), (length, -half, half)]
    return [[(0, 0, 0), tip[i], tip[(i+1) % 4], (0, 0, 0)] for i in range(4)]


def beam_direction(heading_deg, tilt_deg):
    """Blender vector for a plan heading (0 = street, clockwise from above) tilted down."""
    dx, dy = heading_vector(heading_deg)
    c = math.cos(math.radians(tilt_deg))
    return (dx*c, -dy*c, -math.sin(math.radians(tilt_deg)))


def study_rig(columns, rules, operating="Powered · running", animated=False, t0=0.0):
    """Everything the Blender preview needs beyond the building mesh, per frame."""
    heights = {(c["x"], c["y"]): c["floors"] for c in columns}
    state = OPERATING[operating]
    times = frame_times(animated, t0)
    night = night_strength(rules.get("sky", "Day"))
    fixtures = []
    for index, raw in enumerate(rules.get("lights", ())):
        row = upgrade_light(raw)
        if (row[0], row[1]) not in heights:
            continue
        body, bulb, origin, beam = _fixture(row, heights)
        levels = [round(light_level(row, state, t, index), 4) for t in times]
        lamp = dict(type="SPOT" if beam else "POINT",
                    energy=dict(Floodlight=2500.0, Lighthouse=40000.0, Beacon=12000.0, Sign=150.0).get(row[2], 120.0))
        size, _glow, bright, reach = light_scales(row)
        # Blender lamps have no range, so a longer reach is the energy that lights that far as well.
        lamp["energy"] *= bright*size**2*reach**2
        if size != 1:
            bulb = [[tuple(o + (v-o)*size for v, o in zip(p, origin)) for p in quad] for quad in bulb]
        if beam:
            beam["length"] *= reach
        entry = dict(name=f"{row[2]} {row[0]+1},{row[1]+1}", kind=row[2], colour=_rgb(row[3]), origin=origin,
                     body=body, bulb=bulb, lamp=lamp, levels=levels, night=night)
        if beam and (row[2] != "Beacon" or row[9] != "Fixed"):
            entry["beam"] = dict(beam, quads=_beam_quads(beam["length"], beam["spread_deg"]),
                                 headings=[round(light_heading(row, t), 3) for t in times])
        elif beam:
            entry["lamp"] = dict(type="POINT", energy=lamp["energy"]/4)
        fixtures.append(entry)
    features = resolved_features(heights, rules)
    effects = []
    for (x, y), feature in sorted(features.items()):
        roof = STOREY_M*heights[x, y]
        X, Y, _ = _plan(x+.5, y+.5, 0)
        if feature == "Smokestack" and state.load > 0:
            effects.append(dict(kind="smoke", origin=(X, Y, roof+4.6), load=state.load,
                                puffs=_puffs(times, state.load, rise=7.0, spread=1.6, seed=x*31+y)))
        elif feature in ("Vent", "Tank", "Transformer") and state.load > 0:
            effects.append(dict(kind="steam", origin=(X, Y, roof+.8), load=state.load,
                                puffs=_puffs(times, state.load, rise=3.0, spread=.7, seed=x*17+y)))
        elif feature == "AC":
            for dx in (1.34, 2.66):
                spin = [round((t*state.services*9.0) % (2*math.pi), 4) for t in times]
                effects.append(dict(kind="fan", origin=(4*x+dx, -4*y-2, roof+.92), angles=spin))
    standing = sorted(heights)
    lit = {(r[0], r[1]) for r in rules.get("lights", ())}
    clear = [p for p in standing if p not in features and p not in lit] or standing
    wx, wy = max(clear, key=lambda p: (heights[p], p[0]+p[1]))
    warning = dict(origin=_plan(wx+.5, wy+.5, STOREY_M*heights[wx, wy]+.45),
                   levels=[1.0 if state.warning and warning_on(t) else 0.0 for t in times])
    return dict(schema="studio_rig_v1", operating=operating, fps=FPS, times=times, window_power=state.power,
                fixtures=fixtures, effects=effects, warning=warning)


def _puffs(times, load, *, rise, spread, seed, count=6):
    """Per puff: per frame (dx, dy, dz, scale). Puffs leave at even phases and fade by shrinking."""
    out = []
    n = max(2, round(count*load))
    for k in range(n):
        frames = []
        for t in times:
            age = (t/LOOP_S + k/n) % 1.0
            drift = math.sin(seed + k*1.7)*spread*age
            frames.append((round(drift, 3), round(.4*spread*age, 3), round(rise*age, 3),
                           round((.35 + 1.2*age)*(1-age)**.5, 3)))
        out.append(frames)
    return out
