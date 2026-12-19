"""Equipment browser and placed-instance inspector model (B2.5, B2.6).

Reuses ``study_equipment`` (library, summary, footprint, placement, revise, remove, finish) and the
C3 identity in ``study_instances``. Card values come from the PK-1 kit records only: a value the kit
does not carry (rated capacity, attachments) is reported as unknown with the missing field named, never
as zero.
"""
from __future__ import annotations

from dataclasses import replace

from . import study_equipment as se
from .study_instances import finish_of, index_of_id, instances, row_of

FILTERS = ("All", "Required", "Installed", "Optional")
GROUPS = ("Family", "Recipe slot", "Model", "Variant")
SCALE_NOTE = "1 bay = 4 m · storey = 3 m · person ≈ 1.8 m"
CAPACITY_MISSING = "Rated capacity not in kit data (needs a rated-units field per piece)."
ATTACHMENTS_MISSING = "Kit data defines no attachments for this piece."


def _slots(recipe) -> dict[str, tuple[str, str]]:
    """piece id -> ("Required" | "Optional", unit name) from the linked recipe."""
    out = {}
    if not recipe:
        return out
    for title, units in (("Required", recipe["required"]), ("Optional", recipe["optional"])):
        for unit in units:
            for pid in unit["pieces"]:
                out.setdefault(pid, (title, unit["name"]))
    return out


def _installed(study) -> dict[str, int]:
    count: dict[str, int] = {}
    for _, _, pid, _ in study.equipment:
        count[pid] = count.get(pid, 0) + 1
    return count


def missing_dependencies(study, pid: str, *, recipe=None, installed=None) -> list[str]:
    """What this piece needs that the draft lacks.

    An optional stage depends on the required line of its recipe; a port kind with no partner port on
    another installed piece is listed as unconnected.
    """
    recipe = recipe if recipe is not None else (se.recipe_for(study.catalog_id) if study.catalog_id else None)
    installed = installed if installed is not None else _installed(study)
    out = []
    slot = _slots(recipe).get(pid)
    if slot and slot[0] == "Optional":
        placed = set(installed)
        for unit in recipe["required"]:
            if not placed & set(unit["pieces"]):
                out.append(f"required stage {unit['name']}")
    pieces = se.library()[1]
    piece = pieces.get(pid, {})
    others = {port["kind"] for other, n in installed.items() if other in pieces
              and (other != pid or n > 1) for port in pieces[other].get("ports", [])}
    for kind in sorted({p["kind"] for p in piece.get("ports", [])} - others):
        out.append(f"no {kind} partner installed")
    return out


def variant_dependencies(study, piece: dict, *, recipe=None, iid=None) -> dict:
    """Show the draft variant's inherited recipe slot and required installed partners."""
    original = piece.get("studio_variant_of", piece["piece_id"])
    slot = _slots(recipe).get(original)
    installed = _installed(study)
    if iid is not None and (row := row_of(study, iid)):
        installed[row[2]] -= 1
        if not installed[row[2]]:
            del installed[row[2]]
    pieces = se.library()[1]
    partner_kinds = {port["kind"] for pid in installed if pid in pieces
                     for port in pieces[pid].get("ports", [])}
    required = [unit["name"] for unit in recipe["required"]
                if not set(installed).intersection(unit["pieces"])] if slot and slot[0] == "Optional" else []
    unconnected = sorted({p["kind"] for p in piece.get("ports", [])} - partner_kinds)
    return dict(slot=slot, missing=[*(f"required stage {name}" for name in required),
                                    *(f"no {kind} partner installed" for kind in unconnected)])


def variant_placement_problem(study, iid: str, piece: dict, x: int, y: int, turn: int):
    """Check a provisional replacement without overriding other users of its source model."""
    index = index_of_id(study, iid)
    if index is None:
        return "The selected equipment instance is unavailable."
    layout = se.PlacementLayout.from_study(study)
    # A temporary layout key must never shadow an installed model or an existing kit.
    pid = piece["piece_id"] + "__preview"
    while pid in layout.pieces:
        pid += "_"
    layout = replace(layout, pieces={**layout.pieces, pid: piece})
    problem = se.placement_problem(study, x, y, pid, turn, skip_index=index, layout=layout)
    return problem.replace(se.piece_label(pid), se.piece_label(piece["piece_id"])) if problem else None


def publish_preview(study, base_pid: str, *, slug: str, width: int, depth: int,
                    clearance_bays: int | None = None, rated_capacity_per_tick: float | None = None,
                    workers_required: int | None = None, recipe=None, iid=None) -> dict:
    """Resolve and explain the publish-as-variant target before committing anything.

    Returns the source, target family/id, changed dimensions, effective clearance, capacity,
    dependencies and destination, or ``{"problems": [...]}`` when publishing must stay disabled.
    """
    from . import equipment_variants as variants

    kits, pieces = se.library()
    base = pieces[base_pid]
    family = variants.source_family(kits, base_pid)
    problems = variants.publish_problems(
        kits, family, base_pid, width, depth, clearance_bays=clearance_bays,
        rated_capacity_per_tick=rated_capacity_per_tick, workers_required=workers_required, slug=slug)
    if problems:
        return dict(base_id=base_pid, family=family, problems=problems)
    draft = variants.draft(base, width, depth, clearance_bays=clearance_bays,
                           rated_capacity_per_tick=rated_capacity_per_tick,
                           workers_required=workers_required)
    target = variants.preview(kits, family, draft, slug)
    old_w, old_d = base["footprint_bays"]
    new_w, new_d = draft["footprint_bays"]
    radius, source = se.clearance_rule(draft, recipe)
    deps = variant_dependencies(study, draft, recipe=recipe, iid=iid)
    return dict(
        base_id=base_pid, family=family, target_id=target.piece["piece_id"],
        dims=dict(old=(old_w, old_d), new=(new_w, new_d),
                  old_m=(old_w * se.BAY_M, old_d * se.BAY_M), new_m=(new_w * se.BAY_M, new_d * se.BAY_M)),
        height_m=float(draft["game_height_m"]),
        clearance=dict(bays=radius, source=source),
        capacity=draft.get("studio_capacity"),
        rated_capacity_per_tick=draft.get("rated_capacity_per_tick"),
        workers_required=draft.get("workers_required"),
        dependencies=deps, destination=target.ron, mirror=target.mirror, problems=[])


def replace_with_variant(study, iid: str, new_pid: str):
    """Atomically reassign one instance to a published variant (new id, one undo step).

    The old kit id is never touched: other pieces, saves and recipes keep pointing at it. Placement
    is re-validated (overlap, mount, clearance) inside the shared ``revise`` funnel.
    """
    return edit_instance(study, iid, pid=new_pid)


def card(study, pid: str, *, recipe=None, installed=None) -> dict:
    """Everything a library card shows for one piece."""
    pieces = se.library()[1]
    piece = pieces[pid]
    recipe = recipe if recipe is not None else (se.recipe_for(study.catalog_id) if study.catalog_id else None)
    installed = installed if installed is not None else _installed(study)
    w, d = piece["footprint_bays"]
    slot = _slots(recipe).get(pid)
    keep, clearance_source = se.clearance_rule(piece, recipe)
    capacity = piece.get("studio_capacity")
    return dict(
        piece_id=pid, label=se.piece_label(pid), families=list(piece["families"]),
        slot=slot[1] if slot else None, role=slot[0] if slot else None,
        installed=installed.get(pid, 0),
        dims_m=(w * se.BAY_M, d * se.BAY_M, float(piece["game_height_m"])),
        footprint_bays=(w, d), reference_m=tuple(piece.get("reference_size_m") or ()),
        mount=piece["mount"], clearance_m=keep * se.BAY_M, clearance_bays=keep,
        clearance_source=clearance_source,
        ports=[dict(id=p["id"], kind=p["kind"], facing=p["facing"]) for p in piece.get("ports", [])],
        connection_types=sorted({p["kind"] for p in piece.get("ports", [])}),
        outlets=len(piece.get("outlets", [])),
        capacity=capacity, capacity_note=CAPACITY_MISSING,
        rated_capacity_per_tick=piece.get("rated_capacity_per_tick"), workers_required=piece.get("workers_required"),
        geometry="module " + piece["module_id"] if piece.get("module_id") else "kit primitive",
        finish=piece.get("material"), variant=piece.get("module_id") or pid,
        model=se.piece_label(piece.get("studio_variant_of", pid)),
        missing=missing_dependencies(study, pid, recipe=recipe, installed=installed),
        scale=SCALE_NOTE)


def _matches(entry: dict, query: str) -> bool:
    if not query:
        return True
    hay = " ".join([entry["label"], entry["piece_id"], entry["slot"] or "", entry["role"] or "",
                    *entry["families"], *entry["connection_types"], entry["mount"]]).casefold()
    return all(word in hay for word in query.casefold().split())


def browse(study, *, filter: str = "All", search: str = "", group: str = "Family",
           family: str | None = None) -> list[tuple[str, list[dict]]]:
    """Grouped cards. ``filter`` Required/Optional follow the linked recipe; Installed = placed now.

    ``search`` matches function (recipe slot, port kinds, mount) or kit (family, piece id).
    """
    if filter not in FILTERS or group not in GROUPS:
        raise ValueError("Unknown filter or grouping")
    pieces = se.library()[1]
    recipe = se.recipe_for(study.catalog_id) if study.catalog_id else None
    installed = _installed(study)
    fams = set(se.families()) if family is None else {family}
    ids = [pid for pid, p in pieces.items() if fams & set(p["families"]) and pid not in se.STARTER_PIECES]
    ids += [pid for pid in installed if pid in pieces and pid not in ids and pid not in se.STARTER_PIECES]
    cards = [card(study, pid, recipe=recipe, installed=installed) for pid in ids]
    keep = dict(All=lambda c: True, Required=lambda c: c["role"] == "Required",
                Optional=lambda c: c["role"] == "Optional", Installed=lambda c: c["installed"] > 0)[filter]
    cards = [c for c in cards if keep(c) and _matches(c, search)]
    groups: dict[str, list[dict]] = {}
    for c in cards:
        if group == "Family":
            keys = [f for f in c["families"] if f in fams] or c["families"][:1]
        elif group == "Recipe slot":
            keys = [f"{c['role']} · {c['slot']}" if c["slot"] else "Not in this recipe"]
        elif group == "Model":
            keys = [c["model"]]
        else:
            keys = [c["variant"]]
        for k in keys[:1]:
            groups.setdefault(k, []).append(c)
    order = (lambda k: (k.startswith("Optional"), k.startswith("Not"), k)) if group == "Recipe slot" else (lambda k: k)
    return [(k, sorted(groups[k], key=lambda c: c["label"])) for k in sorted(groups, key=order)]


def requirement_filter(unit: str) -> dict:
    """Browser state that opens on one missing requirement."""
    return dict(filter="Required", search=unit.replace("_", " "), group="Recipe slot")


def ghost(study, pid: str, x: int, y: int, turn: int, finish: str | None = None) -> dict:
    """Occupied bays, rotated connectors and the placement verdict before committing."""
    piece = se.library()[1][pid]
    ports = []
    for p in piece.get("ports", []):
        lx, ly = se.rotate_point(piece, p["local_m"][0], p["local_m"][1], turn)
        ports.append(dict(kind=p["kind"], facing=se.rotate_facing(p["facing"], turn),
                          bay=(x + int(lx // se.BAY_M), y + int(ly // se.BAY_M)),
                          local_m=(round(x * se.BAY_M + lx, 3), round(y * se.BAY_M + ly, 3), p["local_m"][2])))
    return dict(cells=se.cells(piece, x, y, turn), ports=ports,
                material=finish or piece.get("material"),
                problem=se.placement_problem(study, x, y, pid, turn % 4))


# ------------------------------------------------------------------ placed-instance inspector

def connections(study, iid: str) -> list[dict]:
    """Port kinds this instance shares with other installed instances (its live connections)."""
    pieces = se.library()[1]
    pairs = instances(study)
    me = dict(pairs).get(iid)
    if me is None or me[2] not in pieces:
        return []
    mine = {p["kind"] for p in pieces[me[2]].get("ports", [])}
    out = []
    for other, row in pairs:
        if other == iid or row[2] not in pieces:
            continue
        for kind in sorted(mine & {p["kind"] for p in pieces[row[2]].get("ports", [])}):
            out.append(dict(kind=kind, instance=other, label=se.piece_label(row[2]), bay=(row[0], row[1])))
    return out


def lost_connections(study, iid: str, new_pid: str) -> list[dict]:
    """Connections that replacing ``iid`` with ``new_pid`` would drop (shown before replacement)."""
    pieces = se.library()[1]
    keep = {p["kind"] for p in pieces.get(new_pid, {}).get("ports", [])}
    return [c for c in connections(study, iid) if c["kind"] not in keep]


def swap_choices(study, iid: str) -> list[dict]:
    """Same-family models for a swap, each with the connections it would lose and its verdict."""
    pieces = se.library()[1]
    row = row_of(study, iid)
    if row is None or row[2] not in pieces:
        return []
    fams = set(pieces[row[2]]["families"])
    out = []
    for pid, p in pieces.items():
        if pid == row[2] or pid in se.STARTER_PIECES or not fams & set(p["families"]):
            continue
        idx = index_of_id(study, iid)
        problem = se.placement_problem(study, row[0], row[1], pid, row[3], skip_index=idx)
        out.append(dict(piece_id=pid, label=se.piece_label(pid), lost=lost_connections(study, iid, pid),
                        problem=problem))
    return sorted(out, key=lambda c: (c["problem"] is not None, c["label"]))


def attachments(study, iid: str) -> tuple[list[dict], str]:
    """Compatible attachments, or ([], reason) when the kit carries none (the control is hidden)."""
    pieces = se.library()[1]
    row = row_of(study, iid)
    piece = pieces.get(row[2], {}) if row else {}
    found = piece.get("studio_attachments") or []
    return (list(found), "") if found else ([], ATTACHMENTS_MISSING)


def change_kind(before, after) -> tuple[str, str]:
    """("Cosmetic" | "Simulation", why) for an inspector edit, shown before Apply."""
    if before.equipment == after.equipment:
        return ("Cosmetic", "Finish only: appearance changes, production and placement do not.")
    if sorted(r[2] for r in before.equipment) == sorted(r[2] for r in after.equipment):
        return ("Simulation", "Placement changes occupied bays, ports and access; capacity is unchanged.")
    return ("Simulation", "Installed stages change: recipe coverage and capacity may change.")


def instance_card(study, iid: str) -> dict:
    row = row_of(study, iid)
    if row is None:
        raise ValueError("That piece is no longer installed. Select it again.")
    x, y, pid, turn = row
    base = card(study, pid) if pid in se.library()[1] else dict(label=se.piece_label(pid), missing=["kit unavailable"])
    problem = next((r["reason"] for r in se.review(study) if (r["x"], r["y"], r["piece_id"]) == (x, y, pid)), None)
    found, reason = attachments(study, iid)
    return dict(base, instance=iid, bay=(x, y), turn=turn, finish=finish_of(study, iid),
                connections=connections(study, iid), problem=problem,
                attachments=found, attachments_reason=reason)


def edit_instance(study, iid: str, *, x=None, y=None, turn=None, pid=None, finish="keep"):
    """Swap, turn, move or re-finish one instance as one undo step. Returns (study, iid)."""
    i = index_of_id(study, iid)
    if i is None:
        raise ValueError("That piece is no longer installed. Select it again.")
    ox, oy, opid, oturn = study.equipment[i]
    material = finish_of(study, iid) if finish == "keep" else finish
    out = se.revise(study, i, ox if x is None else x, oy if y is None else y, opid if pid is None else pid,
                    oturn if turn is None else turn, material)
    assert index_of_id(out, iid) is not None
    return out, iid


def reset_instance(study, iid: str):
    """Kit default finish and the original turn when it still fits; else only the finish."""
    try:
        return edit_instance(study, iid, turn=0, finish=None)
    except ValueError:
        return edit_instance(study, iid, finish=None)


def remove_instance(study, iid: str):
    i = index_of_id(study, iid)
    if i is None:
        raise ValueError("That piece is no longer installed.")
    return se.remove(study, i)
