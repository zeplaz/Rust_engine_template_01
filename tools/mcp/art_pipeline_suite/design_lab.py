"""Artist-facing workspace. Each asset keeps an independent, undoable draft."""
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, replace
import json
import os
from pathlib import Path
import tkinter as tk
from tkinter import filedialog, messagebox, simpledialog, ttk

from PIL import Image, ImageTk
from rust_engine_mcp.design_study import (
    BODIES, FACADES, SHAPES, SKIES, Study, Surface, building_image, read_project,
    plan_image, repo_root, stage, vehicle_image,
)
from rust_engine_mcp.surface_rules import PALETTES, generate_maps, relight
from rust_engine_mcp.studio_projects import list_projects, new_project, projects_root, save_project
from .scrollable import ScrollableFrame
from .shape_library import list_shapes, open_shape_editor
from .plan_canvas import PlanCanvas, ZONE as ZONE_COLOURS
from .study_damage import STAGES, damage_note
from rust_engine_mcp.study_plan import (paint_bay, inactive_edits, entrance_review, power_review,
                                        power_note, catalog_rows, catalog_building, catalog_choices)
from rust_engine_mcp.study_geometry import DOOR_STYLES
from rust_engine_mcp.design_study import ZONES, POWER

CHANNELS = ("Lit", "Albedo", "Normal", "Height", "Depth", "Bump", "Roughness", "Metallic", "AO", "ORM")
SURFACES = {
    "Kiln brick": (4, 8, 7, 50), "Limestone": (3, 5, 5, 50),
    "Cast concrete": (2, 2, 2, 0), "Oak boards": (2, 10, 3, 35),
    "Painted steel": (3, 3, 3, 0), "Bare alloy": (4, 2, 4, 0),
}
FLOW = {
    "Building": ("Plan", "Materials", "Lighting", "Review & export"),
    "Texture": ("Materials", "Check maps", "Review & export"),
    "Vehicle": ("Body", "Materials", "Lighting", "Review & export"),
}
TOOLS = {
    "Browse building kits": ("buildings", 0), "Edit an assembly": ("buildings", 3),
    "Edit variants": ("buildings", 4), "Pack a building atlas": ("buildings", 5),
    "Browse material profiles": ("buildings", 1), "Edit effects": ("buildings", 2),
    "Edit parameter frames": ("buildings", 6), "Edit massing": ("buildings", 7),
    "Build landscapes": ("landscape", 0), "Browse vehicle families": ("vehicles", 0),
    "Inspect vehicle sheets": ("vehicles",1), "Landscape rules": ("landscape",1),
    "Landscape states": ("landscape",2), "Pack landscape atlas": ("landscape",3),
    "Review jobs & handoffs": ("buildings", 8),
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
    "Plan": ("Browse building kits","Edit an assembly","Edit massing"),
    "Materials": ("Browse material profiles","Edit effects"),
    "Check maps": ("Browse material profiles",),
    "Body": ("Browse vehicle families","Inspect vehicle sheets"),
    "Lighting": ("Edit variants",),
    "Review & export": ("Review jobs & handoffs",),
}
PLAN = "Plan"
# Brushes above the plan, grouped by what they change. Use tags carry their plan colour.
BRUSH_ROWS = (
    (("Shape",("Height",)),("Openings",("Door","Lamp")),
     ("Equipment",("Smokestack","Vent","Tank","Transformer","AC"))),
    (("Use tags",ZONES),("",("Clear",))),
)
PLAN_SECTIONS = ("Shape","Entrance & façade","Equipment & tags","Game checks")
INK, MUTED, BG, CARD, ACTIVE, ACCENT = ("#edf3fc","#aab9cc","#111722","#1c2635","#263c50","#70e0c3")


def label(parent, text, *, size=10, color=INK, bold=False, **kwargs):
    return tk.Label(parent, text=text, fg=color, bg=parent.cget("bg"), anchor="w",
                    font=("Segoe UI",size,"bold" if bold else "normal"), **kwargs)


def button(parent, title, action, *, primary=False, selected=False, padx=10, pady=6, **kw):
    return tk.Button(parent, text=title, command=action, relief="flat", bd=0,
                     bg=ACCENT if primary else ACTIVE if selected else CARD,
                     fg=BG if primary else ACCENT if selected else INK,
                     activebackground="#93efda" if primary else "#32485f",
                     activeforeground=BG if primary else INK, disabledforeground="#69798b",
                     cursor="hand2", highlightthickness=1, highlightcolor=ACCENT,
                     highlightbackground=parent.cget("bg"), padx=padx, pady=pady,
                     font=("Segoe UI",10,"bold" if primary or selected else "normal"), **kw)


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
        self.open_sections = {"Shape","Entrance & façade","Game checks"}
        self.drafts = {"Building": Study(shape="Open U", sky="Dusk", width=9),
                       "Texture": Study(), "Vehicle": Study(surface=Surface(
                           material="Painted steel", columns=3, rows=3, stagger=0, joint=3))}
        self.history = {key: [] for key in FLOW}
        self.future = {key: [] for key in FLOW}
        self.pins = {}
        self.exports = {}
        self.busy = False
        self.vars = {}
        self.status = tk.StringVar(self)
        self.trace = tk.StringVar(self)
        self.compare = tk.BooleanVar(self)
        self.brush = tk.StringVar(self, "Height")
        # Preview only: never stored in the design.
        self.damage = tk.StringVar(self, "Intact")
        self.channel = tk.StringVar(self, "Lit")
        self.repeat = tk.StringVar(self, "1 × 1")
        self.size = tk.StringVar(self, "512")
        self.valid = True
        self.defaults = self.drafts.copy()
        self.saved = self.drafts.copy()
        self.paths = {}
        self.names = {}
        self.section = ""
        self.title_var = tk.StringVar(self)
        header = tk.Frame(self, bg=BG, padx=16, pady=10)
        header.pack(fill="x")
        label(header, "Artist Studio", size=15, bold=True).pack(side="left", padx=(0,22))
        self.navigation = {}
        for title, fn in (("Library",self.library),("Create",self.editor),("Toolboxes",self.toolboxes)):
            item = button(header,title,fn)
            item.pack(side="left",padx=2)
            self.navigation[title] = item
        self.file_actions = tk.Frame(header,bg=BG)
        button(self.file_actions,"Save design",self.save_draft,primary=True).pack(side="right",padx=3)
        button(self.file_actions,"Save copy",lambda:self.save_draft(copy=True)).pack(side="right",padx=3)
        label(self.file_actions,"",textvariable=self.title_var,color=MUTED).pack(side="right",padx=12)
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
        rail = tk.Frame(self.workspace, bg=BG, padx=10, pady=14)
        rail.pack(side="left", fill="y")
        self.asset_title = label(rail, "BUILDING", color=MUTED, size=9, bold=True)
        self.asset_title.pack(fill="x", padx=9, pady=(4,12))
        self.steps = tk.Frame(rail, bg=BG)
        self.steps.pack(fill="x")
        self.context = tk.Frame(rail,bg=BG)
        self.context.pack(fill="x",pady=18)
        self.right = tk.Frame(self.workspace, bg=CARD, padx=12, pady=12)
        self.right.pack(side="right", fill="y")
        self.heading = label(self.right, "", size=15, bold=True)
        self.heading.pack(fill="x", pady=(0,10))
        self.scroll = ScrollableFrame(self.right)
        self.scroll.pack(fill="both", expand=True)
        self.scroll._canvas.configure(width=276, height=260, bg=CARD)
        self.panel = tk.Frame(self.scroll.interior, bg=CARD)
        self.panel.pack(fill="both", expand=True)
        preview = tk.Frame(self.workspace, bg=BG, padx=10, pady=10)
        preview.pack(fill="both", expand=True)
        bar = tk.Frame(preview, bg=BG)
        bar.pack(fill="x", pady=(0,8))
        self.undo = button(bar, "Undo", lambda: self.travel(False))
        self.redo = button(bar, "Redo", lambda: self.travel(True))
        self.undo.pack(side="left")
        self.redo.pack(side="left", padx=3)
        self.render = button(bar, "Blender preview", self.open_blender)
        self.render.pack(side="right")
        self.plan_only = False
        self.zoom_plan = button(bar,"Expand plan",self.expand_plan)
        self.brush_bar = tk.Frame(preview,bg=BG)
        self.palette_buttons = {}
        self.stage_area = tk.Frame(preview,bg=BG)
        self.stage_area.pack(fill="both",expand=True)
        self.stage_area.bind("<Configure>",self.layout_preview)
        self.plan = PlanCanvas(self.stage_area,self.paint)
        self.canvas = tk.Canvas(self.stage_area, bg="#202c3c", highlightthickness=0, width=240, height=240)
        self.canvas.bind("<Configure>", self.draw)
        bar = tk.Frame(preview, bg=BG)
        bar.pack(fill="x", pady=(8,0))
        self.pin_button = button(bar, "Pin version", self.pin_current)
        self.pin_button.pack(side="left")
        self.compare_button = button(bar, "Compare", self.toggle_compare)
        self.compare_button.pack(side="left", padx=4)
        self.revert = button(bar, "Restore pin", self.restore_pin)
        self.revert.pack(side="left")
        label(preview, "", textvariable=self.trace, color=MUTED, wraplength=460, justify="left").pack(fill="x", pady=(6,0))
        for key in ("<Control-z>", "<Control-y>", "<Control-s>", "<Control-o>"):
            parent.bind(key, self.shortcut, add="+")
        self.thumbnails = {}
        self.select("Building")

    def shortcut(self, event):
        if self.winfo_ismapped() and self.section=="Create":
            {"z": lambda: self.travel(False), "y": lambda: self.travel(True),
             "s": self.save_draft, "o": self.open_recipe}[event.keysym.lower()]()
            return "break"

    def _destroyed(self, event):
        if event.widget is self:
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
        if self.timer:
            self.after_cancel(self.timer)
            self.timer = None
            self.flush()
        self.kind = kind
        self.step = step or FLOW[kind][0]
        self.plan_only = False
        self.valid = True
        self.compare.set(False)
        self.status.set("")
        self.rebuild()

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
        if is_open:
            self.host.pack(fill="x", padx=(6,0))
        return self.host

    def toggle_section(self, title):
        if self.flush():
            self.open_sections ^= {title}
            self.rebuild()

    def build_brush_bar(self):
        for child in self.brush_bar.winfo_children():
            child.destroy()
        self.palette_buttons = {}
        for groups in BRUSH_ROWS:
            row = tk.Frame(self.brush_bar, bg=BG)
            row.pack(fill="x", pady=1)
            for title, kinds in groups:
                if title:
                    label(row, title.upper(), size=9, bold=True, color=MUTED).pack(side="left", padx=(10,4))
                for kind in kinds:
                    if kind in ZONE_COLOURS:
                        tk.Frame(row, bg=ZONE_COLOURS[kind], width=6, height=24).pack(side="left")
                    item = button(row, kind, lambda k=kind: self.set_brush(k),
                                  selected=self.brush.get()==kind, padx=7, pady=3)
                    item.pack(side="left", padx=(0,2))
                    self.palette_buttons[kind] = item

    def note(self, text):
        item = label(self.host, text, wraplength=250, justify="left", color=MUTED)
        item.pack(fill="x", pady=(4,12))
        return item

    def action(self, title, fn):
        item = button(self.host, title, fn, selected=True)
        item.pack(fill="x", pady=4)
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
        self.asset_title.configure(text=self.kind.upper())
        self.update_title()
        for child in self.context.winfo_children():
            child.destroy()
        label(self.context,"RELATED TOOLS",color=MUTED,size=9,bold=True).pack(fill="x",padx=8,pady=5)
        related = RELATED[self.step]
        if self.kind=="Vehicle" and self.step=="Lighting":
            related = ("Inspect vehicle sheets",)
        for title in related:
            button(self.context,title,lambda t=title:self.master.open_tools(*TOOLS[t]),anchor="w",
                   wraplength=132).pack(fill="x",pady=2)
        label(self.context,"Separate production files",size=9,color=MUTED,
              wraplength=144,justify="left").pack(fill="x",padx=6,pady=4)
        for host in (self.steps,self.panel):
            for child in host.winfo_children():
                child.destroy()
        self.vars = {}
        self.host = self.panel
        self.groups = {}
        self.scroll._canvas.yview_moveto(0)
        flow = FLOW[self.kind]
        for i, title in enumerate(flow,1):
            button(self.steps, f"{i:02}   {title}", lambda t=title: self.select(self.kind,t),
                   selected=title==self.step, anchor="w").pack(fill="x", pady=3)
        if self.kind=="Building":
            self.render.pack(side="right")
        else:
            self.render.pack_forget()
        if self.step==PLAN:
            self.zoom_plan.pack(side="left",padx=4)
            self.build_brush_bar()
            self.brush_bar.pack(fill="x", pady=(0,6), before=self.stage_area)
        else:
            self.zoom_plan.pack_forget()
            self.brush_bar.pack_forget()
        index = flow.index(self.step)
        self.heading.configure(text=self.step)
        self.back.configure(state="normal" if index else "disabled")
        final = index == len(flow)-1
        self.next.configure(text="Export package" if final else "Next   /   "+flow[index+1],
                            state="disabled" if final and self.busy else "normal")
        if self.step==PLAN:
            self.note("Pick a brush above the plan. Left click paints, right click removes. Each square is 4 × 4 m. Gold edges mark entrances.")
            self.panel_group("Shape")
            saved = list_shapes()
            chooser = ttk.Combobox(self.host,state="readonly",
                values=tuple(k for k in SHAPES if k!="Custom")+tuple(saved))
            chooser.set(self.draft.shape_name or self.draft.shape)
            chooser.pack(fill="x",pady=3)
            def pick_shape(event):
                name = chooser.get()
                if name in saved:
                    self.use_shape(name,*saved[name])
                else:
                    self.commit(replace(self.draft,shape=name,shape_name="",edits=()),True)
            chooser.bind("<<ComboboxSelected>>",pick_shape)
            self.action("Edit shape / save preset…",self.shape_editor)
            self.field("Width · bays","width",(2,24))
            self.field("Length · bays","depth",(2,24))
            if self.draft.shape!="Custom":
                self.field("Storeys","floors",(1,12))
                if self.draft.shape!="Block":
                    self.field("Wing · bays","wing",(1,5))
                self.field("Setback","setback",(0,3))
                self.action("Reset height edits",lambda:self.commit(replace(self.draft,edits=()),True))
            self.note("Height brush: left click adds a floor, right click removes one. Dashed lines mark 16 m. Selecting a preset replaces heights. Undo restores them.")
            self.host = self.panel
            self.panel_group("Entrance & façade")
            self.field("Façade","facade",FACADES)
            self.field("Entrance","door",DOOR_STYLES)
            self.note("Doors need a free edge. One street entrance is automatic.")
            self.host = self.panel
            self.panel_group("Equipment & tags")
            self.field("Density %","density",(0,100))
            self.field("Detail seed","detail_seed",(0,999999))
            self.action("Generate new details", self.generate_details)
            self.action("Reset features & tags",lambda:self.commit(replace(self.draft,features=(),zones=()),True))
            self.note("Generation keeps your painted cells. Clear blocks generated equipment. Tags describe future simulation uses.")
            self.host = self.panel
            self.panel_group("Game checks")
            self.field("Game row","catalog_id",("",)+catalog_rows())
            self.power_label = self.note(power_note(power_review(self.draft)))
            self.field("Damage preview","damage",STAGES,self.damage).bind(
                "<<ComboboxSelected>>", self.refresh)
            self.damage_label = self.note(damage_note(self.draft.heights(),self.damage.get()))
            self.host = self.panel
        elif self.step=="Body":
            self.note("Choose a body and wheel layout. The preview is a side elevation.")
            self.field("Body","body",BODIES)
            self.field("Body bays","bays",(3,9))
            self.field("Axles","axles",(2,3))
            self.field("Stripe","stripe",("Amber","Ivory","Coral","None"))
        elif self.step=="Materials":
            self.note("Pick a finish and tune the repeating pattern. Each tile covers 2 × 2 metres.")
            self.field("Finish","material",tuple(PALETTES)).bind("<<ComboboxSelected>>", self.preset)
            for title,key,limits in (("Units across","columns",(1,16)),("Courses","rows",(1,24)),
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
                self.field("Grid supply","power",POWER)
                self.field("Lit rooms %","occupancy",(0,100))
                self.note("Sky is for preview. The game moves the sun. Window and lamp masks export for full power, brownout (35%) and off. Red outage indicators belong to the game.")
            else:
                self.note("Inspect the sky and passenger windows at different times of day.")
        elif self.step=="Check maps":
            self.note("Inspect the relief under angled light. Repeat the tile to check seams.")
            self.field("Map","channel",CHANNELS,self.channel).bind("<<ComboboxSelected>>", self.refresh)
            self.field("Repeat","repeat",("1 × 1","2 × 2","3 × 3"),self.repeat).bind("<<ComboboxSelected>>", self.refresh)
            self.field("Sun angle °","azimuth",(0,360))
        if not final and self.step not in (PLAN,"Lighting"):
            tk.Frame(self.panel, height=1, bg=ACTIVE).pack(fill="x", pady=12)
            self.field("Seed","seed",(0,999999))
            self.action("Try another seed", self.next_seed)
        if final:
            self.review()
        self.refresh()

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
            self.note(f"{s.width*4} × {s.depth*4} m grid · {len(cells)} occupied bays · {s.door} entry. Includes three emission masks and a bay layout. No live damage or power binding.")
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
        if self.kind in self.exports:
            folder, saved, size = self.exports[self.kind]
            self.note(f"Last export · {size} px\n{folder.name}" +
                      ("\nDraft changed since export" if s!=saved else ""))
            self.action("Open export folder", lambda: os.startfile(folder))
            self.action("Copy recipe path", lambda: self.copy_path(folder))

    def preset(self,event):
        for key,value in zip(("columns","rows","joint","stagger"),SURFACES[event.widget.get()]):
            self.vars[key].set(value)

    def changed(self,*_):
        if self.timer:
            self.after_cancel(self.timer)
        self.timer = self.after(110, self.flush)

    def flush(self):
        if self.timer:
            self.after_cancel(self.timer)
            self.timer = None
        surface, other = {}, {}
        try:
            for key, var in self.vars.items():
                is_surface = hasattr(self.draft.surface,key)
                old = getattr(self.draft.surface if is_surface else self.draft,key)
                (surface if is_surface else other)[key] = type(old)(var.get())
            study = replace(self.draft,surface=replace(self.draft.surface,**surface),**other)
            study.heights()
        except ValueError as exc:
            self.valid = False
            self.status.set(f"Check your input · {exc}")
            return False
        if not self.valid:
            self.status.set("")
        self.valid = True
        if study != self.draft:
            self.commit(study)
        return True

    def commit(self, study, rebuild=False):
        if self.timer:
            self.after_cancel(self.timer)
            self.timer = None
        if study != self.draft:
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

    def travel(self, redo):
        self.flush()
        source, dest = (self.future,self.history) if redo else (self.history,self.future)
        if source[self.kind]:
            dest[self.kind].append(self.draft)
            self.drafts[self.kind] = source[self.kind].pop()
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

    def set_brush(self,kind):
        self.brush.set(kind)
        for key,item in self.palette_buttons.items():
            item.configure(bg=ACTIVE if key==kind else CARD,fg=ACCENT if key==kind else INK,
                           font=("Segoe UI",10,"bold" if key==kind else "normal"))
        self.plan.update_plan(self.draft,kind,self.damage.get())
        self.status.set(f"{kind} brush   /   Left click to paint   ·   Right click to remove")

    def generate_details(self):
        if self.flush():
            self.vars["detail_seed"].set((self.draft.detail_seed+1)%1000000)
            self.flush()

    def use_shape(self,name,width,depth,edits):
        self.commit(replace(self.draft,shape="Custom",shape_name=name,width=width,depth=depth,edits=edits),True)

    def shape_editor(self):
        if self.flush():
            open_shape_editor(self,self.draft,self.use_shape)

    def paint(self,x,y,remove=False):
        if not self.flush():
            return
        try:
            self.commit(paint_bay(self.draft,x,y,self.brush.get(),remove))
        except ValueError as exc:
            self.status.set(str(exc))

    def expand_plan(self):
        self.compare.set(False)
        self.plan_only = not self.plan_only
        self.layout_preview()
        self.refresh()

    def layout_preview(self,event=None):
        split = self.kind=="Building" and self.step==PLAN and not self.compare.get()
        self.zoom_plan.configure(text="Split view" if self.plan_only else "Expand plan")
        if not split:
            self.plan.place_forget()
            self.canvas.place(relx=0,rely=0,x=0,y=0,relwidth=1,relheight=1,width=0,height=0)
        elif self.plan_only:
            self.canvas.place_forget()
            self.plan.place(x=0,y=0,relwidth=1,relheight=1,width=0,height=0)
        elif self.stage_area.winfo_width()>=620:
            self.plan.place(x=0,y=0,relwidth=.52,relheight=1,width=-3,height=0)
            self.canvas.place(relx=.52,x=3,y=0,rely=0,relwidth=.48,relheight=1,width=-3,height=0)
        else:
            self.plan.place(x=0,y=0,relwidth=1,relheight=.58,height=-3,width=0)
            self.canvas.place(relx=0,x=0,y=3,rely=.58,relwidth=1,relheight=.42,width=0,height=-3)

    def preview_key(self):
        view = self.kind
        if self.kind=="Texture":
            return (self.draft,view,self.channel.get() if self.step=="Check maps" else "Lit",
                    int(self.repeat.get()[0]) if self.step=="Check maps" else 1)
        return (self.draft,view,"",1)

    def refresh(self,*_):
        self.update_title()
        self.layout_preview()
        if self.step==PLAN:
            self.plan.update_plan(self.draft,self.brush.get(),self.damage.get())
        notes = getattr(self,"damage_label",None)
        if notes is not None and notes.winfo_exists():
            notes.configure(text=damage_note(self.draft.heights(),self.damage.get()))
        power = getattr(self,"power_label",None)
        if power is not None and power.winfo_exists():
            power.configure(text=power_note(power_review(self.draft)))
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
        self.pin_button.configure(state="disabled")
        self.trace.set("Updating preview…")
        if not self.running:
            self.start_preview()

    def start_preview(self):
        request = self.requested
        self.running = True
        job = self.preview_pool.submit(self.make_preview,request[0])

        def finish():
            if not job.done():
                self.after(20,finish)
                return
            self.running = False
            if request != self.requested:
                self.start_preview()
                return
            try:
                self.current, detail = job.result()
                self.visible_key = request[0]
                self.display_pin = request[1]
                self.pin_button.configure(state="normal")
                self.trace.set(f"{self.draft.surface.material}    /    {detail}    /    Seed {self.draft.surface.seed}")
                self.draw()
            except Exception as exc:
                self.trace.set(f"Preview failed · {exc}")
        finish()

    def make_preview(self,key):
        s,view,channel,count = key
        if s.surface != self.last_surface:
            self.maps = generate_maps(s.surface,512)
            self.last_surface = s.surface
        if view=="Building":
            heights = s.heights()
            return building_image(s,self.maps), f"{s.shape}   /   {sum(heights.values())*16} m² floors   /   {max(heights.values())*3} m   /   {s.sky}"
        if view=="Vehicle":
            return vehicle_image(s,self.maps), f"{s.body}   /   {s.axles} axles   /   {s.sky}"
        img = relight(self.maps,s.azimuth,s.surface.relief_mm) if channel=="Lit" else self.maps[channel.lower()].convert("RGB")
        if count>1:
            tile = img.resize((512//count,)*2, Image.Resampling.LANCZOS)
            img = Image.new("RGB",(tile.width*count,)*2)
            for x in range(count):
                for y in range(count):
                    img.paste(tile,(x*tile.width,y*tile.height))
        return img,f"{channel}   /   2 m tile   /   512 px preview"

    def pin_current(self):
        if self.flush() and self.current and self.visible_key == self.preview_key():
            self.pins[self.kind] = (self.current,self.draft)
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
        images = [self.current]
        if self.display_pin:
            images.insert(0,self.display_pin[0])
        self.canvas.delete("all")
        self.photos = []
        w,h = self.canvas.winfo_width()//len(images), self.canvas.winfo_height()
        if min(w,h)<60:
            return
        for i,img in enumerate(images):
            scale = min((w-20)/img.width,(h-52)/img.height)
            photo = ImageTk.PhotoImage(img.resize((max(1,int(img.width*scale)),max(1,int(img.height*scale))),
                                                  Image.Resampling.BILINEAR), master=self)
            self.photos.append(photo)
            left,top=w*i+(w-photo.width())//2,(h-photo.height())//2+10
            self.canvas.create_image(left,top,image=photo,anchor="nw")
            self.transform = (left,top,scale)
            self.canvas.create_text(w*i+14,18,anchor="w",fill=ACCENT,font=("Segoe UI",9,"bold"),
                                    text="DRAFT" if i==len(images)-1 else "PINNED")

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

    def show_section(self,section):
        if self.timer:
            self.flush()
        self.section = section
        for title,item in self.navigation.items():
            item.configure(bg=ACTIVE if title==section else CARD, fg=ACCENT if title==section else INK)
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

    def editor(self):
        self.show_section("Create")
        self.update_title()

    def thumbnail(self,box,kind):
        from PIL import ImageOps
        thumb = tk.Canvas(box,bg=ACTIVE,height=112,width=100,highlightthickness=0)
        thumb.pack(fill="x",pady=(0,8))
        if kind not in self.thumbnails:
            self.thumbnails[kind] = self.preview_pool.submit(
                self.make_preview,(self.defaults[kind],kind,"Lit",1))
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
                ("Texture","Create a seamless surface, inspect its maps and export a PBR set."),
                ("Vehicle","Design a side view with a body style, wheels and finish."))):
            tiles.columnconfigure(i,weight=1,uniform="tile")
            box = tk.Frame(tiles,bg=CARD,padx=16,pady=12)
            box.grid(row=0,column=i,sticky="nsew",padx=(0,8))
            self.thumbnail(box,kind)
            label(box,kind,size=16,bold=True).pack(fill="x")
            hint = label(box,desc,color=MUTED,wraplength=245,justify="left")
            hint.pack(fill="x",pady=(6,12))
            button(box,"+  New "+kind.lower(),lambda k=kind:self.new_design(k),primary=True).pack(side="bottom",fill="x")
        game = tk.Frame(self.page,bg=CARD,padx=16,pady=10)
        game.pack(fill="x",pady=(14,0))
        label(game,"From the game",size=13,bold=True).pack(side="left",padx=(0,14))
        choices = catalog_choices()
        self.game_choice = ttk.Combobox(game,state="readonly",width=58,values=[t for _,t in choices])
        if choices:
            self.game_choice.current(0)
        self.game_choice.pack(side="left")
        self.game_rows = [r for r,_ in choices]
        button(game,"Import to library",self.import_game_building,primary=True).pack(side="left",padx=10)
        label(game,"Copies the game footprint and storeys into a new design linked to its row.",
              color=MUTED,wraplength=300,justify="left").pack(side="left")
        row = tk.Frame(self.page,bg=BG)
        row.pack(fill="x",pady=(20,4))
        label(row,"Your designs",size=16,bold=True).pack(side="left")
        button(row,"Open library folder",self.show_root).pack(side="right")
        label(self.page,"Saved in assets / staging / artist_studio    ·    Each design keeps its own exports folder.",
              color=MUTED).pack(fill="x",pady=(0,8))
        area = ScrollableFrame(self.page)
        area.pack(fill="both",expand=True)
        area._canvas.configure(bg=BG,height=160)
        projects = list_projects()
        for _,path,kind,name in projects:
            row = tk.Frame(area.interior,bg=CARD,padx=12,pady=6)
            row.pack(fill="x",pady=(0,2))
            label(row,kind,width=11,color=ACCENT,bold=True).pack(side="left")
            button(row,"Edit",lambda p=path,n=name:self.load_path(p,n)).pack(side="right")
            button(row,"Folder",lambda p=path:os.startfile(p.parent)).pack(side="right")
            if (path.parent/"exports").is_dir():
                button(row,"Exports",lambda p=path:os.startfile(p.parent/"exports")).pack(side="right")
            dirty = path==self.paths.get(kind) and self.drafts[kind]!=self.saved[kind]
            active = path==self.paths.get(kind)
            label(row,name+("   •   Open" if active else "")+("   •   Unsaved" if dirty else ""),size=11).pack(side="left")
            try:
                linked = read_project(path)[0].catalog_id
            except (OSError,ValueError,KeyError,TypeError):
                linked = ""
            if linked:
                label(row,"game row · "+linked,color=MUTED).pack(side="left",padx=12)
        if not projects:
            label(self.page,"No saved designs yet. Choose New building, New texture or New vehicle above.",
                  color=MUTED).pack(before=area,fill="x",pady=10)
        if self.paths or self.draft != self.saved[self.kind]:
            button(header,"Resume "+self.names.get(self.kind,self.kind)[:25],self.editor,selected=True).pack(side="right",padx=8)

    def show_root(self):
        projects_root().mkdir(parents=True,exist_ok=True)
        os.startfile(projects_root())

    def toolboxes(self):
        self.show_section("Toolboxes")
        label(self.page,"Production toolboxes",size=20,bold=True).pack(fill="x")
        label(self.page,"These editors use catalog assets, assembly snapshots and bake jobs. Your Create draft stays open.",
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
                button(box,title,lambda t=title:self.master.open_tools(*TOOLS[t]),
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
                path = new_project(kind,name,self.drafts[kind])
                self.paths[kind],self.names[kind] = path,name.strip()
                self.exports.pop(kind,None)
            else:
                save_project(path,kind,self.names[kind],self.drafts[kind])
        except (ValueError,OSError) as exc:
            messagebox.showerror("Could not save design",str(exc),parent=self)
            return False
        self.saved[kind] = self.drafts[kind]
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
        return all(self.confirm_replace(kind) for kind in FLOW)

    def activate(self,kind,study,path,name):
        self.drafts[kind] = self.saved[kind] = study
        self.names[kind],self.paths[kind] = name,path
        self.history[kind].clear()
        self.future[kind].clear()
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

    def new_design(self,kind):
        name = self.ask_name(kind)
        if not name or not name.strip() or not self.confirm_replace(kind):
            return
        try:
            path = new_project(kind,name,self.defaults[kind])
            self.activate(kind,self.defaults[kind],path,name.strip())
        except (OSError,ValueError) as exc:
            messagebox.showerror("Could not create design",str(exc),parent=self)

    def load_path(self,path,name=None):
        try:
            study,kind = read_project(path)
            if name is not None and self.paths.get(kind)==path:
                self.select(kind)
                self.editor()
                return
            if not self.confirm_replace(kind):
                return
            if name is None:
                name = self.ask_name(kind)
                if not name or not name.strip():
                    return
                path = new_project(kind,name,study)
            self.activate(kind,study,path,name)
        except (KeyError,TypeError,ValueError,OSError) as exc:
            messagebox.showerror("Could not open design",str(exc),parent=self)

    def import_game_building(self):
        """Library: start an editable design from a game catalog row and open it on the Plan page."""
        index = self.game_choice.current()
        if index < 0 or not self.confirm_replace("Building"):
            return
        try:
            name, study, notes = catalog_building(self.game_rows[index])
            path = new_project("Building", name, study)
        except (OSError,ValueError) as exc:
            messagebox.showerror("Could not import building",str(exc),parent=self)
            return
        self.activate("Building", study, path, name)
        self.status.set(" ".join([f"Imported {name} from the game catalog.", *notes]))

    def open_recipe(self):
        path = filedialog.askopenfilename(parent=self,filetypes=[("Draft or exported recipe","*.json")])
        if path:
            self.load_path(Path(path))


