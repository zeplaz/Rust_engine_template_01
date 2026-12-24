"""Studio shell around the Building draft (W "Toolboxes and layout", "Quality and refresh checks").

Top strip overflow, toolbox state, center view modes with independent zoom and pan, the
selection inspector, the bottom status line, responsive collapse and disabled-command reasons.
Everything here is view state: nothing enters a Study, a package or an export hash.
"""
from __future__ import annotations

from dataclasses import dataclass
import tkinter as tk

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
# Header items that fold into the overflow menu first; the name and Save design never fold.
OVERFLOW_ORDER = ("Toolboxes", "Street lamps", "Game buildings", "Materials", "Vehicles", "Equipment kits", "Save copy")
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
        self.center_mode = "Split"
        self.selection = set()
        self.layout = layout_plan(10_000)
        self.toolbox_scroll = {}
        self.pins = {}
        self.overflowed = ()
        self.cursor_known = False
        self.sticky = None  # pinned toolbox section header (B1.7)
        self._installed = False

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

    def fit_header(self, width):
        """Fold secondary header actions into the overflow menu before the name or Save clips."""
        lab = self.lab
        items = dict(lab.navigation)
        items["Save copy"] = lab.save_copy_button
        for title in OVERFLOW_ORDER:
            items[title].pack_forget()
        lab.more_button.pack_forget()
        hidden = []

        def needed():
            used = lab.header_title.winfo_reqwidth() + lab.file_actions.winfo_reqwidth() + 60
            used += sum(item.winfo_reqwidth() + 4 for t, item in lab.navigation.items() if t not in hidden)
            used += lab.save_copy_button.winfo_reqwidth() if "Save copy" not in hidden else 0
            return used + (lab.more_button.winfo_reqwidth() if hidden else 0)

        for title in OVERFLOW_ORDER:
            if needed() <= width:
                break
            hidden.append(title)
        for title, item in lab.navigation.items():
            if title not in hidden:
                item.pack(side="left", padx=(0, SPACE[1]))
        if "Save copy" not in hidden:
            lab.save_copy_button.pack(side="right", padx=(SPACE[1], 0), after=lab.save_button)
        menu = lab.more_menu
        menu.delete(0, "end")
        for title in hidden:
            menu.add_command(label=lab.nav_labels.get(title, title), command=lab.nav_commands[title])
        if hidden:
            lab.more_button.pack(side="left", padx=(0, SPACE[1]))
        self.overflowed = tuple(hidden)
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
