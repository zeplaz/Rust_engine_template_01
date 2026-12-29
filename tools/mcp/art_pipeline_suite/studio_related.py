"""Links from the open page to the items it uses, or that use it. Back returns to the same place.

The list is worked out when it is asked for, from what is open and selected, so no page holds its own copy.
"""

from __future__ import annotations

import json
from pathlib import Path

from rust_engine_mcp import kit_document, studio_projects, study_equipment, vehicle_document, vehicle_roles
from rust_engine_mcp.study_instances import id_at

from . import studio_links
from .studio_shell import open_popup

MAX_ROWS = 16
NOTHING = "Nothing linked to what is open"
ARROW = "  →"
# The jobs that carry goods to and from buildings (truck_view.rs truck_role).
FREIGHT = ("cargo_light", "cargo_heavy", "cargo_tanker")


def open_links(lab):
    """The pop-up under the header's Links button."""
    found = links(lab)
    rows = [(text + ARROW, action, False) for text, action in found[:MAX_ROWS]]
    if len(found) > MAX_ROWS:
        rows.append((f"{len(found) - MAX_ROWS} more. Use search (Ctrl+F) to reach them.", lambda: None, False))
    return open_popup(lab.links_button, rows or [(NOTHING, lambda: None, False)])


def links(lab):
    """``[(text, action)]`` for the open page. An action opens the item through ``studio_links``."""
    page = _PAGES.get(lab.section)
    out, seen = [], set()
    for text, action in page(lab) if page else ():
        if text not in seen:
            seen.add(text)
            out.append((text, action))
    return out


def _open(lab, text, kind, key):
    return text, lambda: studio_links.open(lab, kind, key)


def _material_ids(lab):
    library = getattr(lab, "material_library", None) or studio_links.material_library.MaterialLibrary()
    return {pid: library.fields(pid)["label"] for pid in library.ids()}


def _open_material(lab, names, material, where):
    """A row only for a library material; a built-in pattern has no page."""
    if material in names:
        yield _open(lab, f"Open material {names[material]}  ·  {where}", "material", material)


def _names(path: Path, material: str) -> bool:
    try:
        return json.dumps(material) in path.read_text(encoding="utf-8")
    except (OSError, UnicodeError):
        return False


def _vehicle_name(family: str) -> str:
    from .vehicle_editor import names

    return names(family)


def _vehicle_uses(lab, material: str):
    """Families linking a material: as open on the Vehicles page, else as saved or kept as a draft."""
    docs = getattr(lab, "vehicle_docs", {})
    for family in vehicle_document.families():
        if family in docs:
            used = material in docs[family].value.get("material_links", {}).values()
        else:
            used = any(_names(folder / f"{family}{suffix}", material) for folder, suffix in
                       ((vehicle_document.grammar_dir(), ".ron"), (vehicle_document.drafts_root(), ".json")))
        if used:
            yield family


def material_uses(material: str):
    """``[(kind, key, text)]`` of the saved designs and the kits that name a material."""
    out = [("design", path, f"Open design {name}")
           for _when, path, _kind, name in studio_projects.list_projects() if _names(path, material)]
    out += [("kit", pid, f"Open kit {study_equipment.piece_label(pid)}")
            for pid, piece in study_equipment.library()[1].items() if json.dumps(material) in json.dumps(piece)]
    out += [("kit_draft", path, f"Open kit draft {name}")
            for name, _family, path in kit_document.list_drafts()[0] if _names(path, material)]
    return out


def _materials_page(lab):
    material = lab.material_page.pid
    if not material:
        return
    for kind, key, text in material_uses(material):
        yield _open(lab, text, kind, key)
    for family in _vehicle_uses(lab, material):
        yield _open(lab, f"Open vehicle {_vehicle_name(family)}", "vehicle", family)
    family = getattr(lab, "vehicle_picked", None)
    if family in getattr(lab, "vehicle_docs", {}):
        def paint():
            def show():
                lab.vehicle_docs[family].paint_from("body", material)  # the page's Undo takes it back
                lab.vehicles(family)
                return lab.section == "Vehicles"

            studio_links.travel(lab, "vehicle", family, show)

        yield f"Use on vehicle {_vehicle_name(family)}  ·  body colour", paint
    study = lab.drafts["Building"]
    if repr(material) in repr(study):
        yield "Show the open design that uses it", lambda: _to_plan(lab)
    doc = getattr(lab, "kit_doc", None)
    if doc is not None and material in study_equipment.finish_choices():
        name = doc.name or study_equipment.piece_label(doc.piece["piece_id"])

        def use():
            def show():
                doc.set_field("material", material)  # the kit page's Undo takes it back
                return _show_kits(lab)

            studio_links.travel(lab, "kit", doc.piece["piece_id"], show)

        yield f"Use on kit {name}  ·  body finish", use


def _show_kits(lab):
    from .kit_workspace import open_kits

    return open_kits(lab) is not None


def _to_plan(lab, cell=None, pick=None):
    from .design_lab import PLAN
    from .role_workspace import show_in_plan

    def show():
        lab.editor()
        lab.select("Building", PLAN)
        if cell is not None:
            show_in_plan(lab, [cell])
            lab.plan.picked = pick
        return lab.section == "Create"

    return studio_links.travel(lab, "plan", cell, show)


def _kit_page(lab):
    doc, page = getattr(lab, "kit_doc", None), getattr(lab, "kit_page", None)
    if doc is None:
        return
    names = _material_ids(lab)
    group, index = getattr(page, "selected", ("parts", 0))
    rows = doc.piece.get(group)
    if isinstance(rows, list) and index < len(rows) and isinstance(rows[index], dict):
        yield from _open_material(lab, names, rows[index].get("material"), "selected part")
    yield from _open_material(lab, names, doc.piece.get("material"), "body finish")
    yield from _open_material(lab, names, doc.piece.get("trim_material"), "trim finish")
    pid = doc.piece["piece_id"]
    placed = next((e for e in lab.drafts["Building"].equipment if e[2] == pid), None)
    if placed is not None:
        x, y = placed[:2]
        yield "Show on plan", lambda: _to_plan(lab, (x, y), tuple(placed[:4]))


def _piece_in_hand(lab):
    """The placed piece picked on the plan, or the one covering the cursor bay."""
    study = lab.draft
    picked = getattr(lab.plan, "picked", None)
    if picked is not None and tuple(picked[:4]) in study.equipment:
        return tuple(picked[:4])
    cx, cy = lab.plan.cursor
    pieces = study_equipment.library()[1]
    for x, y, pid, turn in study.equipment:
        if pid in pieces:
            width, depth = study_equipment.footprint(pieces[pid], turn)
            if x <= cx < x + width and y <= cy < y + depth:
                return x, y, pid, turn
    return None


def _edit_kit(lab, piece):
    study = lab.draft
    pid = piece[2]
    instance = id_at(study, study.equipment.index(piece))

    def show():
        from .kit_workspace import open_kits

        doc = getattr(lab, "kit_doc", None)
        if doc is not None and doc.dirty and doc.piece.get("piece_id") == pid:
            lab.kit_instance = instance
            return open_kits(lab) is not None  # keep the edits in hand
        return open_kits(lab, pid, instance) is not None

    return studio_links.travel(lab, "kit", pid, show)


def _create_page(lab):
    from .design_lab import GAME

    if lab.kind != "Building":
        return
    study, names = lab.draft, _material_ids(lab)
    if study.catalog_id and lab.step == GAME:
        yield _open(lab, f"Open role {study.catalog_id}", "role", study.catalog_id)
        yield from _freight_links(lab)
    piece = _piece_in_hand(lab)
    if piece is not None:
        x, y, pid = piece[:3]
        label = study_equipment.piece_label(pid)
        if pid in study_equipment.library()[1]:
            yield f"Edit this kit  ·  {label}", lambda: _edit_kit(lab, piece)
        yield from _open_material(lab, names, study_equipment.finish_for(study, x, y, pid), label)
    yield from _open_material(lab, names, study.surface.material, "walls")
    for *_wall, finish in study.wall_finishes:
        yield from _open_material(lab, names, finish.surface.material, "a local wall")


def _vehicle_role_link(lab, roles, role):
    family = roles.family(role)
    if family in vehicle_document.families():
        yield _open(lab, f"Open vehicle role {vehicle_roles.role_label(role)}  ·  {_vehicle_name(family)}",
                    "vehicle_role", role)


def _freight_links(lab):
    roles = studio_links.vehicle_roles_of(lab)
    for role in FREIGHT:
        if roles is not None and role in roles.roles:
            yield from _vehicle_role_link(lab, roles, role)


def _vehicle_page(lab):
    page = lab.vehicle_page
    doc = getattr(page, "doc", None)
    if doc is None:
        return
    names = _material_ids(lab)
    for slot, material in doc.value.get("material_links", {}).items():
        yield from _open_material(lab, names, material, f"{vehicle_document.label(slot)} colour")
    roles = page.role_doc
    if roles is None:
        return
    if page.view.get() == "Role" and page.role_panel is not None:
        role = page.role_panel.role
        if role is None:
            return
        holder = roles.family(role)
        if holder != page.family:
            yield from _vehicle_role_link(lab, roles, role)
        if role in FREIGHT and lab.drafts["Building"].catalog_id:
            yield "Show the open design that freight serves", lambda: _to_plan(lab)
        return
    for role in roles.held_by(page.family):
        yield from _vehicle_role_link(lab, roles, role)


def _catalog_page(lab):
    from .design_lab import GAME

    rid = lab.game_page.rid
    if rid and lab.drafts["Building"].catalog_id == rid:
        def back():
            def show():
                lab.editor()
                lab.select("Building", GAME)
                return lab.section == "Create"

            studio_links.travel(lab, "role", rid, show)

        yield "Back to role step", back
    if rid:
        yield from _freight_links(lab)


_PAGES = {"Create": _create_page, "Equipment kits": _kit_page, "Materials": _materials_page,
          "Vehicles": _vehicle_page, "Game buildings": _catalog_page}
