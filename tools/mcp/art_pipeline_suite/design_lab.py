"""Artist-facing workspace. Each asset keeps an independent, undoable draft."""
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, replace
import json
import os
from pathlib import Path
import time
import tkinter as tk
from tkinter import colorchooser, filedialog, messagebox, simpledialog, ttk

from PIL import Image, ImageTk
from rust_engine_mcp.design_study import (
    BODIES, FACADES, SHAPES, SKIES, Study, Surface, building_frame, building_scene, read_project,
    plan_image, repo_root, stage, vehicle_image,
)
from rust_engine_mcp.study_preview import (BEHAVIOURS, HZ_SCALE, LIGHT_IN_GAME, LIGHT_KINDS, LIGHT_TYPES, LIGHT_WHEN,
                                           OPERATING, OPERATING_NAMES, PULSE_CHZ, PreviewState, AIMED, SWIVELS, ARC_DEG, RPM, heading_vector,
                                           LIGHT_SIZES, SIZE_SLOT, TUNING_LIMITS, light_tuning, tune_light)
from rust_engine_mcp.surface_rules import PALETTES, generate_maps, is_library, relight, source_stamp
from rust_engine_mcp.studio_projects import (design_records, filter_designs, list_projects,
                                             new_project, placement_for, project_design_id,
                                             projects_root, save_project)
from . import design_choices
from .scrollable import ScrollableFrame
from .shape_library import list_shapes, open_shape_editor
from .plan_canvas import PlanCanvas, ZONE as ZONE_COLOURS, held_reasons, CONNECT
from .studio_search_box import SearchBox
from .studio_related import open_links
from .aps_theme import COLOR_PASS, ink_on
from .studio_shell import CONTROL_EDGE
from .studio_shell import TABS, follow_popup_rules
from .studio_shell import (BRUSH_KEYS, CENTER_MODES, Inspector, StatusLine, StudioShell, ViewNav,
                           brush_caption, brush_key, coalesce, explain_disabled, group_of,
                           remember_place, return_to_place)
from .study_damage import (STAGES, breaking_offset, damage_note, tile_fractions, strike_fractions,
                           strike_note, warheads)
from .aps_tooltips import bind_aps_tooltip
from .game_buildings import GameBuildingsPage
from rust_engine_mcp.study_plan import (paint_bay, inactive_edits, entrance_review, power_review,
                                        power_note, catalog_rows, catalog_building, catalog_choices,
                                        tag_note, yard_held_bays, clear_yard_leftovers, outlet_note)
from rust_engine_mcp.study_geometry import DOOR_STYLES, CONNECTOR_KINDS
from rust_engine_mcp import study_equipment
from rust_engine_mcp.study_plan import (resize_lot, protect_equipment, lot_clips, clip_summary, crop_lot,
                                        reposition_offset, toggle_lock, place_connector)
from rust_engine_mcp.design_study import ZONES, YARD_FILLS, HOME_STARTERS, home_starter, home_hints

CHANNELS = ("Lit", "Albedo", "Normal", "Height", "Depth", "Bump", "Roughness", "Metallic", "AO", "ORM")
SURFACES = {
    "Kiln brick": (4, 8, 7, 50), "Limestone": (3, 5, 5, 50),
    "Cast concrete": (2, 2, 2, 0), "Oak boards": (2, 10, 3, 35),
    "Painted steel": (3, 3, 3, 0), "Bare alloy": (4, 2, 4, 0),
}
GAME = "Role & Game Link"
OPEN_PLAN = "Open plan"


def home_advice(study):
    hints = home_hints(study)
    return "Home advice (saving is never blocked)\n" + ("\n".join(hints) if hints else "Nothing to flag.")


def surface_choices():
    """The one finish list for walls and surfaces: Studio patterns, then every library material."""
    return tuple(PALETTES) + tuple(study_equipment.finish_choices())


FLOW = {
    "Building": ("Plan", GAME, "Materials", "Lighting", "Review & export"),
    "Texture": ("Materials", "Check maps", "Review & export"),
    "Vehicle": ("Body", "Materials", "Lighting", "Review & export"),
}
TOOLS = {
    "Browse building kits": ("buildings", "catalog"), "Edit an assembly": ("buildings", "assembly"),
    "Edit variants": ("buildings", "variants"), "Pack a building atlas": ("buildings", "atlas"),
    "Browse material profiles": ("buildings", "materials"), "Edit effects": ("buildings", "effects"),
    "Edit parameter frames": ("buildings", "param_frame"), "Edit massing": ("buildings", "voxel_massing"),
    "Build landscapes": ("landscape", "landscape_presets"), "Browse vehicle families": ("vehicles", "vehicle_families"),
    "Inspect vehicle sheets": ("vehicles", "vehicle_workspace"), "Landscape rules": ("landscape", "landscape_grammar"),
    "Landscape states": ("landscape", "landscape_states"), "Pack landscape atlas": ("landscape", "landscape_atlas"),
    "Review jobs & handoffs": ("buildings", "dashboard"),
}
GROUPS = (
    ("Building kits","Select a kit, assemble its modules and prepare visual variants.",
     ("Browse building kits","Edit an assembly","Edit variants")),
    ("Materials & effects","Look up registered finishes and layer effects on an assembly.",
     ("Browse material profiles","Edit effects")),
    ("Layout studies","Edit parameter hints and the engine’s small massing grid.",
     ("Edit parameter frames","Edit massing")),
    ("Landscapes","Choose a preset and validate the rules and states before baking.",
     ("Build landscapes","Landscape rules","Landscape states","Pack landscape atlas")),
    ("Vehicle sheets","Find existing vehicle art and inspect its sheet and metadata.",
     ("Browse vehicle families","Inspect vehicle sheets")),
    ("Baking & delivery","Pack baked frames or check a queued Blender handoff.",
     ("Pack a building atlas","Review jobs & handoffs")),
)
RELATED = {
    GAME: ("Browse building kits", "Edit variants"),
    "Plan": ("Browse building kits","Edit an assembly","Edit massing"),
    "Materials": ("Browse material profiles","Edit effects"),
    "Check maps": ("Browse material profiles",),
    "Body": ("Browse vehicle families","Inspect vehicle sheets"),
    "Lighting": ("Edit variants",),
    "Review & export": ("Review jobs & handoffs",),
}
PLAN = "Plan"
# Brushes beside the plan, grouped by what they change. Use tags carry their plan colour.
# W toolbox groups: Select, Shape and height, Openings, Use tags, Courtyard, Process equipment.
BRUSH_ROWS = (
    (("Select",("",)),("Shape and height",("Height","Smokestack","Vent","Tank","Transformer","AC","Clear")),
     ("Openings",("Door",))),
    (("Use tags",ZONES),),
    (("Courtyard",YARD_FILLS),),
)
# PK-3 connector runs between equipment ports: one brush per run kind, keyed by CONNECT.
CONNECTOR_LABELS = {"PipeRun": "Pipe run", "PipeRack": "Pipe rack", "Conveyor": "Conveyor",
                    "RailSpur": "Rail spur", "Cable": "Cable"}
# The Lighting step paints lights on the same plan. Select picks a light to edit.
LIGHT_BRUSH_ROWS = ((("Lights",LIGHT_KINDS),("",("Select",))),)
LIGHTING = "Lighting"
PLAN_SECTIONS = ("Shape","Entrance","Courtyard","Equipment & tags")
# Damage preview: the engine's stage pattern (fire/flood fallback) or placed strikes (blast carve).
STRIKES = "Strikes"
DAMAGE_MODES = STAGES + (STRIKES,)
SWATCHES = ("#ffdb38","#ffc878","#e8f1ff","#ff2919","#62e0ff","#7cff6b")
INK, MUTED, BG, CARD, ACTIVE, ACCENT = ("#edf3fc","#aab9cc","#111722","#1c2635","#263c50","#70e0c3")
# Pressed / disabled button states and the 3D stage backdrop (named so panels never carry raw hex).
ACCENT_PRESSED, CARD_PRESSED, DISABLED_INK, STAGE_BG = ("#93efda","#32485f","#69798b","#202c3c")
WARN = "#f2b866"


SHORT_PREVIEW = 480  # Pixels of preview column under which its notes give way to the views.


REQUEST_WORDS = {"queued": "Waiting"}


def plain_id(text):
    return str(text).replace("_", " ").capitalize()


def role_choices():
    """(row, name) for the role pickers. The id stays only where two roles share a name."""
    pairs = [(row, text.rsplit("  ·  ", 1)[0]) for row, text in catalog_choices()]
    names = [name for _, name in pairs]
    return [(row, f"{name}  ·  {row}" if names.count(name) > 1 else name) for row, name in pairs]


def role_names(ids):
    """What a role picker shows for each id: its name, or the id when the game has no name for it."""
    names = dict(role_choices())
    return [names.get(row, row) for row in ids]


def label(parent, text, *, size=10, color=INK, bold=False, **kwargs):
    return tk.Label(parent, text=text, fg=color, bg=parent.cget("bg"), anchor="w",
                    font=("Segoe UI",size,"bold" if bold else "normal"), **kwargs)


def button(parent, title, action, *, primary=False, selected=False, padx=10, pady=6, **kw):
    return tk.Button(parent, text=title, command=action, relief="flat", bd=0,
                     bg=ACCENT if primary else ACTIVE if selected else CARD,
                     fg=BG if primary else INK,
                     activebackground=ACCENT_PRESSED if primary else CARD_PRESSED,
                     activeforeground=BG if primary else INK, disabledforeground=DISABLED_INK,
                     cursor="hand2", highlightthickness=1, highlightcolor=ACCENT,
                     highlightbackground=CONTROL_EDGE, padx=padx, pady=pady,  # 3:1 unfocused edge
                     font=("Segoe UI",10,"bold" if primary else "bold underline" if selected else "normal"), **kw)


class DesignLab(tk.Frame):
    def __init__(self, parent):
        super().__init__(parent, bg=BG)
        self.pool = ThreadPoolExecutor(max_workers=1)
        self.bind("<Destroy>", self._destroyed, add="+")
        self.preview_pool = ThreadPoolExecutor(max_workers=1)
        self.running = False
        self.timer = self.maps = self.last_surface = self.current = None
        self.kind = "Building"
        self.step = PLAN
        self.open_sections = {"Shape","Entrance","Courtyard","Lights"}
        self.drafts = {"Building": Study(shape="Open U", sky="Dusk", width=9),
                       "Texture": Study(), "Vehicle": Study(surface=Surface(
                           material="Painted steel", columns=3, rows=3, stagger=0, joint=3))}
        self.history = {key: [] for key in FLOW}
        self.future = {key: [] for key in FLOW}
        self.generated = None  # The seed the open building came from (design_choices record).
        self.accepted = []  # Accepted designs, so Undo and Redo move the seed too.
        self.pins = {}
        self.exports = {}
        self.busy = False
        self.role_workspace = None
        self.vars = {}
        self.status = tk.StringVar(self)
        self.trace = tk.StringVar(self)
        self.compare = tk.BooleanVar(self)
        self.brush = tk.StringVar(self, "Height")
        self.page_brushes = {PLAN: "Height", LIGHTING: "Roof lamp"}
        # Preview only: never stored in the design.
        self.damage = tk.StringVar(self, "Intact")
        self.damage_offset = (0, 0)
        self.strikes = []
        self.warhead = tk.StringVar(self, "medium")
        self.operating = tk.StringVar(self, OPERATING_NAMES[0])
        self.animate = tk.BooleanVar(self, True)
        self.anim_t = 0.0
        self.anim_clock = time.perf_counter()
        self.anchors = []
        self.light_sel = None
        self.light_job = None
        self.light_list = None
        self.channel = tk.StringVar(self, "Lit")
        self.repeat = tk.StringVar(self, "1 × 1")
        self.size = tk.StringVar(self, "512")
        self.start_from = tk.StringVar(self, OPEN_PLAN)
        self.valid = True
        self.defaults = self.drafts.copy()
        self.saved = self.drafts.copy()
        self.paths = {}
        self.places = {}
        self.names = {}
        self.section = ""
        self._design_query = ""
        self.title_var = tk.StringVar(self)
        header = tk.Frame(self, bg=BG, padx=16, pady=10)
        header.pack(fill="x")
        self.header_title = label(header, "Artist Studio", size=15, bold=True)
        self.header_title.pack(side="left", padx=(0,22))
        self.shell = StudioShell(self)
        self.back_nav = button(header, "‹ Back", self.shell.go_back, padx=8, pady=5, state="disabled")
        self.back_nav.pack(side="left", padx=(0,8))
        self.shell.bind_tip(self.back_nav, self.shell.back_tip)
        self.navigation = {}
        # Catalogue administration is distinct from linking a draft to a role.
        self.nav_labels = {"Library": "Designs", "Game buildings": "Catalogue admin"}
        self.nav_commands = {"Library": self.library, "Create": self.editor, "Equipment kits": self.equipment_kits,
                             "Materials": self.materials, "Vehicles": self.vehicles,
                             "Street lamps": self.street_lamps, "Game buildings": self.game_buildings,
                             "Toolboxes": self.toolboxes, "Save copy": lambda: self.save_draft(copy=True)}
        for title in TABS:
            item = button(header,self.nav_labels.get(title,title),lambda t=title: self.shell.open_tab(t))
            item.pack(side="left",padx=2)
            item.bind("<Return>", lambda _e, w=item: w.invoke())
            self.shell.bind_tip(item, lambda t=title: self.shell.tip(t))
            self.navigation[title] = item
        # Less used pages, and whatever the window has no room for.
        self.more_button = button(header, "More  ▾", self.shell.open_more, padx=10, pady=5)
        self.more_button.pack(side="left", padx=2)
        for key in ("<Return>", "<Down>"):
            self.more_button.bind(key, lambda _e: self.more_button.invoke())
        self.shell.bind_tip(self.more_button, self.shell.more_tip)
        self.search_box = SearchBox(header, self)
        self.search_box.pack(side="left", padx=(8, 0))
        parent.bind("<Control-f>", self.search_box.focus_search, add="+")
        # Related items of the open page and what is selected on it.
        self.links_button = button(header, "Links  ▾", lambda: open_links(self), padx=10, pady=5)
        self.links_button.pack(side="left", padx=(6, 0))
        for key in ("<Return>", "<Down>"):
            self.links_button.bind(key, lambda _e: self.links_button.invoke())
        parent.bind("<Control-l>", lambda _e: self.links_button.invoke(), add="+")
        self.file_actions = tk.Frame(header,bg=BG)
        self.save_button = button(self.file_actions,"Save design",self.save_draft,primary=True)
        self.save_button.pack(side="right",padx=3)
        self.save_copy_button = button(self.file_actions,"Save copy",lambda:self.save_draft(copy=True))
        self.save_copy_button.pack(side="right",padx=3)
        self.title_label = label(self.file_actions,"",textvariable=self.title_var,color=MUTED)
        self.title_label.pack(side="right",padx=12)
        tk.Frame(self,height=1,bg=ACTIVE).pack(fill="x")
        self.workspace = tk.Frame(self,bg=BG)
        self.page = tk.Frame(self,bg=BG)
        footer = tk.Frame(self.workspace, bg=BG, padx=14, pady=10)
        footer.pack(side="bottom", fill="x")
        self.next = button(footer, "", self.advance, primary=True)
        self.next.pack(side="right")
        self.back = button(footer, "Back", self.previous)
        self.back.pack(side="right", padx=8)
        label(footer, "", textvariable=self.status, color=MUTED, wraplength=610, justify="left").pack(side="left")
        self.status_line = StatusLine(self.workspace, self, BG, INK, MUTED, WARN)
        self.status_line.pack(side="bottom", fill="x", padx=16)
        rail = tk.Frame(self.workspace, bg=BG, padx=10, pady=4)
        rail.pack(fill="x")
        rail_top = tk.Frame(rail, bg=BG)
        rail_top.pack(fill="x")
        self.rail_actions = tk.Frame(rail, bg=BG)
        self.asset_title = label(rail, "BUILDING", color=MUTED, size=9, bold=True)
        self.asset_title.pack(in_=rail_top, side="left", padx=(0,10))
        self.steps = tk.Frame(rail, bg=BG)
        self.steps.pack(in_=rail_top, side="left")
        self.context = tk.Menubutton(rail, text="Tools  ▾", bg=CARD, fg=INK, takefocus=1,
                                     activebackground=ACTIVE, activeforeground=INK, padx=10, pady=5)
        self.context.pack(in_=self.rail_actions, side="right")
        self.tools_menu = tk.Menu(self.context, tearoff=False)
        self.context.configure(menu=self.tools_menu)
        # Top strip: current review action, undo and redo beside the step shortcuts.
        self.review_action = button(rail, "Review & export", self.review_command, padx=8, pady=4)
        self.review_action.pack(in_=self.rail_actions, side="right", padx=6)
        self.undo = button(rail, "Undo", lambda: self.travel(False), padx=8, pady=4)
        self.redo = button(rail, "Redo", lambda: self.travel(True), padx=8, pady=4)
        self.redo.pack(in_=self.rail_actions, side="right", padx=(2,6))
        self.undo.pack(in_=self.rail_actions, side="right")
        def fit_rail(_event=None):
            needed = (self.asset_title.winfo_reqwidth() + self.steps.winfo_reqwidth()
                      + self.rail_actions.winfo_reqwidth() + 30)
            compact = rail.winfo_width() < needed
            if getattr(self, "_rail_compact", None) == compact:
                return
            self._rail_compact = compact
            self.rail_actions.pack_forget()
            if compact:
                self.rail_actions.pack(fill="x", pady=(3,0))
            else:
                self.rail_actions.pack(in_=rail_top, side="right")
        rail.bind("<Configure>", fit_rail)
        self.steps.bind("<Configure>", lambda _: rail.after_idle(fit_rail))
        self.dock = tk.Frame(self.workspace, bg=BG, padx=5)
        self.toolbox = ScrollableFrame(self.dock)
        self.toolbox.pack(fill="both", expand=True)
        self.toolbox._canvas.configure(width=232, height=240, bg=BG)
        self.brush_bar = tk.Frame(self.toolbox.interior, bg=BG)
        self.dock_toggle = button(rail, "Hide brushes", self.toggle_dock, padx=6, pady=4)
        self.dock_visible = True
        self.brush_open = {}
        self.right = tk.Frame(self.workspace, bg=CARD, padx=12, pady=12)
        self.right.pack(side="right", fill="y")
        self.heading = label(self.right, "", size=15, bold=True)
        self.heading.pack(fill="x", pady=(0,10))
        self.inspector = Inspector(self.right, CARD, INK, MUTED)
        self.scroll = ScrollableFrame(self.right)
        self.scroll.pack(fill="both", expand=True)
        self.scroll._canvas.configure(width=276, height=260, bg=CARD)
        self.panel = tk.Frame(self.scroll.interior, bg=CARD)
        self.panel.pack(fill="both", expand=True)
        preview = tk.Frame(self.workspace, bg=BG, padx=10, pady=10)
        preview.pack(fill="both", expand=True)
        self.preview_frame = preview
        bar = tk.Frame(preview, bg=BG)
        bar.pack(fill="x", pady=(0,8))
        self.render = button(bar, "Blender preview", self.open_blender)
        self.render.pack(side="right")
        # Center: Split, Plan only or Draft only. Each view keeps its own zoom and pan.
        self.center_bar = tk.Frame(bar, bg=BG)
        self.center_buttons = {}
        for mode in CENTER_MODES:
            item = button(self.center_bar, mode, lambda m=mode: self.shell.set_center(m), padx=6, pady=4)
            item.pack(side="left", padx=1)
            self.center_buttons[mode] = item
        self.palette_buttons = {}
        self.stage_area = tk.Frame(preview,bg=BG)
        self.stage_area.pack(fill="both",expand=True)
        self.stage_area.bind("<Configure>",self.layout_preview)
        self.plan = PlanCanvas(self.stage_area,self.paint)
        # PK-2 process equipment: next placement's quarter turns and the kit family shown.
        self.equip_turn = 0
        self.equip_family = tk.StringVar(self, "")
        self.equip_piece = tk.StringVar(self, "")
        self.equip_note = None
        # PK-9 finish for the next placement and for F on a placed piece; "Kit default" = none.
        self.equip_finish = tk.StringVar(self, study_equipment.finish_label(None))
        self.plan.on_finish = self.apply_finish
        self.plan.on_drop_tool = self.drop_tool
        # Esc anywhere in the Studio window (not only with the plan focused) steps out of the tool.
        self.winfo_toplevel().bind("<Escape>", self.escape, add="+")
        self.plan.on_rotate = self.rotate_equipment
        self.plan.on_move = self.move_equipment
        self.plan.on_inspect = self.open_equipment
        self.plan.on_lock = self.toggle_lock
        self.plan.on_connector = self.place_connector
        self.plan.on_remove_connector = self.remove_connector
        self.plan.on_hover = self.status_line.show_cursor
        self.plan.on_select_toggle = self.shell.toggle_select
        self.plan.on_brush_key = self.brush_shortcut
        self.plan.on_blocked = self.status.set
        self.plan.on_layers_room = self.layout_preview
        self.plan.brush_keys = BRUSH_KEYS
        self.plan_nav = self.plan.nav = ViewNav(self.plan, self.plan.draw)
        self.canvas = tk.Canvas(self.stage_area, bg=STAGE_BG, highlightthickness=0, width=240, height=240)
        self.canvas.bind("<Configure>", self.draw)
        self.draft_nav = ViewNav(self.canvas, self.draw)
        self.view_angles = {}
        self.yard_views = []
        self.draft_views = []
        self.preview_error = None
        self.canvas.bind("<Motion>", coalesce(self.canvas, self.inspect_yard), add="+")
        self.canvas.bind("<Button-1>", self.pick_draft_bay, add="+")
        self.canvas.bind("<Leave>", lambda _: self.canvas.delete("yard_hint"), add="+")
        self.view_controls = tk.Frame(self.canvas, bg=STAGE_BG)
        for caption, delta in (("View left", -1), ("Reset view", 0), ("View right", 1)):
            button(self.view_controls, caption, lambda n=delta: self.turn_draft(n),
                   padx=4, pady=3).pack(side="left", padx=1)
        bar = self.pin_bar = tk.Frame(preview, bg=BG)
        bar.pack(fill="x", pady=(8,0))
        self.pin_button = button(bar, "Pin version", self.pin_current)
        self.pin_button.pack(side="left")
        self.compare_button = button(bar, "Compare", self.toggle_compare)
        self.compare_button.pack(side="left", padx=4)
        self.revert = button(bar, "Restore pin", self.restore_pin)
        self.revert.pack(side="left")
        self.state_bar = self.build_state_bar(preview)
        self.trace_label = label(preview, "", textvariable=self.trace, color=MUTED, wraplength=460, justify="left")
        self.trace_label.pack(fill="x", pady=(6,0))
        preview.bind("<Configure>", self.fit_preview_notes, add="+")
        for key in ("<Control-z>", "<Control-y>", "<Control-s>", "<Control-o>"):
            parent.bind(key, self.shortcut, add="+")
        for n in range(1, 6):
            parent.bind(f"<Control-Key-{n}>", lambda _e, i=n-1: self.tab_shortcut(i), add="+")
            parent.bind(f"<Alt-Key-{n}>", lambda _e, i=n-1: self.step_shortcut(i), add="+")
        parent.bind("<Alt-Left>", self.back_shortcut, add="+")
        reasons = ((self.undo, "Undo · nothing to undo in this draft"), (self.redo, "Redo · nothing to redo"),
                   (self.back, "Back · this is the first step"),
                   (self.next, "Export · a package is already being written"),
                   (self.compare_button, "Compare · pin a version first"),
                   (self.revert, "Restore pin · pin a version first"),
                   (self.pin_button, "Pin version · wait for the preview to finish updating"))
        for widget, reason in reasons:
            explain_disabled(widget, reason, self.status_line.show_hint)
        self.winfo_toplevel().bind("<Configure>", self._toplevel_resized, add="+")
        self.thumbnails = {}
        self.select("Building")
        self.anim_job = self.after(120, self.tick)

    def fit_preview_notes(self, event):
        """A short window (or large text) drops the two notes so the plan and draft stay visible."""
        short = event.height < SHORT_PREVIEW
        self.place_pin_bar(short, event.width)
        if short == (not self.trace_label.winfo_manager()):
            return
        if short:
            self.state_note.pack_forget()
            self.trace_label.pack_forget()
        else:
            self.state_note.pack(fill="x", pady=(4,0))
            self.trace_label.pack(fill="x", pady=(6,0))
        self.fit_state_bar()

    def place_pin_bar(self, short, width):
        """In a short window the pin buttons share the top row, which gives the views one more row."""
        top = self.render.master
        need = sum(w.winfo_reqwidth() for w in (self.render, self.center_bar, self.pin_bar)) + 40
        target = top if short and width >= need else self.preview_frame
        if str(self.pin_bar.pack_info().get("in")) == str(target):
            return
        self.pin_bar.pack_forget()
        if target is top:
            self.pin_bar.pack(in_=top, side="left", padx=8)
        else:
            self.pin_bar.pack(in_=target, fill="x", pady=(8,0), after=self.stage_area)

    def build_state_bar(self, parent):
        """Preview-state controls under every Building view. Nothing here enters the design."""
        bar = tk.Frame(parent, bg=BG)
        row = tk.Frame(bar, bg=BG)
        row.pack(fill="x", pady=(8,0))
        title = label(row, "PREVIEW STATE", size=9, bold=True, color=MUTED)
        damage_group = tk.Frame(row, bg=BG)
        label(damage_group, "Damage").pack(side="left")
        self.damage_box = ttk.Combobox(damage_group, values=DAMAGE_MODES, textvariable=self.damage, state="readonly", width=14)
        self.damage_box.pack(side="left", padx=(4,4))
        self.damage_box.bind("<<ComboboxSelected>>", self.damage_changed)
        self.strike_tools = tk.Frame(damage_group, bg=BG)
        try:
            heads = tuple(warheads())
        except (OSError, KeyError, ValueError):
            heads = ("medium",)
        self.warhead_box = ttk.Combobox(self.strike_tools, values=heads, textvariable=self.warhead,
                                        state="readonly", width=8)
        self.warhead_box.pack(side="left", padx=(0,4))
        self.clear_strikes = button(self.strike_tools, "Clear strikes", self.reset_strikes, padx=7, pady=3)
        self.clear_strikes.pack(side="left")
        bind_aps_tooltip(self.warhead_box, "studio_strike_warhead")
        self.placement = button(row, "Another placement", self.next_placement, padx=7, pady=3)
        operating_group = tk.Frame(row, bg=BG)
        label(operating_group, "Operating").pack(side="left")
        self.operating_box = ttk.Combobox(operating_group, values=OPERATING_NAMES, textvariable=self.operating,
                                          state="readonly", width=18)
        self.operating_box.pack(side="left", padx=4)
        self.operating_box.bind("<<ComboboxSelected>>", self.refresh)
        self.motion = button(row, "Pause motion", self.toggle_motion, padx=7, pady=3)
        groups = (title, damage_group, self.placement, operating_group, self.motion)
        def fit(_event=None):
            width = row.winfo_width()
            if width < 20:
                return
            x, y, line_height = 0, 0, 0
            shown = groups
            trace = getattr(self, "trace_label", None)
            if trace is not None and not trace.winfo_manager():  # Short: the heading gives up its room.
                title.place_forget()
                shown = groups[1:]
            for group in shown:
                needed = group.winfo_reqwidth() + 8
                if x and x + needed > width:
                    x, y, line_height = 0, y + line_height, 0
                group.place(x=x, y=y)
                line_height = max(line_height, group.winfo_reqheight() + 4)
                x += needed
            height = y + line_height
            if row.winfo_reqheight() != height:
                row.configure(height=height)
        self.fit_state_bar = fit
        row.bind("<Configure>", fit)
        row.bind("<Map>", lambda _: row.after_idle(fit))
        for widget, key in ((self.damage_box,"studio_damage_preview"),(self.placement,"studio_damage_placement"),
                            (self.operating_box,"studio_operating_preview"),(self.motion,"studio_preview_motion")):
            bind_aps_tooltip(widget, key)
        self.state_note = label(bar, "", color=MUTED, wraplength=620, justify="left", size=9)
        self.state_note.pack(fill="x", pady=(4,0))
        return bar

    def damage_fracs(self):
        """Remaining integrity per local 16 m tile for the chosen damage mode, or None if intact."""
        stage = self.damage.get()
        heights = self.drafts["Building"].heights()
        if stage == STRIKES:
            return strike_fractions(heights, self.strikes, self.damage_offset)[0] if self.strikes else None
        if stage == "Intact":
            return None
        return tile_fractions(heights, stage, self.damage_offset)

    def damage_text(self):
        heights = self.drafts["Building"].heights()
        if self.damage.get() == STRIKES:
            return strike_note(heights, self.strikes, self.damage_offset)
        return damage_note(heights, self.damage.get(), self.damage_offset)

    def turn_draft(self, delta):
        """Orbit the active workspace without submitting or altering its draft."""
        self.view_angles[self.step] = (self.view_angles.get(self.step, 0)+delta)%4 if delta else 0
        self.refresh()

    def inspect_yard(self, event):
        """Use the actual displayed projection, including a comparison's pinned half."""
        self.canvas.delete("yard_hint")
        for left, top, sx, sy, probe in self.yard_views:
            hit = probe.at((event.x-left)/sx, (event.y-top)/sy)
            if hit:
                (x, y), finish, area = hit
                return self.yard_hint(f"{finish}   /   {area} m²   /   bay {x+1}, {y+1}")
        bay = self.draft_bay_at(event.x, event.y)
        if bay is not None:
            study = self.drafts["Building"]
            reason = held_reasons(study, study.heights()).get(bay)
            if reason:
                return self.yard_hint(f"{reason}   /   bay {bay[0]+1}, {bay[1]+1}", WARN)

    def yard_hint(self, text, colour=INK):
        label = self.canvas.create_text(self.canvas.winfo_width()//2, 38, anchor="n", fill=colour, text=text,
                                        font=("Segoe UI", 9, "bold"), tags="yard_hint")
        a, b, c, d = self.canvas.bbox(label)
        panel = self.canvas.create_rectangle(a-5,b-2,c+5,d+2, fill=STAGE_BG, outline="", tags="yard_hint")
        self.canvas.tag_lower(panel, label)
        return text

    def draft_bay_at(self, cx, cy):
        """Inverse-map a draft canvas point to the bay under it (roofs first), or None."""
        heights = self.drafts["Building"].heights()
        for left, top, sx, sy, view in reversed(self.draft_views):
            bay = view.bay_at((cx-left)/sx, (cy-top)/sy, heights)
            if bay is not None:
                return bay
        return None

    def pick_draft_bay(self, event):
        """Click in the draft selects the same bay as the plan; Ctrl+click adds to the selection."""
        if self.kind == "Building" and self.step == "Materials":
            from rust_engine_mcp.study_wall_pick import draft_wall_at
            for left, top, sx, sy, view in reversed(self.draft_views):
                key = draft_wall_at(self.draft, view, (event.x-left)/sx, (event.y-top)/sy)
                if key is not None:
                    self.open_wall_editor(key)
                    return
        bay = self.draft_bay_at(event.x, event.y)
        if bay is None or self.kind != "Building":
            return
        if event.state & 0x4:
            self.shell.toggle_select(bay)
        else:
            self.shell.selection.clear()
        self.plan.cursor = bay
        self.shell.cursor_known = True
        if self.plan.study is not None and self.on_plan():
            self.plan.describe()
        self.status_line.show_cursor(bay)
        self.shell.refresh_inspector()
        self.draw()

    def open_wall_editor(self, key):
        from .study_material_editor import open_editor
        if self.flush():
            open_editor(self, SURFACES, CHANNELS, face=key)

    def pick_plan_wall(self, x, y, side):
        from rust_engine_mcp.study_materials import wall_at
        try:
            key = wall_at(self.draft, x, y, side)
        except ValueError as exc:
            self.status.set(str(exc))
            return
        self.open_wall_editor(key)

    def preview_state(self):
        """Frozen preview inputs: the sim operating state and the engine damage carve."""
        fracs = self.damage_fracs()
        heads = warheads() if self.strikes and self.damage.get() == STRIKES else {}
        craters = tuple((x, y, heads[h]["radius_m"]) for x, y, h in self.strikes if h in heads)
        return PreviewState(operating=self.operating.get(), damage=self.damage.get(),
                            tile_fracs=tuple(fracs.items()) if fracs else (),
                            tile_offset=self.damage_offset, craters=craters,
                            view_turns=self.view_angles.get(self.step, 0))

    def strike(self, xm, ym, remove=False):
        """Plan click in Strikes mode: add an impact here, or remove the nearest one."""
        if remove:
            if self.strikes:
                self.strikes.remove(min(self.strikes, key=lambda s: (s[0]-xm)**2+(s[1]-ym)**2))
        else:
            self.strikes.append((xm, ym, self.warhead.get()))
        self.refresh()

    def reset_strikes(self):
        self.strikes = []
        self.refresh()

    def damage_changed(self, *_):
        if self.damage.get() == STRIKES:
            self.status.set("Strikes   /   Left click the plan to place an impact   ·   Right click removes the nearest")
        elif self.damage.get() != "Intact" and not any(f < 0.999 for _,f in self.preview_state().tile_fracs):
            # A small footprint can dodge every hit at one placement. Show one that breaks.
            self.damage_offset = breaking_offset(self.drafts["Building"].heights(), self.damage.get(),
                                                 self.damage_offset)
        self.refresh()

    def next_placement(self):
        heights = self.drafts["Building"].heights()
        stage = self.damage.get()
        if stage in ("Intact", STRIKES):
            self.damage_offset = (self.damage_offset[0]+1, self.damage_offset[1])
        else:
            self.damage_offset = breaking_offset(heights, stage, self.damage_offset)
        self.refresh()

    def toggle_motion(self):
        self.anim_t = self.motion_time()
        self.anim_clock = time.perf_counter()
        self.animate.set(not self.animate.get())
        self.motion.configure(text="Pause motion" if self.animate.get() else "Play motion")
        self.draw()

    def motion_time(self):
        if not self.animate.get():
            return self.anim_t
        return self.anim_t + time.perf_counter() - self.anim_clock

    def tick(self):
        """Redraw the animated layer (lights, smoke, fans) about nine times a second."""
        self.anim_job = None
        self.shell.refresh_marks()  # edits on any page reach the tab dots
        if (self.animate.get() and self.kind == "Building" and self.anchors and self.section == "Create"
                and self.canvas.winfo_ismapped()):
            self.draw()
        self.anim_job = self.after(110, self.tick)

    def shortcut(self, event):
        if self.winfo_ismapped() and self.section=="Create":
            {"z": lambda: self.travel(False), "y": lambda: self.travel(True),
             "s": self.save_draft, "o": self.open_recipe}[event.keysym.lower()]()
            return "break"

    def _destroyed(self, event):
        if event.widget is self:
            if getattr(self, "anim_job", None):
                self.after_cancel(self.anim_job)
                self.anim_job = None
            self.preview_pool.shutdown(wait=False, cancel_futures=True)
            self.pool.shutdown(wait=False, cancel_futures=True)

    @property
    def draft(self):
        return self.drafts[self.kind]

    def recipe(self):
        if self.kind != "Building":
            return self.drafts["Building"]
        if not self.valid:
            raise ValueError("Finish the highlighted edit")
        return self.draft

    def select(self, kind, step=None):
        if (self.timer or not self.valid) and not self.flush():
            return
        if self.on_plan():
            self.page_brushes[self.step] = self.brush.get()
            self.shell.remember_toolbox(self.step)
        if kind != self.kind:
            remember_place(self)
        self.kind = kind
        self.step = step or FLOW[kind][0]
        if self.on_plan():
            self.brush.set(self.page_brushes[self.step])
            self.shell.restore_toolbox(self.step)
        self.valid = True
        self.compare.set(False)
        self.status.set("")
        self.rebuild()

    def step_shortcut(self, index):
        """Alt+1…5 returns directly to a step of the current flow."""
        flow = FLOW[self.kind]
        if self.section == "Create" and index < len(flow):
            self.select(self.kind, flow[index])
            return "break"

    def tab_shortcut(self, index):
        """Ctrl+1…5 opens a header tab, also one that is folded into More."""
        if self.winfo_ismapped():
            self.shell.open_tab(TABS[index])
            return "break"

    def back_shortcut(self, _event=None):
        if self.winfo_ismapped():
            self.shell.go_back()
            return "break"

    def review_command(self):
        """Top-strip review action: open Review & export, or export when already there."""
        if self.step == FLOW[self.kind][-1]:
            self.advance()
        else:
            self.select(self.kind, FLOW[self.kind][-1])

    def update_review_action(self):
        issues = self.status_line.refresh_issues(self.draft) if self.kind == "Building" else []
        final = self.step == FLOW[self.kind][-1]
        text = "Export package" if final else "Review & export"
        if issues:
            text += f"  ·  {len(issues)} issue{'s' if len(issues) != 1 else ''}"
        self.review_action.configure(text=text, fg=WARN if issues else INK)

    def brush_shortcut(self, brush):
        if self.step == PLAN:
            self.set_brush(brush)

    def _toplevel_resized(self, event):
        if event.widget is not self.winfo_toplevel() or getattr(self, "_relayout_job", None):
            return
        size = (event.width, event.height)
        if size == getattr(self, "_laid_out", None):
            return
        self._laid_out = size

        def run():
            self._relayout_job = None
            if self.winfo_exists():
                self.shell.relayout()
        self._relayout_job = self.after_idle(run)

    def advance(self):
        if not self.flush():
            return
        flow = FLOW[self.kind]
        if self.step == flow[-1]:
            self.stage_study()
        else:
            self.select(self.kind, flow[flow.index(self.step)+1])

    def previous(self):
        flow = FLOW[self.kind]
        self.select(self.kind, flow[max(0,flow.index(self.step)-1)])

    def panel_group(self, title):
        """Collapsible group in the right panel; later note/field/action calls fill it."""
        is_open = title in self.open_sections
        head = button(self.panel, ("▼   " if is_open else "▶   ")+title,
                      lambda: self.toggle_section(title), anchor="w")
        head.pack(fill="x", pady=(10,2))
        self.host = self.groups[title] = tk.Frame(self.panel, bg=CARD)
        self.host.head = head
        if is_open:
            self.host.pack(fill="x", padx=(6,0), after=head)
        return self.host

    def toggle_section(self, title):
        """Show or hide one group in place; the rest of the page is left alone."""
        group = self.groups.get(title)
        if group is None or not group.winfo_exists():
            return
        self.open_sections ^= {title}
        is_open = title in self.open_sections
        group.head.configure(text=("▼   " if is_open else "▶   ")+title)
        if is_open:
            group.pack(fill="x", padx=(6,0), after=group.head)
        else:
            group.pack_forget()

    def toggle_dock(self):
        self.dock_visible = not self.dock_visible
        self.show_dock()

    def show_dock(self):
        """Brush dock and form panel; a narrow window shows one dock at a time."""
        one = self.shell.layout["one_dock"] and self.on_plan()
        if self.on_plan():
            self.dock_toggle.pack(in_=self.rail_actions, side="right", padx=5)
        else:
            self.dock_toggle.pack_forget()
        shown = self.dock_visible and self.on_plan()
        self.dock_toggle.configure(text=("Show form" if one else "Hide brushes") if shown else "Show brushes")
        if one and shown:
            self.right.pack_forget()
        else:
            self.right.pack(side="right", fill="y", before=self.preview_frame)
        if shown:
            self.dock.pack(side="left", fill="y", before=self.preview_frame)
        else:
            self.dock.pack_forget()

    def brush_group(self, title):
        """One collapsible toolbox group. State is kept per workspace; by default only the
        group holding the active brush (else the first group) is open."""
        head = button(self.brush_bar, title, None, anchor="w", pady=4)
        head.pack(fill="x", pady=(4,1))
        body = tk.Frame(self.brush_bar, bg=BG)
        key = (self.step, title)

        def show(expanded):
            self.brush_open[key] = expanded
            head.configure(text=("−   " if expanded else "+   ") + title)
            if expanded:
                body.pack(fill="x", after=head)
            else:
                body.pack_forget()

        head.configure(command=lambda: show(not self.brush_open[key]))
        if self.active_group is None:
            self.active_group = title
        show(self.brush_open.get(key, title == self.active_group))
        return body

    def brush_bar_key(self, rows):
        """Everything the brush bar shows, or None when the kit library cannot say."""
        try:
            kits = (study_equipment.families(), study_equipment.finish_choices(),
                    study_equipment.palette(self.draft.catalog_id, self.equip_family.get())
                    if self.equip_family.get() else None)
        except (ValueError, KeyError, OSError):
            return None
        return repr((rows is BRUSH_ROWS, self.step, self.brush.get(), self.shell.pins.get(self.step, ()),
                     self.draft.catalog_id, self.equip_family.get(), self.equip_turn, self.equip_finish.get(), kits))

    def build_brush_bar(self, rows=BRUSH_ROWS):
        key = self.brush_bar_key(rows)
        if key is not None and key == getattr(self, "brush_bar_built", None) and self.brush_bar.winfo_children():
            if rows is BRUSH_ROWS:  # Most edits leave every button as it was; making them again is slow.
                self.refresh_equipment_note()
            return
        for child in self.brush_bar.winfo_children():
            child.destroy()
        self.palette_buttons = {}
        self.active_group = group_of(self.brush.get(), rows)
        if self.brush.get().startswith(CONNECT):
            self.active_group = "Connectors"
        self.active_brush = label(self.brush_bar, brush_caption(self.brush.get()), size=9, bold=True,
                                  color=INK, wraplength=210, justify="left")
        self.active_brush.pack(fill="x", pady=(0,4))
        pins = [b for b in self.shell.pins.get(self.step, ())
                if any(b in kinds for groups in rows for _, kinds in groups)]
        if pins:
            row = tk.Frame(self.brush_bar, bg=BG)
            row.pack(fill="x", pady=(0,4))
            label(row, "PINNED", size=8, color=MUTED).pack(anchor="w")
            for kind in pins:
                button(row, kind or "Inspect", lambda k=kind: self.set_brush(k), padx=2, pady=2).pack(fill="x")
        for groups in rows:
            for title, kinds in groups:
                row = self.brush_group(title or ("Selection" if rows is LIGHT_BRUSH_ROWS else "Erase"))
                for column in range(2):
                    row.columnconfigure(column, weight=1, uniform="brush")
                slot = 0
                for kind in kinds:
                    cell = tk.Frame(row, bg=BG)
                    if kind in ZONE_COLOURS:
                        tk.Frame(cell, bg=ZONE_COLOURS[kind], width=5).pack(side="left", fill="y")
                    key = brush_key(kind)
                    caption = (kind or "Inspect") + (f"   [{key}]" if key else "")
                    item = button(cell, caption, lambda k=kind: self.set_brush(k),
                                  selected=self.brush.get()==kind, padx=2, pady=3, wraplength=0)
                    item.pack(fill="both", expand=True)
                    # Measure the actual scaled font before choosing a column.
                    text_width = int(item.tk.call("font", "measure", item.cget("font"), caption))
                    span = 2 if text_width + 14 > 108 else 1
                    if span == 2 and slot % 2:
                        slot += 1
                    cell.grid(row=slot//2, column=slot%2, columnspan=span,
                              sticky="nsew", padx=1, pady=1)
                    slot += span
                    # Right click pins a brush to the top of this workspace's toolbox.
                    item.bind("<Button-3>", lambda _e, k=kind: self.pin_brush(k), add="+")
                    if kind in ZONE_COLOURS:
                        bind_aps_tooltip(item, "studio_use_tags")
                    elif kind in YARD_FILLS:
                        bind_aps_tooltip(item, "studio_courtyard_brush")
                    self.palette_buttons[kind] = item
        if rows is BRUSH_ROWS:
            self.build_equipment_row()
            self.build_connector_row()
        self.brush_bar_built = self.brush_bar_key(rows)

    def pin_brush(self, kind):
        self.shell.toggle_pin(self.step, kind)
        self.build_brush_bar(LIGHT_BRUSH_ROWS if self.step == LIGHTING else BRUSH_ROWS)

    def open_production_tool(self, title):
        # A typed lot size stays pending in the form; only Resize lot or Enter applies it.
        if self.section == "Create" and not self.flush(lot=False):
            return
        opener = getattr(self.master, "open_tools", None)
        if not opener:
            self.status.set("Production editors require the full Artist Studio.")
            return
        opener(*TOOLS[title])

    def build_tools_menu(self):
        menu = self.tools_menu
        menu.delete(0, "end")
        for child in menu.winfo_children():
            child.destroy()
        related = RELATED[self.step]
        if self.kind=="Vehicle" and self.step==LIGHTING:
            related = ("Inspect vehicle sheets",)
        for title in related:
            menu.add_command(label=title, command=lambda t=title: self.open_production_tool(t))
        menu.add_separator()
        for category, _, commands in GROUPS:
            submenu = tk.Menu(menu, tearoff=False)
            for title in commands:
                submenu.add_command(label=title, command=lambda t=title: self.open_production_tool(t))
            menu.add_cascade(label=category, menu=submenu)

    def build_equipment_row(self):
        """Keep the narrow tool dock clear. The library owns previews and variants."""
        row = self.brush_group("Process equipment")
        try:
            families = study_equipment.families()
            own = study_equipment.family_for(self.draft.catalog_id) if self.draft.catalog_id else None
            if not families:
                raise ValueError("No families installed")
            if getattr(self, "equip_family_for", None) != self.draft.catalog_id or self.equip_family.get() not in families:
                self.equip_family.set(own or families[0])
                self.equip_family_for = self.draft.catalog_id
            groups = study_equipment.palette(self.draft.catalog_id, self.equip_family.get())
        except (ValueError, KeyError, OSError) as exc:
            label(row, f"Kit library unavailable: {exc}", size=9, color=WARN,
                  wraplength=195, justify="left").pack(fill="x")
            return
        self.equip_choices = {f"{title} · {study_equipment.piece_label(pid)}": pid
                              for title, ids in groups for pid in ids}
        self.finish_ids = {study_equipment.finish_label(None): None}
        self.finish_ids.update({study_equipment.finish_label(m): m for m in study_equipment.finish_choices()})
        current = self.brush.get().removeprefix(study_equipment.BRUSH_PREFIX)
        self.equip_piece.set(next((s for s, pid in self.equip_choices.items() if pid == current), ""))
        button(row, "Browse equipment…", self.open_equipment, pady=4).pack(fill="x", pady=3)
        label(row, "", textvariable=self.equip_piece, size=9, color=INK,
              wraplength=195, justify="left").pack(fill="x")
        self.turn_next = button(row, f"Rotate next piece · {self.equip_turn * 90}°",
                                self.turn_next_equipment, pady=3)
        self.turn_next.pack(fill="x")
        label(row, "Next finish · F paints hovered piece", size=9, color=MUTED,
              wraplength=195, justify="left").pack(fill="x", pady=(6,2))
        ttk.Combobox(row, values=list(self.finish_ids), textvariable=self.equip_finish,
                     state="readonly", width=18).pack(fill="x")
        label(row, "Click a piece to edit · Drag to move\nR · Rotate selected piece, else next piece\n"
                   "View left / right turns the camera only", size=9,
              color=MUTED, justify="left", wraplength=195).pack(fill="x", pady=4)
        self.equip_note = label(row, "", size=9, color=MUTED, wraplength=195, justify="left")
        self.equip_note.pack(fill="x")
        self.refresh_equipment_note()

    def build_connector_row(self):
        """PK-3 connector runs: one brush per run kind. Click a port to start, another to finish."""
        row = self.brush_group("Connectors")
        label(row, "Click ports to draw · right-click a run to remove · Esc cancels", size=9,
              color=MUTED, wraplength=195, justify="left").pack(fill="x", pady=(2, 4))
        for kind in CONNECTOR_KINDS:
            brush = CONNECT + kind
            item = button(row, CONNECTOR_LABELS[kind], lambda b=brush: self.set_brush(b),
                          selected=self.brush.get() == brush, pady=3)
            item.pack(fill="x", pady=2)
            self.palette_buttons[brush] = item

    def open_equipment(self, index=None):
        from .equipment_library import open_library
        if self.step == PLAN and hasattr(self, "finish_ids"):
            open_library(self, index)

    def pick_equipment(self):
        pid = self.equip_choices.get(self.equip_piece.get())
        if pid:
            self.plan.pick(None)
            self.set_brush(study_equipment.BRUSH_PREFIX + pid)
            self.status.set(f"{study_equipment.piece_label(pid)}   /   Click to place · R turns · F paints finish")

    def move_equipment(self, index, x, y):
        if not self.flush():
            return
        try:
            study = study_equipment.move(self.draft, index, x, y)
        except (ValueError, IndexError) as exc:
            self.status.set(str(exc))
            return
        self.plan.picked = (x, y, *self.draft.equipment[index][2:])
        self.commit(study)

    def place_connector(self, kind, points, pins):
        """Commit a finished connector using the port identities selected in the plan."""
        if not self.flush():
            return
        try:
            study = place_connector(self.draft, kind, points, pins)
        except ValueError as exc:
            self.status.set(str(exc))
            return
        self.commit(study)
        self.status.set(f"{kind} connector placed   ·   tier from crossings")
        return True

    def remove_connector(self, index):
        if self.flush() and 0 <= index < len(self.draft.connectors):
            rows = self.draft.connectors
            self.commit(replace(self.draft, connectors=rows[:index] + rows[index + 1:]))
            self.status.set("Connector removed")

    def current_finish(self):
        return getattr(self, "finish_ids", {}).get(self.equip_finish.get())

    def apply_finish(self, x, y):
        """F: give the piece under (x, y) the picked finish (Kit default clears the override)."""
        if not self.flush():
            return
        hit = study_equipment.piece_at(self.draft, x, y)
        if hit is None:
            self.status.set("No equipment piece under the cursor.")
            return
        _, (px, py, pid, _turn) = hit
        try:
            study = study_equipment.set_finish(self.draft, px, py, pid, self.current_finish())
        except ValueError as exc:
            self.status.set(str(exc))
            return
        self.commit(study)
        self.status.set(f"{study_equipment.piece_label(pid)} finish: {self.equip_finish.get()}")

    def rotate_equipment(self):
        """R edits the highlighted piece. Without a selection it turns the placement ghost."""
        selected = self.plan.picked
        if not selected:
            if self.brush.get().startswith(study_equipment.BRUSH_PREFIX):
                self.turn_next_equipment()
            else:
                self.status.set("Select equipment or choose a kit to turn.")
            return
        if not self.flush() or selected not in self.draft.equipment:
            return
        x, y, pid, turn = selected
        turn = (turn + 1) % 4
        try:
            finish = study_equipment.finish_for(self.draft, x, y, pid)
            updated = study_equipment.revise(self.draft, self.draft.equipment.index(selected),
                                             x, y, pid, turn, finish)
        except ValueError as exc:
            self.status.set(str(exc))
            return
        self.plan.picked = (x, y, pid, turn)
        self.commit(updated)
        self.status.set(f"Rotate selected piece · {study_equipment.piece_label(pid)} now {turn * 90}°")

    def turn_next_equipment(self):
        self.equip_turn = (self.equip_turn + 1) % 4
        self.plan.turn = self.equip_turn
        self.turn_next.configure(text=f"Rotate next piece · {self.equip_turn * 90}°")
        if self.brush.get().startswith(study_equipment.BRUSH_PREFIX):
            self.plan.describe()
        self.status.set(f"Rotate next piece · {self.equip_turn * 90}°")

    def refresh_equipment_note(self):
        if self.equip_note is None or not self.equip_note.winfo_exists():
            return
        try:
            info = study_equipment.summary(self.draft)
            bad = study_equipment.review(self.draft)
        except Exception:
            return
        parts = []
        if info["recipe"]:
            parts.append("Needs: " + ", ".join(info["missing"]) if info["missing"] else "All required units placed")
        if bad:
            parts.append(f"{len(bad)} piece{'s' if len(bad) > 1 else ''} no longer fit")
        self.equip_note.configure(text="   ·   ".join(parts), fg=WARN if (info["missing"] or bad) else MUTED)

    def yard_held_note(self, study, inactive=None):
        """Warn when leftover items keep open bays at Ground; offer to clear just those items."""
        held = yard_held_bays(study, inactive)
        if not held:
            return
        x, y = held[0]
        self.note(f"{len(held)} open bay{'s keep' if len(held) != 1 else ' keeps'} Ground instead of the "
                  f"courtyard fill because leftover equipment, tags or lights are still painted there. "
                  f"First at {x+1}, {y+1}.")
        self.action("Clear leftover items on open bays",
                    lambda: self.commit(clear_yard_leftovers(self.draft), True))

    def note(self, text):
        item = label(self.host, text, wraplength=250, justify="left", color=MUTED)
        item.pack(fill="x", pady=(4,12))
        return item

    def action(self, title, fn):
        item = button(self.host, title, fn, selected=True)
        item.pack(fill="x", pady=4)
        item.bind("<Configure>", lambda e: item.configure(wraplength=max(80, e.width - 24)))
        return item

    def field(self, title, key, choices, var=None):
        row = tk.Frame(self.host, bg=CARD)
        row.pack(fill="x", pady=4)
        label(row, title).pack(side="left")
        if var is None:
            obj = self.draft.surface if hasattr(self.draft.surface, key) else self.draft
            var = self.vars[key] = tk.StringVar(self, str(getattr(obj,key)))
        if isinstance(choices[0], int):
            widget = ttk.Spinbox(row, from_=choices[0], to=choices[1], textvariable=var, width=12)
        else:
            widget = ttk.Combobox(row, values=choices, textvariable=var, state="readonly", width=15)
        widget.pack(side="right")
        if key in self.vars:
            var.trace_add("write", self.changed)
        return widget

    def rebuild(self):
        # Same page rebuilt (undo, reset, preset): keep the panel where the artist was looking.
        same_page = getattr(self, "built_page", None) == (self.kind, self.step)
        canvas = self.scroll._canvas
        scroll_px = canvas.canvasy(0) if same_page else 0.0
        self.built_page = (self.kind, self.step)
        self.asset_title.configure(text=self.kind.upper())
        self.update_title()
        self.build_tools_menu()
        for host in (self.steps,self.panel):
            for child in host.winfo_children():
                child.destroy()
        role_workspace = getattr(self, "role_workspace", None)
        if role_workspace is not None:
            role_workspace.destroy()
            self.role_workspace = None
        self.vars = {}
        self.host = self.panel
        self.groups = {}
        flow = FLOW[self.kind]
        for i, title in enumerate(flow,1):
            button(self.steps, f"{i:02}   {title}", lambda t=title: self.select(self.kind,t),
                   selected=title==self.step, anchor="w", padx=6, pady=4).pack(side="left", padx=2)
        if self.kind=="Building":
            self.render.pack(side="right")
        else:
            self.render.pack_forget()
        if self.kind=="Building":
            below = {"before": self.trace_label} if self.trace_label.winfo_manager() else {}
            self.state_bar.pack(fill="x", **below)
        else:
            self.state_bar.pack_forget()
        if self.on_plan():
            self.center_bar.pack(side="left",padx=4)
            self.build_brush_bar(LIGHT_BRUSH_ROWS if self.step==LIGHTING else BRUSH_ROWS)
            self.brush_bar.pack(fill="x", pady=(0,6))
        else:
            self.center_bar.pack_forget()
            self.brush_bar.pack_forget()
        self.show_dock()
        index = flow.index(self.step)
        self.heading.configure(text=self.step)
        self.back.configure(state="normal" if index else "disabled")
        final = index == len(flow)-1
        self.next.configure(text="Export package" if final else "Next   /   "+flow[index+1],
                            state="disabled" if final and self.busy else "normal")
        if self.step==PLAN:
            self.note("Pick a brush in the left toolbox. Left click paints, right click removes. Each square is 4 × 4 m. Gold edges mark entrances.")
            self.panel_group("Shape")
            if self.draft.shape_name in HOME_STARTERS:
                self.home_label = self.note(home_advice(self.draft))
            saved = list_shapes()
            # Separate commands: Generate shape, Apply saved shape, Generate complete design, Resize lot.
            label(self.host, "Generate shape", size=9, color=MUTED).pack(anchor="w")
            chooser = ttk.Combobox(self.host,state="readonly",values=tuple(k for k in SHAPES if k!="Custom"))
            # After a resize the original generated shape stays named for explicit reuse.
            origin = self.draft.shape_name if self.draft.shape_name in SHAPES else ""
            chooser.set(self.draft.shape if self.draft.shape!="Custom" else origin)
            chooser.pack(fill="x",pady=3)
            if self.draft.shape == "Custom" and origin:
                label(self.host, f"Custom edits from {origin}. Choose it again to regenerate.", size=9,
                      color=MUTED, wraplength=250, justify="left").pack(anchor="w")
            def pick_shape(event):
                if self.flush():
                    self.apply_shape(replace(self.draft,shape=chooser.get(),shape_name="",edits=()))
            chooser.bind("<<ComboboxSelected>>",pick_shape)
            if saved:
                label(self.host, "Apply saved shape", size=9, color=MUTED).pack(anchor="w")
                stored = ttk.Combobox(self.host,state="readonly",values=tuple(saved))
                stored.set(self.draft.shape_name if self.draft.shape_name in saved else "")
                stored.pack(fill="x",pady=3)
                stored.bind("<<ComboboxSelected>>",
                            lambda _e: self.flush() and self.use_shape(stored.get(),*saved[stored.get()]))
            self.action("Compare generated designs…", self.compare_designs)
            self.action("Generate from one seed…", self.generate_design)
            if self.generated:
                self.note(f"This design came from seed {self.generated['seed']}. The seed is saved with the draft.")
            self.action("Edit shape / save preset…",self.shape_editor)
            self.lot_fields = [self.field("Width · bays","width",(2,64)), self.field("Length · bays","depth",(2,64))]
            for widget in self.lot_fields:
                # Typing is buffered: the lot changes on Enter, focus out, arrows or Resize lot.
                widget.bind("<Return>", lambda _e: self.resize_lot_command(), add="+")
                widget.bind("<FocusOut>", lambda _e: self.after_idle(self.resize_lot_command), add="+")
                widget.configure(command=lambda: self.after_idle(self.resize_lot_command))
            self.action("Resize lot", self.resize_lot_command)
            if self.draft.shape!="Custom":
                self.field("Storeys","floors",(1,12))
                if self.draft.shape!="Block":
                    self.field("Wing · bays","wing",(1,5))
                self.field("Setback","setback",(0,3))
                self.action("Reset height edits",lambda:self.apply_shape(replace(self.draft,edits=())))
            self.note("Resize lot keeps every bay and item as Custom; new strips start empty. Shrinking over items asks "
                      "before it crops or shifts anything. Choose a shape to regenerate it. L locks the bay under the cursor "
                      "so generators keep it.")
            self.note("Compare shows three designs beside each other. Using one is a single step, so Undo restores the previous design.")
            self.note("Height brush: left click adds a floor, right click removes one. Dashed lines mark 16 m. Selecting a preset replaces heights. Undo restores them.")
            self.host = self.panel
            self.panel_group("Entrance")
            self.field("Entrance","door",DOOR_STYLES)
            self.note("Click near an exposed wall to choose the door face. Green arrows show open approaches, red arrows show obstructions. Right-click with Door to remove only the entrance.")
            from rust_engine_mcp.study_geometry import entrance_sides
            entries = entrance_sides(self.draft.heights(), asdict(self.draft))
            door_cells = list(entries)
            explicit = {(row[0], row[1]) for row in (getattr(self.draft, "doors", None) or ())}
            if getattr(self.draft, "doors", None) is None:
                explicit = {(x, y) for x, y, k in self.draft.features if k == "Door"}
            door_list = ttk.Combobox(self.host, state="readonly", values=[
                f"Bay {x+1},{y+1} / {('east', 'street', 'west', 'rear')[entries[(x,y)]]}"
                + (" / automatic" if (x,y) not in explicit else "") for x, y in door_cells])
            door_list.pack(fill="x", pady=4)
            if door_cells:
                door_list.current(0)
            def selected_door():
                i = door_list.current()
                return door_cells[i] if 0 <= i < len(door_cells) else None
            def door_mode(move=False):
                self.set_brush("Door")
                self.door_move_from = selected_door() if move else None
                self.status.set("Click an exposed edge to move the selected door." if move else "Click an exposed edge to add a door. Right click removes only a door.")
            button(self.host, "Add door", door_mode).pack(fill="x", pady=2)
            button(self.host, "Move selected door", lambda: door_mode(True),
                   state="normal" if door_cells else "disabled").pack(fill="x", pady=2)
            button(self.host, "Remove selected door", lambda: self.edit_plan_door(*(selected_door() or (0,0)), remove=True),
                   state="normal" if door_cells else "disabled").pack(fill="x", pady=2)
            self.plan.on_door_edit = self.edit_plan_door
            doors = [tuple(p) for p in entrance_review(self.draft).get("street") or ()]
            if not doors:
                self.note("No street entrance. Add a door on the street edge to anchor the driveway.")
            if self.draft.access is not None:
                doors = door_cells
            if doors:
                labels = ("Nearest centre",) + tuple(f"Bay {x+1},{y+1}" for x, y in doors)
                pick = ttk.Combobox(self.host, state="readonly", values=labels)
                if self.draft.primary_door in doors:
                    x, y = self.draft.primary_door
                    pick.set(f"Bay {x+1},{y+1}")
                else:
                    pick.set("Nearest centre")
                pick.pack(fill="x", pady=3)
                def set_primary(_event=None, options=doors, box=pick):
                    index = box.current()
                    primary = None if index <= 0 else options[index - 1]
                    access = self.draft.access
                    if access is not None:
                        ident = next((i for i,x,y,f in access.doors if (x,y) == primary), "")
                        access = replace(access, primary_door_id=ident)
                    self.commit(replace(self.draft, primary_door=primary, access=access), True)
                pick.bind("<<ComboboxSelected>>", set_primary)
                self.note("Primary door is a preference. Road ties and routes are authored separately."
                          if self.draft.access is not None else
                          "Primary door leads the driveway. Other painted street doors stay usable if the primary approach is blocked.")
            self.access_controls()
            self.host = self.panel
            self.panel_group("Courtyard")
            bind_aps_tooltip(self.field("Open bays","courtyard",YARD_FILLS), "studio_courtyard")
            self.note("Fills every open bay inside the grid. Ground leaves the terrain showing. "
                      "Use the Courtyard brushes in the left toolbox to change single bays; right click returns a bay to this fill.")
            self.action("Clear courtyard brush marks",lambda:self.commit(replace(self.draft,yard=())))
            self.yard_held_note(self.draft)
            self.host = self.panel
            self.panel_group("Equipment & tags")
            self.field("Density %","density",(0,100))
            self.field("Detail seed","detail_seed",(0,999999))
            self.action("Generate new details", self.generate_details)
            self.action("Reset features & tags",lambda:self.commit(replace(self.draft,features=(),zones=()),True))
            self.note("Generation keeps your painted cells. Clear blocks generated equipment. Lights are painted on the Lighting step.")
            self.tag_label = self.note(tag_note(self.draft))
            bind_aps_tooltip(self.tag_label, "studio_use_tags")
            from rust_engine_mcp.study_role_link import link_summary
            self.role_summary = self.note(link_summary(self.draft))
            self.action("Review role & equipment", lambda: self.select("Building", GAME))
            self.damage_label = self.note(self.damage_text())
            bind_aps_tooltip(self.damage_label, "studio_damage_preview")
            self.host = self.panel
        elif self.step == GAME:
            self.build_game_step()
        elif self.step=="Body":
            self.note("Choose a body and wheel layout. The preview is a side elevation.")
            self.field("Body","body",BODIES)
            self.field("Body bays","bays",(3,9))
            self.field("Axles","axles",(2,3))
            self.field("Stripe","stripe",("Amber","Ivory","Coral","None"))
        elif self.step=="Materials":
            if self.kind == "Building":
                from .study_material_editor import open_editor
                self.field("Façade","facade",FACADES)
                self.action("Pick a wall · materials & signs",
                            lambda: self.flush() and open_editor(self, SURFACES, CHANNELS))
                self.note(f"Base controls affect the whole building. {len(self.draft.wall_finishes)} local walls in the draft. "
                          "Local walls and signs are published with the building.")
                from rust_engine_mcp.study_wall_finish import orphan_note
                orphans = orphan_note(self.draft)
                if orphans:
                    self.note(orphans).configure(fg=WARN)
            library = is_library(self.draft.surface.material)
            self.note("This finish comes from the material library. Edit its look on the Materials page." if library else
                      "Pick a finish and tune the repeating pattern. Each tile covers 2 × 2 metres.")
            box = self.field("Finish","material",surface_choices())
            box.configure(width=24)
            box.bind("<<ComboboxSelected>>", self.preset)
            if library:
                self.action("Open in Materials", lambda: self.materials(self.draft.surface.material))
            for title,key,limits in () if library else (
                    ("Units across","columns",(1,16)),("Courses","rows",(1,24)),
                    ("Stagger %","stagger",(0,100)),("Joint %","joint",(1,25)),
                    ("Relief · mm","relief_mm",(0,50)),("Wear %","wear",(0,100))):
                self.field(title,key,limits)
            if self.kind != "Texture":
                textures = [(path,name) for _,path,kind,name in list_projects() if kind=="Texture"]
                if textures:
                    self.note("Use a saved texture from your library")
                    choice = ttk.Combobox(self.panel,state="readonly",values=[name for _,name in textures])
                    choice.pack(fill="x")
                    choice.current(0)
                    self.action("Apply saved texture",lambda:self.apply_texture(textures[choice.current()][0]))
                else:
                    self.note("Save a texture in Library to reuse its rules here.")
        elif self.step=="Lighting":
            self.field("Time of day","sky",SKIES)
            if self.kind=="Building":
                self.field("Lit rooms %","occupancy",(0,100))
                self.note("Paint lights on the plan with the brushes above. Right click removes that type. "
                          "Use Operating below the preview to see each light by state. Sky is for preview; the game moves the sun.")
                self.note("The plan draws each outlet's plume at the Operating load.")
                if outlet_note(self.draft):
                    self.note(outlet_note(self.draft))
                self.light_panel()
            else:
                self.note("Inspect the sky and passenger windows at different times of day.")
        elif self.step=="Check maps":
            self.note("Inspect the relief under angled light. Repeat the tile to check seams.")
            self.field("Map","channel",CHANNELS,self.channel).bind("<<ComboboxSelected>>", self.refresh)
            self.field("Repeat","repeat",("1 × 1","2 × 2","3 × 3"),self.repeat).bind("<<ComboboxSelected>>", self.refresh)
            self.field("Sun angle °","azimuth",(0,360))
        if not final and self.step not in (PLAN,"Lighting") and not is_library(self.draft.surface.material):
            tk.Frame(self.panel, height=1, bg=ACTIVE).pack(fill="x", pady=12)
            self.field("Seed","seed",(0,999999))
            self.action("Try another surface seed", self.next_seed)
        if final:
            self.review()
        self.refresh()
        def restore():
            canvas.update_idletasks()
            box = canvas.bbox("all")
            tall = (box[3]-box[1]) if box else 0
            canvas.yview_moveto(scroll_px/tall if tall else 0.0)
        self.after_idle(restore)

    def review(self):
        s = self.draft
        self.note({"Building":"Includes the building image, floor plan and Blender import recipe.",
                   "Texture":"Includes nine texture maps and a lit swatch.",
                   "Vehicle":"Includes a side elevation. A multi-angle game atlas requires a production bake."}[self.kind])
        if self.kind != "Texture":
            self.note("Also includes nine surface maps and a lit swatch.")
        self.field("Map size · px","size",("256","512","1024"),self.size)
        self.note("Export saves your design and creates a new package inside its exports folder. Previous packages stay intact.")
        if self.kind == "Building":
            cells = s.heights()
            self.note(f"{s.width*4} × {s.depth*4} m grid · {len(cells)} occupied bays · {s.door} entry · {len(s.lights)} lights. "
                      "Includes three emission masks, the bay layout, lights and use-tag areas. "
                      "Damage and operating state are preview only and are not exported.")
            check = entrance_review(s)
            if not check["available"]:
                self.note(f"Production door missing · {check['module']}. The study uses a proxy.")
            else:
                self.note(f"{check['count']} entrances · {check['module']} needs {check['span']} bay(s) per opening. Studio shows single-bay proxies.")
                if check["blocked"]:
                    x,y = check["blocked"][0]
                    self.note(f"Insufficient wall width at {x+1}, {y+1}. Choose a narrower door or extend the wall on the Plan page.")
            self.note(power_note(power_review(s)))
            missing = inactive_edits(s)
            if missing:
                self.note(f"{len(missing)} painted features are outside the current footprint or blocked. First inactive item: {missing[0]}.")
            self.yard_held_note(s, missing)
        if self.kind == "Building":
            from rust_engine_mcp.study_export_extent import wall_section_problems_for_study
            problems = wall_section_problems_for_study(s)
            if problems:
                self.note(problems[0]["reason"] + ". Fix it in Materials before testing or publishing.")
                self.action("Review wall sections", lambda: self.select("Building", "Materials"))
            else:
                from .game_test_panel import GameTestSection
                GameTestSection(self, self.host)
            from .operations_panel import build_review_panels
            build_review_panels(self, self.host)
        if self.kind in self.exports:
            folder, saved, size = self.exports[self.kind]
            self.note(f"Last export · {size} px\n{folder.name}" +
                      ("\nDraft changed since export" if s!=saved else ""))
            self.action("Open export folder", lambda: os.startfile(folder))
            self.action("Copy recipe path", lambda: self.copy_path(folder))
        # CAT-5: publishing a design is a Review & export action, and the panel says plainly
        # where the design will appear in the game library (or why it cannot be published).
        if self.kind == "Building":
            self.host = self.panel
            placement = placement_for(s.catalog_id)
            if placement["ok"]:
                self.note(f"Appears in game as\n{placement['path']}")
                self.action("Publish…", self.publish_command)
            else:
                self.note(f"Publish blocked · {placement['reason']}")

    def ask_choice(self, title, prompt, options):
        """Blocking choice dialog; returns the selected option label, or None on Cancel."""
        result = []
        win = tk.Toplevel(self)
        win.title(title)
        win.configure(bg=BG)  # Before the prompt: its label takes this colour.
        win.transient(self.winfo_toplevel())
        win.grab_set()
        label(win, prompt, wraplength=380, justify="left").pack(padx=16, pady=(14, 8))
        choices = []
        for option in options:
            choices.append(button(win, option, lambda o=option: (result.append(o), win.destroy()), anchor="w"))
            choices[-1].pack(fill="x", padx=16, pady=3)
        choices.append(button(win, "Cancel", lambda: win.destroy(), padx=10, pady=5))
        choices[-1].pack(padx=16, pady=(6, 12))
        for item in choices:
            item.configure(takefocus=1, highlightthickness=2, highlightbackground=BG, highlightcolor=ACCENT)
            item.bind("<Return>", lambda _e, w=item: w.invoke())
        follow_popup_rules(win, focus=choices[0])
        self.wait_window(win)
        return result[0] if result else None

    def ask_publish_mode(self):
        """new revision / new variant / new variant that replaces, or None to cancel."""
        choice = self.ask_choice(
            "Publish design",
            "Publish this design as:\n\n"
            "New revision — append a revision to the existing package.\n"
            "New variant — create a new sibling variant.\n"
            "New variant that replaces — create a new variant and retire an existing one.",
            ("New revision", "New variant", "New variant that replaces"))
        return {"New revision": "revision", "New variant": "variant",
                "New variant that replaces": "replace"}.get(choice)

    def publish_design(self, mode="revision", variant="", replace=""):
        """CAT-5: publish the open Building draft through CAT-4's ``studio_promote.publish``.

        Returns CAT-4's result dict (``package``, ``revision``, ``profile``, …). The role's menu
        placement is checked first, then the draft is exported and handed to ``publish``.
        """
        from rust_engine_mcp import studio_promote
        placement = placement_for(self.draft.catalog_id)
        if not placement["ok"]:
            raise ValueError(placement["reason"])
        if not self.flush():
            raise ValueError("Finish the highlighted edit before publishing.")
        project = self.paths.get(self.kind)
        if project is None or not project.is_file():
            if not self.save_draft():
                raise ValueError("Save the design before publishing.")
            project = self.paths[self.kind]
        folder = stage(self.draft, int(self.size.get()), self.kind, project)
        result = studio_promote.publish(
            folder, self.draft.catalog_id, mode=mode, variant=variant, replace=replace,
            display_name=self.names.get(self.kind, ""),
            design_id=project_design_id(project),
            forked_from=self.draft.forked_from or None)
        self.exports[self.kind] = folder, self.draft, int(self.size.get())
        return result

    def publish_command(self):
        """Review & export → Publish: choose a mode, then publish the current draft."""
        from rust_engine_mcp import studio_promote
        if self.busy:
            self.status.set("Wait for the current export to finish.")
            return
        placement = placement_for(self.draft.catalog_id)
        if not placement["ok"]:
            messagebox.showerror("Publish", placement["reason"], parent=self)
            return
        mode = self.ask_publish_mode()
        if not mode:
            return
        variant = replace_id = ""
        if mode in ("variant", "replace"):
            variant = simpledialog.askstring("New variant", "Variant ID (letters, digits, _ or -):",
                                             parent=self)
            if not variant:
                return
            if mode == "replace":
                replace_id = simpledialog.askstring(
                    "Replacement", "Existing variant ID this new variant replaces:", parent=self)
                if not replace_id:
                    return
        try:
            result = self.publish_design(mode, variant, replace_id)
        except (OSError, ValueError, KeyError, TypeError) as exc:
            messagebox.showerror("Publish", str(exc), parent=self)
            return
        self.search_box.changed()
        message = f"Published {result['package']} revision {result['revision']} profile {result['profile']}"
        if result.get("retired"):
            message += f" · retired {result['retired']}"
        self.status.set(message)
        self.rebuild()

    def withdraw_command(self, package):
        """Withdraw a published revision (CAT-4's ``studio_promote.withdraw``)."""
        from rust_engine_mcp import studio_promote
        reason = simpledialog.askstring(
            "Withdraw revision",
            f"Withdraw {package['package_id']} revision {package['revision']}.\nReason (broken art):",
            parent=self)
        if not reason or not reason.strip():
            return
        try:
            studio_promote.withdraw(package["package_id"], package["revision"], reason)
        except (OSError, ValueError, KeyError, TypeError) as exc:
            messagebox.showerror("Withdraw", str(exc), parent=self)
            return
        self.status.set(f"{package['package_id']} revision {package['revision']} withdrawn")
        self.library()

    def recall_command(self, package):
        """Recall a published revision to a fix revision of the same variant (CAT-4)."""
        from rust_engine_mcp import studio_promote
        fix = simpledialog.askinteger(
            "Recall revision",
            f"Recall {package['package_id']} revision {package['revision']}.\n"
            "Fix revision (same variant):", parent=self, minvalue=1)
        if fix is None:
            return
        reason = simpledialog.askstring("Recall revision", "Reason (faulty simulation data):",
                                        parent=self)
        if not reason or not reason.strip():
            return
        try:
            studio_promote.recall(package["package_id"], package["revision"], fix, reason)
        except (OSError, ValueError, KeyError, TypeError) as exc:
            messagebox.showerror("Recall", str(exc), parent=self)
            return
        self.status.set(f"{package['package_id']} revision {package['revision']} recalled to {fix}")
        self.library()

    def preset(self,event):
        for key,value in zip(("columns","rows","joint","stagger"),SURFACES.get(event.widget.get(),())):
            if key in self.vars:
                self.vars[key].set(value)
        if is_library(event.widget.get()) != ("columns" not in self.vars):
            self.flush()
            self.after_idle(self.rebuild)

    def changed(self,*_):
        if self.timer:
            self.after_cancel(self.timer)
        self.timer = self.after(110, lambda: self.flush(lot=False))

    def lot_pending(self):
        """Typed lot size not yet committed, as (width, depth), or None."""
        try:
            pair = int(self.vars["width"].get()), int(self.vars["depth"].get())
        except (KeyError, ValueError, tk.TclError):
            return None
        return pair if pair != (self.draft.width, self.draft.depth) else None

    def resize_lot_command(self):
        """Commit the typed lot size. Shrinking over items asks first and defaults to Cancel."""
        pair = self.lot_pending() if self.kind == "Building" else None
        if pair is None or not (pair[0] >= 2 and pair[1] >= 2):
            return self.flush()
        rows = lot_clips(self.draft, *pair)
        if not rows:
            return self.flush()
        self.plan.show_clips(rows)
        try:
            choice = self.ask_crop(pair, rows)
        finally:
            self.plan.show_clips([])
        if choice is None:
            self.vars["width"].set(str(self.draft.width))
            self.vars["depth"].set(str(self.draft.depth))
            self.status.set(f"Lot unchanged · resizing to {pair[0]} × {pair[1]} would remove {len(rows)} items")
            return False
        try:
            study = crop_lot(self.draft, *pair, *choice)
        except ValueError as exc:
            self.status.set(f"Lot unchanged · {exc}")
            return False
        self.commit(study, True)
        self.status.set(f"Lot {pair[0]} × {pair[1]} · " +
                        (f"shifted by {choice[0]}, {choice[1]} bays" if any(choice) else f"cropped {len(rows)} items")
                        + " · Undo restores")
        return True

    def ask_crop(self, pair, rows):
        """(ox, oy) to keep, or None. Offers a shift when it keeps everything; default Cancel."""
        offset = reposition_offset(self.draft, *pair)
        text = (f"Resizing to {pair[0]} × {pair[1]} bays cuts {len(rows)} items:\n\n{clip_summary(rows)}\n\n")
        if offset:
            answer = messagebox.askyesnocancel(
                "Shrink lot", text + f"Yes shifts the design {offset[0]} bays left and {offset[1]} up so nothing "
                "is lost. No crops the items listed. Cancel keeps the lot.", parent=self, default=messagebox.CANCEL)
            return None if answer is None else offset if answer else (0, 0)
        ok = messagebox.askokcancel("Crop lot", text + "OK removes them as one undo step. Cancel keeps the lot.",
                                    parent=self, default=messagebox.CANCEL)
        return (0, 0) if ok else None

    def toggle_lock(self, x, y):
        if self.flush():
            self.commit(toggle_lock(self.draft, x, y))
            self.status.set(f"Bay {x+1},{y+1} " + ("locked · generators keep it" if (x, y) in self.draft.locks
                                                   else "unlocked"))

    def flush(self, lot=True):
        if self.timer:
            self.after_cancel(self.timer)
            self.timer = None
        surface, other = {}, {}
        try:
            for key, var in self.vars.items():
                is_surface = hasattr(self.draft.surface,key)
                old = getattr(self.draft.surface if is_surface else self.draft,key)
                (surface if is_surface else other)[key] = type(old)(var.get())
            source = self.draft
            if not lot and self.kind == "Building":
                other.update(width=source.width, depth=source.depth)
            study = replace(source,surface=replace(source.surface,**surface),**other)
            if self.kind == "Building":
                if (study.width, study.depth) != (source.width, source.depth) and lot_clips(source, study.width, study.depth):
                    raise ValueError(f"Resizing to {study.width} × {study.depth} cuts items. Press Resize lot to review.")
                if (study.width, study.depth) != (source.width, source.depth):
                    resized = resize_lot(source, study.width, study.depth)
                    study = replace(resized, surface=study.surface, **other)
                elif (study.floors, study.wing, study.setback) != (source.floors, source.wing, source.setback):
                    study = protect_equipment(source, study)
            study.heights()
        except ValueError as exc:
            self.valid = False
            self.status.set(f"Check your input · {exc}")
            return False
        if not self.valid:
            self.status.set("")
        self.valid = True
        if not lot and self.kind == "Building" and self.lot_pending():
            self.status.set("Lot size pending · Enter or Resize lot applies it")
        if study != self.draft:
            self.commit(study, rebuild=study.shape != source.shape or study.shape_name != source.shape_name)
        return True

    def locked_edit(self, study):
        """Why the open building draft may not become ``study``: it would change a locked plan layer."""
        return self.plan.layers.edit_refusal(self.draft, study) if self.kind == "Building" else ""

    def refuse_edit(self, reason):
        def restore():
            self.rebuild()  # A field that already shows the refused value goes back.
            self.plan.say(reason)  # After the caller, so its own success message does not stay.
        self.status.set(reason)
        self.after_idle(restore)

    def commit(self, study, rebuild=False, merge=False, new_design=False):
        """One undo step per call; ``merge`` folds a brush-stroke continuation into the last step.

        False when a locked layer refused it. ``new_design`` fills a design just created, which
        takes nothing from anyone, so locks left from the last one do not apply.
        """
        if self.timer:
            self.after_cancel(self.timer)
            self.timer = None
        if not new_design and (reason := self.locked_edit(study)):
            self.refuse_edit(reason)
            return False
        if study != self.draft and not (merge and self.history[self.kind]):
            self.history[self.kind].append(self.draft)
            self.history[self.kind] = self.history[self.kind][-80:]
            self.future[self.kind].clear()
        self.drafts[self.kind] = study
        self.status.set("")
        self.valid = True
        if rebuild:
            self.rebuild()
        else:
            self.refresh()
        return True

    def travel(self, redo):
        self.flush()
        source, dest = (self.future,self.history) if redo else (self.history,self.future)
        if source[self.kind]:
            left = self.draft
            dest[self.kind].append(left)
            self.drafts[self.kind] = source[self.kind].pop()
            self.generated = design_choices.after_travel(self.accepted, left, self.draft, redo, self.generated)
            self.valid = True
            self.status.set("")
            self.rebuild()

    def next_seed(self):
        if self.flush():
            self.vars["seed"].set((self.draft.surface.seed+1)%1000000)
            self.flush()

    def apply_texture(self,path=None):
        if self.flush():
            try:
                surface = read_project(path)[0].surface if path else self.drafts["Texture"].surface
                self.commit(replace(self.draft, surface=surface), True)
            except (OSError,ValueError,TypeError,KeyError) as exc:
                self.status.set(str(exc))

    def on_plan(self):
        return self.kind=="Building" and self.step in (PLAN,LIGHTING)

    def update_plan_canvas(self):
        self.plan.on_access_click = self.access_click if self.kind == "Building" else None
        self.plan.access_work = getattr(self, "access_work", {})
        self.plan.on_door_edit = self.edit_plan_door if self.kind == "Building" else None
        self.plan.on_door_move = self.edit_plan_door if self.kind == "Building" else None
        self.plan.on_door_preview = self.preview_plan_door if self.kind == "Building" else None
        self.plan.brush = self.brush.get()
        self.plan.on_wall_pick = self.pick_plan_wall if self.kind == "Building" and self.step == "Materials" else None
        light = self.draft.lights[self.light_sel] if self.light_sel is not None else None
        striking = self.damage.get() == STRIKES
        self.plan.strike_mode, self.plan.on_strike = striking, self.strike
        self.plan.lighting_mode = self.step == LIGHTING
        self.plan.turn = self.equip_turn
        self.plan.plume_load = OPERATING[self.operating.get()].load
        self.refresh_equipment_note()
        self.plan.update_plan(self.draft,self.brush.get(),self.damage.get(),self.damage_offset,light,
                              fracs=(self.damage_fracs() or {}) if striking else None,
                              strikes=self.preview_state().craters if striking else ())

    def set_brush(self,kind):
        self.access_work = {}
        self.plan.access_work = {}
        self.plan.door_press = None
        self.door_move_from = None
        self.plan.door_face = None
        self.brush.set(kind)
        for key,item in self.palette_buttons.items():
            item.configure(bg=ACTIVE if key==kind else CARD,fg=INK,
                           font=("Segoe UI",10,"bold underline" if key==kind else "normal"))
        if not kind.startswith(study_equipment.BRUSH_PREFIX) and hasattr(self, "equip_piece"):
            self.equip_piece.set("")
        active = getattr(self, "active_brush", None)
        if active is not None and active.winfo_exists():
            active.configure(text=brush_caption(kind))
        self.status_line.show_action(brush_caption(kind))
        self.update_plan_canvas()
        if kind.startswith(CONNECT):
            self.status.set("Connector   /   Click a matching port to start · click another to finish · Esc cancels")
        elif not kind:
            self.status.set("Inspect   /   Click equipment to edit · Pick a brush to paint")
        elif kind == "Select":
            self.status.set("Select brush   /   Left click a bay to edit its light")
        else:
            self.status.set(f"{kind} brush   /   Left click to paint   ·   Right click to remove   ·   Esc drops the tool")

    def escape(self, event):
        if event.widget is self.plan or not self.winfo_ismapped() or not self.on_plan():
            return  # the plan's own key handler already ran, or the plan is not showing
        if event.widget.winfo_class() in ("TCombobox", "Entry", "TEntry", "Text", "Spinbox"):
            return
        self.plan.cancel()

    def drop_tool(self):
        """Esc steps out of the current brush (light selection first)."""
        if self.light_sel is not None:
            self.light_sel = None
            if self.light_list is not None and self.light_list.winfo_exists():
                self.light_list.selection_clear(0, "end")
            self.update_plan_canvas()
            self.status.set("Light deselected   /   Esc again drops the brush")
            return
        self.set_brush("")

    # ---- Lighting step: authored lights -------------------------------------------------

    def light_label(self, row):
        x,y,kind,colour,behaviour,chz,irregular,when,aim,swivel,arc,rpm = row[:12]
        rhythm = "" if behaviour=="Steady" else f" {chz/HZ_SCALE:g} Hz"
        jitter = f" ±{irregular}%" if irregular else ""
        beam = ""
        if kind in AIMED:
            beam = {"Fixed": f" · aim {aim}°", "Sweep": f" · sweep {arc}° at {aim}°",
                    "Rotate": f" · turns {rpm} rpm"}[swivel]
        size = light_tuning(row)[0]
        scale = "" if size=="Normal" else f" · {size}"
        return f"{kind}{scale} · bay {x+1},{y+1} · {behaviour}{rhythm}{jitter} · {when}{beam}"

    def show_light_selection(self):
        """Select-brush click: highlight the light in the list and open its editor, nothing else."""
        if self.light_list is not None and self.light_list.winfo_exists():
            self.light_list.selection_clear(0, "end")
            self.light_list.selection_set(self.light_sel)
            self.light_list.see(self.light_sel)
            self.fill_light_editor()
            self.plan.update_lights(self.draft, self.draft.lights[self.light_sel])
        else:
            self.refresh_light_panel()

    def refresh_light_panel(self):
        """Redraw only the Lights group after a light is added or removed."""
        group = self.groups.get("Lights")
        if group is None or not group.winfo_exists():
            return
        for child in group.winfo_children():
            child.destroy()
        host, self.host = self.host, group
        self.fill_light_group()
        self.host = host
        self.update_plan_canvas()

    def light_panel(self):
        """Right panel on the Lighting step: the list of lights and an editor for the selected one."""
        self.panel_group("Lights")
        self.fill_light_group()
        self.host = self.panel

    def fill_light_group(self):
        lights = self.draft.lights
        if self.light_sel is not None and self.light_sel >= len(lights):
            self.light_sel = None
        self.light_list = None
        if not lights:
            self.note("No lights yet. Choose a light type in the left toolbox and click a bay.")
            self.host = self.panel
            return
        self.light_list = tk.Listbox(self.host, height=min(6,len(lights)), activestyle="none",
                                     bg=ACTIVE, fg=INK, selectbackground=INK, selectforeground=BG,
                                     highlightthickness=0, relief="flat", exportselection=False)
        for row in lights:
            self.light_list.insert("end", self.light_label(row))
        self.light_list.pack(fill="x", pady=(4,6))
        bind_aps_tooltip(self.light_list, "studio_light_list")
        if self.light_sel is not None:
            self.light_list.selection_set(self.light_sel)
        self.light_list.bind("<<ListboxSelect>>", self.pick_light)
        self.light_editor = tk.Frame(self.host, bg=CARD)
        self.light_editor.pack(fill="x")
        self.fill_light_editor()
        self.host = self.panel

    def pick_light(self, *_):
        chosen = self.light_list.curselection()
        self.light_sel = chosen[0] if chosen else None
        self.fill_light_editor()
        self.plan.update_lights(self.draft, self.draft.lights[self.light_sel] if self.light_sel is not None else None)

    def fill_light_editor(self):
        for child in self.light_editor.winfo_children():
            child.destroy()
        if self.light_sel is None:
            label(self.light_editor, "Select a light to set its colour and behaviour.", color=MUTED,
                  wraplength=250, justify="left").pack(fill="x", pady=4)
            return
        x,y,kind,colour,behaviour,chz,irregular,when,aim,swivel,arc,rpm = self.draft.lights[self.light_sel][:12]
        host, self.host = self.host, self.light_editor
        label(self.light_editor, f"{kind} · bay {x+1},{y+1}", bold=True).pack(fill="x", pady=(6,0))
        label(self.light_editor, "In the game: " + LIGHT_IN_GAME.get(kind, "not drawn, Studio only"),
              color=MUTED, size=9,
              wraplength=250, justify="left").pack(fill="x")
        row = tk.Frame(self.light_editor, bg=CARD)
        row.pack(fill="x", pady=4)
        label(row, "Colour").pack(side="left")
        self.light_widgets = {}
        chip = self.light_widgets["chip"] = tk.Button(row, text=colour, bg=colour, fg=ink_on(colour),
                                                      activebackground=colour, activeforeground=ink_on(colour),
                                                      relief="flat", width=9, command=self.choose_light_colour,
                                                      cursor="hand2")
        chip.pack(side="right")
        bind_aps_tooltip(chip, "studio_light_colour")
        swatches = tk.Frame(self.light_editor, bg=CARD)
        swatches.pack(fill="x", pady=(0,4))
        for tone in SWATCHES:
            tk.Button(swatches, bg=tone, activebackground=tone, width=2, relief="flat", cursor="hand2",
                      command=lambda c=tone: self.set_light(3, c)).pack(side="right", padx=1)
        for title, slot, choices, tip in (("Behaviour",4,BEHAVIOURS,"studio_light_behaviour"),
                                          ("Active when",7,LIGHT_WHEN,"studio_light_when")):
            var = tk.StringVar(self, self.draft.lights[self.light_sel][slot])
            box = self.field(title, f"light{slot}", choices, var)
            box.bind("<<ComboboxSelected>>", lambda _e, v=var, k=slot: self.set_light(k, v.get()))
            bind_aps_tooltip(box, tip)
        for title, slot, limits, step, value, tip in (
                ("Pulse · Hz",5,(PULSE_CHZ[0]/HZ_SCALE,PULSE_CHZ[1]/HZ_SCALE),.05,chz/HZ_SCALE,"studio_light_pulse"),
                ("Irregularity %",6,(0,100),5,irregular,"studio_light_irregular")):
            line = tk.Frame(self.light_editor, bg=CARD)
            line.pack(fill="x", pady=4)
            label(line, title).pack(side="left")
            var = tk.StringVar(self, f"{value:g}")
            spin = ttk.Spinbox(line, from_=limits[0], to=limits[1], increment=step, textvariable=var, width=12,
                               state="disabled" if slot==5 and behaviour=="Steady" else "normal")
            spin.pack(side="right")
            bind_aps_tooltip(spin, tip)
            if slot == 5:
                self.light_widgets["pulse"] = spin
            var.trace_add("write", lambda *_a, v=var, k=slot: self.queue_light_number(k, v))
        self.size_editor()
        if kind in AIMED:
            self.aim_editor(aim, swivel, arc, rpm)
        self.action("Remove light", self.remove_light)
        self.host = host

    def size_editor(self):
        """Size, glow, brightness and reach: from a small marker to a big yard mast."""
        size, *percents = light_tuning(self.draft.lights[self.light_sel])
        label(self.light_editor, "SIZE AND STRENGTH", color=MUTED, size=9, bold=True).pack(fill="x", pady=(8,0))
        var = tk.StringVar(self, size)
        box = self.field("Size", f"light{SIZE_SLOT}", tuple(LIGHT_SIZES), var)
        box.bind("<<ComboboxSelected>>", lambda _e, v=var: self.set_light(SIZE_SLOT, v.get()))
        bind_aps_tooltip(box, "studio_light_size")
        for (slot, limits), title, key, value in zip(
                TUNING_LIMITS.items(), ("Glow %","Brightness %","Reach %"), ("glow","brightness","reach"), percents):
            line = tk.Frame(self.light_editor, bg=CARD)
            line.pack(fill="x", pady=4)
            label(line, title).pack(side="left")
            num = tk.StringVar(self, str(value))
            spin = ttk.Spinbox(line, from_=limits[0], to=limits[1], increment=5, textvariable=num, width=12,
                               state="disabled" if size=="Marker" and key!="glow" else "normal")
            spin.pack(side="right")
            bind_aps_tooltip(spin, f"studio_light_{key}")
            self.light_widgets[key] = spin
            num.trace_add("write", lambda *_a, v=num, k=slot: self.queue_light_number(k, v))

    def aim_editor(self, aim, swivel, arc, rpm):
        """Aim, swivel, sweep arc and turn speed for lights that throw a beam."""
        label(self.light_editor, "BEAM", color=MUTED, size=9, bold=True).pack(fill="x", pady=(8,0))
        var = tk.StringVar(self, swivel)
        box = self.field("Swivel", "light9", SWIVELS, var)
        box.bind("<<ComboboxSelected>>", lambda _e, v=var: self.set_light(9, v.get()))
        bind_aps_tooltip(box, "studio_light_swivel")
        for title, slot, limits, step, value, tip, off, key in (
                ("Aim °",8,(0,359),15,aim,"studio_light_aim",False,"aim"),
                ("Sweep arc °",10,ARC_DEG,10,arc,"studio_light_arc",swivel!="Sweep","arc"),
                ("Turn · rpm",11,RPM,1,rpm,"studio_light_rpm",swivel=="Fixed","rpm")):
            line = tk.Frame(self.light_editor, bg=CARD)
            line.pack(fill="x", pady=4)
            label(line, title).pack(side="left")
            num = tk.StringVar(self, str(value))
            spin = ttk.Spinbox(line, from_=limits[0], to=limits[1], increment=step, textvariable=num, width=12,
                               wrap=slot==8, state="disabled" if off else "normal")
            spin.pack(side="right")
            bind_aps_tooltip(spin, tip)
            self.light_widgets[key] = spin
            if slot == 8:
                self.light_widgets["aim_var"] = num
            num.trace_add("write", lambda *_a, v=num, k=slot: self.queue_light_number(k, v))
        # Compass: the street is at the bottom, as on the plan. Click to aim.
        dial = self.light_widgets["dial"] = tk.Canvas(self.light_editor, width=236, height=132, bg=CARD,
                                                      highlightthickness=0, cursor="hand2")
        dial.pack(pady=(4,2))
        bind_aps_tooltip(dial, "studio_light_aim")

        def aim_at(event):
            import math
            ang = int(round(math.degrees(math.atan2(-(event.x-118), event.y-66)) % 360 / 5) * 5) % 360
            self.set_light(8, ang)
            # Show the new aim in its field; the write echoes back as a no-op.
            self.light_widgets["aim_var"].set(str(ang))
        dial.bind("<Button-1>", aim_at)
        self.draw_dial()

    def draw_dial(self):
        """Redraw the beam compass for the selected light (aim arrow, sweep arc or rotate ring)."""
        dial = self.light_widgets["dial"]
        dial.delete("all")
        row = self.draft.lights[self.light_sel]
        colour, aim, swivel, arc = row[3], row[8], row[9], row[10]
        r, cx0, c = 132/2-14, 236/2, 132/2
        dial.create_oval(cx0-r, c-r, cx0+r, c+r, outline=MUTED)
        for deg, name in ((0,"Street 0°"),(90,"90°"),(180,"Rear 180°"),(270,"270°")):
            dx, dy = heading_vector(deg)
            dial.create_text(cx0+dx*(r+4), c+dy*(r+2)+(6 if deg==0 else -6 if deg==180 else 0),
                             text=name, fill=MUTED, font=("Segoe UI", 9),
                             anchor="center" if deg in (0,180) else "e" if deg==90 else "w")
        if swivel == "Rotate":
            dial.create_oval(cx0-r*.8, c-r*.8, cx0+r*.8, c+r*.8, outline=colour, dash=(3,3), width=2)
        elif swivel == "Sweep":
            # Tk arcs start at east and run counter-clockwise; plan heading 0 points down.
            dial.create_arc(cx0-r*.9, c-r*.9, cx0+r*.9, c+r*.9, start=-90-aim-arc/2, extent=arc,
                            fill=colour, outline=colour, stipple="gray50")
        dx, dy = heading_vector(aim)
        dial.create_line(cx0, c, cx0+dx*r*.9, c+dy*r*.9, fill=colour, width=3, arrow="last")

    def queue_light_number(self, slot, var):
        if self.light_job:
            self.after_cancel(self.light_job)
        self.light_job = self.after(220, lambda: self.apply_light_number(slot, var))

    def apply_light_number(self, slot, var):
        self.light_job = None
        try:
            value = float(var.get())
        except (ValueError, tk.TclError):
            self.status.set("Check your input · enter a number")
            return
        if slot in TUNING_LIMITS:
            pass  # tune_light clamps
        elif slot == 5:
            value = min(PULSE_CHZ[1], max(PULSE_CHZ[0], round(value*HZ_SCALE)))
        elif slot == 8:
            value = round(value) % 360
        elif slot == 10:
            value = min(ARC_DEG[1], max(ARC_DEG[0], round(value)))
        elif slot == 11:
            value = min(RPM[1], max(RPM[0], round(value)))
        else:
            value = min(100, max(0, round(value)))
        self.set_light(slot, value)

    def set_light(self, slot, value):
        if self.light_sel is None:
            return
        lights = list(self.draft.lights)
        old = lights[self.light_sel]
        if slot >= SIZE_SLOT:
            row = tune_light(old, slot, value)
        else:
            row = old[:slot] + (value,) + old[slot+1:]
        if row == old:
            return
        lights[self.light_sel] = row
        before = self.draft
        study = replace(before, lights=tuple(lights))
        if reason := self.locked_edit(study):
            self.refuse_edit(reason)
            return
        # A light's colour, rhythm, aim and swivel only change the animated layer over the cached
        # building image, one bay of the plan, its list line and the control that changed.
        if self.timer:
            self.after_cancel(self.timer)
            self.timer = None
        self.history[self.kind] = (self.history[self.kind] + [before])[-80:]
        self.future[self.kind].clear()
        self.drafts[self.kind] = study
        self.patch_preview_lights(before, study)
        self.plan.update_lights(study, lights[self.light_sel])
        if self.light_list is not None and self.light_list.winfo_exists():
            self.light_list.delete(self.light_sel)
            self.light_list.insert(self.light_sel, self.light_label(lights[self.light_sel]))
            self.light_list.selection_set(self.light_sel)
        self.update_title()
        self.undo.configure(state="normal")
        self.redo.configure(state="disabled")
        if hasattr(self, "blender"):
            self.blender.changed()
        self.update_light_editor(slot)

    def patch_preview_lights(self, before, study):
        """Swap edited light rows into the on-screen preview's anchors and redraw that layer only."""
        key = getattr(self, "visible_key", None)
        if self.running or not self.current or key is None or key[0] != before or not self.anchors:
            self.refresh()
            return
        for anchor in self.anchors:
            if "index" in anchor:
                anchor["light"] = study.lights[anchor["index"]]
        self.visible_key = (study,) + key[1:]
        if self.requested and self.requested[0] == key:
            self.requested = (self.visible_key, self.requested[1])
        self.draw()

    def update_light_editor(self, slot):
        """Update the editor controls that depend on ``slot`` without rebuilding the editor."""
        w = getattr(self, "light_widgets", {})
        if not w or not w["chip"].winfo_exists():
            self.fill_light_editor()
            return
        row = self.draft.lights[self.light_sel]
        if slot == 3:
            w["chip"].configure(text=row[3], bg=row[3], fg=ink_on(row[3]), activebackground=row[3],
                                activeforeground=ink_on(row[3]))
        if slot == 4:
            w["pulse"].configure(state="disabled" if row[4] == "Steady" else "normal")
        if slot == SIZE_SLOT:
            for key in ("brightness", "reach"):
                w[key].configure(state="disabled" if light_tuning(row)[0] == "Marker" else "normal")
        if slot == 9 and "arc" in w:
            w["arc"].configure(state="normal" if row[9] == "Sweep" else "disabled")
            w["rpm"].configure(state="disabled" if row[9] == "Fixed" else "normal")
        if slot in (3, 8, 9, 10) and "dial" in w:
            self.draw_dial()

    def choose_light_colour(self):
        current = self.draft.lights[self.light_sel][3]
        picked = colorchooser.askcolor(current, parent=self, title="Light colour")[1]
        if picked:
            self.set_light(3, picked.lower())

    def remove_light(self):
        lights = list(self.draft.lights)
        lights.pop(self.light_sel)
        self.light_sel = None
        self.commit(replace(self.draft, lights=tuple(lights)))
        self.refresh_light_panel()

    def generate_design(self):
        """Review a seed and candidate before adding one change to the undo stack."""
        if not self.flush():
            return
        from rust_engine_mcp import study_variants
        seed = simpledialog.askinteger("Generate a design",
                                       "Design seed. The same seed still repeats, but a seed now lays the building on the street.",
                                       parent=self,
                                       initialvalue=self.generated["seed"] if self.generated else 1,
                                       minvalue=0, maxvalue=design_choices.MAX_SEED)
        if seed is None:
            return
        try:
            keep = True
            if self.draft.equipment:
                keep = messagebox.askyesnocancel(
                    "Keep placed equipment?",
                    "Yes keeps equipment, supports and finishes. No replaces all pieces in the proposed design.",
                    parent=self, default=messagebox.YES)
                if keep is None:
                    return
            study, record = design_choices.make(
                self.draft, seed, record=self.generated, keep=keep,
                kind=design_choices.building_type(self.draft, self.generated))
        except ValueError as exc:
            self.status.set(f"Generator: {exc}")
            return
        detail = study_variants.describe(study)
        previous = study_variants.describe(self.draft)
        diff = study_variants.diff_text(study_variants.candidate_diff(self.draft, study))
        if study == self.draft:
            self.status.set(f"Seed {seed} proposes no change · nothing applied")
            return
        if reason := self.locked_edit(study):  # Before asking to apply what would be refused.
            self.refuse_edit(reason)
            return
        if not messagebox.askyesno("Apply generated design?",
                                  f"Current\n{previous}\n\nSeed {seed}\n{detail}\n\n{diff}", parent=self):
            return
        self.accept_generated(study, record, detail.splitlines()[0])

    def compare_designs(self):
        """Show three generated designs side by side; the window calls ``accept_generated``."""
        if self.flush():
            return design_choices.DesignChoices(self)

    def accept_generated(self, study, record, summary):
        """Make a generated design the draft in one undo step, and remember its seed for saving."""
        step = design_choices.Accepted(self.draft, study, self.generated, record)
        self.generated = record  # Before the commit: it redraws the panel that names the seed.
        if not self.commit(study, True):
            self.generated = step.old
            return False
        self.accepted = [*self.accepted, step][-80:]
        self.status.set(f"Design seed {record['seed']} · {summary} · Undo restores the last design")
        return True

    def generate_details(self):
        if self.flush():
            self.vars["detail_seed"].set((self.draft.detail_seed+1)%1000000)
            self.flush()

    def apply_shape(self, candidate):
        try:
            candidate = protect_equipment(self.draft, candidate)
            candidate.heights()
        except ValueError as exc:
            self.rebuild()
            self.status.set(f"Shape unchanged: {exc}")
            return
        self.commit(candidate, True)

    def use_shape(self,name,width,depth,edits):
        """Apply a saved shape at its own size. A smaller shape is placed by explicit alignment."""
        from rust_engine_mcp.study_shapes import align_shape
        alignment = "Origin corner"
        if (width, depth) != (self.draft.width, self.draft.depth) and width <= self.draft.width and depth <= self.draft.depth:
            answer = messagebox.askyesnocancel(
                "Line up saved shape",
                f"{name} is {width} × {depth} bays on a {self.draft.width} × {self.draft.depth} lot. It is never "
                "scaled.\nYes puts it at the origin corner. No centres it on the street edge.",
                parent=self, default=messagebox.CANCEL)
            if answer is None:
                self.rebuild()
                return
            alignment = "Origin corner" if answer else "Street centre"
        try:
            edits = align_shape(edits, width, depth, self.draft.width, self.draft.depth, alignment)
        except ValueError as exc:
            self.rebuild()
            self.status.set(str(exc))
            return
        self.apply_shape(replace(self.draft,shape="Custom",shape_name=name,edits=edits))

    def shape_editor(self):
        if self.flush():
            open_shape_editor(self,self.draft,self.use_shape)

    def access_controls(self):
        from rust_engine_mcp.study_plan import enable_access, access_problems, access_status
        self.host = self.panel
        self.panel_group("Road access")
        if self.draft.access is None:
            self.note("Legacy frontage is active. Enable access to author road ties, paths and service areas.")
            self.action("Author road access", lambda: self.commit(enable_access(self.draft), True))
            return
        self.note("Choose a tool, then click bays on the plan. Esc cancels an unfinished path or area.")
        self.action("Road tie", lambda: self.start_access_tool("Road tie"))
        self.action("Connect tie to target", self.start_access_route)
        self.action("Loading / parking area", lambda: self.start_access_tool("Service area"))
        self.action("Reserve open bay", lambda: self.start_access_tool("Reserved open"))
        self.action("Finish path or area", self.finish_access_work)
        self.action("Manage access objects", self.manage_access)
        errors = access_problems(self.draft)
        lines = [" / ".join(errors)] if errors else []
        status = access_status(self.draft)
        if status:
            missing = []
            if status["unconnected_doors"]:
                n = len(status["unconnected_doors"])
                missing.append(f"{n} door{'s' if n != 1 else ''} not yet tied to a road")
            if status["unconnected_pads"]:
                n = len(status["unconnected_pads"])
                missing.append(f"{n} service area{'s' if n != 1 else ''} not yet reached by a path")
            if status["unused_ties"]:
                n = len(status["unused_ties"])
                missing.append(f"{n} road tie{'s' if n != 1 else ''} without a path")
            if status["blocked_doors"]:
                n = len(status["blocked_doors"])
                missing.append(f"{n} door approach{'es' if n != 1 else ''} blocked")
            if missing:
                lines.append(" · ".join(missing))
        self.note((" / ".join(lines) + ". Road contact is checked in game.") if lines
                  else "Access geometry connected. Road contact is checked in game.")

    def start_access_tool(self, mode):
        self.set_brush(mode)
        self.plan.picked = None
        self.status.set(f"{mode} / click bays on the plan")

    def choose_access(self, title, labels):
        if not labels:
            self.status.set("No matching access objects yet.")
            return None
        options = "\n".join(f"{i+1}. {label}" for i,label in enumerate(labels))
        index = simpledialog.askinteger(title, options, parent=self, minvalue=1, maxvalue=len(labels))
        return None if index is None else index-1

    def start_access_route(self):
        a = self.draft.access
        if not a or not a.ties:
            self.status.set("Add a road tie first.")
            return
        i = self.choose_access("Select road tie", [f"{r[3]} / {r[4]} / {r[1]+1},{r[2]+1}" for r in a.ties])
        if i is None:
            return
        targets = [(r[0], f"Door {r[1]+1},{r[2]+1}") for r in a.doors]
        targets += [(r[0], r[1]) for r in a.pads]
        j = self.choose_access("Select door or service area", [r[1] for r in targets])
        if j is None:
            return
        self.start_access_tool("Access path")
        tie = a.ties[i]
        self.access_work = dict(tie=tie[0], target=targets[j][0], cells=[])
        self.plan.access_work = self.access_work
        self.status.set("Click adjacent bays from the tie toward the target, then finish.")

    def access_click(self, mode, cell, face, remove):
        from rust_engine_mcp.study_plan import access_id
        if not self.flush() or self.draft.access is None:
            return
        a = self.draft.access
        x,y = cell
        if mode == "Road tie":
            if remove:
                self.status.set("Use Manage access objects to remove a tie.")
                return
            dx,dy = ((1,0),(0,1),(-1,0),(0,-1))[face]
            if 0 <= x+dx < self.draft.width and 0 <= y+dy < self.draft.depth:
                self.status.set("Road ties must face outward from the lot edge.")
                return
            if any((r[1],r[2],r[3]) == (x,y,face) for r in a.ties):
                self.status.set("A tie already exists on that edge.")
                return
            if cell in self.draft.heights() and not any((r[1],r[2],r[3]) == (x,y,face) for r in a.doors):
                self.status.set("Choose a clear edge or a coincident door face.")
                return
            vehicle = messagebox.askyesnocancel("Road tie service", "Vehicle access? Choose No for pedestrian.", parent=self)
            if vehicle is None:
                return
            row = (access_id("tie"),x,y,face,"vehicle" if vehicle else "pedestrian",not a.ties)
            self.commit(replace(self.draft, access=replace(a, ties=a.ties+(row,))), True)
        elif mode == "Reserved open":
            cells = set(a.reserved_open)
            if remove:
                cells.discard(cell)
            elif cell in self.draft.heights():
                self.status.set("Reserved space must be open.")
                return
            else:
                cells.add(cell)
            self.commit(replace(self.draft, access=replace(a, reserved_open=tuple(sorted(cells)))))
        elif mode == "Access path":
            work = getattr(self, "access_work", {})
            if "tie" not in work:
                self.status.set("Select a tie and target with Connect tie to target.")
                return
            cells = work["cells"]
            tie = next(r for r in a.ties if r[0] == work["tie"])
            if remove:
                if cells:
                    cells.pop()
            elif not cells:
                if cell != (tie[1],tie[2]):
                    self.status.set("Start the path at the selected tie.")
                    return
                cells.append(cell)
            elif abs(cells[-1][0]-x)+abs(cells[-1][1]-y) == 1 and cell not in self.draft.heights():
                cells.append(cell)
            else:
                self.status.set("Choose an adjacent open bay.")
                return
            self.plan.draw()
        elif mode == "Service area":
            cells = self.access_work.setdefault("cells", [])
            if remove and cell in cells:
                cells.remove(cell)
            elif not remove and cell not in self.draft.heights() and cell not in cells:
                cells.append(cell)
            self.plan.access_work = self.access_work
            self.plan.draw()

    def finish_access_work(self):
        from rust_engine_mcp.study_plan import access_id, access_problems
        a = self.draft.access
        work = getattr(self, "access_work", {})
        if not a:
            return
        cells = tuple(work.get("cells", ()))
        if self.brush.get() == "Access path" and "tie" in work:
            row = (access_id("route"),work["tie"],work["target"],cells)
            candidate = replace(self.draft, access=replace(a, routes=a.routes+(row,)))
            errors = access_problems(candidate)
            if any(f"Route {row[0]}" in e for e in errors):
                self.status.set(next(e for e in errors if f"Route {row[0]}" in e))
                return
        elif self.brush.get() == "Service area" and cells:
            parking = messagebox.askyesnocancel("Service area", "Parking area? Choose No for loading.", parent=self)
            if parking is None:
                return
            row = (access_id("pad"),"parking" if parking else "loading",cells)
            candidate = replace(self.draft, access=replace(a, pads=a.pads+(row,)))
            errors = access_problems(candidate)
            if any(f"Pad {row[0]}" in e for e in errors):
                self.status.set(next(e for e in errors if f"Pad {row[0]}" in e))
                return
        else:
            self.status.set("Choose a path or service area first.")
            return
        self.set_brush("")
        self.commit(candidate, True)

    def manage_access(self):
        a = self.draft.access
        if not a:
            return
        rows = [("tie",r[0],f"Road tie {r[1]+1},{r[2]+1} / {r[4]}") for r in a.ties]
        rows += [("route",r[0],f"Path / {r[1]} → {r[2]}") for r in a.routes]
        rows += [("pad",r[0],f"{r[1]} / {len(r[2])} bays") for r in a.pads]
        i = self.choose_access("Manage access", [r[2] for r in rows])
        if i is None:
            return
        kind,ident,_ = rows[i]
        if kind == "tie":
            primary = messagebox.askyesnocancel("Road tie", "Make primary? Choose No to remove.", parent=self)
            if primary is None:
                return
            ties = tuple((r[:5]+(r[0] == ident,)) if primary else r for r in a.ties if primary or r[0] != ident)
            routes = a.routes if primary else tuple(r for r in a.routes if r[1] != ident)
            a = replace(a, ties=ties, routes=routes)
        elif messagebox.askyesno("Remove access object", "Remove selected object and its connections?", parent=self):
            if kind == "route":
                a = replace(a, routes=tuple(r for r in a.routes if r[0] != ident))
            else:
                a = replace(a, pads=tuple(r for r in a.pads if r[0] != ident),
                            routes=tuple(r for r in a.routes if r[2] != ident))
        else:
            return
        self.commit(replace(self.draft, access=a), True)

    def preview_plan_door(self, x, y, face):
        from rust_engine_mcp.study_plan import door_edit_preview
        _, cells, reason = door_edit_preview(self.draft, x, y, face=face,
                                              move_from=self.plan.door_press or getattr(self, "door_move_from", None))
        return cells, reason

    def edit_plan_door(self, x, y, *, remove=False, face=None, move_from=None):
        from rust_engine_mcp.study_plan import door_edit_preview
        if not self.flush():
            return
        candidate, _, reason = door_edit_preview(self.draft, x, y, remove=remove, face=face,
                                                 move_from=None if remove else (move_from or getattr(self, "door_move_from", None)))
        if reason:
            self.status.set(reason)
            return
        self.door_move_from = None
        self.commit(candidate, rebuild=True)

    def paint(self,x,y,remove=False,target=None,stroke=False):
        """True when the design changed, False when refused or nothing to do."""
        if not self.flush():
            return False
        brush = target if remove and target else self.brush.get()
        if brush == "Select":
            here = [i for i,row in enumerate(self.draft.lights) if (row[0],row[1])==(x,y)]
            if here:
                # Repeated clicks cycle through the lights in one bay.
                after = [i for i in here if self.light_sel is None or i > self.light_sel]
                self.light_sel = (after or here)[0]
                self.show_light_selection()
            else:
                self.status.set("No light in that bay. Pick a light type to add one.")
            return False
        if not brush:
            if remove:
                return False
            self.status.set("Inspect   /   Pick a brush to paint or click equipment to edit")
            return False
        try:
            study = paint_bay(self.draft,x,y,brush,remove,turn=self.equip_turn,finish=self.current_finish())
        except ValueError as exc:
            self.status.set(f"Bay {x+1},{y+1}: {exc}")
            return False
        if study == self.draft:
            if remove:
                self.status.set("Nothing to remove here.")
            return False
        if brush in LIGHT_KINDS:
            match = [i for i,row in enumerate(study.lights) if row[:3]==(x,y,brush)]
            self.light_sel = match[0] if match else None
            self.commit(study, merge=stroke)
            self.refresh_light_panel()
        else:
            self.commit(study, merge=stroke)
        return True

    def expand_plan(self):
        """Toggle Plan only and Split (kept for keyboard and older callers)."""
        self.compare.set(False)
        self.shell.set_center("Split" if self.shell.center_mode == "Plan only" else "Plan only")

    @property
    def plan_only(self):
        return self.shell.effective_center() == "Plan only"

    def layout_preview(self,event=None):
        role_workspace = getattr(self, "role_workspace", None)
        if self.kind == "Building" and self.step == GAME and role_workspace is not None:
            self.plan.place_forget()
            self.view_controls.place(relx=.5, rely=1, anchor="s", y=-2)
            wide = self.stage_area.winfo_width() >= 760
            if wide:
                self.canvas.place(relx=0, rely=0, x=0, y=0, relwidth=.43, relheight=1, width=-6, height=0)
                role_workspace.place(relx=.43, rely=0, x=6, y=0, relwidth=.57, relheight=1, width=-6, height=0)
            else:
                self.canvas.place(relx=0, rely=0, x=0, y=0, relwidth=1, relheight=.32, width=0, height=-4)
                role_workspace.place(relx=0, x=0, rely=.32, y=4, relwidth=1, relheight=.68, width=0, height=-4)
            return
        if self.kind == "Building":
            self.view_controls.place(relx=.5, rely=1, anchor="s", y=-2)
        else:
            self.view_controls.place_forget()
        mode = self.shell.effective_center()
        for name, item in self.center_buttons.items():
            item.configure(bg=ACTIVE if name == self.shell.center_mode else CARD,
                           fg=INK, font=("Segoe UI",10,"bold underline" if name == self.shell.center_mode else "normal"))
        split = (self.on_plan() or (self.kind == "Building" and self.step == "Materials")) and not self.compare.get() and mode != "Draft only"
        if not split:
            self.plan.place_forget()
            self.canvas.place(relx=0,rely=0,x=0,y=0,relwidth=1,relheight=1,width=0,height=0)
        elif self.plan_only:
            self.canvas.place_forget()
            self.plan.place(x=0,y=0,relwidth=1,relheight=1,width=0,height=0)
        elif self.stage_area.winfo_width()>=620:
            share = .52
            if self.plan.layers.is_open:  # Room for the list beside the plan, not over it.
                share = max(share, min(.8, (self.plan.layers.width()+320)/self.stage_area.winfo_width()))
            self.plan.place(x=0,y=0,relwidth=share,relheight=1,width=-3,height=0)
            self.canvas.place(relx=share,x=3,y=0,rely=0,relwidth=1-share,relheight=1,width=-3,height=0)
        else:
            self.plan.place(x=0,y=0,relwidth=1,relheight=.58,height=-3,width=0)
            self.canvas.place(relx=0,x=0,y=3,rely=.58,relwidth=1,relheight=.42,width=0,height=-3)

    def preview_key(self):
        view = self.kind
        if self.kind=="Texture":
            return (self.draft,view,self.channel.get() if self.step=="Check maps" else "Lit",
                    int(self.repeat.get()[0]) if self.step=="Check maps" else 1,None)
        return (self.draft,view,"",1,self.preview_state() if view=="Building" else None)

    def refresh(self,*_):
        self.update_title()
        self.layout_preview()
        if self.on_plan() or (self.kind == "Building" and self.step == "Materials"):
            self.update_plan_canvas()
        self.update_review_action()
        self.shell.refresh_inspector()
        notes = getattr(self,"damage_label",None)
        if notes is not None and notes.winfo_exists():
            notes.configure(text=self.damage_text())
        tags = getattr(self,"tag_label",None)
        if tags is not None and tags.winfo_exists():
            tags.configure(text=tag_note(self.draft))
        advice = getattr(self,"home_label",None)
        if advice is not None and advice.winfo_exists():
            advice.configure(text=home_advice(self.draft))
        if self.kind=="Building":
            state = OPERATING[self.operating.get()]
            stage = self.damage.get()
            damage = "" if stage=="Intact" else "\n" + self.damage_text()
            if stage == STRIKES:
                self.strike_tools.pack(side="left", padx=(0,8), after=self.damage_box)
            else:
                self.strike_tools.pack_forget()
            self.after_idle(self.fit_state_bar)
            self.state_note.configure(text=f"{state.name}: {state.effects}\nIn the game: {state.cause}{damage}")
        self.undo.configure(state="normal" if self.history[self.kind] else "disabled")
        self.redo.configure(state="normal" if self.future[self.kind] else "disabled")
        pin = self.pins.get(self.kind)
        self.compare_button.configure(state="normal" if pin else "disabled",
                                      text="Single view" if self.compare.get() else "Compare")
        self.revert.configure(state="normal" if pin else "disabled")
        if hasattr(self, "blender"):
            self.blender.changed()
        key = self.preview_key()
        self.requested = (key,pin if self.compare.get() else None)
        if (not self.running and self.current is not None
                and self.requested == (getattr(self,"visible_key",None), getattr(self,"display_pin",None))):
            # Nothing the image depends on changed (pin, expand plan, a list pick): redraw, don't re-render.
            self.pin_button.configure(state="normal")
            self.draw()
            return
        self.pin_button.configure(state="disabled")
        self.trace.set("Updating preview…")
        # The last valid render stays on screen under an Updating badge until the new one lands.
        self.draw_badge()
        if not self.running:
            self.start_preview()

    def start_preview(self):
        request = self.requested
        self.running = True
        job = self.preview_pool.submit(self.render_comparison, *request)

        def finish():
            if not job.done():
                self.after(20,finish)
                return
            self.running = False
            if request != self.requested:
                self.start_preview()
                return
            try:
                (self.current, detail, self.anchors), comparison = job.result()
                self.pin_image, self.pin_anchors, self.pin_state = comparison
                self.visible_key = request[0]
                self.display_pin = request[1]
                self.preview_error = None
                self.pin_button.configure(state="normal")
                self.trace.set(f"{self.draft.surface.material}    /    {detail}    /    Seed {self.draft.surface.seed}")
                self.draw()
            except Exception as exc:
                # Keep the last valid render; say plainly that it is not current.
                self.preview_error = str(exc)
                self.trace.set(f"Preview failed · {exc}")
                self.draw_badge()
        finish()

    def render_comparison(self, key, pin):
        """The worker snapshots both views at the same yaw, preserving pinned damage."""
        image, anchors, state = (pin[0], pin[3], pin[2]) if pin else (None, (), None)
        if pin and key[1] == "Building" and state.view_turns != key[4].view_turns:
            state = replace(state, view_turns=key[4].view_turns)
            image, _, anchors = self.make_preview((pin[1], "Building", "", 1, state))
        return self.make_preview(key), (image, anchors, state)

    def make_preview(self,key):
        """Worker thread: (image, caption, animation anchors). Buildings return the static scene."""
        s,view,channel,count,state = key
        surface = (s.surface, source_stamp(s.surface.material))
        if surface != self.last_surface:
            self.maps = generate_maps(s.surface,512)
            self.last_surface = surface
        if view=="Building":
            heights = s.heights()
            base, anchors = building_scene(s,self.maps,state,inspect_yard=True)
            return base, f"{s.shape}   /   {sum(heights.values())*16} m² floors   /   {max(heights.values())*3} m   /   {s.sky}", anchors
        if view=="Vehicle":
            return vehicle_image(s,self.maps), f"{s.body}   /   {s.axles} axles   /   {s.sky}", []
        img = relight(self.maps,s.azimuth,s.surface.relief_mm) if channel=="Lit" else self.maps[channel.lower()].convert("RGB")
        if count>1:
            tile = img.resize((512//count,)*2, Image.Resampling.LANCZOS)
            img = Image.new("RGB",(tile.width*count,)*2)
            for x in range(count):
                for y in range(count):
                    img.paste(tile,(x*tile.width,y*tile.height))
        return img,f"{channel}   /   2 m tile   /   512 px preview",[]

    def pin_current(self):
        if self.flush() and self.current and self.visible_key == self.preview_key():
            # Editing light properties updates active anchor dictionaries in place.
            self.pins[self.kind] = (self.current, self.draft, self.visible_key[4],
                                    tuple(dict(a) for a in self.anchors))
            self.status.set("Version pinned. Edit the design, then choose Compare.")
            self.refresh()

    def toggle_compare(self):
        self.compare.set(not self.compare.get())
        self.refresh()

    def restore_pin(self):
        self.compare.set(False)
        self.commit(self.pins[self.kind][1],True)

    def draw(self,*_):
        if not self.current:
            return
        current = self.current
        t = self.motion_time() if self.visible_key[1]=="Building" else 0
        if self.anchors and self.visible_key[1]=="Building":
            # Animated layer over the cached scene: lights, warning lamp, smoke, steam, fans.
            current = building_frame(current,self.anchors,self.visible_key[0],self.visible_key[4],
                                     t)
        images = [current]
        if self.display_pin:
            pinned = self.pin_image
            if self.pin_anchors:
                pinned = building_frame(pinned, self.pin_anchors, self.display_pin[1], self.pin_state, t)
            images.insert(0,pinned)
        self.canvas.delete("all")
        self.photos = []
        self.yard_views = []
        self.draft_views = []
        w,h = self.canvas.winfo_width()//len(images), self.canvas.winfo_height()
        if min(w,h)<60:
            return
        zoom, (panx, pany) = self.draft_nav.state()
        for i,img in enumerate(images):
            building = self.visible_key[1]=="Building"
            scale = min((w-20)/img.width,max(1,h-(72 if building else 52))/img.height)*zoom
            photo = ImageTk.PhotoImage(img.resize((max(1,int(img.width*scale)),max(1,int(img.height*scale))),
                                                  Image.Resampling.BILINEAR), master=self)
            self.photos.append(photo)
            left,top=w*i+(w-photo.width())//2+panx,(h-photo.height())//2+(0 if building else 10)+pany
            self.canvas.create_image(left,top,image=photo,anchor="nw")
            self.transform = (left,top,scale)
            source = self.current if i == len(images)-1 else self.pin_image
            sx, sy = photo.width()/source.width, photo.height()/source.height
            probe = source.info.get("yard_probe")
            if probe is not None:
                self.yard_views.append((left,top,sx,sy,probe))
            view = source.info.get("draft_view")
            if view is not None:
                self.draft_views.append((left,top,sx,sy,view))
                self.draw_draft_selection(left, top, sx, sy, view)
            caption = ""
            if building:
                caption = f"   /   {self.visible_key[4].view_turns*90}°"
                if view is not None:
                    across, deep = view.extent_m()
                    caption += f"   /   {across} m across × {deep} m deep"
            self.canvas.create_text(w*i+14,18,anchor="w",fill=INK,font=("Segoe UI",9,"bold"),
                                    text=("DRAFT" if i==len(images)-1 else "PINNED") + caption)
        self.draw_badge()

    def draw_draft_selection(self, left, top, sx, sy, view):
        """The plan's selection outlined on the draft roof (or ground) at the displayed yaw."""
        heights = self.drafts["Building"].heights()
        for x, y in self.shell.selected_cells():
            pts = view.outline(x, y, heights.get((x, y), 0))
            flat = [v for px, py in pts for v in (left+px*sx, top+py*sy)]
            self.canvas.create_polygon(*flat, outline=INK, fill="", width=2, dash=(4, 2), tags="draft_sel")

    def draw_badge(self):
        """Updating or failed state over the last valid render; nothing when current."""
        self.canvas.delete("preview_badge")
        if self.current is None:
            return
        text = (f"✖ Preview failed · showing last valid render · {self.preview_error}" if self.preview_error
                else "● Updating…" if self.running or getattr(self, "requested", None) !=
                (getattr(self, "visible_key", None), getattr(self, "display_pin", None)) else "")
        if text:
            self.canvas.create_text(self.canvas.winfo_width()-12, 18, anchor="e", text=text[:120],
                                    fill=WARN, font=("Segoe UI", 9, "bold"), tags="preview_badge")

    def open_blender(self):
        from .blender_preview import BlenderPreview
        if not self.flush():
            return
        if not hasattr(self,"blender"):
            self.blender = BlenderPreview(self)
        self.blender.show()

    def stage_study(self):
        if self.busy or not self.save_draft():
            return
        project = self.paths[self.kind]
        kind,study,size = self.kind,self.draft,int(self.size.get())
        self.busy = True
        self.next.configure(state="disabled")
        self.status.set("Exporting a new package…")
        job = self.pool.submit(stage,study,size,kind,project)

        def done():
            if not job.done():
                self.after(80,done)
                return
            self.busy = False
            try:
                folder = job.result()
                if self.paths.get(kind) == project:
                    self.exports[kind] = folder,study,size
                self.status.set(f"Exported to {project.parent.name}/exports/{folder.name}")
            except Exception as exc:
                self.status.set(f"Export failed · {exc}")
            if self.step=="Review & export":
                self.rebuild()
        done()

    def copy_path(self,folder):
        self.clipboard_clear()
        self.clipboard_append(str(folder/"recipe.json"))
        self.status.set(f"Copied recipe path · {folder.name}")

    def update_title(self):
        name = self.names.get(self.kind,"Untitled "+self.kind.lower())
        dirty = self.draft != self.saved[self.kind]
        self.title_var.set(name[:26]+("   •   Unsaved" if dirty else "   ·   Saved" if self.kind in self.paths else ""))
        self.shell.refresh_marks()
        self.shell.fit_header()  # the name changes width

    def show_section(self,section):
        if self.timer:
            self.flush()
        for name in ("kit_page", "material_page", "vehicle_page"):
            page = getattr(self, name, None)
            if page is not None and page.winfo_exists():
                page.flush()
        self.shell.leaving(section)
        self.section = section
        self.search_box.changed()
        self.game_page = None
        self.workspace.pack_forget()
        self.page.pack_forget()
        self.file_actions.pack_forget()
        for child in self.page.winfo_children():
            child.destroy()
        self.master.title("Artist Studio  /  "+section)
        if section=="Create":
            self.file_actions.pack(side="right")
            self.workspace.pack(fill="both",expand=True)
        else:
            self.page.pack(fill="both",expand=True,padx=24,pady=16)
        self.shell.refresh_marks(force=True)

    def editor(self):
        self.show_section("Create")
        self.update_title()

    def thumbnail(self,box,kind):
        from PIL import ImageOps
        thumb = tk.Canvas(box,bg=ACTIVE,height=112,width=100,highlightthickness=0)
        thumb.pack(fill="x",pady=(0,8))
        if kind not in self.thumbnails:
            self.thumbnails[kind] = self.preview_pool.submit(
                self.make_preview,(self.defaults[kind],kind,"Lit",1,
                                   PreviewState() if kind=="Building" else None))
        job = self.thumbnails[kind]

        def draw(event=None):
            if not thumb.winfo_exists() or not job.done() or job.exception():
                return
            image = job.result()[0]
            size = (max(1,thumb.winfo_width()),112)
            if kind=="Texture":
                image = ImageOps.fit(image,size)
            else:
                image = ImageOps.pad(image,size,color=image.getpixel((0,0)))
            thumb.photo = ImageTk.PhotoImage(image,master=self)
            thumb.delete("all")
            thumb.create_image(0,0,image=thumb.photo,anchor="nw")

        def ready():
            if job.done():
                draw()
            elif thumb.winfo_exists():
                self.after(50,ready)
        thumb.bind("<Configure>",draw)
        ready()

    def library(self):
        self.show_section("Library")
        header = tk.Frame(self.page,bg=BG)
        header.pack(fill="x",pady=(0,12))
        label(header,"Start a design",size=20,bold=True).pack(side="left")
        button(header,"Import recipe…",self.open_recipe).pack(side="right")
        tiles = tk.Frame(self.page,bg=BG)
        tiles.pack(fill="x")
        for i,(kind,desc) in enumerate((
                ("Building","Shape a footprint, paint heights and check the lighting in Blender."),
                ("Texture","Create a repeating surface, check its texture maps and export them."),
                ("Vehicle","Design a side view with a body style, wheels and finish."))):
            tiles.columnconfigure(i,weight=1,uniform="tile")
            box = tk.Frame(tiles,bg=CARD,padx=16,pady=12)
            box.grid(row=0,column=i,sticky="nsew",padx=(0,8))
            self.thumbnail(box,kind)
            label(box,kind,size=16,bold=True).pack(fill="x")
            hint = label(box,desc,color=MUTED,wraplength=245,justify="left")
            hint.pack(fill="x",pady=(6,12))
            button(box,"+  New "+kind.lower(),lambda k=kind:self.new_design(k),primary=kind=="Building").pack(side="bottom",fill="x")
            if kind=="Building":
                row = tk.Frame(box,bg=CARD)
                row.pack(side="bottom",fill="x",pady=(0,6))
                label(row,"Start from").pack(side="left")
                ttk.Combobox(row,state="readonly",textvariable=self.start_from,
                             values=(OPEN_PLAN,*HOME_STARTERS),width=16).pack(side="right")
        self._library_art_requests()
        game = tk.Frame(self.page,bg=CARD,padx=16,pady=10)
        game.pack(fill="x",pady=(14,0))
        label(game,"Start from a role",size=13,bold=True).pack(side="left",padx=(0,14))
        choices = role_choices()
        self.game_choice = ttk.Combobox(game,state="readonly",width=58,values=[t for _,t in choices])
        if choices:
            self.game_choice.current(0)
        self.game_choice.pack(side="left")
        self.game_rows = [r for r,_ in choices]
        copy = button(game,"Copy into a new design",self.import_game_building)
        copy.pack(side="left",padx=10)
        bind_aps_tooltip(copy,"studio_game_import")
        bind_aps_tooltip(self.game_choice,"studio_game_import")
        label(game,"Starts a linked design. Edit the plan freely without changing the role.",
              color=MUTED,wraplength=300,justify="left").pack(side="left")
        self.designs_area = tk.Frame(self.page,bg=BG)
        self.designs_area.pack(fill="both",expand=True)
        self._render_designs()
        if self.paths or self.draft != self.saved[self.kind]:
            button(header,"Resume "+self.names.get(self.kind,self.kind)[:25],self.editor,selected=True).pack(side="right",padx=8)

    def _status_colour(self, status):
        return {"draft": MUTED, "exported": INK, "published": COLOR_PASS, "out of date": WARN}.get(status, MUTED)

    def _set_search(self, query):
        self._design_query = (query or "").strip()
        self._render_designs()

    def _render_designs(self):
        """Searchable design list: name, role, category, style pack and status."""
        area = getattr(self, "designs_area", None)
        if area is None or not area.winfo_exists():
            return
        for child in area.winfo_children():
            child.destroy()
        row = tk.Frame(area,bg=BG)
        row.pack(fill="x",pady=(20,4))
        label(row,"Your designs",size=16,bold=True).pack(side="left")
        button(row,"Open library folder",self.show_root).pack(side="right")
        search = tk.Frame(area,bg=BG)
        search.pack(fill="x",pady=(0,6))
        label(search,"Search").pack(side="left")
        var = tk.StringVar(self, getattr(self,"_design_query",""))
        box = ttk.Entry(search, textvariable=var, width=44)
        box.pack(side="left",padx=8)
        box.bind("<KeyRelease>", lambda _e, v=var: self._set_search(v.get()))
        button(search,"Clear",lambda: self._set_search("")).pack(side="left")
        label(area,"Search looks at name, role, category, style pack and status.",
              color=MUTED).pack(fill="x",pady=(0,8))
        scroll = ScrollableFrame(area)
        scroll.pack(fill="both",expand=True)
        scroll._canvas.configure(bg=BG,height=160)
        dirty = {self.paths[k] for k in self.paths
                 if self.paths[k] is not None and self.drafts[k] != self.saved[k]}
        records = filter_designs(design_records(dirty=dirty), getattr(self,"_design_query",""))
        for record in records:
            self._library_design_row(scroll.interior, record)
        if not records:
            empty = tk.Frame(scroll.interior, bg=BG)
            empty.pack(fill="x", pady=10)
            label(empty, "No saved designs match this search." if getattr(self,"_design_query","").strip()
                  else "No saved designs yet. Choose New building, New texture or New vehicle above.",
                  color=MUTED).pack(fill="x")

    def _library_design_row(self, parent, record):
        """One design row, then a nested row per published revision (Withdraw / Recall)."""
        path = record["path"]
        kind = record["kind"]
        name = record["name"]
        row = tk.Frame(parent,bg=CARD,padx=12,pady=6)
        row.pack(fill="x",pady=(0,2))
        label(row,kind,width=11,color=MUTED,bold=True).pack(side="left")
        button(row,"Edit",lambda p=path,n=name:self.load_path(p,n)).pack(side="right")
        button(row,"Folder",lambda p=path:os.startfile(p.parent)).pack(side="right")
        if (path.parent/"exports").is_dir():
            button(row,"Exports",lambda p=path:os.startfile(p.parent/"exports")).pack(side="right")
        active = path == self.paths.get(kind)
        dirty = active and self.drafts[kind] != self.saved[kind]
        label(row,name,size=11).pack(side="left")
        label(row,record["status"],color=self._status_colour(record["status"]),bold=True).pack(side="left",padx=10)
        if active:
            label(row,"Open" + (" · Unsaved" if dirty else ""),color=MUTED).pack(side="left",padx=6)
        details = []
        if record["catalog_id"]:
            details.append("role · " + dict(role_choices()).get(record["catalog_id"], record["catalog_id"]))
        if record["placement"]:
            details.append("appears in game as " + record["placement"])
        elif record["placement_reason"]:
            details.append(record["placement_reason"])
        if record["forked_from"]:
            details.append("copied from another design " + record["forked_from"][:8])
        label(row,"   ·   ".join(details),color=MUTED).pack(side="left",padx=12)
        for package in record["packages"]:
            rev = tk.Frame(parent,bg=ACTIVE,padx=12,pady=3)
            rev.pack(fill="x",pady=(0,2),padx=(22,0))
            label(rev,f"{package['package_id']}  ·  revision {package['revision']}  ·  {package['profile']}",
                  color=INK).pack(side="left")
            button(rev,"Recall…",lambda p=package: self.recall_command(p)).pack(side="right",padx=4)
            button(rev,"Withdraw…",lambda p=package: self.withdraw_command(p)).pack(side="right")

    def _library_art_requests(self):
        from rust_engine_mcp import art_request
        box = tk.Frame(self.page,bg=CARD,padx=16,pady=10)
        box.pack(fill="x",pady=(14,0))
        head = tk.Frame(box,bg=CARD)
        head.pack(fill="x")
        label(head,"Art requests",size=13,bold=True).pack(side="left")
        button(head,"Street lamps preview",self.street_lamps).pack(side="right")
        label(box,"Requests for new art appear here. Claim one to work on it, or pass it on with a note.",
              color=MUTED,wraplength=720,justify="left").pack(fill="x",pady=(4,8))
        rows = art_request.list_requests(limit=12)
        if not rows:
            label(box,"No open art requests.",color=MUTED).pack(fill="x")
            return
        for row in rows:
            line = tk.Frame(box,bg=ACTIVE,padx=8,pady=6)
            line.pack(fill="x",pady=(0,4))
            label(line,f"{plain_id(row['kind'])}  ·  {REQUEST_WORDS.get(row['status'], plain_id(row['status']))}",color=INK,bold=True).pack(side="left")
            label(line,row["title"],size=11).pack(side="left",padx=10)
            if row.get("claimed_by"):
                label(line,row["claimed_by"],color=MUTED).pack(side="left")
            rid = row["request_id"]
            button(line,"Close",lambda i=rid:self._close_art_request(i)).pack(side="right")
            button(line,"Pass on",lambda i=rid:self._handoff_art_request(i)).pack(side="right",padx=4)
            button(line,"Claim",lambda i=rid:self._claim_art_request(i)).pack(side="right",padx=4)
            if row.get("resume"):
                label(box,"Next: "+row["resume"].replace("_"," "),color=MUTED,wraplength=720,justify="left").pack(fill="x")
            if row.get("handoff_note"):
                label(box,row["handoff_note"],color=MUTED,wraplength=720,justify="left").pack(fill="x")

    def _claim_art_request(self, request_id):
        from rust_engine_mcp import art_request
        try:
            art_request.claim(request_id, "studio")
        except (OSError, ValueError, FileNotFoundError) as exc:
            messagebox.showerror("Art request", str(exc), parent=self)
        self.library()

    def _handoff_art_request(self, request_id):
        from rust_engine_mcp import art_request
        note = simpledialog.askstring("Pass on", "What should the next person pick up?", parent=self)
        if not note:
            return
        resume = simpledialog.askstring("Pass on", "Where to start (optional).", parent=self) or ""
        try:
            art_request.handoff(request_id, note=note, claimed_by="studio", resume=resume)
        except (OSError, ValueError, FileNotFoundError) as exc:
            messagebox.showerror("Art request", str(exc), parent=self)
        self.library()

    def _close_art_request(self, request_id):
        from rust_engine_mcp import art_request
        try:
            art_request.set_status(request_id, "closed")
        except (OSError, ValueError, FileNotFoundError) as exc:
            messagebox.showerror("Art request", str(exc), parent=self)
        self.library()

    def equipment_kits(self):
        from .kit_workspace import open_kits
        open_kits(self)

    def materials(self, pid=None):
        from .material_workspace import open_materials
        open_materials(self, pid)

    def vehicles(self, family=None):
        from .vehicle_editor import open_vehicles
        open_vehicles(self, family)

    def commit_page(self, study):
        """One undo step on the building draft for a change made from another Studio page."""
        if self.kind != "Building":
            self.select("Building", PLAN)
        self.plan.picked = None
        if not self.commit(study):
            # The calling page stays in front, so say it where it cannot be missed.
            messagebox.showinfo("Plan not changed", self.status.get(), parent=self)
            return False
        return True

    def street_lamps(self):
        from PIL import ImageTk
        from rust_engine_mcp.street_lamp_preview import STATE_WORDS, STATES, TIER_WORDS, TIERS, preview_image
        self.show_section("Street lamps")
        label(self.page,"Street lamps",size=20,bold=True).pack(fill="x")
        label(self.page,"See the lamps as the game draws them: lit at night, dark when flooded, gaps where posts are damaged, washed away, fallen or removed, and burnt out after a repair.",
              color=MUTED,wraplength=760,justify="left").pack(fill="x",pady=(4,10))
        controls = tk.Frame(self.page,bg=BG)
        controls.pack(fill="x")
        self.lamp_tier = getattr(self,"lamp_tier", tk.StringVar(self,"paved"))
        self.lamp_state = getattr(self,"lamp_state", tk.StringVar(self,"intact_night"))
        self.lamp_punched = getattr(self,"lamp_punched", ())
        def chooser(var, keys, words):
            box = ttk.Combobox(controls,state="readonly",values=[words[k] for k in keys],width=16)
            box.set(words.get(var.get(), var.get()))
            box.bind("<<ComboboxSelected>>", lambda _e: (var.set(keys[box.current()]), self.street_lamps()))
            return box
        tier = chooser(self.lamp_tier, TIERS, TIER_WORDS)
        state = chooser(self.lamp_state, STATES, STATE_WORDS)
        tier.pack(side="left")
        state.pack(side="left",padx=8)
        button(controls,"Refresh preview",self.street_lamps,primary=True).pack(side="left")
        brushes = tk.Frame(self.page,bg=BG)
        brushes.pack(fill="x",pady=(8,0))
        button(brushes,"Knock down one lamp",lambda:self._lamp_preview_punch(1)).pack(side="left")
        button(brushes,"Put the lamps back",self._lamp_preview_restore).pack(side="left",padx=6)
        button(brushes,"Remove all lamps",lambda:self.lamp_state.set("stripped") or self.street_lamps()).pack(side="left")
        image = preview_image(self.lamp_tier.get(), self.lamp_state.get(), punched=tuple(self.lamp_punched))
        photo = ImageTk.PhotoImage(image, master=self)
        canvas = tk.Label(self.page, image=photo, bg=BG)
        canvas.image = photo
        canvas.pack(pady=12)
        label(self.page,"These buttons change this preview only. In the game, pick a road and use its card to remove, restore or restyle the lamps, set night hours or relight them.",
              color=MUTED,wraplength=760,justify="left").pack(fill="x")
        from .lamp_panel import attach
        attach(self)

    def _lamp_preview_punch(self, index):
        punched = set(getattr(self,"lamp_punched", ()))
        punched.add(index)
        self.lamp_punched = tuple(sorted(punched))
        self.street_lamps()

    def _lamp_preview_restore(self):
        self.lamp_punched = ()
        if getattr(self,"lamp_state", None) is not None and self.lamp_state.get() == "stripped":
            self.lamp_state.set("intact_night")
        self.street_lamps()

    def show_root(self):
        projects_root().mkdir(parents=True,exist_ok=True)
        os.startfile(projects_root())

    def toolboxes(self):
        self.show_section("Toolboxes")
        label(self.page,"Production toolboxes",size=20,bold=True).pack(fill="x")
        label(self.page,"These editors use catalog assets, saved assemblies and bake jobs. Your Create draft stays open.",
              color=MUTED).pack(fill="x",pady=(4,14))
        area = ScrollableFrame(self.page)
        area.pack(fill="both",expand=True)
        area._canvas.configure(bg=BG)
        for i,(name,help_text,tools) in enumerate(GROUPS):
            area.interior.columnconfigure(i%3,weight=1,uniform="tool")
            box = tk.Frame(area.interior,bg=CARD,padx=12,pady=10)
            box.grid(row=i//3,column=i%3,padx=4,pady=4,sticky="nesw")
            label(box,name,size=13,bold=True).pack(fill="x")
            label(box,help_text,wraplength=245,justify="left",color=MUTED).pack(fill="x",pady=6)
            for title in tools:
                button(box,title,lambda t=title:self.open_production_tool(t),
                       selected=True,anchor="w").pack(fill="x",pady=2)

    def ask_name(self,kind,copy=False):
        return simpledialog.askstring("Save copy" if copy else "New "+kind.lower(),
            f"Name your {kind.lower()}\nSaved in Library / {kind}",parent=self,
            initialvalue=self.names.get(kind,kind)+" copy" if copy else "")

    def save_kind(self,kind,copy=False,name=None):
        path = self.paths.get(kind)
        if path is None or copy:
            name = name or self.ask_name(kind,copy)
            if not name or not name.strip():
                return False
        try:
            if path is None or copy:
                draft = self.drafts[kind]
                # CAT-5: a copy records its lineage through CAT-4's Study.fork helper.
                if copy and path is not None:
                    draft = draft.fork(from_id=project_design_id(path))
                path = new_project(kind,name,draft)
                self.paths[kind],self.names[kind] = path,name.strip()
                self.exports.pop(kind,None)
            else:
                save_project(path,kind,self.names[kind],self.drafts[kind])
            if kind=="Building":
                design_choices.write_record(path,self.generated)
        except (ValueError,OSError) as exc:
            messagebox.showerror("Could not save design",str(exc),parent=self)
            return False
        self.saved[kind] = self.drafts[kind]
        self.search_box.changed()
        self.update_title()
        self.status.set(f"Saved in Library / {kind} / {self.names[kind]}")
        return True

    def save_draft(self,copy=False):
        if self.flush() and self.save_kind(self.kind,copy):
            if self.section=="Library":
                self.library()
            return True
        return False

    def confirm_replace(self,kind):
        if self.saved[kind]==self.drafts[kind]:
            return True
        name = self.names.get(kind,kind)
        choice = messagebox.askyesnocancel("Unsaved design",f"Save changes to {name}?",parent=self)
        return choice is False or (choice is True and self.save_kind(kind))

    def can_close(self):
        if self.busy:
            messagebox.showinfo("Export in progress","Wait for the package to finish writing.",parent=self)
            return False
        self.flush()
        from . import kit_workspace, lamp_panel, material_workspace, vehicle_editor
        return (all(self.confirm_replace(kind) for kind in FLOW) and kit_workspace.confirm_leave(self)
                and material_workspace.confirm_leave(self) and vehicle_editor.confirm_leave(self)
                and lamp_panel.confirm_leave(self))

    def activate(self,kind,study,path,name):
        if kind==self.kind:
            remember_place(self)
        self.drafts[kind] = self.saved[kind] = study
        self.names[kind],self.paths[kind] = name,path
        self.history[kind].clear()
        self.future[kind].clear()
        if kind=="Building":
            self.generated,self.accepted = design_choices.read_record(path),[]
        self.pins.pop(kind,None)
        self.exports.pop(kind,None)
        packages = path.parent/"exports"
        if packages.is_dir():
            latest = max(packages.glob("*/recipe.json"),key=lambda p:p.stat().st_mtime_ns,default=None)
            if latest:
                try:
                    previous,_ = read_project(latest)
                    size = json.loads(latest.read_text(encoding="utf-8"))["size"]
                    self.exports[kind] = latest.parent,previous,size
                except (KeyError,TypeError,ValueError,OSError):
                    pass
        self.select(kind)
        self.editor()
        return_to_place(self)

    def new_design(self,kind):
        name = self.ask_name(kind)
        if not name or not name.strip() or not self.confirm_replace(kind):
            return
        try:
            path = new_project(kind,name,self.defaults[kind])
            self.activate(kind,self.defaults[kind],path,name.strip())
            starter = self.start_from.get()
            if kind=="Building" and starter in HOME_STARTERS:
                # A separate step on the new design, so Undo returns to the open plan.
                self.commit(home_starter(starter,self.defaults[kind]),True,new_design=True)
                self.start_from.set(OPEN_PLAN)
                self.status.set(f"Started from {starter} · Undo returns to the open plan")
        except (OSError,ValueError) as exc:
            messagebox.showerror("Could not create design",str(exc),parent=self)

    def load_path(self,path,name=None):
        try:
            study,kind = read_project(path)
            if name is not None and self.paths.get(kind)==path:
                if kind==self.kind:
                    remember_place(self)
                self.select(kind)
                self.editor()
                return_to_place(self)
                return
            if not self.confirm_replace(kind):
                return
            if name is None:
                name = self.ask_name(kind)
                if not name or not name.strip():
                    return
                source,path = path,new_project(kind,name,study)
                design_choices.write_record(path,design_choices.read_record(source))
            self.activate(kind,study,path,name)
        except (KeyError,TypeError,ValueError,OSError) as exc:
            messagebox.showerror("Could not open design",str(exc),parent=self)

    def build_game_step(self):
        """Role & Game Link destination. Pass B2 owns the workspace in role_workspace.py;
        until it exists the existing role panel stands in as the placeholder frame."""
        try:
            from .role_workspace import build_role_workspace
        except ImportError:
            return self.build_role_panel()
        # Keep the draft visible beside a spacious, independently scrolling review.
        self.role_workspace = ScrollableFrame(self.stage_area)
        self.role_workspace._canvas.configure(bg=CARD)
        host = tk.Frame(self.role_workspace.interior, bg=CARD, padx=16, pady=12)
        host.pack(fill="both", expand=True)
        result = build_role_workspace(self, host)
        self.layout_preview()
        return result

    def build_role_panel(self):
        """Compare before applying. The candidate never enters the automatic field flush."""
        from rust_engine_mcp.study_role import role_review, with_role

        current = self.draft.catalog_id
        self.note(f"Linked · {current or 'Unlinked art draft'}\nPreview a role below. Applying it preserves the plan.")
        ids = list(catalog_rows())
        if current and current not in ids:
            ids.insert(0, current)
        choices = ["", *ids]
        self.role_picker = ttk.Combobox(self.host, state="readonly", values=["Unlinked art draft", *role_names(ids)])
        self.role_picker.pack(fill="x", pady=4)
        self.role_picker.current(choices.index(current))
        bind_aps_tooltip(self.role_picker, "studio_game_building")

        def apply():
            try:
                candidate = with_role(self.draft, choices[self.role_picker.current()])
            except ValueError as exc:
                self.status.set(str(exc))
                return
            self.commit(candidate, rebuild=True)
            self.status.set("Role updated. Save to keep the link or Undo to restore the previous role.")

        self.role_apply = self.action("Apply role", apply)
        self.role_feedback = self.note("")
        self.action("Revise plan", lambda: self.select("Building", PLAN))
        self.action("Save current draft as variant", lambda: self.save_draft(copy=True))
        details = tk.Frame(self.host, bg=CARD)
        details.pack(fill="x")

        def show_bay(bay):
            self.select("Building", PLAN)
            self.plan.cursor = bay
            self.plan.describe()
            self.plan.focus_set()

        def preview(event=None):
            for child in details.winfo_children():
                child.destroy()
            role = choices[self.role_picker.current()]
            self.role_apply.configure(text="Apply role" if role else "Remove link",
                                      state="disabled" if role == current else "normal")
            try:
                result = role_review(self.draft, role)
            except (OSError, ValueError, KeyError) as exc:
                self.role_feedback.configure(text=f"Cannot review this role. {exc}")
                self.role_apply.configure(state="disabled")
                return
            kit = result["recipe"]
            requirements = ("Missing · " + ", ".join(kit["missing"]) if kit["missing"] else
                            "All required units present" if kit["recipe"] else "No equipment recipe specified")
            self.role_feedback.configure(text=result["link"]["detail"] + "\n" + requirements)

            def section(title, text):
                label(details, title, bold=True).pack(fill="x", pady=(8, 2))
                body = label(details, text, wraplength=250, justify="left", color=MUTED)
                body.pack(fill="x")
                return body

            for bay, reason in result["issues"]:
                button(details, f"Bay {bay} · {reason}", lambda b=bay: show_bay(b),
                       wraplength=225, anchor="w").pack(fill="x", pady=2)
            w, d = result["envelope"]
            section("From Plan", f"Lot {self.draft.width*4} × {self.draft.depth*4} m · {w} × {d} tiles\n"
                    f"{result['occupied_tiles']} tiles contain structure\n"
                    f"{result['built_m2']} m² built · {result['floor_m2']} m² floor area\n"
                    f"{result['open_m2']} m² open · {result['yard_m2']} m² yard finish\n"
                    f"Highest roof · {result['max_height_m']} m")
            access = result["access"]
            section("Access", f"{access['count']} entrances · {len(access.get('street', []))} street facing"
                    if access["available"] else "Door span data unavailable")
            ports = ", ".join(f"{n} {kind}" for kind, n in sorted(result["ports"].items()))
            section("Process equipment", "Required units present · " + (", ".join(kit["present"]) or "none") +
                    "\nOptional · " + (", ".join(kit["optional"]) or "none") +
                    "\nKit ports · " + (ports or "none"))
            section("Process and use tags", result["process"])
            self.power_label = section("Base catalogue power", result["power"])
            bind_aps_tooltip(self.power_label, "studio_game_power")

        self.role_picker.bind("<<ComboboxSelected>>", preview)
        preview()

    def game_buildings(self, select=None):
        """Game buildings page: list, explain, edit and add the game's catalog rows."""
        self.show_section("Game buildings")
        theme = dict(label=label, button=button, BG=BG, CARD=CARD, ACTIVE=ACTIVE, INK=INK, MUTED=MUTED,
                     ACCENT=ACCENT, WARN=WARN)
        self.game_page = GameBuildingsPage(self, theme, select)

    def link_design(self, row):
        """Point the open building design at a game building (the design changes, never the catalog)."""
        if self.drafts["Building"].catalog_id == row:
            return
        before = self.drafts["Building"]
        from rust_engine_mcp.study_role import with_role
        try:
            linked = with_role(before, row)
        except ValueError as exc:
            self.status.set(str(exc))
            return
        self.history["Building"] = (self.history["Building"] + [before])[-80:]
        self.future["Building"].clear()
        self.drafts["Building"] = linked
        self.update_title()
        self.status.set(f"The open design now links to {row}. Save the design to keep the link.")
        self.game_buildings(row)

    def import_game_building(self, row=None):
        """Start an editable design from a game catalog row and open it on the Plan page."""
        if row is None:
            index = self.game_choice.current()
            row = self.game_rows[index] if index >= 0 else None
        if row is None or not self.confirm_replace("Building"):
            return
        try:
            name, study, notes = catalog_building(row)
            path = new_project("Building", name, study)
        except (OSError,ValueError) as exc:
            messagebox.showerror("Could not import building",str(exc),parent=self)
            return
        self.activate("Building", study, path, name)
        self.status.set(" ".join([f"Started {name} with the selected role.", *notes]))

    def open_recipe(self):
        path = filedialog.askopenfilename(parent=self,filetypes=[("Draft or exported recipe","*.json")])
        if path:
            self.load_path(Path(path))


    def accept_landing(self, result):
        """Return from a Tools destination (studio_landing.LandingResult).

        An apply-to-a-copy result (``changes`` list) becomes a NEW draft: the open draft and its project
        file stay untouched, the switch is one history entry, and the change list is kept on
        ``landing_copy``. Anything else (reference, Cancel, Back) restores the draft and reports in the
        status line.
        """
        text = result.describe()
        value = result.value if isinstance(result.value, dict) else {}
        if result.action == "apply" and value.get("material_ref"):
            material = value["material_ref"]
            try:
                self.commit(replace(self.draft, surface=replace(self.draft.surface, material=material)), True)
                self.status.set(f"The finish is now {study_equipment.finish_label(material)}. Undo restores the old one.")
            except ValueError as exc:
                self.status.set(str(exc))
            return None
        if result.action != "apply" or "changes" not in value:
            self.status.set(text)
            return None
        kind = self.kind
        source = self.draft
        copy = value.get("study") if isinstance(value.get("study"), type(source)) else replace(source)
        name = (str(self.names.get(kind) or kind) + " · copy")[:80]
        create = getattr(self, "new_project_fn", None) or new_project
        try:
            path = create(kind, name, copy)
        except (OSError, ValueError) as exc:
            self.status.set(f"Could not create the copy. {exc}")
            return None
        self.history[kind] = (self.history[kind] + [source])[-80:]
        self.future[kind].clear()
        self.drafts[kind] = self.saved[kind] = copy
        self.names[kind], self.paths[kind] = name, path
        self.landing_copy = dict(value, source=source, path=path)
        self.update_title()
        self.rebuild()
        self.status.set(f"New draft '{name}' · " + text)
        return path
