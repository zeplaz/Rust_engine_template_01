"""Studio shell around the Building draft (W "Toolboxes and layout", "Quality and refresh checks").

Header tabs, unsaved marks, Back, short pop-ups, top strip overflow, toolbox state, center view modes with independent zoom and pan, the
selection inspector, the bottom status line, responsive collapse and disabled-command reasons.
Everything here is view state: nothing enters a Study, a package or an export hash.
"""
from __future__ import annotations

from dataclasses import dataclass
import tkinter as tk
from tkinter import ttk

from .aps_tooltips import _Tooltip
from rust_engine_mcp import study_equipment
from rust_engine_mcp.study_export_extent import wall_section_problems_for_study
from rust_engine_mcp.study_plan import entrance_review, inactive_edits, yard_held_bays

CENTER_MODES = ("Split", "Plan only", "Draft only")
TOOL_GROUPS = ("Select", "Shape and height", "Openings", "Use tags", "Courtyard", "Process equipment")
# Plan-focused brush shortcuts. R, F and L stay piece rotation, finish and lock.
BRUSH_KEYS = {"i": "", "h": "Height", "d": "Door", "x": "Clear"}
SEVERITY = {"error": "✖ Error", "warning": "▲ Warning", "note": "● Note"}
# Logical widths (px at 96 dpi) below which the layout gives up space, in this order.
INSPECTOR_MIN, ONE_DOCK_MIN, SECONDARY_MIN = 1500, 1400, 1000
# Header tabs in the order of the Studio plan ("One workspace"). Library is the Designs tab, and the
# building editor counts as part of it. Everything else lives under More.
TABS = ("Library", "Equipment kits", "Materials", "Vehicles", "Street lamps")
MORE_PAGES = ("Create", "Game buildings", "Toolboxes")
# Header items that give up room first: the last tabs fold into More. Designs and Save design never fold.
OVERFLOW_ORDER = ("Save copy", "Street lamps", "Vehicles", "Materials", "Equipment kits")
DIRTY_MARK = "● "
BACK_DEPTH = 30
ZOOM_LIMITS = (0.5, 4.0)
# B1.12 readability: every Studio gap is a step on the 4 px grid.
SPACE = (0, 4, 8, 12, 16, 24)
# Control boundary against the dark Studio ground (reuses the disabled-ink slate): clears 3:1.
CONTROL_EDGE = "#69798b"
# Landing strip on the production tools, per APS theme. Light: sash slate edge and the APS warn hue
# (#865800, 4.5:1 on the selection fill; the theme token now matches). Dark: muted edge
# and the stock warn token.
TOOL_ACCENTS = {"light": dict(edge="#6b8299", warn="#865800"), "dark": dict(edge="#9aa0ad", warn="#e0b050")}
TEXT_MIN, BOUNDARY_MIN = 4.5, 3.0


def brush_key(brush):
    """Shortcut letter shown beside an active brush, or ''."""
    return next((k.upper() for k, b in BRUSH_KEYS.items() if b == brush), "")


def brush_caption(brush):
    name = "Inspect" if not brush else brush.removeprefix(study_equipment.BRUSH_PREFIX)
    if brush.startswith(study_equipment.BRUSH_PREFIX):
        name = study_equipment.piece_label(name)
    key = brush_key(brush)
    return f"Active · {name}" + (f"   [{key}]" if key else "")


def group_of(brush, rows):
    """Toolbox group holding a brush, so only that group opens by default."""
    if brush.startswith(study_equipment.BRUSH_PREFIX):
        return "Process equipment"
    for groups in rows:
        for title, kinds in groups:
            if brush in kinds:
                return title
    return None


def bay_metres(cell):
    x, y = cell
    return f"Bay {x+1},{y+1}   ·   x {x*4}–{x*4+4} m   ·   y {y*4}–{y*4+4} m"


def layout_plan(width, height=0):
    """What a logical window size keeps: inspector first, then one dock, then the secondary view."""
    return dict(inspector=width >= INSPECTOR_MIN, one_dock=width < ONE_DOCK_MIN,
                secondary=width >= SECONDARY_MIN)


# ------------------------------------------------------------------ readability audit (B1.12)

def _luminance(colour):
    h = colour.lstrip("#")
    if len(h) == 3:
        h = "".join(c*2 for c in h)
    channels = [int(h[i:i+2], 16)/255 for i in (0, 2, 4)]
    lin = [c/12.92 if c <= 0.03928 else ((c+0.055)/1.055)**2.4 for c in channels]
    return 0.2126*lin[0] + 0.7152*lin[1] + 0.0722*lin[2]


def contrast_ratio(fg, bg):
    """WCAG 2 contrast ratio between two #rrggbb colours (1.0 – 21.0)."""
    hi, lo = sorted((_luminance(fg), _luminance(bg)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


# (foreground, background, role) by palette name. Text needs 4.5:1, boundaries 3:1.
STUDIO_TEXT_PAIRS = (
    ("INK", "BG"), ("INK", "CARD"), ("INK", "ACTIVE"), ("INK", "STAGE_BG"), ("INK", "CARD_PRESSED"),
    ("MUTED", "BG"), ("MUTED", "CARD"), ("MUTED", "ACTIVE"), ("ACCENT", "BG"), ("ACCENT", "CARD"),
    ("ACCENT", "ACTIVE"), ("BG", "ACCENT"), ("BG", "ACCENT_PRESSED"), ("WARN", "BG"), ("WARN", "CARD"),
    ("TOOL_TEXT", "TOOL_SELECT"), ("TOOL_WARN", "TOOL_SELECT"), ("TOOL_WARN", "TOOL_PANEL"),
)
STUDIO_BOUNDARY_PAIRS = (
    ("ACCENT", "BG"), ("ACCENT", "CARD"),  # keyboard focus ring
    ("CONTROL_EDGE", "BG"), ("CONTROL_EDGE", "CARD"),  # unfocused control edge on dark ground
    ("TOOL_EDGE", "TOOL_SELECT"), ("TOOL_EDGE", "TOOL_PANEL"),  # landing strip on the production tools
    ("DISABLED_INK", "BG"), ("DISABLED_INK", "CARD"),  # disabled labels stay legible (WCAG-exempt)
)


def tool_colours(mode=None):
    """Landing-strip colours for the production tools in the given (default: active) APS theme."""
    from . import aps_theme

    mode = mode or aps_theme.theme_mode()
    tokens = aps_theme._DARK_TOKENS if mode == "dark" else aps_theme._LIGHT_TOKENS
    return dict(bg=tokens["COLOR_SELECT_BG"], text=tokens["COLOR_TEXT_BODY"], panel=tokens["COLOR_PANEL_BG"],
                **TOOL_ACCENTS["dark" if mode == "dark" else "light"])


def studio_palette(mode=None):
    """Named colours the Studio and its landing strip draw with (strip in the given APS theme)."""
    from . import design_lab as d

    names = ("INK", "MUTED", "BG", "CARD", "ACTIVE", "ACCENT", "ACCENT_PRESSED", "CARD_PRESSED",
             "DISABLED_INK", "STAGE_BG", "WARN")
    palette = {n: getattr(d, n) for n in names}
    tool = tool_colours(mode)
    palette.update(CONTROL_EDGE=CONTROL_EDGE, TOOL_TEXT=tool["text"], TOOL_SELECT=tool["bg"],
                   TOOL_PANEL=tool["panel"], TOOL_WARN=tool["warn"], TOOL_EDGE=tool["edge"])
    return palette


def contrast_audit(palette, text_pairs=STUDIO_TEXT_PAIRS, boundary_pairs=STUDIO_BOUNDARY_PAIRS):
    """Failing pairs as (fg, bg, ratio, needed). Empty means the palette passes."""
    out = []
    for pairs, need in ((text_pairs, TEXT_MIN), (boundary_pairs, BOUNDARY_MIN)):
        for fg, bg in pairs:
            ratio = contrast_ratio(palette[fg], palette[bg])
            if ratio < need:
                out.append((fg, bg, round(ratio, 2), need))
    return out


def off_grid(values, step=4):
    """Spacing values that are not on the ``step`` px grid."""
    return sorted({v for v in values if int(v) % step})


def widget_spacing(widget):
    """Every padx/pady (own and geometry-manager) under ``widget``, for the 4 px grid audit."""
    import re

    def numbers(raw):
        return [int(float(n)) for n in re.findall(r"-?\d+(?:\.\d+)?", str(raw))]

    found = []
    stack = [widget]
    while stack:
        item = stack.pop()
        stack.extend(item.winfo_children())
        for key in ("padx", "pady"):
            try:
                found.extend(numbers(item.cget(key)))
            except tk.TclError:
                pass
        manager = item.winfo_manager()
        info = {}
        try:
            info = item.pack_info() if manager == "pack" else item.grid_info() if manager == "grid" else {}
        except tk.TclError:
            pass
        for key in ("padx", "pady"):
            raw = info.get(key)
            if raw not in (None, ""):
                found.extend(numbers(raw))
    return found


# ------------------------------------------------------------------ toolbox headers and dock (B1.7, B1.8)

def sticky_title(headers, top):
    """Title of the section the viewport top is inside, once its header has scrolled away.

    ``headers`` is [(y, title)] in interior pixels; ``top`` the first visible interior pixel.
    """
    current = None
    for y, title in sorted(headers):
        if y < top:
            current = title
        else:
            break
    return current


def pan_to_show(box, cells, size, margin=SPACE[2], top=SPACE[5]):
    """(dx, dy) pan that brings the bays ``cells`` inside a canvas of ``size``. (0, 0) when visible."""
    if not cells:
        return 0, 0
    ox, oy, p = box
    w, h = size
    x0 = ox + min(c[0] for c in cells)*p
    y0 = oy + min(c[1] for c in cells)*p
    x1 = ox + (max(c[0] for c in cells)+1)*p
    y1 = oy + (max(c[1] for c in cells)+1)*p

    def axis(lo, hi, low, high):
        if hi - lo > high - low or lo < low:
            return low - lo
        if hi > high:
            return high - hi
        return 0

    return axis(x0, x1, margin, w - margin), axis(y0, y1, top, h - margin)


# ------------------------------------------------------------------ validation summary

@dataclass(frozen=True)
class Issue:
    key: str
    severity: str
    text: str
    bay: tuple | None = None
    step: str = "Plan"

    def label(self):
        where = f"   ·   bay {self.bay[0]+1},{self.bay[1]+1}" if self.bay else ""
        return f"{SEVERITY[self.severity]}   ·   {self.text}{where}"


def collect_issues(study):
    """Persistent review items for the bottom line. Each names severity in text, not only colour."""
    out = []
    try:
        check = entrance_review(study)
        if not check["available"]:
            out.append(Issue("door-missing", "warning", f"Production door missing · {check['module']}"))
        for x, y in check.get("blocked") or ():
            out.append(Issue(f"door-{x}-{y}", "error", "Wall too narrow for the door", (x, y)))
    except (KeyError, ValueError, OSError):
        pass
    try:
        for row in study_equipment.review(study):
            out.append(Issue(f"piece-{row['x']}-{row['y']}-{row['piece_id']}", "error",
                             f"{study_equipment.piece_label(row['piece_id'])}: {row['reason']}",
                             (row["x"], row["y"])))
        missing = study_equipment.summary(study)["missing"]
        if missing:
            out.append(Issue("role-missing", "warning", "Role needs " + ", ".join(missing),
                             step="Role & Game Link"))
    except (KeyError, ValueError, OSError):
        pass
    lost = inactive_edits(study)
    if lost:
        out.append(Issue("inactive", "warning", f"{len(lost)} painted items outside the footprint or blocked"))
    held = yard_held_bays(study, lost)
    if held:
        out.append(Issue("yard-held", "note", f"{len(held)} open bays held at Ground by leftover items",
                         tuple(held[0])))
    for i, problem in enumerate(wall_section_problems_for_study(study)):
        out.append(Issue(f"wall-{i}", "error", problem["reason"], step="Materials"))
    return out


# ------------------------------------------------------------------ short pop-ups

def popup_box(anchor, size, bounds):
    """Top-left of a pop-up: below its control, above it when there is no room, inside ``bounds``.

    ``anchor`` is (x, y, width, height), ``size`` (width, height), ``bounds`` (left, top, right, bottom).
    """
    ax, ay, _aw, ah = anchor
    width, height = size
    left, top, right, bottom = bounds
    x = max(left, min(ax, right - width))
    y = ay + ah
    if y + height > bottom:
        y = ay - height if ay - height >= top else max(top, bottom - height)
    return x, y


def _inside(container, widget):
    return widget is not None and (str(widget) == str(container) or str(widget).startswith(f"{container}."))


class Popup(tk.Toplevel):
    """A short list of choices beside the control that asked. Use ``open_popup``.

    Esc or a click outside closes it and the keyboard goes back to the control.
    ``rows`` holds (text, command, marked) and None for a divider.
    """

    def __init__(self, control, rows):
        from . import design_lab as d

        super().__init__(control, bg=d.CONTROL_EDGE, padx=1, pady=1)
        self.withdraw()
        self.overrideredirect(True)
        self.control, self.owner = control, control.winfo_toplevel()
        self.items = []
        self._had_focus = False
        for row in rows:
            if row is None:
                tk.Frame(self, height=1, bg=d.ACTIVE).pack(fill="x")
                continue
            text, command, marked = row
            item = d.button(self, text, lambda c=command: self.choose(c), selected=marked, anchor="w")
            item.pack(fill="x")
            item.bind("<Return>", lambda _e, w=item: w.invoke())
            item.bind("<Up>", lambda _e, i=len(self.items): self.step(i - 1))
            item.bind("<Down>", lambda _e, i=len(self.items): self.step(i + 1))
            self.items.append(item)
        self.bind("<Escape>", self._escape)
        self.bind("<FocusIn>", lambda _e: setattr(self, "_had_focus", True))
        self.bind("<FocusOut>", lambda _e: self.after_idle(self._focus_left))
        self._watch_owner()
        self.owner._studio_popup = self
        self.place_beside()

    def place_beside(self):
        self.update_idletasks()
        c, o = self.control, self.owner
        anchor = c.winfo_rootx(), c.winfo_rooty(), c.winfo_width(), c.winfo_height()
        screen = 0, 0, self.winfo_screenwidth(), self.winfo_screenheight()
        if not (screen[0] <= anchor[0] < screen[2] and screen[1] <= anchor[1] < screen[3]):
            # A second monitor: stay within the window that asked.
            screen = (o.winfo_rootx(), o.winfo_rooty(),
                      o.winfo_rootx() + o.winfo_width(), o.winfo_rooty() + o.winfo_height())
        x, y = popup_box(anchor, (self.winfo_reqwidth(), self.winfo_reqheight()), screen)
        self.geometry(f"+{x}+{y}")
        self._owner_box = self._box()
        self.deiconify()
        self.lift()
        try:
            self.wm_attributes("-topmost", True)
        except tk.TclError:
            pass
        if self.items:
            self.items[0].focus_force()

    def _box(self):
        o = self.owner
        return o.winfo_rootx(), o.winfo_rooty(), o.winfo_width(), o.winfo_height()

    def _watch_owner(self):
        """One set of bindings per window; they act on whichever pop-up is open."""
        owner = self.owner
        if getattr(owner, "_studio_popup_watch", False):
            return
        owner._studio_popup_watch = True

        def current():
            popup = getattr(owner, "_studio_popup", None)
            return popup if popup is not None and popup.winfo_exists() else None

        def pressed(event):
            popup = current()
            if popup and event.widget is not popup.control:  # the control itself toggles
                popup.close()

        def moved(event):
            popup = current()
            if popup and event.widget is owner and popup._box() != popup._owner_box:
                popup.close()

        def escaped(_event):
            popup = current()
            if popup:
                popup.close()
                return "break"

        owner.bind("<ButtonPress>", pressed, add="+")
        owner.bind("<Configure>", moved, add="+")
        owner.bind("<Escape>", escaped, add="+")

    def step(self, index):
        self.items[index % len(self.items)].focus_set()
        return "break"

    def _escape(self, _event=None):
        self.close()
        return "break"

    def _focus_left(self):
        if self.winfo_exists() and self._had_focus and not _inside(self, self.focus_get()):
            self.close()

    def choose(self, command):
        self.close()
        command()

    def close(self):
        if not self.winfo_exists():
            return
        focus = self.focus_get()
        # A click into another field has already moved the keyboard there; leave it.
        give_back = focus is None or focus is self.owner or _inside(self, focus)
        away = focus is None and self._had_focus  # another program has the keyboard
        control = self.control
        self.owner._studio_popup = None
        self.destroy()
        if give_back and control.winfo_exists():
            if away:
                control.focus_set()
            else:
                control.focus_force()


def open_popup(control, rows):
    """Open the pop-up of ``control``, or close it when it is already open. Returns it or None."""
    owner = control.winfo_toplevel()
    current = getattr(owner, "_studio_popup", None)
    if current is not None and current.winfo_exists():
        same = current.control is control
        current.close()
        if same:
            return None
    return Popup(control, rows)


# ------------------------------------------------------------------ pop-up rules for ordinary windows

def watch_controls(widget):
    """Remember the control last pressed, so a window can open beside the one that asked."""
    root = widget._root()
    if getattr(root, "_studio_watching", False):
        return
    root._studio_watching = True
    root._studio_pressed = None
    root.bind_all("<ButtonPress-1>", lambda e: setattr(root, "_studio_pressed", e.widget), add="+")
    # A key means the keyboard is in use: the control that asked is then the one with the focus.
    for sequence in ("<KeyPress>", "<Tab>"):
        root.bind_all(sequence, lambda _e: setattr(root, "_studio_pressed", None), add="+")


def _focused(widget):
    try:
        return widget.focus_get()
    except (KeyError, tk.TclError):  # an open combobox list has no Python widget
        return None


def _usable(widget, owner):
    try:
        return (isinstance(widget, tk.Misc) and bool(widget.winfo_exists()) and bool(widget.winfo_viewable())
                and widget.winfo_toplevel() is owner)
    except tk.TclError:
        return False


def window_box(anchor, size, bounds):
    """``popup_box``, but beside the control when neither below nor above leaves it in sight."""
    x, y = popup_box(anchor, size, bounds)
    ax, ay, aw, ah = anchor
    width, height = size
    if y < ay + ah and y + height > ay and x < ax + aw and x + width > ax:
        if ax + aw + width <= bounds[2]:
            x = ax + aw
        elif ax - width >= bounds[0]:
            x = ax - width
    return x, y


def _place_window(window, control, owner, size):
    if not owner.winfo_viewable():
        return  # nothing to be beside; sizing a child of a hidden window would leave it 1 x 1
    window.update_idletasks()
    width, height = size or (window.winfo_reqwidth(), window.winfo_reqheight())
    anchor = control.winfo_rootx(), control.winfo_rooty(), control.winfo_width(), control.winfo_height()
    # Room for the title bar and the task bar, which the window sizes do not include.
    bounds = 0, 0, window.winfo_screenwidth() - 16, window.winfo_screenheight() - 80
    if not (bounds[0] <= anchor[0] < bounds[2] and bounds[1] <= anchor[1] < bounds[3]):
        bounds = (owner.winfo_rootx(), owner.winfo_rooty(),  # a second monitor
                  owner.winfo_rootx() + owner.winfo_width(), owner.winfo_rooty() + owner.winfo_height())
    fit = min(width, bounds[2] - bounds[0]), min(height, bounds[3] - bounds[1])
    x, y = window_box(anchor, fit, bounds)
    shrink = f"{fit[0]}x{fit[1]}" if size or fit != (width, height) else ""
    window.geometry(f"{shrink}+{x}+{y}")


def follow_popup_rules(window, *, focus=None, control=None, size=None):
    """Give an ordinary window the pop-up rules. Call it once the window is built, before it takes focus.

    It opens beside the control that asked and stays on screen, Esc closes it, ``focus`` gets the
    keyboard, and closing it returns the keyboard to where it was. Returns that last step, for a
    window that hides instead of closing.
    """
    owner = window.master.winfo_toplevel()
    was = _focused(owner)
    if was is not None and _inside(window, was):
        was = None
    if control is None:
        pressed = getattr(owner._root(), "_studio_pressed", None)
        control = pressed if _usable(pressed, owner) else was
    if not _usable(control, owner):
        control = owner
    _place_window(window, control, owner, size)

    state = getattr(window, "_studio_asked", None)
    if state is None:
        state = window._studio_asked = {}

        def give_back():
            if not owner.winfo_exists():
                return
            try:
                grab = owner.grab_current()
            except (KeyError, tk.TclError):
                grab = None
            if grab is not None and grab is not owner and not (window.winfo_exists() and _inside(window, grab)):
                return  # a follow-up question is open; the keyboard is its
            now = _focused(owner)
            if now is not None and now is not owner and not _inside(window, now):
                return  # the window's action has already put the keyboard somewhere
            target = next((w for w in (state["was"], state["control"]) if _usable(w, owner)), owner)
            if state.get("inside"):
                target.focus_force()
            else:
                target.focus_set()

        def later():
            try:
                owner.after_idle(give_back)
            except tk.TclError:  # the Studio itself is closing
                pass

        state["give_back"] = later
        window.bind("<FocusIn>", lambda _e: state.__setitem__("inside", True), add="+")
        window.bind("<Destroy>", lambda e: later() if e.widget is window else None, add="+")
        if not window.bind("<Escape>"):
            window.bind("<Escape>", lambda _e: window.destroy())
    state.update(was=was, control=control)
    if focus is not None:
        if was is not None:  # the Studio has the keyboard, so the new window may take it
            focus.focus_force()
        else:
            focus.focus_set()
    return state["give_back"]


# ------------------------------------------------------------------ unsaved work and places

def unsaved_work(lab):
    """{page: [names]} of work held in memory only. Read from each page's own state, never copied."""
    out = {}
    designs = [lab.names.get(kind) or f"Untitled {kind.lower()}"
               for kind in lab.drafts if lab.drafts[kind] != lab.saved[kind]]
    if designs:
        out["Library"] = designs
    kit = getattr(lab, "kit_doc", None)
    if kit is not None and kit.dirty:
        out["Equipment kits"] = [kit.name or study_equipment.piece_label(kit.piece["piece_id"])]
    library = getattr(lab, "material_library", None)
    if library is not None and library.dirty():
        out["Materials"] = [library.fields(pid)["label"] for pid in library.work]
    vehicles = [doc.family for doc in getattr(lab, "vehicle_docs", {}).values() if doc.dirty]
    if vehicles:
        from .vehicle_editor import names

        out["Vehicles"] = [names(family) for family in vehicles]
    roles = getattr(lab, "role_doc", None)
    if roles is not None and roles.dirty:  # the same words as the question asked on closing
        out.setdefault("Vehicles", []).append("vehicle roles")
    game = getattr(lab, "game_page", None)
    if lab.section == "Game buildings" and game is not None and game.dirty():
        out["Game buildings"] = [game.rid]
    lamps = getattr(lab, "lamp_doc", None)
    if lamps is not None and lamps.dirty:
        out["Street lamps"] = ["lamp looks"]
    return out


def scrollers(widget):
    """Every vertically scrolling widget under ``widget``, in a stable order."""
    found, stack = [], [widget]
    while stack:
        item = stack.pop()
        stack.extend(reversed(item.winfo_children()))
        if isinstance(item, (tk.Canvas, tk.Listbox, ttk.Treeview)) and str(item.cget("yscrollcommand")):
            found.append(item)
    return found


def _live(page):
    return page if page is not None and page.winfo_exists() else None


def capture_place(lab):
    """The open page, what is open on it and how far it is scrolled."""
    section = lab.section
    area = lab.workspace if section == "Create" else lab.page
    place = dict(section=section, scrolls=[w.yview()[0] for w in scrollers(area)])
    if section == "Create":
        place.update(kind=lab.kind, step=lab.step, path=lab.paths.get(lab.kind), name=lab.names.get(lab.kind))
    elif section == "Library":
        place.update(query=lab._design_query)
    elif section == "Equipment kits":
        page = _live(getattr(lab, "kit_page", None))
        place.update(doc=getattr(lab, "kit_doc", None), instance=getattr(lab, "kit_instance", None),
                     selected=getattr(page, "selected", None), turn=getattr(page, "turn", 0),
                     query=page.query.get() if hasattr(page, "query") else "")
    elif section == "Materials":
        page = _live(getattr(lab, "material_page", None))
        place.update(item=getattr(lab, "material_picked", None), query=page.query.get() if page else "")
    elif section == "Vehicles":
        page = _live(getattr(lab, "vehicle_page", None))
        place.update(item=getattr(lab, "vehicle_picked", None))
        if page:
            place.update(part=page.part, point=page.point, facing=page.facing, view=page.view.get())
    elif section == "Game buildings":
        place.update(item=getattr(getattr(lab, "game_page", None), "rid", None))
    return place


def open_place(lab, place):
    """Show a captured place again. The caller checks that the page really opened."""
    section = place["section"]
    if section == "Create":
        kind, path = place["kind"], place["path"]
        if path is not None and lab.paths.get(kind) != path:
            lab.load_path(path, place["name"])  # asks before it replaces unsaved work
            if lab.section != "Create" or lab.paths.get(kind) != path:
                return
        if (lab.kind, lab.step) != (kind, place["step"]):
            lab.select(kind, place["step"])
        lab.editor()
    elif section == "Library":
        lab._design_query = place["query"]
        lab.library()
    elif section == "Equipment kits":
        from . import kit_workspace

        doc = place["doc"]
        if doc is not getattr(lab, "kit_doc", None) and not kit_workspace.confirm_leave(lab):
            return
        lab.kit_doc, lab.kit_instance = doc, place["instance"]
        page = kit_workspace.open_kits(lab)
        if doc is None:
            page.query.set(place["query"])
        elif place["selected"] and place["selected"][1] < len(doc.rows(place["selected"][0])):
            page.turn, page.selected = place["turn"], place["selected"]
            page.refresh()
    elif section == "Materials":
        lab.materials(place["item"])
        if place["query"]:
            lab.material_page.query.set(place["query"])
    elif section == "Vehicles":
        lab.vehicles(place["item"])
        page = lab.vehicle_page
        if "part" in place:
            page.part, page.point, page.facing = place["part"], place["point"], place["facing"]
            page.view.set(place["view"])
            page.refresh()
            page.show_view()
    elif section == "Game buildings":
        lab.game_buildings(place["item"])
    else:
        lab.nav_commands[section]()


# ------------------------------------------------------------------ inspector

def _mixed(values, unit=""):
    values = sorted(set(values), key=str)
    if len(values) == 1:
        return f"{values[0]}{unit}"
    return f"mixed · {len(values)} values ({values[0]}{unit} … {values[-1]}{unit})"


def piece_rows(study, row, mode):
    pieces = study_equipment.library()[1]
    x, y, pid, turn = row
    piece = pieces.get(pid)
    if piece is None:
        return [("Mode", mode), ("Piece", pid), ("Problem", "Not in the kit library")]
    w, d = study_equipment.footprint(piece, turn)
    rows = [("Mode", mode), ("Piece", study_equipment.piece_label(pid)),
            ("Footprint", f"{w} × {d} bays · {w*4} × {d*4} m"),
            ("Height", f"{piece['game_height_m']:g} m"), ("Turn", f"{turn*90}°"),
            ("Mount", str(piece.get("mount", "ground"))), ("Ports", str(len(piece.get("ports") or ())))]
    if mode == "Placed instance":
        finish = study_equipment.finish_for(study, x, y, pid)
        rows.append(("Finish", study_equipment.finish_label(finish)))
        bad = [r["reason"] for r in study_equipment.review(study) if (r["x"], r["y"], r["piece_id"]) == (x, y, pid)]
        rows.append(("Conflicts", bad[0] if bad else "None"))
        rows.append(("Actions", "Drag to move · R rotate selected piece · F finish · Delete removes"))
    else:
        rows.append(("Finish", study_equipment.finish_label(piece.get("material"))))
        rows.append(("Actions", "Click to place · R rotate next piece"))
    return rows


def selection_rows(study, cells, picked=None, brush="", cursor=False):
    """Inspector rows for the selection: a placed instance, the armed library default, or bays.

    ``cursor=True`` labels a single uncommitted cursor bay rather than a selection, so a bare
    pointer position is never reported as "affected".
    """
    if picked:
        return piece_rows(study, picked, "Placed instance")
    if brush.startswith(study_equipment.BRUSH_PREFIX):
        pid = brush.removeprefix(study_equipment.BRUSH_PREFIX)
        return piece_rows(study, (0, 0, pid, 0), "Library default")
    cells = sorted(set(cells))
    if not cells:
        return [("Selection", "Nothing selected")]
    heights = study.heights()
    zones = {(x, y): z for x, y, z in study.zones}
    floors = [heights.get(c, 0) for c in cells]
    head = ("Cursor bay" if cursor and len(cells) == 1
            else f"{len(cells)} bay{'s' if len(cells) != 1 else ''} affected")
    rows = [("Selection", head)]
    if len(cells) == 1:
        rows.append(("Where", bay_metres(cells[0])))
    rows += [("Height", _mixed(floors, " storeys")),
             ("Floor area", f"{16*sum(1 for f in floors if f)} m²"),
             ("Support", _mixed(["Roof" if f else "Open ground" for f in floors])),
             ("Use tag", _mixed([zones.get(c, "None") for c in cells])),
             ("Locked", _mixed(["Yes" if c in study.locks else "No" for c in cells]))]
    return rows


class Inspector(tk.Frame):
    """Auxiliary inspector: the first region to collapse on narrow windows."""

    def __init__(self, parent, bg, ink, muted):
        super().__init__(parent, bg=bg, padx=SPACE[1], pady=SPACE[2])
        self.colours = ink, muted
        tk.Label(self, text="INSPECTOR", bg=bg, fg=muted, anchor="w", padx=0, pady=0,
                 font=("Segoe UI", 9, "bold")).pack(fill="x")
        self.grid_host = tk.Frame(self, bg=bg)
        self.grid_host.pack(fill="x")
        self.grid_host.columnconfigure(1, weight=1)
        self.rows = []

    def show(self, rows):
        if rows == self.rows:
            return
        self.rows = rows
        for child in self.grid_host.winfo_children():
            child.destroy()
        ink, muted = self.colours
        for i, (name, value) in enumerate(rows):
            tk.Label(self.grid_host, text=name, bg=self["bg"], fg=muted, anchor="w", padx=0, pady=0,
                     font=("Segoe UI", 9)).grid(row=i, column=0, sticky="w", padx=(0, SPACE[2]))
            tk.Label(self.grid_host, text=value, bg=self["bg"], fg=ink, anchor="w", justify="left",
                     padx=0, pady=0, wraplength=200, font=("Consolas", 9)).grid(row=i, column=1, sticky="w")

    def text(self):
        return "\n".join(f"{k}: {v}" for k, v in self.rows)


# ------------------------------------------------------------------ status line

class StatusLine(tk.Frame):
    """Bottom line: bay in metres, active action, right-click target, persistent issues."""

    def __init__(self, parent, lab, bg, ink, muted, warn):
        super().__init__(parent, bg=bg)
        self.lab = lab
        self.where = tk.StringVar(self)
        self.action = tk.StringVar(self)
        self.rmb = tk.StringVar(self)
        self.hint = tk.StringVar(self)
        for var, colour in ((self.where, ink), (self.action, ink), (self.rmb, muted), (self.hint, warn)):
            tk.Label(self, textvariable=var, bg=bg, fg=colour, anchor="w", padx=0, pady=0,
                     font=("Segoe UI", 9)).pack(side="left", padx=(0, SPACE[4]))
        self.issues_button = tk.Menubutton(self, text="✓ No issues", bg=bg, fg=muted, takefocus=1,
                                           relief="flat", font=("Segoe UI", 9, "bold"), highlightthickness=1,
                                           padx=SPACE[1], pady=SPACE[0],
                                           highlightbackground=CONTROL_EDGE, highlightcolor=ink)
        self.issues_button.pack(side="right")
        self.issues_menu = tk.Menu(self.issues_button, tearoff=False)
        self.issues_button.configure(menu=self.issues_menu)
        self.back_button = tk.Button(self, text="", relief="flat", bg=bg, fg=warn, bd=0, padx=SPACE[1], pady=SPACE[0],
                                     command=self.return_to_origin, font=("Segoe UI", 9))
        self.colours = ink, muted, warn
        self.issues = []
        self.dismissed = set()
        self.origin = None
        self._study = None

    def show_cursor(self, cell, rmb=""):
        self.where.set(bay_metres(cell) if cell else "")
        self.rmb.set(rmb.split("(Tab")[0].strip() if rmb else "")

    def show_action(self, text):
        self.action.set(text)
        self.hint.set("")

    def show_hint(self, text):
        self.hint.set(text)

    def refresh_issues(self, study):
        if study is self._study:
            return self.visible()
        self._study = study
        self.issues = collect_issues(study)
        keys = {i.key for i in self.issues}
        self.dismissed &= keys  # a resolved issue that comes back is shown again
        shown = self.visible()
        ink, muted, warn = self.colours
        worst = next((s for s in ("error", "warning", "note") if any(i.severity == s for i in shown)), None)
        self.issues_button.configure(
            text=f"{SEVERITY[worst].split()[0]} {len(shown)} issue{'s' if len(shown) != 1 else ''}" if shown
            else "✓ No issues", fg=warn if worst in ("error", "warning") else muted)
        self.issues_menu.delete(0, "end")
        for issue in shown:
            self.issues_menu.add_command(label=issue.label(), command=lambda i=issue: self.frame_issue(i))
        if shown:
            self.issues_menu.add_separator()
            self.issues_menu.add_command(label="Dismiss notes", command=self.dismiss_notes)
        return shown

    def visible(self):
        return [i for i in self.issues if i.key not in self.dismissed]

    def dismiss_notes(self):
        self.dismissed |= {i.key for i in self.issues if i.severity == "note"}
        self._study = None
        self.refresh_issues(self.lab.draft)

    def frame_issue(self, issue):
        """Go to the issue's step and bay; offer a return to where the artist was."""
        lab = self.lab
        origin = lab.step
        lab.select("Building", issue.step)
        if lab.step != issue.step:
            return False
        if issue.bay and hasattr(lab, "plan"):
            lab.plan.cursor = tuple(issue.bay)
            lab.shell.ensure_plan_visible()
            if lab.plan.study is not None:
                lab.plan.describe()
        if origin != issue.step:
            self.origin = origin
            self.back_button.configure(text=f"‹ Return to {origin}")
            self.back_button.pack(side="right", padx=SPACE[2])
        self.show_hint(issue.label())
        return True

    def return_to_origin(self):
        origin, self.origin = self.origin, None
        self.back_button.pack_forget()
        if origin:
            self.lab.select("Building", origin)


# ------------------------------------------------------------------ helpers bound by the Studio

def explain_disabled(widget, reason, say):
    """Disabled commands stay focusable and say why on focus and on hover."""
    widget.configure(takefocus=1)

    def show(_event=None):
        if str(widget.cget("state")) == "disabled":
            say(reason() if callable(reason) else reason)

    widget.bind("<FocusIn>", show, add="+")
    widget.bind("<Enter>", show, add="+")


def coalesce(widget, handler):
    """Keep only the newest pointer event and run ``handler`` once per idle frame."""
    pending = {}

    def run():
        event = pending.pop("event", None)
        if event is not None and widget.winfo_exists():
            handler(event)

    def queue(event):
        first = "event" not in pending
        pending["event"] = event
        if first:
            widget.after_idle(run)

    return queue


class ViewNav:
    """Independent zoom and pan for one center view. Ctrl+wheel zooms, middle drag pans."""

    def __init__(self, canvas, redraw):
        self.canvas, self.redraw = canvas, redraw
        self.zoom, self.pan = 1.0, (0, 0)
        self._grab = None
        canvas.bind("<Control-MouseWheel>", lambda e: self.zoom_by(1.25 if e.delta > 0 else 0.8), add="+")
        canvas.bind("<ButtonPress-2>", self.grab, add="+")
        canvas.bind("<B2-Motion>", self.drag, add="+")
        canvas.bind("<ButtonRelease-2>", lambda _e: setattr(self, "_grab", None), add="+")

    def zoom_by(self, factor):
        self.zoom = min(ZOOM_LIMITS[1], max(ZOOM_LIMITS[0], self.zoom*factor))
        self.redraw()

    def grab(self, event):
        self._grab = (event.x - self.pan[0], event.y - self.pan[1])

    def drag(self, event):
        if self._grab:
            self.pan = (event.x - self._grab[0], event.y - self._grab[1])
            self.redraw()

    def reset(self):
        self.zoom, self.pan = 1.0, (0, 0)
        self.redraw()

    def state(self):
        return self.zoom, self.pan


class StudioShell:
    """Shell state for one DesignLab. Reads the lab, writes only widgets and view state."""

    def __init__(self, lab):
        self.lab = lab
        watch_controls(lab)
        self.center_mode = "Split"
        self.selection = set()
        self.layout = layout_plan(10_000)
        self.toolbox_scroll = {}
        self.pins = {}
        self.overflowed = ()
        self.cursor_known = False
        self.sticky = None  # pinned toolbox section header (B1.7)
        self._installed = False
        self.trail = []  # places Back can return to, newest last
        self.restoring = False
        self.designs_view = "Library"
        self.header_width = 0
        self.header_heading = True
        self._marks = None

    # -- header tabs, unsaved marks and Back
    def open_tab(self, title):
        """A tab press. Designs returns to the design in hand, and a second press lists them all."""
        lab = self.lab
        if lab.section != title and not self.may_leave():
            return
        if title == "Library":
            if lab.section != "Library":
                if lab.section != "Create" and self.designs_view == "Create":
                    lab.editor()
                else:
                    lab.library()
        elif lab.section != title:
            lab.nav_commands[title]()

    def may_leave(self):
        """Catalogue admin keeps its edits only on the page, so ask before the page goes."""
        page = getattr(self.lab, "game_page", None)
        return self.lab.section != "Game buildings" or page is None or page.confirm_discard()

    def leaving(self, section):
        """Called by the lab before it replaces the open page with ``section``."""
        lab = self.lab
        if not self.restoring and lab.section and section != lab.section:
            self.trail.append(capture_place(lab))
            del self.trail[:-BACK_DEPTH]
        if section in ("Library", "Create"):
            self.designs_view = section

    def go_back(self):
        lab = self.lab
        if not self.trail or not self.may_leave():
            return False
        place = self.trail.pop()
        self.restoring = True
        try:
            open_place(lab, place)
        finally:
            self.restoring = False
        if lab.section != place["section"]:  # the artist declined to leave
            self.trail.append(place)
            return False
        lab.update_idletasks()  # the rebuilt page needs its scroll ranges first
        area = lab.workspace if lab.section == "Create" else lab.page
        for widget, at in zip(scrollers(area), place["scrolls"]):
            widget.yview_moveto(at)
        self.refresh_marks(force=True)
        return True

    def page_label(self, title):
        return self.lab.nav_labels.get(title, title)

    def tip(self, title):
        """Tooltip of a tab: its key, and the work that is not saved."""
        text = f"{self.page_label(title)}   ·   Ctrl+{TABS.index(title) + 1}"
        names = unsaved_work(self.lab).get(title)
        return text + (f"\nUnsaved work: {', '.join(names)}" if names else "")

    def more_tip(self):
        work = unsaved_work(self.lab)
        rows = [f"{self.page_label(t)}: {', '.join(work[t])}" for t in (*self.overflowed, *MORE_PAGES)
                if t in work and t != "Create"]
        return "Unsaved work\n" + "\n".join(rows) if rows else "More pages"

    def back_tip(self):
        if not self.trail:
            return "Back   ·   no earlier page yet"
        return f"Back to {self.page_label(self.trail[-1]['section'])}   ·   Alt+Left"

    def bind_tip(self, widget, text):
        """A tooltip whose words are read when it opens, for pointer and keyboard alike."""
        for event in ("<Enter>", "<FocusIn>"):
            widget.bind(event, lambda _e: _Tooltip.show_for(widget, text()), add="+")
        for event in ("<Leave>", "<FocusOut>", "<ButtonPress>", "<Unmap>", "<Destroy>"):
            widget.bind(event, lambda _e: _Tooltip.hide(), add="+")

    def open_tab_id(self):
        section = self.lab.section
        return "Library" if section == "Create" else section

    def more_rows(self):
        lab, work = self.lab, unsaved_work(self.lab)
        here = lab.section

        def row(title):
            mark = DIRTY_MARK if title in work else ""
            marked = title == (here if title in MORE_PAGES else self.open_tab_id())
            command = lambda: self.open_tab(title)
            return mark + self.page_label(title), command, marked

        folded = [row(t) for t in TABS if t in self.overflowed]
        rows = folded + ([None] if folded else []) + [row(t) for t in MORE_PAGES]
        if "Save copy" in self.overflowed and here == "Create":
            rows += [None, ("Save copy", lab.nav_commands["Save copy"], False)]
        return rows

    def open_more(self):
        _Tooltip.hide()
        return open_popup(self.lab.more_button, self.more_rows())

    def refresh_marks(self, force=False):
        """Open page and unsaved work on the header. Writes only when something changed."""
        lab = self.lab
        if not getattr(lab, "more_button", None):
            return
        work = unsaved_work(lab)
        key = (lab.section, tuple(sorted(work)), self.overflowed, bool(self.trail))
        if key == self._marks and not force:
            return
        self._marks = key
        open_id = self.open_tab_id()
        for title in TABS:
            self._mark(lab.navigation[title], self.page_label(title), title == open_id, title in work)
        under_more = (*(t for t in TABS if t in self.overflowed), *MORE_PAGES)
        self._mark(lab.more_button, "More  ▾", open_id in under_more and open_id != "Library",
                   any(t in work for t in under_more if t not in ("Create", "Library")))
        lab.back_nav.configure(state="normal" if self.trail else "disabled")
        self.fit_header()

    def _mark(self, item, text, is_open, dirty):
        from . import design_lab as d

        # Open: bold and underlined, so it reads without colour. Unsaved: a dot.
        item.configure(text=(DIRTY_MARK if dirty else "") + text, bg=d.ACTIVE if is_open else d.CARD,
                       fg=d.ACCENT if is_open else d.INK,
                       font=("Segoe UI", 10, "bold underline") if is_open else ("Segoe UI", 10))

    # -- center
    def set_center(self, mode):
        assert mode in CENTER_MODES, mode
        self.center_mode = mode
        self.lab.layout_preview()
        self.lab.refresh()

    def effective_center(self):
        """Center mode after responsive collapse: a narrow window drops the secondary view."""
        if self.center_mode == "Split" and not self.layout["secondary"]:
            return "Plan only"
        return self.center_mode

    def ensure_plan_visible(self):
        if self.lab.on_plan() and self.effective_center() == "Draft only":
            self.set_center("Split")

    # -- selection shared by plan and draft
    def focus_bay(self, cell):
        """Select a reported bay so the plan and inspector show the same target."""
        plan = self.lab.plan
        if not (0 <= cell[0] < self.lab.draft.width and 0 <= cell[1] < self.lab.draft.depth):
            return False
        self.ensure_plan_visible()
        plan.pick(None)
        self.selection = {tuple(cell)}
        plan.cursor = tuple(cell)
        self.cursor_known = True
        self.refresh_inspector()
        plan.describe()
        plan.focus_set()
        return True

    def toggle_select(self, cell):
        self.selection ^= {cell}
        self.refresh_inspector()
        return cell in self.selection

    def selected_cells(self):
        lab = self.lab
        picked = getattr(lab.plan, "picked", None)
        if picked:
            piece = study_equipment.library()[1].get(picked[2])
            if piece:
                return study_equipment.cells(piece, picked[0], picked[1], picked[3])
        if self.selection:
            return sorted(self.selection)
        known = lab.plan.study is not None or self.cursor_known
        return [lab.plan.cursor] if known else []

    def install(self):
        """Bind the toolbox header pin and the dock-open framing once the lab widgets exist."""
        lab = self.lab
        if self._installed or not hasattr(lab, "toolbox") or not hasattr(lab, "plan"):
            return
        self._installed = True
        status = getattr(lab, "status_line", None)
        if status is not None and status.winfo_manager() == "pack":
            status.pack_configure(padx=SPACE[4])  # the bottom line sits on the 4 px grid
        canvas = lab.toolbox._canvas
        scrollbar_set = lab.toolbox._vscroll.set

        def scrolled(first, last):
            scrollbar_set(first, last)
            self.update_sticky()

        canvas.configure(yscrollcommand=scrolled)
        self.sticky = tk.Button(lab.toolbox, relief="flat", bd=0, anchor="w", padx=SPACE[1], pady=SPACE[1],
                                highlightthickness=1, highlightbackground=CONTROL_EDGE,
                                command=self.jump_to_sticky, font=("Segoe UI", 9, "bold"))
        self.sticky_target = None
        lab.plan.bind("<Configure>", lambda _e: lab.after_idle(self.keep_selection_visible), add="+")

    # -- B1.7 toolbox section headers stay reachable while scrolling
    def toolbox_headers(self):
        """[(y, title, widget)] for each toolbox group header, in interior pixels."""
        lab = self.lab
        bar = getattr(lab, "brush_bar", None)
        if bar is None or not bar.winfo_exists():
            return []
        out = []
        for child in bar.winfo_children():
            if isinstance(child, tk.Button):
                text = str(child.cget("text"))
                if text[:1] in ("−", "+") and text[1:4] == "   ":
                    out.append((bar.winfo_y() + child.winfo_y(), text[4:], child))
        return out

    def update_sticky(self):
        lab = self.lab
        if self.sticky is None or not lab.toolbox.winfo_exists():
            return None
        canvas = lab.toolbox._canvas
        heads = self.toolbox_headers()
        top = canvas.canvasy(0)
        title = sticky_title([(y, t) for y, t, _w in heads], top)
        if not title:
            self.sticky.place_forget()
            self.sticky_target = None
            return None
        head = next(w for _y, t, w in heads if t == title)
        self.sticky_target = head
        self.sticky.configure(text=f"▲   {title}", bg=head.cget("bg"), fg=head.cget("fg"),
                              activebackground=head.cget("bg"))
        self.sticky.place(x=0, y=0, width=canvas.winfo_width() or 220)
        self.sticky.lift()
        return title

    def jump_to_sticky(self):
        """Scroll the pinned section header back into view (its expand/collapse is then one click)."""
        lab, head = self.lab, self.sticky_target
        if head is None or not head.winfo_exists():
            return
        canvas = lab.toolbox._canvas
        total = max(1, lab.toolbox.interior.winfo_height())
        y = lab.brush_bar.winfo_y() + head.winfo_y()
        canvas.yview_moveto(max(0.0, y/total))
        self.update_sticky()
        head.focus_set()

    # -- B1.8 selected bay stays visible when a dock opens
    def keep_selection_visible(self):
        lab = self.lab
        plan = getattr(lab, "plan", None)
        if plan is None or plan.study is None or not hasattr(plan, "grid_box") or not plan.winfo_exists():
            return (0, 0)
        if not plan.winfo_manager():
            return (0, 0)
        cells = self.selected_cells()
        size = plan.winfo_width(), plan.winfo_height()
        if min(size) < 40:
            return (0, 0)
        dx, dy = pan_to_show(plan.grid_box, cells, size)
        if dx or dy:
            nav = lab.plan_nav
            nav.pan = (nav.pan[0] + dx, nav.pan[1] + dy)
            nav.redraw()
        return dx, dy

    def refresh_inspector(self):
        lab = self.lab
        inspector = getattr(lab, "inspector", None)
        if inspector is None:
            return
        self.install()
        if lab.kind != "Building" or not self.layout["inspector"]:
            inspector.pack_forget()
            return
        if not inspector.winfo_manager():
            inspector.pack(fill="x", before=lab.scroll, pady=(0, SPACE[2]))
        picked = getattr(lab.plan, "picked", None)
        brush = lab.brush.get() if lab.on_plan() else ""
        cursor_known = lab.plan.study is not None or self.cursor_known
        if picked:
            source, cells, cursor = "Placed equipment", (), False
        elif lab.on_plan() and brush.startswith(study_equipment.BRUSH_PREFIX):
            source, cells, cursor = "Equipment library default", (), False
        elif self.selection:
            source, cells, cursor = f"Selected bays ({len(self.selection)})", self.selection, False
        elif cursor_known:
            source, cells, cursor = "Cursor bay", [lab.plan.cursor], True
        else:
            source, cells, cursor = "Nothing selected", (), False
        try:
            rows = selection_rows(lab.draft, cells, picked, brush, cursor=cursor)
        except (KeyError, ValueError, OSError) as exc:
            rows = [("Selection", f"Unavailable · {exc}")]
        inspector.show([("Selection source", source), *rows])
        lab.plan.selection = set(self.selection)
        if lab.plan.study is not None and lab.plan.winfo_exists():
            lab.plan.draw_selection()

    # -- toolbox state per workspace
    def remember_toolbox(self, step):
        canvas = self.lab.toolbox._canvas
        self.toolbox_scroll[step] = canvas.yview()[0]

    def restore_toolbox(self, step):
        canvas = self.lab.toolbox._canvas
        at = self.toolbox_scroll.get(step, 0.0)
        self.lab.after_idle(lambda: canvas.winfo_exists() and canvas.yview_moveto(at))

    def toggle_pin(self, step, brush):
        pins = self.pins.setdefault(step, [])
        if brush in pins:
            pins.remove(brush)
        else:
            pins.append(brush)
        return list(pins)

    # -- responsive layout
    def logical(self, pixels):
        scale = self.lab.winfo_fpixels("1i") / 96.0
        return pixels / scale if scale > 0 else pixels

    def relayout(self, width=None, height=None):
        lab = self.lab
        top = lab.winfo_toplevel()
        pixels = width if width is not None else top.winfo_width()
        width = self.logical(pixels)
        height = self.logical(height if height is not None else top.winfo_height())
        if width < 200:  # not mapped yet
            return self.layout
        self.layout = layout_plan(width, height)
        inspector = getattr(lab, "inspector", None)
        if inspector is not None:
            if self.layout["inspector"] and lab.kind == "Building":
                inspector.pack(fill="x", before=lab.scroll, pady=(0, SPACE[2]))
            else:
                inspector.pack_forget()
        lab.show_dock()
        lab.layout_preview()
        self.fit_header(pixels)
        return self.layout

    def fit_header(self, width=None):
        """Fold the last tabs into More before anything on the header clips.

        ``width`` is the window in pixels, so larger text at 150 % folds sooner by itself.
        """
        lab = self.lab
        self.header_width = width or self.header_width
        width = self.header_width
        if not width:
            return self.overflowed
        items = dict(lab.navigation)
        items["Save copy"] = lab.save_copy_button
        hidden, heading = [], True

        def needed():
            used = 32 + lab.back_nav.winfo_reqwidth() + 8 + lab.more_button.winfo_reqwidth() + 8
            used += lab.search_box.winfo_reqwidth() + 8
            used += lab.links_button.winfo_reqwidth() + 4
            used += lab.header_title.winfo_reqwidth() + 22 if heading else 0
            used += sum(lab.navigation[t].winfo_reqwidth() + 4 for t in TABS if t not in hidden)
            if lab.section == "Create":
                used += lab.title_label.winfo_reqwidth() + 24 + lab.save_button.winfo_reqwidth() + 6
                used += 0 if "Save copy" in hidden else lab.save_copy_button.winfo_reqwidth() + 6
            return used

        for title in OVERFLOW_ORDER:
            if needed() <= width:
                break
            hidden.append(title)
            if title == "Save copy" and needed() > width:
                heading = False  # the window title already says where we are
        if tuple(hidden) == self.overflowed and heading == self.header_heading:
            return self.overflowed
        for title in OVERFLOW_ORDER:
            items[title].pack_forget()
        lab.header_title.pack_forget()
        if heading:
            lab.header_title.pack(side="left", padx=(0, 22), before=lab.back_nav)
        for title in TABS[1:]:
            if title not in hidden:
                items[title].pack(side="left", padx=2, before=lab.more_button)
        if "Save copy" not in hidden:
            lab.save_copy_button.pack(side="right", padx=3, after=lab.save_button)
        self.overflowed, self.header_heading = tuple(hidden), heading
        self.refresh_marks()
        return self.overflowed


def remember_place(lab):
    """Note where the author is in the open design, for this session only; never saved with it."""
    path = lab.paths.get(lab.kind)
    if path is not None:
        lab.places[path] = (lab.step, lab.brush.get(), lab.plan.cursor, lab.plan_nav.state(),
                            lab.draft_nav.state(), dict(lab.view_angles))


def return_to_place(lab):
    """Reopening a design returns to its step, tool, bay and views instead of the first step."""
    place = lab.places.get(lab.paths.get(lab.kind))
    if place is None:
        return
    step, brush, cursor, plan_view, draft_view, turns = place
    lab.view_angles = dict(turns)
    lab.plan_nav.zoom, lab.plan_nav.pan = plan_view
    lab.draft_nav.zoom, lab.draft_nav.pan = draft_view
    if step != lab.step:
        lab.select(lab.kind, step)
    if lab.on_plan():
        lab.plan.cursor = cursor
        lab.set_brush(brush)
    lab.refresh()


def snapshot(lab):
    """What a production route must hand back unchanged."""
    return dict(kind=lab.kind, step=lab.step, brush=lab.brush.get(), draft=lab.draft,
                undo=len(lab.history[lab.kind]), redo=len(lab.future[lab.kind]),
                plan_zoom=lab.plan_nav.state(), draft_zoom=lab.draft_nav.state(),
                cursor=lab.plan.cursor, picked=lab.plan.picked, selection=frozenset(lab.shell.selection),
                center=lab.shell.center_mode, turns=dict(lab.view_angles))
