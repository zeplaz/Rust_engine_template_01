"""Test a Studio building in the game engine before export.

Two halves:

* ``coverage(study)`` lists the capabilities exposed by the Studio renderer for each authored
  feature (plan: src/dev/plan_studio_engine_ingest_v1.md).
* ``prepare`` / ``command`` / ``read_run`` run the real game on the Studio test plot (`--test studio`
  through tools/sim_review/playcheck.py: a flat 64² pad, no world features, towns, armies, fire or
  weather; src/scenario/studio_plot.rs). The pad shows the design's massing next to built and
  under-construction copies of its linked game building. The run then compares what the engine
  built against what the Studio asked for and collects crashes and errors from the log.

Everything here is presentation only: the massing file says ``sim_occupation: false``.
"""
from __future__ import annotations

import hashlib
import json
import re
import shutil
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

from .paths import repo_root
from .study_plan import BAYS_PER_TILE, catalog_rows, export_plan
from .surface_rules import generate_maps
from . import studio_promote
from . import study_equipment
from . import study_export_extent

# Labour and grid power are not stores a plot can hand a plant. Everything else a catalog
# consumes is kept in the copies so a served plant can run and show its smoke, steam and flare.
_PLOT_STOCK_SKIP = {"Labour", "Electricity"}
PLOT_STOCK_AMOUNT = 5000.0


def plot_stock(catalog_id):
    """Feedstock kept in each built copy, from the catalog row the plot links."""
    if not catalog_id:
        return {}
    base = str(catalog_id).split(".", 1)[0]
    path = repo_root() / "assets/configs/buildings" / f"{base}.json"
    if not path.is_file():
        return {}
    row = json.loads(path.read_text(encoding="utf-8"))
    return {tag: PLOT_STOCK_AMOUNT for tag in row.get("consumes_resources") or [] if tag not in _PLOT_STOCK_SKIP}


# Engine limits mirrored from src/construction/voxel_massing.rs (checked by tests).
MASSING_FLOORS_MAX = 4
MASSING_MIN_PX_PER_TILE = 24.0
# Studio test plot (src/scenario/studio_plot.rs). The engine moves the massing onto its first slot.
SCENE = "studio"
PLOT_SIDE = 64
PLOT_SIDE_MAX = 256
PLOT_ENV = "RUST_ENGINE_STUDIO_PLOT"
MASSING_ENV = "RUST_ENGINE_STUDIO_MASSING"
CAPTURE_FRAME = 300
TARGET_SIM_STEPS = 1000
SLOT_GAP_TILES = 3
FEED_MARGIN_TILES = 8
CAPTURE_PX = (1280, 720)
ZOOM_RANGE = (1.5, 64.0)            # PIXEL_WORLD_ZOOM_RANGE, pixels per tile (larger = closer)

READS, PARTLY, MISSING, ERROR = "Reads", "Partly", "Not in engine yet", "Problem"
NOT_IN_DUMP = "Not in dump"
# The game keeps running for a short while after the plot sets its clock and before the dump.
CLOCK_SLACK_SECS = 30 * 60
DAY_SECS = 86_400


@dataclass(frozen=True)
class Feature:
    name: str
    status: str
    used: callable
    plan: str
    # studio_package field in sim_run_dump.json; "read" there means this game build draws it.
    dump: str = ""


def _count(n, word):
    return f"{n} {word}{'' if n == 1 else 's'}"


FEATURES = (
    Feature("Lights", READS,
            lambda s: _count(len(s.lights), "light") if s.lights else "", ""),
    Feature("Power states (powered, idle, brownout, unpowered)", PARTLY,
            lambda s: "Package supplies powered, brownout and off masks", "SEI-4 power states"),
    Feature("Effects (smoke, steam, fans)", PARTLY,
            lambda s: _count(sum(1 for f in s.features if f[2] in ("Smokestack", "Vent", "Tank", "Transformer", "AC")), "emitter")
            if any(f[2] in ("Smokestack", "Vent", "Tank", "Transformer", "AC") for f in s.features) else "",
            "SEI-5 effects", dump="outlets"),
    Feature("Painted equipment", MISSING,
            lambda s: _count(n, "item") if (n := sum(row[2] in study_equipment.STARTER_PIECES.values()
                                                   for row in s.features)) else "", "SEI-6 equipment & doors",
            dump="prop_hint"),
    Feature("Entrances and doors", PARTLY,
            lambda s: f"{s.door} entry appearance", "SEI-6 equipment & doors"),
    Feature("Use tags", MISSING,
            lambda s: _count(len(s.zones), "tagged bay") if s.zones else "", "SEI-7 use tags"),
    Feature("Bay detail (4 m)", READS,
            lambda s: f"{s.width} × {s.depth} bays", ""),
    Feature("Albedo", READS,
            lambda s: "Surface colour texture", ""),
)


def footprint_tiles(study):
    return (-(-study.width//BAYS_PER_TILE), -(-study.depth//BAYS_PER_TILE))


def expected_plot_placement(package, tiles, quarter_turns):
    width, depth = tiles
    pad = (-package["depth"]) % BAYS_PER_TILE
    bays = {(row["x"], row["y"]) for row in package["cells"]}
    pieces = study_equipment.library()[1] if package.get("equipment") else {}
    for row in package.get("equipment", []):
        piece = pieces.get(row["piece_id"])
        if piece is None:
            bays.add((row["x"], row["y"]))
        else:
            bays.update(study_equipment.cells(piece, row["x"], row["y"], row["turn"]))
    occupied = {(x // BAYS_PER_TILE, (y + pad) // BAYS_PER_TILE) for x, y in bays}
    mask = [int((x, y) in occupied) for y in range(depth) for x in range(width)]
    geometry = study_export_extent.rotated_tiles(mask, quarter_turns, tiles)
    return dict(quarter_turns=geometry["turns"], occupied_tiles=geometry["tiles"])


def pad_side(footprint, clearance=0):
    """Pad side the game gives this slot footprint (studio_plot::pad_side_for)."""
    w, d = max(1, footprint[0]), max(1, footprint[1])
    gap = SLOT_GAP_TILES + max(0, clearance)

    def need(w, d):
        return max(3 * w + 2 * gap + 2 * FEED_MARGIN_TILES, 2 * d + gap)

    if any(3 * a + 2 * gap + 2 * FEED_MARGIN_TILES <= PLOT_SIDE and 2 * b + gap <= PLOT_SIDE
           for a, b in ((w, d), (d, w))):
        return PLOT_SIDE
    side = min(need(w, d), need(d, w))
    return max(PLOT_SIDE, min(PLOT_SIDE_MAX, -(-side // 32) * 32))


def plot_slots(footprint, side=None, clearance=0):
    """Slot origins (x, z) in the order used by studio_plot::plot_slots."""
    if side is None:
        side = pad_side(footprint, clearance)
    w, d = max(1, footprint[0]), max(1, footprint[1])
    gap = SLOT_GAP_TILES + max(0, min(PLOT_SIDE_MAX, clearance))
    for transposed in (False, True):
        slot_w, slot_d = (d, w) if transposed else (w, d)
        width = 3 * slot_w + 2 * gap
        depth = 2 * slot_d + gap
        if width + 2 * FEED_MARGIN_TILES <= side and depth <= side:
            x0, z0 = (side - width) // 2, (side - depth) // 2
            slots = [(x0 + col * (slot_w + gap),
                      z0 + row * (slot_d + gap))
                     for row in range(2) for col in range(3)]
            return [(z, x) for x, z in slots] if transposed else slots
    if w <= side - 2 and d <= side - 2:
        return [((side - w) // 2, (side - d) // 2)]
    return []


def expected_plot_slots(tiles, quarter_turns, clearance=0):
    """Requested construction copies in Rust's PlotSlot order. Slot zero is presentation only."""
    w, d = tiles if quarter_turns % 2 == 0 else tiles[::-1]
    origins = plot_slots((w, d), clearance=clearance)
    if len(origins) != 6:
        return []
    return list(zip(("built", "served", "under construction", "idle", "brownout"), origins[1:]))


def capture_focus(study, quarter_turns=0, close=False, *, tiles=None):
    """Centre the capture on both plot rows and leave room for power feeds."""
    w, d = tiles if tiles is not None else footprint_tiles(study)
    if quarter_turns % 2:
        w, d = d, w
    slots = plot_slots((w, d))
    if not slots:
        return None
    if close and len(slots)==6:
        # Keep the four committed comparison sites in the same frame at all times of day.
        slots = [slots[i] for i in (1, 2, 4, 5)]
        xs, zs = zip(*slots)
        cx = (min(xs)+max(xs)+w)/2
        cz = (min(zs)+max(zs)+d)/2
        zoom = min(ZOOM_RANGE[1], CAPTURE_PX[0]*0.85/(max(xs)-min(xs)+w),
                   CAPTURE_PX[1]*0.80/(max(zs)-min(zs)+d))
        return f"{cx:.1f},{cz:.1f},{zoom:.1f}"
    x0, z0 = slots[0]
    x1, z1 = slots[-1][0] + w, slots[-1][1] + d
    transposed = len(slots) > 1 and slots[0][0] == slots[1][0]
    margin_x, margin_z = (8, 2 * FEED_MARGIN_TILES) if transposed else (2 * FEED_MARGIN_TILES, 8)
    span_x, span_z = x1 - x0 + margin_x, z1 - z0 + margin_z
    zoom = min(CAPTURE_PX[0]*0.9/span_x, CAPTURE_PX[1]*0.8/span_z)
    zoom = max(ZOOM_RANGE[0], min(ZOOM_RANGE[1], zoom))
    return f"{(x0+x1)/2:.1f},{(z0+z1)/2:.1f},{zoom:.1f}"


def massing_columns(study, origin=(0, 0)):
    """Studio bays → the engine's 16 m massing columns: tallest bay per tile, weight = bay share."""
    tiles = {}
    for (x, y), h in study.heights().items():
        tiles.setdefault((x//BAYS_PER_TILE, y//BAYS_PER_TILE), []).append(h)
    cols = []
    for (tx, ty), hs in sorted(tiles.items()):
        cols.append(dict(tile=[origin[0]+tx, origin[1]+ty],
                         floors=min(MASSING_FLOORS_MAX, max(hs)),
                         color_kind="Valid",
                         weight=round(len(hs)/BAYS_PER_TILE**2, 3)))
    return cols


def role_compatibility(study):
    """One advisory verdict shared by role preview and the game test report."""
    row = study.catalog_id
    status = PARTLY
    detail = "Unlinked art draft. Choose a role for catalogue placement."
    if row:
        status = ERROR
        if row not in catalog_rows():
            detail = f"Linked row {row} is not in the game catalog"
        else:
            limits = study_export_extent.study_limits(study)
            status = READS if limits["ok"] else ERROR
            detail = limits["reason"] or f"{row}: authored export extent {limits['tiles']} tiles within game limits"
    return dict(name="Game building", status=status, detail=detail, plan="")


def export_coverage(study):
    """Game export rows: exported extent and padding, limit violations, Studio-only slots."""
    rows = []
    try:
        extent = study_export_extent.extent_from_study(study)
    except ValueError as error:
        return [dict(name="Game export", status=ERROR, detail=str(error), plan="PAR-0")]
    ox, oy = extent.origin
    pad = extent.padding
    rows.append(dict(name="Game export", status=READS,
                     detail=(f"{extent.tiles[0]} × {extent.tiles[1]} tiles, {extent.occupied_tiles} occupied · "
                             f"origin bay {ox + 1},{oy + 1} · padding {pad['x_far']} bays east, "
                             f"{pad['y_rear']} bays rear · lot {extent.lot[0]} × {extent.lot[1]} bays"),
                     plan=""))
    limits = study_export_extent.limits_report(extent)
    for v in limits["violations"]:
        rows.append(dict(name=f"Limit {v['id']}", status=ERROR if v["blocks_export"] else PARTLY,
                         detail=f"{v['reason']} ({v['frame']} {v['at']})" if v["at"] else v["reason"],
                         plan="PAR-0"))
    for slot in study_export_extent.studio_only(study_export_extent.slot_trace(study)):
        loc = slot["location"]
        rows.append(dict(name=f"Studio-only {slot['preview']}", status=MISSING,
                         detail=f"{slot['label']}. No game reader. Prepare a compatible copy before export.",
                         plan="X5 wall finish reader", bay=(loc["x"], loc["y"])))
    return rows


def coverage(study, run=None):
    """Rows of dict(name, status, detail, plan) for the Test in game section.

    ``run`` is a ``read_run`` result for this design. When the engine read the Studio package's
    bays, the building is drawn per 4 m bay at its authored storeys, not as the 16 m massing.
    """
    rows = []
    heights = study.heights()
    tallest = max(heights.values())
    cols = massing_columns(study)
    detail = f"{len(heights)} bays become {_count(len(cols), 'game tile')} of 16 m"
    storeys = (run or {}).get("package_storeys")
    height_finding = next((f for f in (run or {}).get("findings", []) if f.get("name") == "Height"), None)
    if storeys and height_finding:
        rows.append(dict(name="Height", status=height_finding["status"],
                         detail=height_finding["detail"], plan=""))
    elif storeys:
        rows.append(dict(name="Height", status=NOT_IN_DUMP,
                         detail=f"{len(heights)} bays drawn by the package bay mesh per 4 m bay, "
                                f"up to {storeys} storeys as authored; rendered shell height is not independently measured",
                         plan=""))
    elif tallest > MASSING_FLOORS_MAX:
        rows.append(dict(name="Height", status=PARTLY,
                         detail=f"{detail}. The placed package supports {tallest} storeys. "
                                f"The green reference stops at {MASSING_FLOORS_MAX} floors.", plan="SEI-2 bay massing"))
    else:
        rows.append(dict(name="Height", status=READS, detail=detail, plan=""))
    rows.append(role_compatibility(study))
    rows.extend(export_coverage(study))
    package_fields = (run or {}).get("package_fields") or {}
    if study.equipment:
        rejected = study_equipment.review(study)
        rows.append(dict(name="Process equipment", status=PARTLY,
                         detail=f"{len(study.equipment) - len(rejected)} of {len(study.equipment)} placements "
                                "ready to export", plan="PK-5"))
        for row in rejected:
            rows.append(dict(name=f"Bay {row['x'] + 1}, {row['y'] + 1}", status=PARTLY,
                             detail=row["reason"], plan="PK-5", bay=(row["x"], row["y"])))
    for f in FEATURES:
        used = f.used(study)
        if not used:
            continue
        if f.dump and package_fields.get(f.dump) == "read":
            rows.append(dict(name=f.name, status=READS, detail=f"{used} · drawn in the last game run", plan=""))
        else:
            rows.append(dict(name=f.name, status=f.status, detail=used, plan=f.plan))
    return rows


# ---- running the game -------------------------------------------------------------------------

def slug(name):
    return re.sub(r"[^a-z0-9]+", "_", name.lower()).strip("_")[:48] or "design"


def run_dir(name):
    return repo_root()/"debug_runs"/"studio_game_test"/slug(name)


LIGHT_TIMES = {"Day": 12 * 3600, "Dusk": 17 * 3600, "Night": 22 * 3600}
WARHEADS = "assets/configs/combat/warheads_v1.ron"
_WARHEAD_ID = re.compile(r'\bid\s*:\s*"([^"]+)"')


def warhead_ids(path=None):
    """Warhead ids from the game's warhead table, in file order (RON: the `id: "..."` fields)."""
    try:
        text = Path(path or repo_root()/WARHEADS).read_text(encoding="utf-8")
    except OSError:
        return ()
    text = re.sub(r"//[^\n]*", "", text)
    return tuple(dict.fromkeys(_WARHEAD_ID.findall(text)))


def strike_request(warhead, copy=None):
    """The plot's optional strike: a warhead id and, optionally, the built copy (slot index) it hits."""
    if not warhead:
        return None
    ids = warhead_ids()
    if ids and warhead not in ids:
        raise ValueError(f"Unknown warhead {warhead!r}; the game has {', '.join(ids)}")
    strike = dict(warhead=warhead)
    if copy is not None:
        if isinstance(copy, bool) or not isinstance(copy, int) or copy < 0:
            raise ValueError("Strike copy is a plot slot index (0 or more)")
        strike["copy"] = copy
    return strike


def prepare(study, name, *, time_of_day_secs=None, light_percent=100, quarter_turns=0, close=False,
            strike=None, strike_copy=None, isolated=False):
    """Write massing and the renderer's Studio package beside its plot request.

    ``strike`` is a warhead id from warheads_v1.ron (default None: no strike). The engine hits the
    built copy at plot slot ``strike_copy``, or the last built copy when it is None.
    """
    if getattr(study, "wall_finishes", ()):
        problems = study_export_extent.wall_section_problems_for_study(study)
        if problems:
            raise ValueError(problems[0]["reason"])
    strike = strike_request(strike, strike_copy)
    out = run_dir(name)
    out.mkdir(parents=True, exist_ok=True)
    if isolated:
        out = Path(tempfile.mkdtemp(prefix="run_", dir=out))
    cols = massing_columns(study)
    (out/"massing_preview.json").write_text(json.dumps(dict(
        schema_version=1, title=f"studio:{slug(name)}", presentation_only=True, sim_occupation=False,
        seed=study.surface.seed, pilot_id=study.catalog_id or "studio_design", massing_columns=cols),
        indent=2), encoding="utf-8")
    linked = study.catalog_id if study.catalog_id in catalog_rows() else None
    export_plan(study, out)
    package_path = out/"building_bays.json"
    package_bytes = package_path.read_bytes()
    package = json.loads(package_bytes)
    tiles = footprint_tiles(study)
    if "access" in package:
        package_extent = study_export_extent.extent_from_layout(package)
        package, _ = study_export_extent.canonical_layout(package, package_extent)
        package_bytes = json.dumps(package, indent=2).encode("utf-8")
        package_path.write_bytes(package_bytes)
        tiles = package_extent.tiles
    generate_maps(study.surface, size=256)["albedo"].save(out/"albedo.png")
    plot = dict(catalog_id=linked, footprint=list(tiles))
    if time_of_day_secs is None:
        time_of_day_secs = LIGHT_TIMES.get(study.sky)
    if light_percent != 100:
        plot["light_percent"] = max(0, min(200, int(light_percent)))
    if quarter_turns % 4:
        plot["quarter_turns"] = quarter_turns % 4
    if time_of_day_secs is not None:
        plot["time_of_day_secs"] = time_of_day_secs % 86_400
    if strike:
        plot["strike"] = strike
    stock = plot_stock(linked)
    if stock:
        plot["stock"] = stock
    (out/"studio_plot.json").write_text(json.dumps(plot), encoding="utf-8")
    focus = capture_focus(study, quarter_turns, close, tiles=tiles)
    if focus:
        (out/"capture_focus.txt").write_text(focus, encoding="utf-8")
    else:
        (out/"capture_focus.txt").unlink(missing_ok=True)
    expected = dict(columns=len(cols), floors_max=max(c["floors"] for c in cols),
                    floors_sum=sum(c["floors"] for c in cols), catalog_id=linked, started=time.time(),
                    package_hash=hashlib.sha256(package_bytes).hexdigest(),
                    equipment_exported=len(package.get("equipment", [])),
                    equipment_rejected=package.get("equipment_review", []), isolated=isolated)
    if linked:
        expected["placement"] = expected_plot_placement(package, plot["footprint"], quarter_turns)
        # No revision here: an unpinned row is compared with the design's current one when scored.
        expected["placement"]["catalog_id"] = linked
        if "access" in package:
            expected["placement"]["authored_access"] = {
                kind: len(package["access"][kind]) for kind in ("doors", "ties", "routes", "pads")
            }
        expected["placements"] = [
            dict(expected["placement"], slot=slot, origin=list(origin), mirror_x=False)
            for slot, origin in expected_plot_slots(tiles, quarter_turns, plot.get("approach_clearance", 0))
        ]
    (out/"expected.json").write_text(json.dumps(expected), encoding="utf-8")
    return out, expected


def command(build=False, *, artifact_dir=None, scenario=None):
    """The heavy-job command line. The massing path goes in the environment (see ``environment``)."""
    cmd = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "tools/heavy.ps1", sys.executable, "tools/sim_review/playcheck.py",
           "--scene", SCENE, "--view", "voxel", "--frame", str(CAPTURE_FRAME),
           "--ticks", str(TARGET_SIM_STEPS), "--min-secs", "20", "--secs", "300"]
    if not build:
        cmd.append("--no-build")
    if artifact_dir is not None:
        cmd.extend(("--artifact-dir", str(artifact_dir)))
    if scenario is not None:
        cmd.extend(("--scenario", str(scenario)))
    return cmd


def environment(folder, base):
    env = dict(base)
    env[MASSING_ENV] = str(Path(folder)/"massing_preview.json")
    env[PLOT_ENV] = str(Path(folder)/"studio_plot.json")
    # Keep the caller's filters, while exposing the plot's authoritative state log.
    rust_log = env.get("RUST_LOG", "")
    if not re.search(r"(?:^|,)\s*studio_plot(?:=|,|$)", rust_log):
        env["RUST_LOG"] = f"{rust_log},studio_plot=info" if rust_log else "studio_plot=info"
    focus = Path(folder)/"capture_focus.txt"
    if focus.is_file():
        env["VFX_CAPTURE_FOCUS"] = focus.read_text(encoding="utf-8").strip()
    return env


_ANSI = re.compile(r"\x1b\[[0-9;]*m")
# A tracing line: timestamp, level, then span context and the message after the module path.
_LEVEL = re.compile(r"^\S+\s+(ERROR|WARN)\s+(.*)$")
_PANIC = re.compile(r"panicked at|error\[E\d+\]|could not compile")
_TOPIC = re.compile(r"studio|massing|buildread|building|construction|site", re.I)


def log_problems(text):
    """(errors, warnings) from a game or build log: plain messages, repeats merged with a count."""
    errors, warnings = {}, {}
    for raw in text.splitlines():
        line = _ANSI.sub("", raw).strip()
        level = _LEVEL.match(line)
        if level:
            body = level.group(2)
            # Drop span context: keep what follows the last "module::path: ".
            message = re.split(r"\b[a-z_0-9]+(?:::[a-z_0-9]+)+: ", body)[-1].strip()
            if level.group(1) == "ERROR":
                errors[message] = errors.get(message, 0) + 1
            elif _TOPIC.search(body):
                warnings[message] = warnings.get(message, 0) + 1
        elif _PANIC.search(line):
            errors[line] = errors.get(line, 0) + 1

    def counted(found):
        return [m if n == 1 else f"{m} (×{n})" for m, n in found.items()]
    return counted(errors), counted(warnings)


_PLOT_POWER = re.compile(r"slot\s+([^:]+):\s+PowerLightState=(no lamp|[A-Za-z_]+)")
_PLOT_GRID = re.compile(
    r"slot\s+([^:]+):\s+grid readiness=(\w+) producer=(true|false) "
    r"available_mw=([\d.eE+-]+) demand_mw=([\d.eE+-]+) served_mw=([\d.eE+-]+) "
    r"dispatched_mw=([\d.eE+-]+) shed=(true|false)"
)
_PLOT_STRIKE = re.compile(r"strike\s+warhead=([^\s]+).*?slot\s+(\d+)\s+\(([^)]+)\).*?radius=([0-9.]+)\s+m", re.I)


def plot_diagnostics(text):
    """Extract plot-owned evidence from the info log; absent lines remain unknown."""
    power = {}
    grid = {}
    strike = None
    for raw in text.splitlines():
        line = _ANSI.sub("", raw)
        match = _PLOT_POWER.search(line)
        if match:
            power[match.group(1).strip()] = match.group(2)
        match = _PLOT_GRID.search(line)
        if match:
            slot, readiness, producer, available, demand, served, dispatched, shed = match.groups()
            grid[slot.strip()] = dict(readiness=readiness, producer=producer == "true",
                                      available_mw=float(available), demand_mw=float(demand),
                                      served_mw=float(served), dispatched_mw=float(dispatched),
                                      shed=shed == "true")
        match = _PLOT_STRIKE.search(line)
        if match:
            strike = dict(warhead=match.group(1), slot=int(match.group(2)),
                          label=match.group(3), radius_m=float(match.group(4)))
    return dict(power=power, strike=strike, grid=grid)


def grid_finding(slot, evidence):
    """Startup observation: availability is not service, and a producer needs actual dispatch."""
    available, demand, served, dispatched = (evidence[k] for k in
        ("available_mw", "demand_mw", "served_mw", "dispatched_mw"))
    readiness = evidence["readiness"]
    if readiness not in ("Available", "VariableZeroOffer"):
        status, label = PARTLY, readiness
    elif evidence["shed"]:
        status, label = PARTLY, "load shed"
    elif evidence["producer"]:
        status = READS if dispatched > 0 and served > 0 and demand > 0 else PARTLY
        label = "producer dispatch observed" if status == READS else "producer dispatch not proven"
    elif demand > 0 and served >= demand - 1e-6:
        status, label = (PARTLY, "fully served (not brownout)") if slot == "brownout" else (READS, "fully served")
    elif served > 0 and slot == "brownout":
        status, label = READS, "partial supply"
    else:
        status, label = PARTLY, "no supply" if served == 0 else "partial supply"
    return dict(status=status, name=f"Grid startup - {slot}",
                detail=f"{label}; {available:g} MW available, {served:g}/{demand:g} MW served, {dispatched:g} MW dispatched")


def clock_text(secs):
    """Seconds of the day as HH:MM."""
    secs = int(secs) % DAY_SECS
    return f"{secs // 3600:02d}:{secs % 3600 // 60:02d}"


def authored_storeys(folder):
    """Tallest authored bay in the run's package layout (building_bays.json), or None."""
    try:
        layout = json.loads((Path(folder)/"building_bays.json").read_text(encoding="utf-8"))
        return max(int(cell["floors"]) for cell in layout["cells"])
    except (OSError, ValueError, KeyError, TypeError):
        return None


def requested_time(folder):
    try:
        plot = json.loads((Path(folder)/"studio_plot.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    secs = plot.get("time_of_day_secs") if isinstance(plot, dict) else None
    return int(secs) % DAY_SECS if isinstance(secs, (int, float)) else None


def clock_finding(data, requested):
    """Compare the dump's day_clock with the plot's requested time. Returns (finding, HH:MM or None)."""
    asked = f"the run asked for {clock_text(requested)}" if requested is not None else "no time was requested"
    clock = data.get("day_clock")
    if not isinstance(clock, dict) or not isinstance(clock.get("clock_secs_of_day"), (int, float)):
        return dict(status=NOT_IN_DUMP, name="Clock",
                    detail=f"This game build writes no day_clock section; {asked}"), None
    secs = int(clock["clock_secs_of_day"]) % DAY_SECS
    reading = clock_text(secs)
    day = f" on day {clock['day']}" if isinstance(clock.get("day"), int) else ""
    if requested is None:
        return dict(status=READS, name="Clock", detail=f"Game clock reads {reading}{day}; {asked}"), reading
    late = (secs - requested) % DAY_SECS
    if late >= DAY_SECS - 60:  # the engine truncates the face reading: 18:00 can read 17:59:59
        late = 0
    if late <= CLOCK_SLACK_SECS:
        return dict(status=READS, name="Clock",
                    detail=f"Game clock reads {reading}{day}; {asked} ({late // 60} min of running since)"), reading
    offset = late if late < DAY_SECS // 2 else late - DAY_SECS
    minutes = abs(offset) // 60
    gap = f"{minutes // 60} h {minutes % 60:02d} min" if minutes >= 60 else f"{minutes} min"
    return dict(status=PARTLY, name="Clock",
                detail=f"Game clock reads {reading}{day}, {gap} {'later' if offset > 0 else 'earlier'} than "
                       f"{clock_text(requested)}: the lighting shown is not the requested time"), reading


# Older captures wrote this as "rejected" when no site showed up; it is not a refusal.
# Current ones write the outcome "not_seen" (studio_plot.rs).
_NO_SITE_REASON = "construction funnel produced no site for this request"

_IDENTITY_FIELDS = ("origin", "catalog_id", "revision", "quarter_turns", "mirror_x")
_FIELD_WORDS = dict(origin="starting tile", catalog_id="design variant", revision="design revision",
                    quarter_turns="rotation", mirror_x="mirroring", package_id="design package",
                    occupied_tiles="covered tiles", authored_access="doors and routes")


def _say(field, value):
    """One identity or pose value in the words shown to a player."""
    if field == "origin" and isinstance(value, (list, tuple)) and len(value) == 2:
        return f"starting tile ({value[0]}, {value[1]})"
    if field == "quarter_turns" and type(value) is int:
        return f"turned {value % 4 * 90} degrees"
    if field == "mirror_x" and isinstance(value, bool):
        return "mirrored" if value else "not mirrored"
    return f"{_FIELD_WORDS[field]} {value}"


def _placement_differences(row, declared):
    """Compare a site's local geometry and identity with the requested placement."""
    parts = [f"{_say(field, row.get(field))}, requested {_say(field, declared[field])}"
             for field in _IDENTITY_FIELDS if field in declared and row.get(field) != declared[field]]
    try:
        x, z = row["origin"]
        actual = [(tx - x, tz - z) for tx, tz in row["occupied_tiles"]]
        wanted = list(map(tuple, declared["occupied_tiles"]))
    except (KeyError, TypeError, ValueError):
        return parts + ["placement geometry unavailable"]
    differing = sorted(set(wanted) ^ set(actual))
    if differing:
        dx, dz = differing[0]
        state = "should be covered but is empty" if differing[0] in wanted else "is covered but should be empty"
        parts.append(f"map tile ({x + dx}, {z + dz}) {state} ({len(differing)} tile(s) differ)")
    if len(actual) != len(set(actual)):
        parts.append(f"{len(actual) - len(set(actual))} tile(s) listed twice")
    if "authored_access" in declared and row.get("authored_access") != declared["authored_access"]:
        parts.append(f"doors and routes {row.get('authored_access')}, requested {declared['authored_access']}")
    return parts


def _design_at(catalog_id, pinned=None):
    """(id, revision) the engine builds for a design: its current revision, or the pinned one.

    Mirrors resolve_placement in building_definitions.rs from the published package, never from
    the plot's requests, which are what is being checked. No variant package means revision 1.
    """
    profile = re.fullmatch(r"(.+)-p([0-9]+)", catalog_id)
    bare = profile.group(1) if profile else catalog_id
    rows = []
    if (studio_promote.package_path(bare)/"library.json").is_file():
        try:
            rows = [r for r in studio_promote.read_revisions(bare)
                    if isinstance(r, dict) and type(r.get("revision")) is int]
        except (OSError, ValueError):
            pass  # the engine also ignores an unreadable revisions.json

    def number(row):
        digits = str(row.get("profile", 1)).removeprefix("p")
        return int(digits) if digits.isdigit() and int(digits) else 1

    wanted = [r for r in rows if (r["revision"] == pinned if pinned is not None
                                  else not profile or number(r) == int(profile.group(2)))]
    live = max((r for r in wanted if r.get("status", "published") == "published"),
               key=lambda r: r["revision"], default=None)
    live = live or max((r for r in wanted if r.get("status") != "invalid"),
                       key=lambda r: r["revision"], default=None)
    if live is None:
        return catalog_id, pinned if pinned is not None else 1
    return catalog_id if profile else f"{bare}-p{number(live)}", live["revision"]


def _as_asked(row, catalog_id):
    """An expected placement at the variant and revision it must be built at.

    A row that carries a revision is pinned and keeps it; otherwise the current revision applies.
    """
    if not catalog_id or "catalog_id" not in row:  # geometry-only request: no identity to hold
        return row
    resolved, revision = _design_at(catalog_id, row.get("revision"))
    if row.get("catalog_id", catalog_id) != catalog_id:
        return dict(row, revision=revision)
    return dict(row, catalog_id=resolved, revision=revision)


def _not_seen(row):
    """True when the game saw no site for a copy and recorded no refusal (old or new capture)."""
    return row.get("outcome") == "not_seen" or (
        row.get("outcome") == "rejected" and row.get("reason") == _NO_SITE_REASON)


def _placed_elsewhere(expected_slots, outcomes, sites, package_id):
    """Slot name to the site that evidently belongs to it but stands on another starting tile.

    Only an unambiguous pair counts: one copy the game saw no site for, and one site of this
    design that no build result claims and that stands on no requested tile.
    """
    unseen = [r.get("slot") for r in outcomes if _not_seen(r)]
    claimed = [r.get("site_id") for r in outcomes]
    requested = [list(r["origin"]) for r in expected_slots if "origin" in r]
    strays = [r for r in sites if r.get("package_id") == package_id
              and type(r.get("site_id")) is int and r["site_id"] not in claimed
              and isinstance(r.get("origin"), list) and len(r["origin"]) == 2
              and r["origin"] not in requested]
    return {unseen[0]: strays[0]} if len(unseen) == 1 and len(strays) == 1 else {}


def _slot_findings(expected_slots, plot_rows, placements, package_id):
    """Join each requested slot to its commit outcome and then its measured site."""
    findings = []
    valid = bool(expected_slots) and isinstance(plot_rows, list)
    outcomes = [r for r in plot_rows if isinstance(r, dict)] if isinstance(plot_rows, list) else []
    sites = [r for r in placements if isinstance(r, dict)]
    used_ids = set()
    readable = isinstance(plot_rows, list) and len(outcomes) == len(plot_rows)
    elsewhere = _placed_elsewhere(expected_slots, outcomes, sites, package_id)
    for wanted in expected_slots:
        slot = wanted["slot"]
        rows = [r for r in outcomes if r.get("slot") == slot]
        status, detail = READS, ""
        if not rows:
            status, detail = NOT_IN_DUMP, (
                "never asked for: the plot made no request, so there is no build result" if readable
                else "missing, cause unknown: the capture has no readable build result for it")
        elif len(rows) != 1:
            status, detail = ERROR, f"this copy has {len(rows)} build results instead of one"
        else:
            outcome = rows[0]
            state = outcome.get("outcome")
            site_id = outcome.get("site_id")
            if _not_seen(outcome):
                status, site = ERROR, elsewhere.get(slot)
                if site:
                    detail = (f"placed elsewhere: site {site['site_id']} stands at "
                              f"{_say('origin', site['origin'])}, requested {_say('origin', wanted.get('origin'))}")
                else:
                    detail = "missing, cause unknown: the game saw no site and recorded no refusal"
            elif state in ("refused", "rejected", "cancelled", "fallback"):
                status, detail = ERROR, f"the build was {state}: {outcome.get('reason') or 'no reason given'}"
            elif state not in ("placed", "committed"):  # "committed": older captures
                status, detail = NOT_IN_DUMP, f"the build result is not known yet ({state})"
            elif site_id is None:
                status, detail = NOT_IN_DUMP, "the build finished but did not say which site it made"
            elif type(site_id) is not int or not 0 < site_id < 2**64:
                status, detail = ERROR, f"the build reported an unusable site number {site_id!r}"
            elif site_id in used_ids or sum(r.get("site_id") == site_id for r in outcomes) != 1:
                status, detail = ERROR, f"another copy claims the same site number {site_id}"
            else:
                used_ids.add(site_id)
                measured = [r for r in sites if type(r.get("site_id")) is int and r["site_id"] == site_id]
                if len(measured) != 1:
                    status = ERROR if measured else NOT_IN_DUMP
                    detail = f"site {site_id} was measured {len(measured)} times instead of once"
                    if not measured:
                        detail = f"missing, cause unknown: {detail}"
                else:
                    site = measured[0]
                    fields = _IDENTITY_FIELDS
                    missing_fields = [k for k in (*fields, "package_id") if outcome.get(k) is None]
                    missing_site_fields = [k for k in (*fields, "package_id", "occupied_tiles") if site.get(k) is None]
                    if "authored_access" in wanted and site.get("authored_access") is None:
                        missing_site_fields.append("authored_access")
                    differences = [f"build result says {_say(k, outcome[k])}, requested {_say(k, wanted[k])}"
                                   for k in fields if k in wanted and outcome.get(k) is not None and outcome.get(k) != wanted[k]]
                    if any(r.get("package_id") is not None and r["package_id"] != package_id for r in (outcome, site)):
                        differences.append(f"design package {outcome.get('package_id')} (build result) and "
                                           f"{site.get('package_id')} (site), requested {package_id}")
                    comparable = {k: v for k, v in wanted.items() if k not in missing_site_fields}
                    site_differences = _placement_differences(site, comparable)
                    if "placement geometry unavailable" in site_differences:
                        site_differences.remove("placement geometry unavailable")
                        if not any(k in missing_site_fields for k in ("origin", "occupied_tiles")):
                            missing_site_fields.append("valid placement geometry")
                    differences.extend(site_differences)
                    missing = []
                    if missing_fields:
                        missing.append("build result lacks " + ", ".join(_FIELD_WORDS.get(k, k) for k in missing_fields))
                    if missing_site_fields:
                        missing.append("measured site lacks " + ", ".join(_FIELD_WORDS.get(k, k) for k in missing_site_fields))
                    if differences:
                        status, detail = ERROR, f"site {site_id} does not match: " + "; ".join(differences + missing)
                    elif missing:
                        status, detail = NOT_IN_DUMP, f"site {site_id} cannot be confirmed: " + "; ".join(missing)
                    else:
                        detail = f"site {site_id} matches: " + ", ".join(
                            _say(k, site.get(k)) for k in fields)
        valid = valid and status == READS
        findings.append(dict(status=status, name="Studio placement", detail=f"The {slot} copy: {detail}"))
    expected_names = [r["slot"] for r in expected_slots]
    extra_slots = [r.get("slot") for r in outcomes if r.get("slot") not in expected_names]
    extra_sites = [r.get("site_id") for r in sites
                   if r.get("package_id") == package_id and
                   (type(r.get("site_id")) is not int or r["site_id"] not in used_ids)]
    malformed_outcomes = len(plot_rows) - len(outcomes) if isinstance(plot_rows, list) else 0
    malformed_sites = len(placements) - len(sites)
    if malformed_outcomes or malformed_sites:
        valid = False
        findings.append(dict(status=ERROR, name="Studio placement",
                             detail=f"Unreadable entries: {malformed_outcomes} build result(s), "
                                    f"{malformed_sites} measured site(s)"))
    if extra_slots or extra_sites:
        valid = False
        findings.append(dict(status=ERROR, name="Studio placement",
                             detail=f"Not requested: build results for {extra_slots}; "
                                    f"sites matching no copy {extra_sites}"))
    if expected_slots and not valid:
        missing = [r["slot"] for r in expected_slots if not any(o.get("slot") == r["slot"] for o in outcomes)]
        findings.append(dict(status=NOT_IN_DUMP if missing and not extra_slots and not extra_sites
                             and not malformed_outcomes and not malformed_sites else ERROR,
                             name="Studio placement counts",
                             detail=f"Asked for {len(expected_slots)} copies; {len(outcomes)} build result(s), "
                                    f"{sum(r.get('package_id') == package_id for r in sites)} measured site(s). "
                                    f"Copies with no result: {len(missing)} {missing}"))
    if not expected_slots:
        findings.append(dict(status=NOT_IN_DUMP, name="Studio placement",
                             detail="Plot has no requested construction copies"))
    return findings, valid


def dump_findings(data, expected, folder):
    """Findings from a parsed sim_run_dump.json. Returns (findings, extra run fields)."""
    findings = []
    catalog_id = expected.get("catalog_id")
    # Rust's studio_package_id strips a trailing numeric profile suffix.
    profile = re.fullmatch(r"(.+)-p[0-9]+", catalog_id or "")
    package_id = profile.group(1) if profile else catalog_id
    package = data.get("studio_package", {}).get(package_id, {}) if package_id else {}
    pres = data.get("presentation", {})
    got = {k: pres.get(f"massing_{k}", {}).get("max", 0) for k in ("columns", "floors_max", "studio_override")}

    # Committed Studio placements for this catalog id, matched against what prepare() requested.
    # ``cells == "read"`` is a loader-read inference: it only proves bay parity once a committed
    # site reproduces the requested mask, pose, variant and revision.
    declared = expected.get("placement")
    declared = _as_asked(declared, catalog_id) if declared else declared
    reported = data.get("studio_placements")
    placements = []
    if catalog_id and isinstance(reported, list):
        placements = [row for row in reported if isinstance(row, dict) and row.get("package_id") == package_id]

    def placement_matches(row):
        """True when a reported site reproduces the requested mask, pose, variant and revision."""
        if not declared:
            return False
        geometry = dict(declared)
        geometry["mirror_x"] = False
        return not _placement_differences(row, geometry)

    slot_findings = []
    if "placements" in expected:
        all_sites = reported if isinstance(reported, list) else []
        plot_rows = data.get("studio_plot_placements")
        wanted = [_as_asked(row, catalog_id) for row in expected["placements"]]
        slot_findings, matched = _slot_findings(wanted, plot_rows, all_sites, package_id)
    else:
        matched = len(placements) == 1 and placement_matches(placements[0])

    bay_mesh = package.get("cells") == "read" and package.get("package") != "fallback"
    storeys = (authored_storeys(folder) or expected.get("floors_max")) if bay_mesh else None
    raw_keys = ("columns", "floors_max", "floors_sum")
    raw = {k: pres.get(f"massing_source_{k}", {}).get("max") for k in raw_keys}
    raw_present = raw["columns"] is not None and raw["floors_max"] is not None
    zoom = pres.get("pixel_px_per_tile")
    collapsed = isinstance(zoom, (int, float)) and 0 < zoom < MASSING_MIN_PX_PER_TILE and got["floors_max"] == 1
    # Compare the loaded reference, not the zoom-adjusted display geometry.
    measured = raw if raw_present else got
    if not got["studio_override"]:
        findings.append(dict(status=ERROR, name="Design not loaded",
                             detail="The engine ignored the design's massing file (studio override stayed off)"))
    elif measured["columns"] != expected["columns"]:
        findings.append(dict(status=ERROR, name="Height",
                             detail=f"Engine built {int(measured['columns'])} columns; the design has {expected['columns']}"))
    elif not raw_present and collapsed and expected["floors_max"] > 1:
        findings.append(dict(status=NOT_IN_DUMP, name="Height",
                             detail="Overview LOD collapses reference columns to one floor; this capture has no pre-LOD height measurement"))
    elif measured["floors_max"] != expected["floors_max"]:
        findings.append(dict(status=ERROR, name="Height",
                             detail=f"Engine's tallest reference column is {int(measured['floors_max'])} floors; "
                                    f"the design asks for {expected['floors_max']}"))
    elif raw_present and raw["floors_sum"] is not None and "floors_sum" in expected and raw["floors_sum"] != expected["floors_sum"]:
        findings.append(dict(status=ERROR, name="Height", detail=f"Loaded reference floor sum {int(raw['floors_sum'])} differs from authored {expected['floors_sum']}"))
    elif bay_mesh and not matched:
        findings.append(dict(status=NOT_IN_DUMP, name="Height",
                             detail=f"{catalog_id} reports package bay cells, but no committed placement measured the bay mesh"))
    elif storeys:
        shell = (data.get("pixel_world") or {}).get("studio_shell_height_m")
        shell_verts = (data.get("pixel_world") or {}).get("studio_shell_vertices")
        equipment = (data.get("pixel_world") or {}).get("studio_equipment_height_m")
        equipment_verts = (data.get("pixel_world") or {}).get("studio_equipment_vertices")
        measured = (data.get("pixel_world") or {}).get("studio_packages_measured")
        if not isinstance(shell, (int, float)) or not measured:
            findings.append(dict(status=NOT_IN_DUMP, name="Height",
                                 detail=f"{catalog_id} package bay mesh loaded; authored package has up to {storeys} storeys. "
                                        f"Reference massing matches {expected['columns']} columns; rendered shell height is not independently measured."))
        else:
            findings.append(dict(status=READS, name="Height",
                                 detail=f"{catalog_id} package bay mesh loaded; authored package has up to {storeys} storeys. "
                                        f"Reference massing matches {expected['columns']} columns. "
                                        f"Rendered shell {shell:.2f} m from {int(shell_verts or 0)} vertices; "
                                        f"equipment {float(equipment or 0):.2f} m from {int(equipment_verts or 0)} vertices."))
    else:
        findings.append(dict(status=READS, name="Height",
                             detail=f"The reference massing has {expected['columns']} columns, up to "
                                    f"{expected['floors_max']} floors"))
    fields = {}
    if catalog_id:
        if not package or package.get("package") == "fallback":
            findings.append(dict(status=ERROR, name="Studio package",
                                 detail=package.get("reason", f"Engine reported no package for {catalog_id}")))
        else:
            names = dict(cells="Bay detail", emission="Emission masks", albedo="Albedo",
                         lights="Lights", door_hint="Door appearance", usage_tags="Use tags",
                         prop_hint="Painted equipment", outlets="Emitter anchors")
            statuses = dict(read=READS, ignored=MISSING, fallback=PARTLY)
            for field, label in names.items():
                state = package.get(field)
                if state not in statuses:
                    continue
                fields[field] = state
                if field == "cells" and state == "read" and not matched:
                    findings.append(dict(status=NOT_IN_DUMP, name=label,
                                         detail=f"{catalog_id} · cells read in the loader, but no committed "
                                                f"placement measured the bays"))
                else:
                    findings.append(dict(status=statuses[state], name=label, detail=f"{catalog_id} · {state}"))
    if "placements" in expected:
        findings.extend(slot_findings)
    elif declared and not placements:
        detail = (f"No committed site reported for {catalog_id}" if isinstance(reported, list)
                  else "Capture has no committed Studio placement measurements")
        findings.append(dict(status=NOT_IN_DUMP, name="Studio placement", detail=detail))
    elif declared:
        expected_tiles = sorted(map(tuple, declared["occupied_tiles"]))
        for row in placements:
            x, z = row["origin"]
            actual = sorted((tx - x, tz - z) for tx, tz in row["occupied_tiles"])
            matches = placement_matches(row)
            detail = (f"Site {row['site_id']} at ({x}, {z}), {row['catalog_id']} revision {row['revision']}, "
                      f"turns {row['quarter_turns']}, mirror {row['mirror_x']}, {len(actual)} occupied tiles")
            if not matches:
                parts = [f"Expected turns {declared['quarter_turns']} without mirroring"]
                if "catalog_id" in declared and row.get("catalog_id") != declared["catalog_id"]:
                    parts.append(f"variant {declared['catalog_id']}, reported {row.get('catalog_id')}")
                if "revision" in declared and row.get("revision") != declared["revision"]:
                    parts.append(f"revision {declared['revision']}, reported {row.get('revision')}")
                missing = sorted(set(expected_tiles) - set(actual))
                extra_tiles = sorted(set(actual) - set(expected_tiles))
                if missing or extra_tiles:
                    parts.append(f"missing local tiles {missing}, unexpected local tiles {extra_tiles}")
                detail += ". " + "; ".join(parts) + "."
            findings.append(dict(status=READS if matches else ERROR, name="Studio placement", detail=detail))
            if "authored_access" in declared:
                measured = row.get("authored_access")
                requested = declared["authored_access"]
                findings.append(dict(status=READS if measured == requested else ERROR, name="Studio access geometry",
                                     detail=f"Site {row['site_id']} attached {measured}; the package asked for {requested}"))
    if "equipment_exported" in expected:
        exported = expected["equipment_exported"]
        rejected = expected.get("equipment_rejected", [])
        if exported or rejected:
            equipment = package.get("equipment")
            loaded = equipment.get("read") if isinstance(equipment, dict) else None
            skipped = equipment.get("skipped") if isinstance(equipment, dict) else None
            detail = f"{exported} exported · {len(rejected)} rejected before export"
            if loaded is None:
                detail += " · engine count unavailable"
            else:
                detail += f" · {loaded} loaded · {skipped} skipped by engine"
            status = READS if loaded == exported and not rejected and skipped == 0 else PARTLY
            findings.append(dict(status=status, name="Process equipment", detail=detail))
            for row in rejected:
                findings.append(dict(status=PARTLY, name=f"Rejected bay {row['x'] + 1}, {row['y'] + 1}",
                                     detail=row["reason"]))
    requested = requested_time(folder)
    clock, reading = clock_finding(data, requested)
    findings.append(clock)
    # package_fields lets coverage() mark rows the engine now draws (e.g. prop_hint: "read").
    operations = data.get("studio_operations")
    samples = []
    if isinstance(operations, dict) and isinstance(operations.get("sites"), list):
        for sample in operations["sites"]:
            if (isinstance(sample, dict) and sample.get("catalog_id") == catalog_id
                    and isinstance(sample.get("tick"), int)
                    and isinstance(sample.get("ticks"), int) and sample["ticks"] > 0
                    and isinstance(operations.get("tick"), int)
                    and 0 <= operations["tick"] - sample["tick"] <= sample["ticks"]
                    and isinstance(sample.get("produced_by_tag"), dict)):
                samples.append(sample)
    return findings, dict(operations=samples, placements=placements, package_storeys=storeys,
                          clock=reading, package_fields=fields,
                          clock_requested=None if requested is None else clock_text(requested))


def read_run(folder, expected, run_log):
    """Compare the engine's dump with what the design asked for. Returns dict(findings, capture)."""
    root = repo_root()
    findings = []
    extra = dict(package_storeys=None, clock=None, clock_requested=None, package_fields={},
                 plot_power={}, plot_strike=None, plot_grid={})
    text = run_log or ""
    isolated = expected.get("isolated", False)
    game_log = folder/"game.log" if isolated else root/"debug_runs"/"sim_review"/"playcheck_run.log"
    if game_log.is_file() and game_log.stat().st_mtime >= expected["started"]:
        text += "\n" + game_log.read_text(encoding="utf-8", errors="replace")
        if not isolated:
            shutil.copy2(game_log, folder/"game.log")
    errors, warnings = log_problems(text)
    diagnostics = plot_diagnostics(text)
    extra["plot_power"] = diagnostics["power"]
    extra["plot_strike"] = diagnostics["strike"]
    extra["plot_grid"] = diagnostics["grid"]
    for slot, evidence in diagnostics["grid"].items():
        findings.append(grid_finding(slot, evidence))
    for slot, state in diagnostics["power"].items():
        status = READS
        if slot == "served" and state != "powered":
            status = PARTLY if state == "no lamp" else ERROR
        elif slot == "brownout" and state != "short":
            status = PARTLY  # load shedding or no consumer lamp is not an observed brownout
        findings.append(dict(status=status, name=f"Power · {slot}",
                             detail=f"Studio plot reports PowerLightState={state}"))
    if diagnostics["strike"] is not None:
        strike = diagnostics["strike"]
        findings.append(dict(status=READS, name="Strike",
                             detail=f"{strike['warhead']} hit slot {strike['slot']} ({strike['label']}); "
                                    f"radius {strike['radius_m']:g} m"))
    elif (Path(folder) / "studio_plot.json").is_file():
        try:
            requested_strike = json.loads((Path(folder) / "studio_plot.json").read_text(encoding="utf-8")).get("strike")
        except (OSError, ValueError, TypeError):
            requested_strike = None
        if requested_strike:
            findings.append(dict(status=NOT_IN_DUMP, name="Strike",
                                 detail="A strike was requested, but no studio_plot strike log was found; outcome unknown"))
    for message in errors[:6]:
        findings.append(dict(status=ERROR, name="Engine error", detail=message[:240]))
    for message in warnings[:6]:
        findings.append(dict(status=PARTLY, name="Engine warning", detail=message[:240]))
    dump = folder/"sim_run_dump.json" if isolated else root/"debug_runs"/"sim_run_dump.json"
    if not dump.is_file() or dump.stat().st_mtime < expected["started"]:
        findings.append(dict(status=ERROR, name="No result",
                             detail="The game wrote no fresh dump: it did not reach the simulation. See game.log"))
    else:
        data = json.loads(dump.read_text(encoding="utf-8"))
        hash_expected = expected.get("package_hash")
        package_path = folder/"building_bays.json"
        changed = hash_expected and (not package_path.is_file()
                                     or hashlib.sha256(package_path.read_bytes()).hexdigest() != hash_expected)
        wrong_scene = isolated and (data.get("launch") or {}).get("test_scene") != "StudioPlot"
        if changed or wrong_scene:
            findings.append(dict(status=ERROR, name="Run mismatch",
                                 detail="The package changed during the run." if changed
                                 else "The saved dump does not identify the Studio plot."))
        else:
            found, extra = dump_findings(data, expected, folder)
            findings += found
        if not isolated:
            shutil.copy2(dump, folder/"sim_run_dump.json")
    capture = folder/"game_capture.png" if isolated else root/"debug_runs"/"captures"/"tactical_rtt_live.png"
    shot = None
    if capture.is_file() and capture.stat().st_mtime >= expected["started"]:
        shot = folder/"game_capture.png"
        if not isolated:
            shutil.copy2(capture, shot)
    elif not any(f["status"] == ERROR for f in findings):
        findings.append(dict(status=PARTLY, name="No picture", detail="The game did not save a capture"))
    return dict(findings=findings, capture=shot, **extra)


def report(name, study, rows, run=None):
    """Markdown report for the run folder and the clipboard (engine gap notes for the board)."""
    lines = [f"# Studio game test · {name}", "",
             f"{study.width*4} × {study.depth*4} m · {len(study.heights())} bays · catalog "
             f"{study.catalog_id or '(not linked)'}", "", "## What the engine reads", ""]
    for r in rows:
        lines.append(f"- **{r['name']}** · {r['status']} · {r['detail']}" + (f" · plan {r['plan']}" if r.get("plan") else ""))
    if run:
        lines += ["", "## Game run", ""]
        for f in run["findings"]:
            lines.append(f"- **{f['name']}** · {f['status']} · {f['detail']}")
    gaps = [r for r in rows if r["status"] == MISSING]
    if gaps:
        lines += ["", "## Engine gaps this design hits", ""]
        lines += [f"- {r['name']} ({r['detail']}) → {r['plan']}" for r in gaps]
    return "\n".join(lines) + "\n"


# ---- PAR-0 asymmetric refinery fixture --------------------------------------------------------
# Canonical design: 14 x 11 occupied bays padded to 16 x 12 (4 x 3 tiles), shifted by ``offset``
# into a larger lot. Mirrored by tools/mcp/python/tests/fixtures/par0_refinery_v1.json for the
# Rust lane. Coordinates below are canonical package bays before the offset.
PAR0_NOTCH = {(x, y) for x in range(8, 12) for y in range(0, 4)}
PAR0_COURT = ({(x, y) for x in range(4, 8) for y in range(4, 8)}
              | {(x, y) for x in range(8, 10) for y in range(5, 8)}
              | {(x, 8) for x in range(4, 10)})
PAR0_WING = {(x, y) for x in range(12, 14) for y in range(8, 12)}
PAR0_TANK = "bullet_tank"


def par0_refinery_bays():
    """Built canonical bays: row y = 0 stays empty (rear padding), x 14-15 pad the east wing."""
    main = {(x, y) for y in range(1, 12) for x in range(12)} - PAR0_NOTCH - PAR0_COURT
    return sorted(main | PAR0_WING, key=lambda p: (p[1], p[0]))


def par0_refinery_study(offset=(1, 0), lot=(19, 13)):
    """L-shaped refinery lot for PAR-0 (plan_artist_parity_v2.md, "Ordered integration" item 1).

    Fully empty interior tile (1, 1); mixed courtyard tiles (2, 1), (1, 2), (2, 2); a mixed east
    wing tile (3, 2); a primary street door; a quarter-turned bullet tank crossing the tile boundary
    x = 8; a second identical tank; a vessel finish; a roof stack with one outlet; blank lot margins.
    """
    from .design_study import Study

    ox, oy = offset
    if ox < 0 or oy < -1 or lot[0] < 14 + ox or lot[1] < 12 + oy:
        raise ValueError("The PAR-0 building needs 14 x 11 bays inside the lot")
    at = lambda x, y: (x + ox, y + oy)
    return Study(shape="Custom", width=lot[0], depth=lot[1], floors=2, density=0, occupancy=0,
                 catalog_id="industrial_fuel_refinery",
                 edits=tuple((*at(x, y), 2) for x, y in par0_refinery_bays()),
                 features=((*at(5, 11), "Door"),), primary_door=at(5, 11),
                 equipment=((*at(6, 8), PAR0_TANK, 1), (*at(9, 5), PAR0_TANK, 0),
                            (*at(1, 1), "stack_chimney_1u", 0)),
                 finishes=((*at(6, 8), PAR0_TANK, "paint_white_vessel_01"),))


# ---- refinery outage study: the artist's Fuel-refinery project plus twin hydrocrackers ----------
# The saved project (no hydrocracker, lot full) is copied, widened east by an open yard strip, and
# two hydrocrackers are placed there. The saved project file is never written.
REFINERY_PROJECT = "assets/staging/artist_studio/Building/Fuel-refinery-e39cac92/project.json"
OUTAGE_YARD_BAYS = 9
OUTAGE_HYDROCRACKERS = ((1, 1), (1, 6))  # (x, y) from the yard strip's west edge, turn 0


def refinery_outage_study(project=REFINERY_PROJECT):
    """The artist's refinery with two hydrocrackers in a new east yard strip (outage scenario)."""
    from dataclasses import replace
    from .design_study import read_project

    study = read_project(repo_root()/project)[0]
    west = study.width
    yard = tuple((x, y, 0) for y in range(study.depth) for x in range(west, west + OUTAGE_YARD_BAYS))
    study = replace(study, width=west + OUTAGE_YARD_BAYS, edits=study.edits + yard)
    for dx, y in OUTAGE_HYDROCRACKERS:
        study = study_equipment.place(study, west + dx, y, "hydrocracker", 0)
    return study
