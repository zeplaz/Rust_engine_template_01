"""One way to open any Studio item. Back is the shell's own history (``StudioShell.go_back``)."""

from __future__ import annotations

from pathlib import Path
from tkinter import messagebox

from rust_engine_mcp import game_catalog, kit_document, material_library, studio_projects, vehicle_document
from rust_engine_mcp import study_equipment, vehicle_roles
from rust_engine_mcp.street_lamp_preview import STATES, TIERS

from .studio_shell import BACK_DEPTH, capture_place

GONE = {"design": "That design", "kit": "That equipment kit", "kit_draft": "That kit draft",
        "material": "That material", "vehicle": "That vehicle", "lamp": "That street lamp",
        "role": "That building role", "vehicle_role": "That vehicle role"}
# Pages with typed fields that are lost if the page is rebuilt while one cannot be used.
FIELD_PAGES = {"Materials": "material_page", "Vehicles": "vehicle_page"}


def open(lab, kind: str, key) -> bool:
    """Show one item. False when it is gone or the artist chose to stay; the page is then unchanged.

    ``key``: design or kit draft file, kit piece id, material id, vehicle family,
    "tier/state" for a lamp, or a game building row for a role.
    """
    show = _FINDERS[kind](lab, key)
    if show is None:
        messagebox.showinfo("Not found", f"{GONE[kind]} is no longer there. It may have been renamed or removed.",
                            parent=lab)
        return False
    return travel(lab, kind, key, show)


def travel(lab, kind: str, key, show) -> bool:
    """Leave the page as ``open`` does, run ``show`` and keep the old place for Back."""
    if not _may_leave(lab, kind, key):
        return False
    trail = lab.shell.trail
    before, newest = _place(lab), trail[-1] if trail else None
    if not show():
        return False
    # The shell notes the old page itself when the page changes; another item on the same page is noted here.
    if not (trail and trail[-1] is not newest) and before["section"] and _place(lab) != before:
        trail.append(before)
        del trail[:-BACK_DEPTH]
        lab.shell.refresh_marks(force=True)
    return True


def _place(lab):
    place = capture_place(lab)
    if place["section"] == "Street lamps":
        place["item"] = f"{lab.lamp_tier.get()}/{lab.lamp_state.get()}"
    return place


def _may_leave(lab, kind, key):
    """The open page's own leave check. Design and kit replacement ask inside their own open."""
    if lab.section == "Game buildings" and getattr(lab, "game_page", None) is not None:
        return (kind == "role" and key == lab.game_page.rid) or lab.game_page.confirm_discard()
    page = getattr(lab, FIELD_PAGES.get(lab.section, ""), None)
    if page is not None and page.winfo_exists():
        return bool(page.flush())  # the page says what is wrong with the value
    if lab.section == "Equipment kits" and kind not in ("kit", "kit_draft"):
        page = getattr(lab, "kit_page", None)
        if page is not None and page.winfo_exists() and not page.flush():
            from .kit_workspace import confirm_leave

            return confirm_leave(lab)
    return True


def _failed(lab, title, error):
    messagebox.showerror(title, str(error), parent=lab)
    return False


def _design(lab, key):
    path = Path(key)
    row = next((r for r in studio_projects.list_projects() if r[1] == path), None)
    if row is None:
        return None
    _, _, kind, name = row

    def show():
        lab.load_path(path, name)  # asks before it replaces unsaved work
        return lab.section == "Create" and lab.paths.get(kind) == path

    return show


def _kit(lab, key):
    if key not in study_equipment.library()[1]:
        return None

    def show():
        from .kit_workspace import open_kits

        doc = getattr(lab, "kit_doc", None)
        if doc is not None and doc.dirty and doc.piece.get("piece_id") == key:
            return open_kits(lab) is not None  # keep the edits in hand
        return open_kits(lab, key) is not None

    return show


def _kit_draft(lab, key):
    path = Path(key)
    if not path.is_file():
        return None

    def show():
        from .kit_workspace import confirm_leave, open_kits

        doc = getattr(lab, "kit_doc", None)
        if doc is None or doc.path != path:
            if not confirm_leave(lab):
                return False
            try:
                doc = kit_document.open_draft(path)
            except (OSError, ValueError, KeyError, TypeError) as err:
                return _failed(lab, "Could not open the kit draft", err)
            lab.kit_doc, lab.kit_instance = doc, None
        return open_kits(lab) is not None

    return show


def _material(lab, key):
    library = getattr(lab, "material_library", None) or material_library.MaterialLibrary()
    if key not in library.ids():
        return None

    def show():
        lab.materials(key)
        return lab.material_page.pid == key

    return show


def _vehicle(lab, key):
    if key not in vehicle_document.families():
        return None

    def show():
        lab.vehicles(key)
        return lab.vehicle_page.family == key

    return show


def _lamp(lab, key):
    tier, _, state = str(key).partition("/")
    if tier not in TIERS or state not in STATES:
        return None

    def show():
        import tkinter as tk

        for attr, value in (("lamp_tier", tier), ("lamp_state", state)):
            if not hasattr(lab, attr):
                setattr(lab, attr, tk.StringVar(lab, value))
            getattr(lab, attr).set(value)
        lab.street_lamps()
        return True

    return show


def _role(lab, key):
    if key not in game_catalog.row_ids():
        return None

    def show():
        lab.game_buildings(key)
        return lab.game_page.rid == key

    return show


def vehicle_roles_of(lab):
    """The vehicle roles as the Vehicles page holds them, or None when the file cannot be read."""
    doc = getattr(lab, "role_doc", None)
    if doc is not None:
        return doc
    try:
        return vehicle_roles.RoleDocument.open()
    except (OSError, ValueError, KeyError, TypeError):
        return None


def _vehicle_role(lab, key):
    doc = vehicle_roles_of(lab)
    if doc is None or key not in doc.roles:
        return None
    family = doc.family(key)
    if family not in vehicle_document.families():
        return None

    def show():
        lab.vehicles(family)
        page = lab.vehicle_page
        if page.family != family:
            return False
        page.go("Role")
        return page.role_panel is not None and page.role_panel.pick(key)

    return show


_FINDERS = {"design": _design, "kit": _kit, "kit_draft": _kit_draft, "material": _material,
            "vehicle": _vehicle, "lamp": _lamp, "role": _role, "vehicle_role": _vehicle_role}
