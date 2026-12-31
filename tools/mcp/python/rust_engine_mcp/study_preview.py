"""Preview-only state for Studio buildings: operating state, damage and authored lights.

Nothing here is stored as game data. Operating states are the simulation's own states, read from
the engine sources named in ``sim``; the Studio never invents a parallel ladder.

Engine sources (read-only):
- src/economy/facility_inputs.rs          PowerState (Connected / Disconnected / Overloaded)
- src/render/pixel_world/power_lights.rs  PowerLightState window output 1 / 0.35 / 0,
                                           red warning lamp, WARNING_BLINK_PERIOD_S
- src/presentation/site_operating.rs      MFG_WORK_THRESHOLD 0.05: throughput above that -> Work
- src/economy/resource_flow.rs            FacilityFlowState.output_full: production paused

Smoke and steam follow the exported Studio outlet table. Fan movement stays symbolic.
"""
from dataclasses import dataclass
import math
import re

# Engine WARNING_BLINK_PERIOD_S (power_lights.rs); tests compare it with Rust.
WARNING_BLINK_PERIOD_S = 1.2
# Engine PowerLightState::window_output for Short (power_lights.rs).
SHORT_WINDOW_OUTPUT = 0.35
# Engine sync_plant_visual_from_mfg threshold (presentation/mod.rs).
WORK_THROUGHPUT = 0.05


@dataclass(frozen=True)
class OperatingState:
    name: str
    # Studio window/emission key (study_geometry.emission_scale).
    power: str
    # PowerLightState the engine shows for a consumer building in this state.
    light: str
    # VisualActionPhase the engine sets.
    phase: str
    # Production load 0..1 (current_throughput share). Drives smoke and steam.
    load: float
    # Building services (fans, transformer hum) 0..1. Run whenever power arrives.
    services: float
    # The engine's red warning lamp blinks.
    warning: bool
    sim: str
    effects: str
    # The same cause in plain words; ``sim`` names the engine code and is not shown.
    cause: str


OPERATING_STATES = (
    OperatingState("Powered · running", "Powered", "Powered", "Work", 1.0, 1.0, False,
                   "PowerState::Connected and current_throughput > 0.05 → VisualActionPhase::Work",
                   "Windows and lamps lit. Stacks smoke and vents steam at full load. Fans turn.",
                   "the site has power and is producing."),
    OperatingState("Powered · idle", "Powered", "Powered", "Idle", 0.0, 0.4, False,
                   "PowerState::Connected and current_throughput ≤ 0.05 (no order, starved or no workers) → Idle",
                   "Lights on. No smoke or steam. Fans turn slowly.",
                   "the site has power but no work: no order, no materials or no workers."),
    OperatingState("Powered · paused", "Powered", "Powered", "Idle", 0.0, 0.4, False,
                   "FacilityFlowState.output_full: stall reason “production paused” until trucks haul output → Idle",
                   "Lights on. Production stops, so stacks and vents go quiet. Fans turn slowly. "
                   "The game draws this exactly like idle; only the info card says production paused.",
                   "the store is full, so production waits for trucks to haul it away."),
    OperatingState("Brownout", "Brownout", "Short", "Work", SHORT_WINDOW_OUTPUT, SHORT_WINDOW_OUTPUT, True,
                   "PowerState::Overloaded below SHORT_SUPPLY_RATIO → PowerLightState::Short; output × power share",
                   "Windows at 35%. Red warning lamp blinks. Reduced smoke. Slow fans.",
                   "the site gets too little power, so it produces less."),
    OperatingState("Unpowered", "Off", "Unpowered", "Idle", 0.0, 0.0, True,
                   "PowerState::Disconnected → PowerLightState::Unpowered; no throughput → Idle",
                   "Windows and lamps dark. Red warning lamp blinks. Everything stops.",
                   "the site has no power."),
)
OPERATING = {s.name: s for s in OPERATING_STATES}
OPERATING_NAMES = tuple(OPERATING)

# Authored light types. ``engine`` names the game lamp it stands for, or "studio only".
LIGHT_TYPES = {
    "Roof lamp": dict(colour="#ffdb38", behaviour="Steady", when="Powered",
                      engine="building lamp (LAMP_WARM)"),
    "Wall lamp": dict(colour="#ffc878", behaviour="Steady", when="Powered",
                      engine="entrance lamp (StreetLightKind::Entrance)"),
    "Floodlight": dict(colour="#e8f1ff", behaviour="Steady", when="Running",
                       engine="studio only"),
    "Beacon": dict(colour="#ff2919", behaviour="Blink", when="Warning",
                   engine="building warning lamp (blinks every 1.2 s)"),
    "Sign": dict(colour="#62e0ff", behaviour="Pulse", when="Powered",
                 engine="studio only"),
    "Lighthouse": dict(colour="#fff4d6", behaviour="Steady", when="Powered",
                       engine="studio only", swivel="Rotate"),
}
# What the light editor says each type is in the game; ``engine`` above is what the export carries.
LIGHT_IN_GAME = {"Roof lamp": "the warm building lamp", "Wall lamp": "the lamp at an entrance",
                 "Beacon": "the building warning lamp (blinks every 1.2 s)"}
# Lights that throw a beam and can be aimed, swept or rotated.
AIMED = ("Floodlight", "Beacon", "Lighthouse")
# Swivel: Fixed points at the aim; Sweep swings across the arc centred on the aim and back;
# Rotate turns a full circle. Aim 0° is the building's street side (+y), turning clockwise
# seen from above: 90° west (-x), 180° the rear (-y), 270° east (+x).
SWIVELS = ("Fixed", "Sweep", "Rotate")
ARC_DEG = (10, 360)
RPM = (1, 60)
LIGHT_KINDS = tuple(LIGHT_TYPES)
BEHAVIOURS = ("Steady", "Pulse", "Blink")
LIGHT_WHEN = ("Powered", "Running", "Warning")
COLOUR = re.compile(r"#[0-9a-f]{6}")
# Stored as integers so a design compares and serialises exactly.
HZ_SCALE = 100          # pulse_chz: centi-hertz, 0.10 – 5.00 Hz
PULSE_CHZ = (10, 500)
MAX_LIGHTS = 64


LIGHT_FIELDS = ("x", "y", "kind", "colour", "behaviour", "pulse_chz", "irregularity_pct", "when",
                "aim_deg", "swivel", "arc_deg", "rpm")
# Optional tail of a row, after LIGHT_FIELDS: size and three percentages (100 = factor 1.0).
# A row carries the whole tail or none of it. None means every default, so designs saved before
# these settings existed, and lights nobody adjusted, keep their exact old form.
LIGHT_TUNING = ("size", "glow_pct", "brightness_pct", "reach_pct")
TUNING_DEFAULT = ("Normal", 100, 100, 100)
SIZE_SLOT, GLOW_SLOT, BRIGHTNESS_SLOT, REACH_SLOT = range(len(LIGHT_FIELDS), len(LIGHT_FIELDS) + 4)
# Preview scale of each size. A Marker only glows: it throws no light on its surroundings.
LIGHT_SIZES = {"Marker": .45, "Small": .65, "Normal": 1.0, "Large": 1.5, "Flood": 2.2}
GLOW_PCT = (0, 300)
BRIGHTNESS_PCT = (0, 300)
REACH_PCT = (25, 300)
TUNING_LIMITS = {GLOW_SLOT: GLOW_PCT, BRIGHTNESS_SLOT: BRIGHTNESS_PCT, REACH_SLOT: REACH_PCT}


# The design's own power field (window emission key) to the matching operating state.
POWER_OPERATING = {"Powered": "Powered · running", "Brownout": "Brownout", "Off": "Unpowered"}


def default_light(x, y, kind):
    """One light row, fields as LIGHT_FIELDS, with the type's defaults."""
    spec = LIGHT_TYPES[kind]
    chz = round(HZ_SCALE / WARNING_BLINK_PERIOD_S) if kind == "Beacon" else 100
    return (x, y, kind, spec["colour"], spec["behaviour"], chz, 0, spec["when"],
            0, spec.get("swivel", "Fixed"), 90, 6)


def upgrade_light(row):
    """Pad a light saved before aim and swivel existed (eight fields) to the current row."""
    row = tuple(row)
    if len(row) == 8 and row[2] in LIGHT_TYPES:
        return row + default_light(0, 0, row[2])[8:]
    return row[:len(LIGHT_FIELDS)] if row[len(LIGHT_FIELDS):] == TUNING_DEFAULT else row


def light_tuning(row):
    """(size, glow %, brightness %, reach %) of a light, defaults when it has no tail."""
    return tuple(row[len(LIGHT_FIELDS):]) or TUNING_DEFAULT


def light_scales(row):
    """(size, glow, brightness, reach) as preview factors. A Marker throws no light: brightness 0."""
    size, glow, brightness, reach = light_tuning(row)
    return LIGHT_SIZES[size], glow/100, 0.0 if size == "Marker" else brightness/100, reach/100


def tune_light(row, slot, value):
    """Row with one size, glow, brightness or reach setting changed; percentages are clamped."""
    if slot in TUNING_LIMITS:
        low, high = TUNING_LIMITS[slot]
        value = min(high, max(low, round(value)))
    full = list(row[:len(LIGHT_FIELDS)]) + list(light_tuning(row))
    full[slot] = value
    return upgrade_light(full)


WALL_LIGHTS = ("Wall lamp", "Sign")


def wall_light_face(heights, x, y):
    """Face a wall-hung light goes on: 1 = street (+y), 0 = east (+x), like the 2D preview."""
    if heights.get((x, y+1), 0) < 1:
        return 1
    if heights.get((x+1, y), 0) < 1:
        return 0
    return 1


def wall_light_slots(heights, lights):
    """{(x, y, floor, side): kind} for façade bays a wall lamp or sign takes instead of a window.

    Wall lamps hang on the ground floor, signs on the top floor of their bay.
    """
    slots = {}
    for row in lights:
        x, y, kind = row[0], row[1], row[2]
        if kind in WALL_LIGHTS and (x, y) in heights:
            floor = 0 if kind == "Wall lamp" else heights[x, y] - 1
            slots[(x, y, floor, wall_light_face(heights, x, y))] = kind
    return slots


def light_heading(light, t):
    """Beam heading in degrees at time ``t`` (0 = street side, clockwise from above)."""
    aim, swivel, arc, rpm = light[8:12]
    if swivel == "Rotate":
        return (aim + 360.0 * rpm / 60.0 * t) % 360.0
    if swivel == "Sweep":
        return (aim + arc / 2.0 * math.sin(2 * math.pi * rpm / 60.0 * t)) % 360.0
    return float(aim)


def heading_vector(deg):
    """Local plan direction (+x east, +y street) of a heading."""
    a = math.radians(deg)
    return (-math.sin(a), math.cos(a))


def check_lights(lights):
    if len(lights) > MAX_LIGHTS:
        raise ValueError(f"At most {MAX_LIGHTS} lights")
    seen = set()
    for row in lights:
        base = len(LIGHT_FIELDS)
        if len(row) not in (base, base + len(LIGHT_TUNING)):
            raise ValueError("Invalid light")
        x, y, kind, colour, behaviour, chz, irregular, when, aim, swivel, arc, rpm = row[:base]
        size, *percents = light_tuning(row)
        if size not in LIGHT_SIZES or any(
                type(v) is not int or not low <= v <= high
                for v, (low, high) in zip(percents, TUNING_LIMITS.values())):
            raise ValueError("Invalid light")
        if (any(type(v) is not int for v in (x, y, chz, irregular, aim, arc, rpm))
                or not (0 <= x < 24 and 0 <= y < 24)
                or kind not in LIGHT_TYPES or not isinstance(colour, str) or not COLOUR.fullmatch(colour)
                or behaviour not in BEHAVIOURS or when not in LIGHT_WHEN
                or not PULSE_CHZ[0] <= chz <= PULSE_CHZ[1] or not 0 <= irregular <= 100
                or not 0 <= aim < 360 or swivel not in SWIVELS or not ARC_DEG[0] <= arc <= ARC_DEG[1]
                or not RPM[0] <= rpm <= RPM[1]):
            raise ValueError("Invalid light")
        if (x, y, kind) in seen:
            raise ValueError("One light of each type per bay")
        seen.add((x, y, kind))


def _hash01(*parts):
    """Deterministic 0..1 from integers (SplitMix64 style), so a jittered pulse replays."""
    h = 0x9E3779B97F4A7C15
    for p in parts:
        h = (h ^ (p & 0xFFFFFFFFFFFFFFFF)) * 0xBF58476D1CE4E5B9 & 0xFFFFFFFFFFFFFFFF
        h ^= h >> 31
    return (h & 0xFFFFFF) / float(0xFFFFFF)


def light_active(light, state):
    when = light[7]
    if when == "Warning":
        return state.warning
    if state.power == "Off":
        return False
    return state.phase == "Work" if when == "Running" else True


def light_level(light, state, t, index=0):
    """Brightness 0..1 of one authored light at time ``t`` seconds."""
    if not light_active(light, state):
        return 0.0
    behaviour, chz, irregular, when = light[4:8]
    # Warning lights run on the building's own battery; others follow the supply.
    supply = 1.0 if when == "Warning" else {"Powered": 1.0, "Brownout": SHORT_WINDOW_OUTPUT}[state.power]
    jitter = irregular / 100.0
    if behaviour == "Steady":
        if not jitter:
            return supply
        # Irregular steady light flickers: short dips at random moments.
        step = math.floor(t * 12)
        dip = _hash01(index, step) < 0.25 * jitter
        return supply * (1.0 - 0.7 * jitter * _hash01(index, step, 7)) if dip else supply
    hz = chz / HZ_SCALE
    cycle = math.floor(t * hz)
    # Irregularity shifts each cycle's start and trims its peak.
    phase = t * hz + 0.5 * jitter * (_hash01(index, cycle) - 0.5)
    peak = 1.0 - 0.6 * jitter * _hash01(index, cycle, 3)
    frac = phase - math.floor(phase)
    if behaviour == "Blink":
        level = 1.0 if frac < 0.5 else 0.0
    else:
        level = 0.5 + 0.5 * math.cos(2 * math.pi * frac)
    return supply * peak * level


def warning_on(t):
    """Engine warning_blink_on: lit for the first half of each period."""
    return (t / WARNING_BLINK_PERIOD_S) % 1.0 < 0.5


def night_strength(sky):
    """Glow strength by preview sky, after engine lamp_night_strength (0.18 by day, 1 at night)."""
    return {"Day": 0.18, "Dusk": 0.62, "Night": 1.0}[sky]


@dataclass(frozen=True)
class PreviewState:
    """What the Studio preview shows. Never stored in a design."""
    operating: str = "Powered · running"
    damage: str = "Intact"
    # Remaining height fraction per local 16 m tile (x//4, y//4). Missing = intact.
    tile_fracs: tuple = ()
    # World tile seeds for engine broken_block_top (local tile + placement offset).
    tile_offset: tuple = (0, 0)
    # Strike impacts in local metres with their blast radius: (x_m, y_m, radius_m).
    craters: tuple = ()
    effects: bool = True
    # Clockwise quarter turns of the display only, deliberately outside Study.
    view_turns: int = 0

    @property
    def state(self):
        return OPERATING[self.operating]

    def fracs(self):
        return dict(self.tile_fracs)


def broken_block_top(tx, ty, k):
    """Engine layers.rs broken_block_top share for quarter block ``k`` of world tile (tx, ty)."""
    m = 0xFFFFFFFF
    seed = ((tx & m) * 73_856_093 & m) ^ ((ty & m) * 19_349_663 & m) ^ ((k * 83_492_791) & m)
    r = ((seed * 2_654_435_761) & m) >> 8
    return 1.0 - 0.6 * (r / float(1 << 24))


# Engine BROKEN_COLUMN_GONE_FRAC (layers.rs): a column worn this low is gone.
GONE_FRAC = 0.02
