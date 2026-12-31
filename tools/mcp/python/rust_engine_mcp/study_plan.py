"""Bay-level authoring and export. Coordinates are local, not simulation tile IDs."""
from dataclasses import asdict, replace
from functools import lru_cache
from uuid import uuid4
import json

from PIL import Image

import re

from .study_geometry import (bays, entrance_sides, resolved_features, emission_scale, FEATURE_TYPES, SIDES,
                             assign_tiers, connector_kind, connector_refusal, connector_row, connector_rows,
                             PIN_KEYS, pinned_connector_problem, run_bays)
from .study_wall_finish import SIGN_ATLAS_NAME, sign_atlas, wall_section_rows
from .design_study import ZONES, YARD_FILLS, Study, StudyAccess
from .study_preview import AIMED, LIGHT_KINDS, LIGHT_TYPES, TUNING_DEFAULT, default_light, light_tuning
from .paths import repo_root
from . import study_equipment


DOOR_MODULES = {
    "Service":"door_concrete_service_1u", "Warehouse":"door_warehouse",
    "Shop":"door_double_shop", "Brick entry":"door_brick_residential_1u",
    "Garage":"door_garage", "Factory":"door_factory", "Residential":"door_residential",
    "Industrial gate":"door_gate_industrial",
}
PROP_MODULES = {"Vent":"prop_vent","Smokestack":"stack_chimney_1u","Tank":"prop_tank",
                "AC":"prop_ac","Transformer":"prop_transformer"}


def _rows(mapping):
    return tuple((x,y,value) for (x,y),value in sorted(mapping.items()))


def _street_frontage(heights, point, face):
    return face == 1 and point[1] == max((y for _, y in heights), default=-1)


def access_id(kind):
    return f"{kind}_{uuid4().hex}"


def enable_access(study):
    if study.access is not None:
        return study
    entries = entrance_sides(study.heights(), asdict(study))
    doors = tuple((access_id("door"), x, y, f) for (x,y), f in sorted(entries.items()))
    primary = next((i for i,x,y,f in doors if (x,y) == study.primary_door), "")
    return replace(study, doors=tuple((x,y,f) for _,x,y,f in doors),
                   access=StudyAccess(doors=doors, primary_door_id=primary))


def access_layout(study):
    """Return the v1 access projection in lot coordinates, or None for legacy drafts."""
    a = study.access
    if a is None:
        return None
    span = door_module_span(study.door) or 0
    spans, _ = door_spans(study, span) if span > 0 else ({}, [])
    doors = []
    for ident, x, y, face in a.doors:
        cells = spans.get((x,y))
        if not cells:
            continue
        first = min(cells, key=lambda p: (p[1],p[0]) if face in (0,2) else (p[0],p[1]))
        doors.append(dict(id=ident, x=first[0], y=first[1], face=face, span=span,
                          primary=ident == a.primary_door_id))
    return dict(version=1, lot=[0,0,study.width,study.depth], doors=doors,
                ties=[dict(id=i,x=x,y=y,face=f,service=s,primary=p) for i,x,y,f,s,p in a.ties],
                routes=[dict(id=i,tie_id=t,target_id=d,cells=[list(p) for p in cells])
                        for i,t,d,cells in a.routes],
                pads=[dict(id=i,kind=k,cells=[list(p) for p in cells]) for i,k,cells in a.pads],
                reserved_open=[list(p) for p in a.reserved_open])


def _access_analysis(study):
    """One pass over an authored access block: blocking geometry errors and the verdict.

    Returns ``(errors, status)``. ``errors`` blocks placement (invalid geometry). ``status`` is the
    non-blocking connectivity verdict the artist and game read: a door or pad without a route is
    "road absent" (unconnected), resolved by the game's road authority, never a fabricated link.
    """
    a = study.access
    if a is None:
        return [], None
    layout = access_layout(study)
    heights = study.heights()
    occupied = set(heights) | _equipment_cells(study)
    pools = {(x,y) for x in range(study.width) for y in range(study.depth)
             if {(i,j): f for i,j,f in study.yard}.get((x,y), study.courtyard) == "Pool"}
    inside = lambda p: 0 <= p[0] < study.width and 0 <= p[1] < study.depth
    ids = [r[0] for rows in (a.doors,a.ties,a.routes,a.pads) for r in rows]
    errors = []
    if len(ids) != len(set(ids)) or any(not i for i in ids):
        errors.append("Access IDs must be unique and nonempty.")
    if len(layout["doors"]) != len(a.doors):
        errors.append("A door has a blocked or missing span.")
    if a.primary_door_id and a.primary_door_id not in {r[0] for r in a.doors}:
        errors.append("Primary door is missing.")
    if sum(bool(r[-1]) for r in a.ties) > 1:
        errors.append("Choose at most one primary road tie.")
    ties = {}
    door_faces = {(d["x"]+i*(0 if d["face"] in (0,2) else 1),
                   d["y"]+i*(1 if d["face"] in (0,2) else 0),d["face"])
                  for d in layout["doors"] for i in range(d["span"])}
    for i,x,y,f,service,_ in a.ties:
        if f not in range(4) or service not in ("pedestrian","vehicle"):
            errors.append(f"Invalid tie {i}.")
            continue
        dx,dy = SIDES[f]
        coincident = (x,y,f) in door_faces
        if not inside((x,y)) or inside((x+dx,y+dy)) or ((x,y) in occupied | pools and not coincident):
            errors.append(f"Tie {i} must be on a clear lot edge.")
        ties[i] = (x,y)
    targets = {}
    for d in layout["doors"]:
        dx,dy = SIDES[d["face"]]
        tx,ty = (0,1) if dx else (1,0)
        targets[d["id"]] = {(d["x"]+i*tx+dx,d["y"]+i*ty+dy) for i in range(d["span"])}
    pad_used = set()
    for i,kind,cells in a.pads:
        c = set(cells)
        reached = set()
        stack = list(c)[:1]
        while stack:
            p = stack.pop()
            if p in reached:
                continue
            reached.add(p)
            stack.extend((p[0]+dx,p[1]+dy) for dx,dy in SIDES if (p[0]+dx,p[1]+dy) in c-reached)
        if (kind not in ("parking","loading") or not c or len(c) != len(cells) or reached != c
                or c & (occupied | pools | pad_used) or any(not inside(p) for p in c)):
            errors.append(f"Pad {i} must be connected, clear and disjoint.")
        pad_used.update(c)
        targets[i] = {(x+dx,y+dy) for x,y in c for dx,dy in SIDES} - c
    linked = set()
    used_ties = set()
    for i,t,d,cells in a.routes:
        if t not in ties or d not in targets:
            errors.append(f"Route {i} has a missing tie or target.")
            continue
        if cells:
            valid = (cells[0] == ties[t] and cells[-1] in targets[d]
                     and all(inside(p) and p not in occupied | pools | pad_used for p in cells)
                     and all(abs(p[0]-q[0])+abs(p[1]-q[1]) == 1 for p,q in zip(cells,cells[1:])))
        else:
            tie = next(r for r in a.ties if r[0] == t)
            door = next((r for r in layout["doors"] if r["id"] == d), None)
            valid = False
            if door and tie[3] == door["face"]:
                dx,dy = SIDES[door["face"]]
                tx,ty = (0,1) if dx else (1,0)
                valid = any((tie[1],tie[2]) == (door["x"]+j*tx, door["y"]+j*ty)
                            for j in range(door["span"]))
        if not valid:
            errors.append(f"Route {i} must connect the tie to the target through clear adjacent bays.")
        else:
            linked.add(d)
            used_ties.add(t)
    if any(not inside(p) or p in occupied | pools for p in a.reserved_open):
        errors.append("Reserved open bays must be clear and inside the lot.")

    # Non-blocking verdict: "road absent" for an otherwise valid door/pad, a tie with no path,
    # an approach that stands on a built or wet bay, and the usable bay count of each service area.
    blocked = []
    for d in layout["doors"]:
        dx,dy = SIDES[d["face"]]
        tx,ty = (0,1) if dx else (1,0)
        approach = {(d["x"]+i*tx+dx, d["y"]+i*ty+dy) for i in range(d["span"])}
        if any(inside(p) and p in occupied | pools for p in approach):
            blocked.append(d["id"])
    door_ids = [r[0] for r in a.doors]
    pad_ids = [r[0] for r in a.pads]
    tie_ids = [r[0] for r in a.ties]
    status = dict(
        connected_doors=sorted(d for d in door_ids if d in linked),
        unconnected_doors=sorted(d for d in door_ids if d not in linked),
        connected_pads=sorted(d for d in pad_ids if d in linked),
        unconnected_pads=sorted(d for d in pad_ids if d not in linked),
        unused_ties=sorted(t for t in tie_ids if t not in used_ties),
        blocked_doors=blocked,
        pads=[dict(id=i, kind=k, bays=len(cells)) for i,k,cells in a.pads],
        reserved_open=[list(p) for p in a.reserved_open],
    )
    return errors, status


def access_problems(study):
    """Blocking access geometry errors. Road connectivity is a separate, non-blocking verdict."""
    return _access_analysis(study)[0]


def access_status(study):
    """Non-blocking connectivity verdict: blocked/unconnected doors, unused ties, pad bay counts."""
    return _access_analysis(study)[1]


def _equipment_cells(study):
    if not study.equipment:
        return set()
    _, pieces = study_equipment.library()
    occupied = set()
    for x, y, pid, turn in study.equipment:
        if pid not in pieces:
            raise ValueError(f"Restore missing kit {pid} before changing the plan.")
        occupied.update(study_equipment.cells(pieces[pid], x, y, turn))
    return occupied


def access_cells(access):
    if access is None:
        return set()
    cells = {(x,y) for _,x,y,_ in access.doors}
    cells.update((x,y) for _,x,y,*_ in access.ties)
    cells.update(access.reserved_open)
    for row in (*access.routes, *access.pads):
        cells.update(row[-1])
    return cells


def crop_access(access, inside, ox, oy):
    if access is None:
        return None
    shift = lambda p: (p[0]-ox,p[1]-oy)
    doors = tuple((i,x-ox,y-oy,f) for i,x,y,f in access.doors if inside(x,y))
    ties = tuple((i,x-ox,y-oy,f,s,p) for i,x,y,f,s,p in access.ties if inside(x,y))
    pads = tuple((i,k,tuple(map(shift,c))) for i,k,c in access.pads if all(inside(*p) for p in c))
    targets = {r[0] for r in (*doors,*pads)}
    tie_ids = {r[0] for r in ties}
    routes = tuple((i,t,d,tuple(map(shift,c))) for i,t,d,c in access.routes
                   if t in tie_ids and d in targets and all(inside(*p) for p in c))
    return replace(access, doors=doors, ties=ties, pads=pads, routes=routes,
                   primary_door_id=access.primary_door_id if access.primary_door_id in targets else "",
                   reserved_open=tuple(shift(p) for p in access.reserved_open if inside(*p)))


def origin_name(study):
    """Shape a Custom conversion came from, kept so the artist can regenerate it explicitly."""
    return study.shape_name or (study.shape if study.shape != "Custom" else "")


def resize_lot(study, width, depth):
    """Resize at a fixed origin without re-evaluating the procedural footprint."""
    if (width, depth) == (study.width, study.depth):
        return study
    old = study.heights()
    result = replace(study, width=width, depth=depth, shape="Custom", shape_name=origin_name(study), edits=_rows(old))
    occupied = set(old) | _equipment_cells(study)
    occupied.update(access_cells(study.access))
    if study.primary_door is not None:
        occupied.add(study.primary_door)
    for layer in (study.features, study.zones, study.lights, study.finishes, study.wall_finishes, study.doors or ()):
        occupied.update((row[0], row[1]) for row in layer)
    occupied.update((x, y) for x, y, fill in study.yard if fill != "Ground")
    occupied.update(study.locks)
    # Connector runs occupy every bay their polyline crosses, so a shrink refuses over one.
    for _, _, points, *_ in study.connectors:
        occupied.update(run_bays(points))
    # Older projects can carry positive edits beyond the old boundary. Do not
    # resurrect them on expansion or silently discard them on conversion.
    occupied.update((x, y) for x, y, h in study.edits if h and (x >= study.width or y >= study.depth))
    for x, y in sorted(occupied):
        if x >= min(width, study.width) or y >= min(depth, study.depth):
            raise ValueError(f"Move or clear the item at bay {x+1},{y+1} before resizing.")
    yard = {(x, y): fill for x, y, fill in study.yard if x < width and y < depth}
    if study.courtyard != "Ground":
        for y in range(depth):
            for x in range(width):
                if x >= study.width or y >= study.depth:
                    yard[x, y] = "Ground"
    return replace(result, yard=_rows(yard))


def _window(width, depth, ox=0, oy=0):
    return lambda x, y: ox <= x < ox + width and oy <= y < oy + depth


def _clipped_pieces(study, width, depth, ox=0, oy=0):
    """{(x, y, piece_id): full rotated span} for every piece not wholly inside the kept window."""
    inside = _window(width, depth, ox, oy)
    pieces = study_equipment.library()[1] if study.equipment else {}
    out = {}
    for x, y, pid, turn in study.equipment:
        span = study_equipment.cells(pieces[pid], x, y, turn) if pid in pieces else [(x, y)]
        if not all(inside(*c) for c in span):
            out[x, y, pid] = span
    return out


def lot_clips(study, width, depth, ox=0, oy=0):
    """Every authored object a resize to width x depth (kept window at ox, oy) would cut.

    Each row is dict(kind, x, y, label, cells). Equipment lists its full rotated span, and
    finishes on a clipped piece go with it. Rows are sorted by kind, then (y, x).
    """
    inside = _window(width, depth, ox, oy)
    out = lambda x, y: not inside(x, y)
    heights = study.heights()
    rows = [dict(kind="bay", x=x, y=y, label=f"{h} floors", cells=[(x, y)])
            for (x, y), h in heights.items() if out(x, y)]
    if study.access is not None:
        a = study.access
        for kind, objects in (("road tie", [((x,y),) for _,x,y,*_ in a.ties]),
                              ("access path", [r[-1] for r in a.routes]),
                              ("service area", [r[-1] for r in a.pads]),
                              ("reserved open", [((x,y),) for x,y in a.reserved_open])):
            for cells in objects:
                if cells and any(out(*p) for p in cells):
                    x,y = cells[0]
                    rows.append(dict(kind=kind,x=x,y=y,label=kind,cells=list(cells)))
    lost = _clipped_pieces(study, width, depth, ox, oy)
    rows += [dict(kind="equipment", x=x, y=y, label=study_equipment.piece_label(pid), cells=span)
             for (x, y, pid), span in sorted(lost.items())]
    rows += [dict(kind="equipment finish", x=x, y=y, label=mat, cells=[(x, y)])
             for x, y, pid, mat in study.finishes if (x, y, pid) in lost]
    for kind, layer in (("feature", study.features), ("use tag", study.zones),
                        ("light", study.lights), ("yard", study.yard)):
        for row in layer:
            x, y, name = row[0], row[1], row[2]
            if out(x, y) and not (kind == "yard" and name == "Ground"):
                state = "" if kind == "yard" or (x, y) in heights else "inactive "
                rows.append(dict(kind=state + kind, x=x, y=y, label=name, cells=[(x, y)]))
    rows += [dict(kind="wall finish", x=x, y=y, label=f"storey {z+1} face {side}", cells=[(x, y)])
             for x, y, z, side, _ in study.wall_finishes if out(x, y)]
    rows += [dict(kind="door", x=x, y=y, label=f"face {face}", cells=[(x, y)])
             for x, y, face in study.doors or () if out(x, y)]
    rows += [dict(kind="lock", x=x, y=y, label="locked bay", cells=[(x, y)]) for x, y in study.locks if out(x, y)]
    rows += [dict(kind="inactive edit", x=x, y=y, label=f"{h} floors", cells=[(x, y)])
             for x, y, h in study.edits if h and out(x, y) and (x, y) not in heights]
    lost_ids = {iid for iid, x, y, pid, _ in study.equipment_ids if (x, y, pid) in lost}
    for kind, _, points, *pins in study.connectors:
        if any(out(*p) for p in points) or pins and any(pin[0] in lost_ids for pin in pins[0]):
            x, y = int(points[0][0]), int(points[0][1])
            rows.append(dict(kind="connector", x=x, y=y, label=f"{kind} run",
                             cells=[list(p) for p in points]))
    if study.primary_door is not None and out(*study.primary_door):
        rows.append(dict(kind="primary door", x=study.primary_door[0], y=study.primary_door[1],
                         label="primary entrance", cells=[study.primary_door]))
    return sorted(rows, key=lambda r: (r["kind"], r["y"], r["x"], r["label"]))


def clip_summary(rows, limit=12):
    """Plain removal list for a crop dialog."""
    lines = [f"{r['kind']} {r['label']} at bay {r['x']+1},{r['y']+1}" for r in rows[:limit]]
    if len(rows) > limit:
        lines.append(f"... and {len(rows) - limit} more")
    return "\n".join(lines)


def reposition_offset(study, width, depth):
    """Smallest (ox, oy) shift that keeps every object inside width x depth, else None."""
    if width >= study.width and depth >= study.depth:
        return None
    for oy in range(max(0, study.depth - depth) + 1):
        for ox in range(max(0, study.width - width) + 1):
            if (ox or oy) and not lot_clips(study, width, depth, ox, oy):
                return ox, oy
    return None


def _shift(rows, dx, dy):
    return tuple((r[0] + dx, r[1] + dy, *r[2:]) for r in rows)


def crop_lot(study, width, depth, ox=0, oy=0):
    """Explicit crop: drop every row from lot_clips, shift the window to the origin, resize.

    One result, so the Studio records one undo step. Regrowth starts empty. Refuses an empty
    building and any crop that leaves a kept piece newly unplaceable (split support, blocked door).
    """
    from .study_instances import reconcile

    study = reconcile(study)
    inside = _window(width, depth, ox, oy)
    keep = lambda rows: _shift(tuple(r for r in rows if inside(r[0], r[1])), -ox, -oy)
    lost = _clipped_pieces(study, width, depth, ox, oy)
    equipment = tuple(r for r in study.equipment if r[:3] not in lost)
    kept = {r[:3] for r in equipment}
    equipment_ids = tuple((iid, x - ox, y - oy, pid, turn) for iid, x, y, pid, turn in study.equipment_ids
                          if (x, y, pid) in kept)
    kept_ids = {row[0] for row in equipment_ids}
    heights = {(x - ox, y - oy): h for (x, y), h in study.heights().items() if inside(x, y)}
    if not heights:
        raise ValueError(f"Cropping to {width} × {depth} bays leaves no floors. Keep at least one bay.")
    door = study.primary_door
    door = (door[0] - ox, door[1] - oy) if door is not None and inside(*door) else None
    lost_ids = {iid for iid, x, y, pid, _ in study.equipment_ids if (x, y, pid) in lost}
    connectors = tuple((kind, tier, tuple((x - ox, y - oy) for x, y in points), *pins)
                       for kind, tier, points, *pins in study.connectors
                       if all(inside(x, y) for x, y in points)
                       and not (pins and any(pin[0] in lost_ids for pin in pins[0])))
    trimmed = replace(study, width=min(width, study.width - ox), depth=min(depth, study.depth - oy),
                      shape="Custom", shape_name=origin_name(study), edits=_rows(heights), primary_door=door,
                      access=crop_access(study.access, inside, ox, oy),
                      doors=None if study.doors is None else keep(study.doors),
                      features=keep(study.features), zones=keep(study.zones), lights=keep(study.lights),
                      yard=keep(study.yard), wall_finishes=keep(study.wall_finishes),
                      locks=tuple((x - ox, y - oy) for x, y in study.locks if inside(x, y)),
                      equipment=keep(equipment), finishes=keep(tuple(f for f in study.finishes if f[:3] in kept)),
                      equipment_ids=equipment_ids,
                      instance_finishes=tuple(f for f in study.instance_finishes if f[0] in kept_ids),
                      connectors=connectors)
    if door is not None and not _street_frontage(heights, door, 1):
        trimmed = replace(trimmed, primary_door=None)
    before = {(r["x"] - ox, r["y"] - oy, r["piece_id"]) for r in study_equipment.review(study)}
    broken = [r for r in study_equipment.review(trimmed) if (r["x"], r["y"], r["piece_id"]) not in before]
    if broken:
        r = broken[0]
        raise ValueError(f"Crop would break {study_equipment.piece_label(r['piece_id'])} at bay "
                         f"{r['x']+1},{r['y']+1}: {r['reason']}")
    return resize_lot(trimmed, width, depth)


def protect_paint(source, candidate):
    """Keep painted doors, features and use tags on built bays and painted yard bays open."""
    old, new = source.heights(), candidate.heights()
    edits = {(x, y): h for x, y, h in candidate.edits}
    for point in source.locks:
        if old.get(point, 0) != new.get(point, 0):
            edits[point] = old.get(point, 0)
    for x, y, _ in (*source.features, *source.zones):
        if (x, y) in old and (x, y) not in new:
            edits[x, y] = old[x, y]
    if source.doors is not None:
        for (x, y), face in entrance_sides(old, asdict(source)).items():
            if (x, y) not in new:
                edits[x, y] = old[x, y]
            dx, dy = SIDES[face]
            if (x + dx, y + dy) in new:
                edits[x + dx, y + dy] = 0
    for x, y, fill in source.yard:
        if fill != "Ground" and (x, y) not in old and (x, y) in new:
            edits[x, y] = 0
    if edits == {(x, y): h for x, y, h in candidate.edits}:
        return candidate
    result = replace(candidate, edits=_rows(edits))
    result.heights()
    return result


def locked_only(study):
    """The study with only the pieces (and finishes) that touch a locked bay."""
    if not study.locks or not study.equipment:
        return replace(study, equipment=(), finishes=())
    pieces = study_equipment.library()[1]
    locks = set(study.locks)
    keep = tuple(r for r in study.equipment
                 if r[2] in pieces and locks.intersection(study_equipment.cells(pieces[r[2]], r[0], r[1], r[3])))
    kept = {r[:3] for r in keep}
    return replace(study, equipment=keep, finishes=tuple(f for f in study.finishes if f[:3] in kept))


def toggle_lock(study, x, y):
    locks = set(study.locks) ^ {(x, y)}
    return replace(study, locks=tuple(sorted(locks, key=lambda p: (p[1], p[0]))))


def connector_truck_lanes(study):
    access = study.access
    if access is None:
        return set()
    lanes = {(x, y) for _, x, y, _, service, _ in access.ties if service == "vehicle"}
    vehicle_ties = {row[0] for row in access.ties if row[4] == "vehicle"}
    for _, tie_id, _, cells in access.routes:
        if tie_id in vehicle_ties:
            lanes.update(cells)
    for _, kind, cells in access.pads:
        if kind == "loading":
            lanes.update(cells)
    return lanes


def place_connector(study, kind, points, pins=None):
    """Commit the selected port pins and resolve the run tier against its crossings."""
    from .study_instances import reconcile

    kind = connector_kind(kind)
    if kind is None:
        raise ValueError("Choose one of the five connector kinds: pipe run, pipe rack, conveyor, rail spur or cable.")
    pts = tuple((float(x), float(y)) for x, y in points)
    if not 2 <= len(pts) <= 64:
        raise ValueError("A connector needs between 2 and 64 points.")
    rows = [connector_row(row) for row in study.connectors]
    rows.append(dict(kind=kind, tier=0, points=[list(p) for p in pts]))
    tier = assign_tiers(rows)[-1]["tier"]
    connector = (kind, tier, pts)
    if pins is not None:
        study = reconcile(study)
        connector += (tuple(pins),)
    result = replace(study, connectors=(*study.connectors, connector))
    if pins is not None:
        export_connectors(result)
    return result


def export_connectors(study, equipment=None):
    """Keep legacy runs and refuse invalid pins before any package files are written."""
    rows = [connector_row(row) for row in study.connectors]
    if any("pins" in row for row in rows):
        if equipment is None:
            equipment = study_equipment.export_rows(study, PROP_MODULES)
        # A pinned ID must already be assigned at the exact authored placement. A legacy
        # identity recovered by reconcile(), or an ID synthesized for a painted prop, cannot bind it.
        published = {(r["instance_id"], r["x"], r["y"], r["piece_id"], r["turn"]) for r in equipment}
        authored = {tuple(row) for row in study.equipment}
        accepted = [row for row in study.equipment_ids if row in published and row[1:] in authored]
        validate_layout_connector_pins(dict(connectors=rows, equipment=equipment, width=study.width, depth=study.depth),
                                       authored_ids={row[0] for row in accepted})
        for i, (kind, _, points, *pins) in enumerate(study.connectors, 1):
            if not pins:
                continue
            problem = connector_refusal(points, study_equipment.door_approaches(study), connector_truck_lanes(study))
            if problem:
                raise ValueError(f"Connector {i}: {problem}")
    return connector_rows(rows, study.width, study.depth)


def validate_layout_connector_pins(layout, *, authored_ids=None):
    """Pre-install check for pin identity, package geometry and kit compatibility."""
    runs = [(i, row) for i, row in enumerate(layout.get("connectors") or (), 1)
            if isinstance(row, dict) and "pins" in row]
    if not runs:
        return
    equipment = layout.get("equipment") or ()
    by_id = {}
    for row in equipment:
        if isinstance(row, dict) and isinstance(row.get("instance_id"), str):
            by_id.setdefault(row["instance_id"], []).append(row)
    pieces = study_equipment.library()[1]
    width, depth = layout["width"], layout["depth"]
    for i, row in runs:
        if i > 200 or not connector_rows([row], width, depth):
            raise ValueError(f"Connector {i}: invalid connector geometry.")
        if (not isinstance(row["pins"], (list, tuple)) or len(row["pins"]) != 2
                or any(not isinstance(pin, dict) or pin.keys() != set(PIN_KEYS)
                       or any(not isinstance(value, str) or not value.strip() for value in pin.values())
                       for pin in row["pins"])):
            raise ValueError(f"Connector {i}: expected two ordered endpoint pins.")
        pins = tuple(tuple(pin[key] for key in PIN_KEYS) for pin in row["pins"])
        accepted = set()
        for iid, pid, _ in pins:
            matches = by_id.get(iid, ())
            if len(matches) != 1 or matches[0].get("piece_id") != pid or authored_ids is not None and iid not in authored_ids:
                raise ValueError(f"Connector {i}: stale or ambiguous equipment instance {iid!r}.")
            x, y, turn = (matches[0].get(key) for key in ("x", "y", "turn"))
            if any(type(v) is not int for v in (x, y, turn)) or not (0 <= x < width and 0 <= y < depth and 0 <= turn < 4):
                raise ValueError(f"Connector {i}: invalid placement for instance {iid!r}.")
            accepted.add((iid, x, y, pid, turn))
        endpoints = study_equipment.connector_endpoints(accepted, pieces)
        problem = pinned_connector_problem(row["kind"], row["points"], pins, endpoints)
        if problem:
            raise ValueError(f"Connector {i}: {problem}")


def protect_equipment(source, candidate):
    """Freeze every occupied support height, including zero for ground mounts."""
    if not source.equipment:
        return candidate
    old = source.heights()
    edits = {(x, y): h for x, y, h in candidate.edits}
    for point in _equipment_cells(source):
        edits[point] = old.get(point, 0)
    result = replace(candidate, edits=_rows(edits), equipment=source.equipment, finishes=source.finishes)
    result.heights()
    problems = study_equipment.review(result)
    if problems:
        raise ValueError(problems[0]["reason"])
    return result


def edit_door(study, x, y, *, remove=False, face=None, move_from=None):
    """Edit one ground-floor entrance, materializing the legacy door layout on first edit."""
    if not (0 <= x < study.width and 0 <= y < study.depth):
        raise ValueError("Choose a bay inside the plot.")
    point = (x, y)
    heights = study.heights()
    active = entrance_sides(heights, asdict(study))
    doors = active.copy() if study.doors is None else {(i, j): f for i, j, f in study.doors}
    primary = study.primary_door
    if remove:
        if point not in doors:
            return study
        if face is not None and face != doors[point]:
            raise ValueError("Choose the wall face containing the entrance to remove it.")
        doors.pop(point)
        if primary == point:
            primary = None
    else:
        if point not in heights:
            raise ValueError("Doors need a built bay. Choose a perimeter or courtyard wall.")
        if move_from is not None and move_from not in active:
            raise ValueError("Select an existing entrance to move.")
        if move_from is not None and move_from != point and point in doors:
            raise ValueError("That bay already has an entrance.")
        exposed = [side for side in (1, 0, 2, 3) if (x + SIDES[side][0], y + SIDES[side][1]) not in heights]
        if face is None:
            preferred = doors.get(move_from if move_from is not None else point)
            face = preferred if preferred in exposed else next(iter(exposed), None)
        if type(face) is not int or face not in exposed:
            raise ValueError("Doors need an exposed edge. Choose an open wall face.")
        dx, dy = SIDES[face]
        approach = (x + dx, y + dy)
        if study_equipment.piece_at(study, *approach) is not None:
            raise ValueError("Move the equipment blocking this entrance approach.")
        if 0 <= approach[0] < study.width and 0 <= approach[1] < study.depth:
            yard = {(i, j): fill for i, j, fill in study.yard}
            if yard.get(approach, study.courtyard) == "Pool":
                raise ValueError("Choose a dry approach or change the pool bay before placing the entrance.")
        if move_from is not None:
            doors.pop(move_from)
            if primary == move_from:
                primary = point if study.access is not None or _street_frontage(heights, point, face) else None
        doors[point] = face
        if primary == point and study.access is None and not _street_frontage(heights, point, face):
            primary = None
    access = study.access
    if access is not None:
        rows = list(access.doors)
        old = next((r for r in rows if r[1:3] == (move_from if move_from is not None else point)), None)
        if remove:
            if old:
                rows.remove(old)
                access = replace(access, routes=tuple(r for r in access.routes if r[2] != old[0]),
                                 primary_door_id="" if access.primary_door_id == old[0] else access.primary_door_id)
        elif old:
            rows[rows.index(old)] = (old[0], x, y, doors[point])
        else:
            rows.append((access_id("door"), x, y, doors[point]))
        access = replace(access, doors=tuple(rows))
    return replace(study, doors=_rows(doors), primary_door=primary, access=access,
                   features=tuple(row for row in study.features if row[2] != "Door"))


def paint_bay(study, x, y, brush, remove=False, turn=0, finish=None):
    if not (0 <= x < study.width and 0 <= y < study.depth):
        return study
    if brush.startswith(study_equipment.BRUSH_PREFIX):
        # Left click puts the piece's corner here; right click removes the piece under the cursor.
        return study_equipment.place(study, x, y, brush[len(study_equipment.BRUSH_PREFIX):], turn, remove, finish)
    if brush == "Clear":
        return clear_bay(study, x, y, remove)
    if brush == "Door":
        return edit_door(study, x, y, remove=remove)
    heights = study.heights()
    point = x,y
    height = heights.get(point,0)
    edits = {(i,j):h for i,j,h in study.edits}
    features = {(i,j):k for i,j,k in study.features}
    zones = {(i,j):k for i,j,k in study.zones}
    yard = {(i,j):k for i,j,k in study.yard}
    if brush in YARD_FILLS:
        if height:
            raise ValueError("Courtyard fills go on open bays. Remove the floors first or pick another brush.")
        if remove:
            yard.pop(point,None)
        else:
            yard[point] = brush
        if (study.doors is not None and yard.get(point, study.courtyard) == "Pool"
                and point in study_equipment.door_approaches(study, heights)):
            raise ValueError("Keep the entrance approach clear of pools.")
        return replace(study,yard=_rows(yard))
    if brush in LIGHT_KINDS:
        if not height:
            raise ValueError("Add a bay with the Height brush first.")
        lights = [row for row in study.lights if (row[0],row[1],row[2]) != (x,y,brush)]
        if not remove:
            lights.append(default_light(x,y,brush))
        return replace(study,lights=tuple(lights))
    if brush == "Height":
        value = min(12,max(0,height + (-1 if remove else 1)))
        if value == height:
            return study
        if point in _equipment_cells(study):
            raise ValueError("Move the equipment before changing its supporting bays.")
        if not value:
            if len(heights)==1:
                raise ValueError("Keep one bay or start a new outline with Edit shape.")
            zones.pop(point,None)
            features.pop(point,None)
            study = replace(study,lights=tuple(r for r in study.lights if (r[0],r[1]) != point))
            if study.doors is not None:
                study = edit_door(study, x, y, remove=True)
            if study.primary_door == point:
                study = replace(study, primary_door=None)
        edits[point] = value
        if not height:
            if study.doors is not None and point in study_equipment.door_approaches(study, heights):
                raise ValueError("Move the entrance before building in its approach bay.")
            # A new bay covers the ground; its courtyard override no longer applies.
            study = replace(study,yard=_rows({p:k for p,k in yard.items() if p != point}))
    elif not height:
        raise ValueError("Add a bay with the Height brush first.")
    elif brush in ZONES:
        if remove:
            zones.pop(point,None)
        else:
            zones[point] = brush
    elif brush in FEATURE_TYPES:
        if remove:
            features.pop(point,None)
        else:
            features[point] = brush
    else:
        raise ValueError("Choose a brush.")
    return replace(study,edits=_rows(edits),features=_rows(features),zones=_rows(zones))


def clear_bay(study, x, y, remove=False):
    """Clear brush: erase everything painted on a bay except its floors.

    Left click removes the bay's feature, use tag, lights, courtyard fill and any equipment piece
    over it; a built bay also keeps a Clear mark so generated roof equipment skips it. Right click
    lifts the Clear mark only.
    """
    point = (x, y)
    features = {(i, j): k for i, j, k in study.features}
    if remove:
        if features.get(point) != "Clear":
            return study
        features.pop(point)
        return replace(study, features=_rows(features))
    study = edit_door(study, x, y, remove=True)
    built = point in study.heights()
    features = {(i, j): k for i, j, k in study.features}
    features.pop(point, None)
    if built:
        features[point] = "Clear"
    zones = {(i, j): k for i, j, k in study.zones if (i, j) != point}
    yard = {(i, j): k for i, j, k in study.yard if (i, j) != point}
    lights = tuple(r for r in study.lights if (r[0], r[1]) != point)
    study = replace(study, features=_rows(features), zones=_rows(zones), yard=_rows(yard), lights=lights,
                    primary_door=None if study.primary_door == point else study.primary_door)
    if study_equipment.piece_at(study, x, y) is not None:
        study = study_equipment.place(study, x, y, "", remove=True)
    return study


def inactive_edits(study):
    heights = study.heights()
    entries = entrance_sides(heights,asdict(study))
    rows = [(x,y,tag) for x,y,tag in (*study.features,*study.zones,*((r[0],r[1],r[2]) for r in study.lights))
            if (x,y) not in heights or (tag=="Door" and (x,y) not in entries)]
    rows.extend((x, y, "Door") for x, y, face in (study.doors or ()) if entries.get((x, y)) != face)
    return rows


@lru_cache(maxsize=16)
def door_module_span(style):
    module = DOOR_MODULES[style]
    try:
        catalog = json.loads((repo_root()/"assets/configs/buildings/_module_index.json").read_text(encoding="utf-8"))["entries"]
        return int(next(r for r in catalog if r["module_id"] == module)["grid_units"][0])
    except (OSError, ValueError, TypeError, IndexError, KeyError, StopIteration):
        return None


def door_spans(study, span):
    """Allocate complete exposed wall spans, keeping each authored anchor in its span."""
    heights = study.heights()
    entries = entrance_sides(heights, asdict(study))
    reserved, spans, blocked = set(), {}, []
    equipment = _equipment_cells(study)
    yard = {(x, y): fill for x, y, fill in study.yard}
    order = sorted(entries, key=lambda p: (p != study.primary_door, p[1], p[0], entries[p]))
    for point in order:
        x, y = point
        face = entries[point]
        dx, dy = SIDES[face]
        tx, ty = -dy, dx
        candidates = []
        for offset in range(span):
            cells = tuple((x+(i-offset)*tx, y+(i-offset)*ty) for i in range(span))
            if all(p in heights and (p[0]+dx, p[1]+dy) not in heights
                   and (p, face) not in reserved
                   and (p == point or entries.get(p) != face)
                   and (p[0]+dx, p[1]+dy) not in equipment
                   and yard.get((p[0]+dx, p[1]+dy), study.courtyard) != "Pool"
                   for p in cells):
                candidates.append((abs(2*offset-(span-1)), min(cells), cells))
        if not candidates:
            blocked.append(point)
            continue
        cells = min(candidates)[2]
        spans[point] = cells
        reserved.update((p, face) for p in cells)
    return spans, blocked


def door_edit_preview(study, x, y, *, face=None, remove=False, move_from=None):
    """Return the proposed immutable draft, span cells and refusal reason for a gesture."""
    try:
        span = door_module_span(study.door)
        if span is None or span < 1:
            raise ValueError("The production door width is unavailable.")
        if not remove and move_from is None and face is not None:
            entries = entrance_sides(study.heights(), asdict(study))
            spans, _ = door_spans(study, span)
            if any((x, y) in cells and entries[anchor] == face and anchor != (x, y)
                   for anchor, cells in spans.items()):
                return None, (), "That wall span already contains an entrance."
        candidate = edit_door(study, x, y, face=face, remove=remove, move_from=move_from)
        spans, blocked = door_spans(candidate, span)
        if not remove:
            old_spans, _ = door_spans(study, span)
            newly_blocked = [p for p in blocked if p == (x, y) or p in old_spans]
            if newly_blocked:
                p = newly_blocked[0]
                actual_face = entrance_sides(candidate.heights(), asdict(candidate))[(x, y)]
                dx, dy = SIDES[actual_face]
                start = (span - 1) // 2
                ghost = tuple((x+(i-start)*-dy, y+(i-start)*dx) for i in range(span))
                return None, ghost, f"Insufficient clear wall or approach at bay {p[0]+1},{p[1]+1} for {span} bays."
        return candidate, spans.get((x, y), ()), None
    except ValueError as exc:
        return None, (), str(exc)


def entrance_review(study):
    """Check contiguous exposed ground bays against the real production door span."""
    heights = study.heights()
    entries = entrance_sides(heights,asdict(study))
    module = DOOR_MODULES[study.door]
    street = [point for point, face in sorted(entries.items()) if _street_frontage(heights, point, face)]
    primary = study.primary_door if study.primary_door in street else None
    review = dict(module=module, count=len(entries), span=None, blocked=[], available=False,
                  primary=list(primary) if primary is not None else None, street=[list(p) for p in street])
    try:
        path = repo_root()/"assets/configs/buildings/_module_index.json"
        catalog = json.loads(path.read_text(encoding="utf-8"))["entries"]
        row = next(r for r in catalog if r["module_id"] == module)
        span = int(row["grid_units"][0])
        review.update(span=span, job=row["job_id"], available=(repo_root()/row["glb"]).is_file())
    except (OSError, ValueError, TypeError, IndexError, KeyError, StopIteration):
        return review
    spans, blocked = door_spans(study, span)
    review["spans"] = [{"anchor": list(p), "cells": [list(c) for c in cells]} for p, cells in spans.items()]
    review["blocked"] = [list(p) for p in blocked]
    return review


# Painted markers that look like electrical load in the studio. The game ignores them.
LOAD_MARKERS = ("Transformer", "Utility room", "Workshop")


def _ron_number(text, key):
    match = re.search(rf"\b{key}\s*:\s*([0-9.]+)", text)
    return float(match.group(1)) if match else None


GRID_ROLE_SOURCE = "src/construction/utility_infrastructure_role.rs"


def grid_roles():
    """Roles and catalog ids the engine treats as grid equipment, not load (read from Rust)."""
    text = (repo_root()/GRID_ROLE_SOURCE).read_text(encoding="utf-8")
    found = []
    for name in ("from_json", "from_catalog_id"):
        body = text.split(f"fn {name}(",1)[1].split("_ => None",1)[0]
        found.append(set(re.findall(r'"([a-z0-9_]+)"', body)))
    return found[0], found[1]


def catalog_rows(folder=None):
    """Building catalog rows the engine registers (file stems, skipping _index files)."""
    folder = folder or repo_root()/"assets/configs/buildings"
    def is_role(path):
        if path.name.startswith("_"):
            return False
        try:
            row = json.loads(path.read_text(encoding="utf-8"))
            return isinstance(row, dict) and any(k in row for k in ("role_only", "building_size_x", "is_building"))
        except (OSError, ValueError):
            return False
    return tuple(sorted(p.stem for p in folder.glob("*.json") if is_role(p)))


def power_note(review):
    """One plain sentence for the studio panel: what the game's grid sees for this building."""
    if review["load_mw"] is None:
        head = ("Not linked. Pick the game building this design stands for to see the power "
                "it draws in game. The link changes nothing in the game.")
    elif not review["load_mw"]:
        head = f"Draws no power from the grid in game ({review['catalog_id']})."
    else:
        share = review["transformer_share"]
        head = (f"Draws {review['load_mw']} MW from the grid in game"
                + (f", {round(share*100)}% of one transformer yard." if share else "."))
    if review.get("generation_mw"):
        head += f" Generates {review['generation_mw']:g} MW."
    return " ".join([head, *review["warnings"]])


def power_review(study):
    """Report the game's electrical load for the catalog row (power_ratings.ron + catalog JSON).

    The engine loads a building as catalog power_consumption / consumption_units_per_mw.
    This reports the base catalogue load before draft tag promotion.
    """
    markers = sorted({k for _,_,k in (*study.features,*study.zones) if k in LOAD_MARKERS})
    review = dict(catalog_id=study.catalog_id or None, load_mw=None, transformer_share=None,
                  markers=markers, warnings=[])
    if not study.catalog_id:
        if markers:
            review["warnings"].append(
                f"Painted markers ({', '.join(markers)}) are visual only. Choose a catalog row to see the game load.")
        return review
    try:
        ratings = (repo_root()/"assets/config/power/power_ratings.ron").read_text(encoding="utf-8")
        row = json.loads((repo_root()/"assets/configs/buildings"/f"{study.catalog_id}.json")
                         .read_text(encoding="utf-8"))
        units = _ron_number(ratings, "consumption_units_per_mw")
        yard = _ron_number(ratings, "transformer")
        consumption = float(row.get("power_consumption") or 0.0)
        review["generation_mw"] = float(row.get("power_generation") or 0.0)
    except (OSError, ValueError, TypeError, AttributeError):
        review["warnings"].append(f"Catalog row {study.catalog_id} was not found or could not be read.")
        return review
    if not units:
        review["warnings"].append("power_ratings.ron has no consumption_units_per_mw.")
        return review
    try:
        roles, ids = grid_roles()
    except (OSError, IndexError):
        roles, ids = set(), set()
        review["warnings"].append("Could not read the engine's grid roles. Load may be overstated.")
    role = row.get("utility_role")
    if role in roles or study.catalog_id in ids:
        review["warnings"].append(f"{study.catalog_id} is grid equipment ({role or 'catalog id'}), not a load.")
        review["load_mw"] = 0.0
        return review
    if consumption <= 0 or role == "dam":
        load = 0.0
    else:
        load = max(consumption/units, 0.01)
    review["load_mw"] = round(load, 3)
    if yard and load:
        review["transformer_share"] = round(load/yard, 3)
    if not load and markers:
        review["warnings"].append(
            f"The game draws no load for {study.catalog_id}. Painted markers ({', '.join(markers)}) do not add demand.")
    elif markers:
        review["warnings"].append(
            f"Painted markers ({', '.join(markers)}) do not change demand. The game load is {review['load_mw']} MW.")
    return review


def yard_held_bays(study, inactive=None):
    """Open in-grid bays whose courtyard fill stays Ground because a leftover item still sits there.

    The export keeps yard cells off inactive bays (see export_yard), so a painted feature, tag or
    light left behind by a shape change holds the bay at Ground. Sorted by (y, x).
    """
    heights = study.heights()
    inactive = inactive_edits(study) if inactive is None else inactive
    override = {(x,y):fill for x,y,fill in study.yard}
    held = {(x,y) for x,y,_ in inactive
            if 0 <= x < study.width and 0 <= y < study.depth and (x,y) not in heights
            and override.get((x,y),study.courtyard) != "Ground"}
    return sorted(held, key=lambda p: (p[1],p[0]))


def clear_yard_leftovers(study):
    """Remove leftover features, tags and lights from the bays listed by yard_held_bays."""
    held = set(yard_held_bays(study))
    if not held:
        return study
    keep = lambda rows: tuple(r for r in rows if (r[0],r[1]) not in held)
    return replace(study,features=keep(study.features),zones=keep(study.zones),lights=keep(study.lights))


def export_yard(study, inactive=None):
    """Optional `yard` key: fill per open in-grid bay, or None when every open bay is Ground.

    Lists every bay inside the grid that is neither built nor inactive, sorted by (y, x).
    Overrides on built bays are dropped. The engine draws these as a look only.
    """
    heights = study.heights()
    inactive = inactive_edits(study) if inactive is None else inactive
    skip = set(heights) | {(row[0],row[1]) for row in inactive}
    override = {(x,y):fill for x,y,fill in study.yard}
    cells = [[x,y,override.get((x,y),study.courtyard).lower()]
             for y in range(study.depth) for x in range(study.width) if (x,y) not in skip]
    if all(fill == "ground" for _,_,fill in cells):
        return None
    return dict(seed=study.detail_seed, cells=cells)


def export_plan(study, out):
    """Write normalized emission weights indexed by local bay, face and floor."""
    equipment_review = study_equipment.review(study)
    equipment = study_equipment.export_rows(study, PROP_MODULES, problems=equipment_review)
    connectors = export_connectors(study, equipment)
    rules = asdict(study)
    heights = study.heights()
    features = resolved_features(heights,rules)
    entrances = entrance_sides(heights,rules)
    zones = {(x,y):name for x,y,name in study.zones}
    points = sorted(heights)
    cells = []
    for index,(x,y) in enumerate(points):
        prop = features.get((x,y))
        side = entrances.get((x,y))
        cells.append(dict(x=x,y=y,floors=heights[x,y],column=index,
                          local_tile=[x//4,y//4],bay_in_tile=[x%4,y%4],
                          zone=zones.get((x,y)),feature=prop,prop_hint=PROP_MODULES.get(prop),
                          entrance_face=side,door_hint=DOOR_MODULES[study.door] if side is not None else None,
                          **({"primary": True} if study.primary_door == (x, y)
                             and _street_frontage(heights, (x, y), side) else {})))
    # Red = windows, green = exterior lamps, blue = entrance glazing.
    # The top row beyond all floors carries the roof lamp channel.
    rows = max(heights.values())*4
    mask = Image.new("RGB",(len(points),rows+1))
    column = {p:i for i,p in enumerate(points)}
    for x,y,z,side,door,lit in bays(heights,dict(rules,sky="Night",power="Powered")):
        if lit:
            mask.putpixel((column[x,y],4*z+side),(0,0,255) if door else (255,0,0))
    roof_lamps = {p for p,f in features.items() if f=="Lamp"}
    roof_lamps |= {(r[0],r[1]) for r in study.lights if r[2]=="Roof lamp" and (r[0],r[1]) in heights}
    for point in roof_lamps:
        mask.putpixel((column[point],rows),(0,255,0))
    maps = {}
    for state,power in (("powered","Powered"),("brownout","Brownout"),("off","Off")):
        value = round(255*emission_scale(dict(sky="Night",power=power)))
        name = f"emission_{state}.png"
        mask.point(lambda n: round(n*value/255)).save(out/name)
        maps[state] = name
    layout = dict(schema="artist_bays_v1", bay_m=4, storey_m=3, tile_m=16,
                  origin="local upper left, +x right, +y toward street, before site rotation",
                  width=study.width,
                  depth=study.depth, cells=cells, inactive=inactive_edits(study),
                  entrance_review=entrance_review(study),
                  power_review=power_review(study),
                  lights=export_lights(study),
                  outlets=export_outlets(study) + study_equipment.export_outlets(study, problems=equipment_review),
                  equipment=equipment,
                  connectors=connectors,
                  equipment_review=equipment_review,
                  kit_summary=study_equipment.summary(study, rows=equipment),
                  usage_tags=tag_review(study),
                  emission=dict(maps=maps, channels=["windows","roof lamps","entrances"],
                                row="4 * floor + face", faces=["east","south","west","north"],
                                lamp_row=rows, column="cells[].column", color_space="linear"))
    yard = export_yard(study, layout["inactive"])
    if study.access is not None:
        layout["access"] = access_layout(study)
        errors, status = _access_analysis(study)
        layout["access_errors"] = errors
        layout["access_status"] = status
    if yard is not None:
        layout["yard"] = yard
    if study.expansion:
        layout["expansion"] = {"rects": [list(rect) for rect in study.expansion]}
    from .study_wall_finish import is_library, material_id
    if is_library(study.surface.material):
        layout["wall_finish"] = material_id(study.surface)
    wall = wall_section_rows(study)
    if wall is not None:
        layout["wall_sections"] = wall
    atlas = sign_atlas(study)
    if atlas is not None:
        atlas.save(out/SIGN_ATLAS_NAME)
    else:
        (out/SIGN_ATLAS_NAME).unlink(missing_ok=True)
    (out/"building_bays.json").write_text(json.dumps(layout,indent=2),encoding="utf-8")
    return dict(layout="building_bays.json",emission=maps)


BAYS_PER_TILE = 4  # One 16 m game tile holds four 4 m studio bays.


def catalog_building(row):
    """Start a studio design from a game catalog row (assets/configs/buildings/<row>.json).

    A matching starter plan is optional. A new role can start from an editable blank block,
    and the design keeps the row as catalog_id so Game checks read its real load.
    Returns (name, study, notes); notes say what was clamped to the studio's limits.
    """
    if row not in catalog_rows():
        raise ValueError(f"{row} is not a building in the game catalog")
    data = json.loads((repo_root()/"assets/configs/buildings"/f"{row}.json").read_text(encoding="utf-8"))
    from .legacy_plans import starter_plan
    starter = starter_plan(repo_root(), row, data)
    tiles_x, tiles_y = starter.get("building_size_x"), starter.get("building_size_y")
    if not tiles_x or not tiles_y:
        if data.get("role_only"):
            return (str(data.get("asset_name") or row)[:80], Study(shape="Block", catalog_id=row),
                    ["New editable plan. The role imposes no dimensions."])
        raise ValueError(f"{row} has no starter plan")
    notes = []
    width, depth = tiles_x * BAYS_PER_TILE, tiles_y * BAYS_PER_TILE
    floors = int(starter.get("building_height") or 1)
    if not 1 <= floors <= 12:
        notes.append(f"building_height {floors} is outside 1–12 storeys. Imported as {min(12,max(1,floors))}.")
    # ART-TILE-LIMIT: import the full footprint extent instead of clipping to 24 bays. The total-bay
    # budget is enforced at export by the shared check, never by silently cropping here.
    study = Study(shape="Block", width=max(2, width), depth=max(2, depth),
                  floors=min(12, max(1, floors)), setback=0, catalog_id=row)
    name = str(data.get("asset_name") or row).strip()[:80] or row
    return name, study, notes


def catalog_choices():
    """(row, label) for every game building, labelled for a picker."""
    out = []
    for row in catalog_rows():
        try:
            data = json.loads((repo_root()/"assets/configs/buildings"/f"{row}.json").read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        if data.get("role_only") or data.get("building_size_x"):
            out.append((row, f"{data.get('asset_name') or row}  ·  {row}"))
    return tuple(out)


def export_lights(study):
    """Authored lights in local metres (bay centre, roof or face height) with their behaviour."""
    heights = study.heights()
    out = []
    for light in study.lights:
        x,y,kind,colour,behaviour,chz,irregular,when,aim,swivel,arc,rpm = light[:12]
        if (x,y) not in heights:
            continue
        roof = kind in ("Roof lamp","Beacon","Floodlight","Lighthouse")
        row = dict(x=x,y=y,kind=kind,local_m=[4*x+2,4*y+2],
                   height_m=round(3*heights[x,y]+(1.4 if kind=="Lighthouse" else 0.55),2) if roof else 2.2,
                   colour=colour,behaviour=behaviour,pulse_hz=chz/100,irregularity=irregular/100,
                   active_when=when,engine=LIGHT_TYPES[kind]["engine"])
        if kind in AIMED:
            # Heading in degrees clockwise from the street side (+y), seen from above.
            row.update(aim_deg=aim,swivel=swivel,sweep_arc_deg=arc if swivel=="Sweep" else None,
                       turn_rpm=rpm if swivel!="Fixed" else None)
        # Only what the artist changed; the game reads a missing field as the normal lamp.
        for name,value,default in zip(("size","glow","brightness","reach"),light_tuning(light),TUNING_DEFAULT):
            if value != default:
                row[name] = value if name=="size" else value/100
        out.append(row)
    return out + _piece_light_rows(study, sum(row.get("size") != "Marker" for row in out))


def _piece_light_rows(study, used):
    """Lamps on the installed machines. Past the shared pool a lamp still glows but throws no light."""
    limits = json.loads((repo_root()/"assets/configs/buildings/studio_package_limits_v1.json").read_text(encoding="utf-8"))
    out = []
    for light, (mx, my), height in study_equipment.light_rows(study):
        size = light_tuning(light)[0]
        if size != "Marker":
            size = size if used < limits["light_pool"] else "Marker"
            used += size != "Marker"
        x,y,kind,colour,behaviour,chz,_,when = light[:8]
        row = dict(x=int(mx//4),y=int(my//4),kind=kind,local_m=[round(mx,2),round(my,2)],
                   height_m=round(min(height,40.0),2),colour=colour,behaviour=behaviour,
                   pulse_hz=chz/100,irregularity=0.0,active_when=when,engine="machine lamp")
        if size != "Normal":
            row["size"] = size
        out.append(row)
    return out


OUTLET_KINDS = {
    "Smokestack": ("stack_smoke", [0.34, 0.35, 0.37, 1.0], 8.0),
    "Vent": ("pipe_steam", [0.86, 0.9, 0.94, 1.0], 6.0),
    "Tank": ("pipe_steam", [0.86, 0.9, 0.94, 1.0], 4.0),
    "Transformer": ("vent_heat", [0.82, 0.68, 0.42, 1.0], 3.0),
    "AC": ("vent_heat", [0.82, 0.68, 0.42, 1.0], 3.0),
}


def export_outlets(study):
    """Export supported Studio props as package-only, local-metre emitter anchors.

    The package model pivot is the ground plane: X/Z are bay-centre metres and Y is
    up.  IDs are derived from sorted authored coordinates, so re-exporting a study
    does not renumber an outlet when unrelated props are added.
    """
    heights = study.heights()
    rows = sorted((x, y, kind) for x, y, kind in study.features
                  if kind in OUTLET_KINDS and (x, y) in heights)
    outlets = []
    for x, y, feature in rows:
        kind, colour, rate = OUTLET_KINDS[feature]
        outlets.append(dict(outlet_id=f"{kind}_{x:02d}_{y:02d}", kind=kind,
                            local_m=[4 * x + 2, 3 * heights[x, y], 4 * y + 2],
                            particles_per_s=rate, color_srgba=colour))
    return outlets


def plume_puffs(study, load):
    """Operating plume of every exported outlet at ``load``, as plan puffs in bays.

    Each puff is ``(x, y, radius, colour)``, oldest and widest last. The share follows the
    game: the square root of the load, so low fire still smokes plainly.
    """
    share = max(0.0, min(1.0, load)) ** 0.5
    if not share:
        return []
    count = max(1, round(5 * share))
    puffs = []
    for row in export_outlets(study) + study_equipment.export_outlets(study):
        x, y = row["local_m"][0] / 4, row["local_m"][2] / 4
        colour = "#" + "".join(f"{round(255 * c):02x}" for c in row["color_srgba"][:3])
        for i in range(1, count + 1):
            rise = i / count * share
            puffs.append((x + 0.45 * rise, y - 0.9 * rise, 0.09 + 0.2 * rise, colour))
    return puffs


def outlet_note(study):
    """Lighting-step warning when the design exports no outlet; the plume itself is drawn."""
    if export_outlets(study) or study_equipment.export_outlets(study):
        return ""
    return ("No painted stack, vent, tank, transformer or AC, and no equipment outlet. Export writes "
            "an empty outlet list, so the game will not invent a roof plume.")


# A raw Studio plot does not promote the draft's tag shares into the catalogue.
TAG_TARGETS = {
    "Utility room": ("electrical demand",
                     "catalog power_consumption → PowerFlowBook demand (entities/production/power)"),
    "Workshop": ("jobs",
                 "catalog workers_required → FacilityInputs.workforce (economy/facility_inputs.rs)"),
    "Storage": ("buffer capacity",
                "OUTPUT_BUFFER_CAP / INPUT_BUFFER_TARGET, one value for every site (economy/resource_flow.rs)"),
    "Reinforced": ("blast resistance",
                   "DestructibleDamage / SiteColumnIntegrity per 16 m column (construction)"),
}


def tag_review(study):
    """Report draft shares separately from effects on promoted definitions."""
    heights = study.heights()
    total = sum(heights.values())*16
    out = {}
    for x,y,tag in study.zones:
        if (x,y) not in heights:
            continue
        row = out.setdefault(tag, dict(bays=0, floor_area_m2=0))
        row["bays"] += 1
        row["floor_area_m2"] += heights[x,y]*16
    for tag,row in out.items():
        effect, target = TAG_TARGETS[tag]
        row.update(share=round(row["floor_area_m2"]/total,3) if total else 0.0,
                   would_drive=effect, game_target=target, read_by_game=False)
    return out


def tag_note(study):
    """Explain the difference between draft paint and promoted effects."""
    review = tag_review(study)
    parts = [f"{tag} {row['floor_area_m2']} m² ({round(row['share']*100)}%)"
             for tag, row in sorted(review.items())]
    return (" · ".join(parts) + ("\n" if parts else "") +
            "Review projected load, staffing and output storage in Role & Game Link. "
            "Draft edits take effect in the game only after promotion.")
