"""Studio page for the material library: edit, draw, reuse and apply finishes.

View layer over ``material_library.MaterialLibrary``. The library lives on the lab, so unsaved settings
and undo survive a visit to another page. Drawing and file work run on the lab's preview worker.
"""
from __future__ import annotations

import tkinter as tk
from dataclasses import replace
from pathlib import Path
from tkinter import colorchooser, filedialog, messagebox, simpledialog, ttk

from PIL import Image, ImageTk

from rust_engine_mcp import dcc_bridge
from rust_engine_mcp import material_library as ml
from rust_engine_mcp import material_view as mv
from rust_engine_mcp import material_profiles as mp
from rust_engine_mcp import material_textures as mt
from rust_engine_mcp import study_equipment as se
from rust_engine_mcp import texture_scan as ts
from rust_engine_mcp.material_thumb_cache import get_cached_thumb

from .scan_dialog import ScanDialog
from .scrollable import ScrollableFrame
from .studio_fields import FieldPage

SECTION = "Materials"
PATTERNS = {"weave": "Woven fabric", "ripples": "Water ripples", "brick": "Brick", "concrete": "Concrete", "wood": "Wood planks", "steel": "Steel panel",
            "cladding": "Ribbed cladding", "paint": "Painted metal", "weathered": "Weathered metal",
            "grating": "Grating", "formwork": "Formwork concrete"}
GAME_PX = 128  # equipment_kits.rs and studio_package.rs resize every albedo to this.
THUMB = 32
WATCH_MS = 1500  # How often the pictures on disk are checked for edits made in GIMP or Blender.


def confirm_leave(lab) -> bool:
    """Offer to save edited materials. True when it is safe to close."""
    page, library = getattr(lab, "material_page", None), getattr(lab, "material_library", None)
    shown = page is not None and page.winfo_exists()
    if shown and page.busy:
        messagebox.showinfo("Material is being written", "Wait for it to finish.", parent=lab)
        return False
    if shown and not page.flush():
        return messagebox.askyesno("Unfinished value", "A field holds a value that cannot be used. Leave without it?",
                                   parent=lab)
    if library is None or not library.dirty():
        return True
    names = ", ".join(library.fields(pid)["label"] for pid in library.work)
    choice = messagebox.askyesnocancel("Unsaved materials", f"Save changes to {names}?", parent=lab)
    if not choice:
        return choice is False
    try:
        for pid in list(library.work):
            library.save(pid)
    except (OSError, ValueError) as err:
        messagebox.showerror("Material not saved", str(err), parent=lab)
        return False
    return True


def open_materials(lab, pid=None):
    if getattr(lab, "material_library", None) is None:
        lab.material_library = ml.MaterialLibrary()
    lab.show_section(SECTION)
    lab.material_page = MaterialPage(lab.page, lab, pid)
    lab.material_page.pack(fill="both", expand=True)
    return lab.material_page


class MaterialPage(FieldPage):
    """Materials on the left, the tile and its in-game size in the center, settings on the right."""

    def __init__(self, parent, lab, pid=None):
        from . import design_lab as ui

        super().__init__(parent, bg=ui.BG)
        self.lab, self.ui, self.library = lab, ui, lab.material_library
        self.pid = pid or getattr(lab, "material_picked", None)
        self.pending, self.thumbs, self.photos = {}, {}, []
        self.busy, self.request = False, 0
        self.section, self.selected = "Surface", None
        self.view = tk.StringVar(self, "Lit sphere")
        self.light = tk.StringVar(self, "Daylight")
        self.repeat = tk.StringVar(self, "2 × 2")
        self.study = None
        self._build()
        self.populate()
        self.disk_times, self.read_times = {}, None
        self.after(WATCH_MS, self.watch)

    def _build(self):
        ui = self.ui
        head = tk.Frame(self, bg=ui.BG)
        head.pack(fill="x", pady=(0, 6))
        ui.label(head, "Materials", size=20, bold=True).pack(side="left")
        self.new_button = ui.button(head, "New material", self.new)
        self.new_button.pack(side="right")
        self.scan_button = ui.button(head, "Import scan…", self.scan)
        self.scan_button.pack(side="right", padx=(0, 4))
        self.redo_button = ui.button(head, "Redo", lambda: self.travel(True))
        self.redo_button.pack(side="right", padx=(2, 12))
        self.undo_button = ui.button(head, "Undo", lambda: self.travel(False))
        self.undo_button.pack(side="right")

        left = tk.Frame(self, bg=ui.BG)
        left.pack(side="left", fill="y")
        self.query = tk.StringVar(self)
        row = tk.Frame(left, bg=ui.BG)
        row.pack(fill="x", pady=(0, 6))
        ui.label(row, "Search").pack(side="left")
        self.search = ttk.Entry(row, textvariable=self.query)
        self.search.pack(side="left", fill="x", expand=True, padx=(8, 0))
        self.group_filter = ttk.Combobox(left, state="readonly", width=25)
        self.group_filter.set("All groups")
        self.group_filter.pack(fill="x", pady=(0, 6))
        self.group_filter.bind("<<ComboboxSelected>>", lambda _e: self.populate())
        style = ttk.Style(self)
        style.configure("Material.Treeview", background=ui.CARD, fieldbackground=ui.CARD, foreground=ui.INK,
                        rowheight=THUMB + 6, borderwidth=0, font=("Segoe UI", 10))
        style.map("Material.Treeview", background=[("selected", ui.INK)], foreground=[("selected", ui.BG)])
        body = tk.Frame(left, bg=ui.BG)
        body.pack(fill="both", expand=True)
        self.listing = ttk.Treeview(body, show="tree", style="Material.Treeview", selectmode="browse")
        self.listing.column("#0", width=290)
        scroll = ttk.Scrollbar(body, command=self.listing.yview)
        self.listing.configure(yscrollcommand=scroll.set)
        self.listing.pack(side="left", fill="both", expand=True)
        scroll.pack(side="left", fill="y")

        panel = tk.Frame(self, bg=ui.CARD)
        panel.pack(side="right", fill="y", padx=(8, 0))
        bar = tk.Frame(panel, bg=ui.CARD)
        bar.pack(fill="x", padx=6, pady=5)
        self.tabs = {}
        for tab in ("Surface", "Shading", "Water"):
            btn = ui.button(bar, tab, lambda t=tab: self.open_section(t), pady=4)
            btn.pack(side="left", fill="x", expand=True, padx=2)
            self.tabs[tab] = btn
        right = self.inspector = ScrollableFrame(panel)
        right.pack(fill="both", expand=True)
        right._canvas.configure(width=342, bg=ui.CARD)
        self.fields = tk.Frame(right.interior, bg=ui.CARD, padx=10, pady=8)
        self.fields.pack(fill="both", expand=True)

        center = tk.Frame(self, bg=ui.BG)
        center.pack(side="left", fill="both", expand=True, padx=(10, 0))
        self.title = ui.label(center, "", size=14, bold=True)
        self.title.pack(fill="x")
        self.source = ui.label(center, "", color=ui.MUTED, size=9, justify="left", wraplength=640)
        self.source.pack(fill="x", pady=(2, 6))
        self.message = ui.label(center, "", color=ui.WARN, justify="left", wraplength=640)
        self.message.pack(side="bottom", fill="x", pady=(6, 0))
        self.buttons = {}
        for actions in ((("Save", self.save), ("Use picture…", self.picture), ("Open folder", self.folder)),
                        (("Edit in GIMP", self.gimp), ("Open in Blender", self.blender)),
                        (("Duplicate…", self.duplicate), ("Change ID…", self.rename), ("Delete…", self.delete),
                         ("Find uses", self.find_uses))):
            row = tk.Frame(center, bg=ui.BG)
            row.pack(side="bottom", fill="x", pady=(4, 0))
            for name, action in actions:
                self.buttons[name] = ui.button(row, name, action, primary=name == "Save", pady=4)
                self.buttons[name].pack(side="left", padx=(0, 4))
            if "Save" in dict(actions):
                use = tk.Menubutton(row, text="Use on building  ▾", bg=ui.CARD, fg=ui.INK, takefocus=1, padx=10,
                                    pady=5, activebackground=ui.ACTIVE, activeforeground=ui.INK,
                                    disabledforeground=ui.DISABLED_INK)
                self.use_menu = tk.Menu(use, tearoff=False, postcommand=self.fill_use_menu)
                use.configure(menu=self.use_menu)
                use.pack(side="left", padx=(0, 4))
                self.buttons["Use"] = use
        controls = tk.Frame(center, bg=ui.BG)
        controls.pack(fill="x", pady=(0, 5))
        for variable, choices, width in ((self.repeat, ("1 × 1", "2 × 2", "4 × 4"), 7),
                                         (self.view, mv.VIEWS, 18), (self.light, mv.LIGHTS, 12)):
            box = ttk.Combobox(controls, state="readonly", values=choices, textvariable=variable, width=width)
            box.pack(side="left", padx=(0, 5))
            box.bind("<<ComboboxSelected>>", lambda _e: self.render())
        views = tk.Frame(center, bg=ui.BG)
        views.pack(fill="both", expand=True)
        views.columnconfigure((0, 1), weight=1, uniform="view")
        views.rowconfigure(1, weight=1)
        self.views = []
        for column, text in enumerate(("Source tile", "Lighting study  ·  approximate")):
            caption = ui.label(views, text, color=ui.MUTED, size=9)
            caption.grid(row=0, column=column, sticky="w")
            if column:
                self.caption = caption
            view = tk.Canvas(views, bg=ui.CARD, width=260, height=260, highlightthickness=0)
            view.grid(row=1, column=column, sticky="nsew", padx=(0, 5))
            view.bind("<Configure>", lambda _e: self.draw())
            self.views.append(view)
        self.image = None

        self.query.trace_add("write", lambda *_: self.populate())
        self.listing.bind("<<TreeviewSelect>>", self.pick)
        self.listing.bind("<Control-z>", lambda _e: self.travel(False))
        self.listing.bind("<Control-y>", lambda _e: self.travel(True))
        self.listing.bind("<Delete>", lambda _e: self.delete())

    # ---- list ----------------------------------------------------------------------------

    def populate(self):
        groups = ["All groups", *self.library.choices("category")]
        self.group_filter.configure(values=groups)
        if self.group_filter.get() not in groups:
            self.group_filter.current(0)
        words = self.query.get().casefold().split()
        rows, pack_of = [], {pid: pack for pack, pids in self.library.packs().items() for pid in pids}
        for pid in self.library.ids():
            f = self.library.fields(pid)
            if self.group_filter.current() > 0 and self.group_filter.get() != f["category"]:
                continue
            if all(w in f"{f['surface_type']} {pid} {f['label']} {f['category']} {pack_of.get(pid, '')}".casefold() for w in words):
                rows.append((f["category"], f["label"], pid))
        self.listing.delete(*self.listing.get_children())
        for _category, name, pid in sorted(rows):
            path = mt.texture_dir(pid) / "albedo.png"
            entry = mp.MaterialProfileEntry(pid, name, "", "", path, None, None, 0, 0)
            self.thumbs[pid] = ImageTk.PhotoImage(get_cached_thumb(entry, size=THUMB), master=self)
            self.listing.insert("", "end", iid=pid, image=self.thumbs[pid],
                                text=f"  {name}{' *' if self.library.dirty(pid) else ''}")
        shown = [pid for *_, pid in sorted(rows)]
        if self.pid not in shown:
            self.pid = shown[0] if shown else None
        if self.pid:
            self.listing.selection_set(self.pid)
            self.listing.see(self.pid)
        self.show()

    def pick(self, _event=None):
        picked = self.listing.selection()
        if not picked or picked[0] == self.pid:
            return
        if not self.flush():
            self.listing.selection_set(self.pid)
            return
        self.pid = picked[0]
        self.message.configure(text="")
        self.show()

    def show(self):
        """Fields, notes, buttons and preview for the picked material."""
        self.lab.material_picked = self.pid
        self.roles = self.library.water_roles()
        if self.pid != self.selected:
            self.selected = self.pid
            self.view.set("Water strokes" if self.pid == self.roles.get("strokes") else
                          "Breaking foam" if self.pid == self.roles.get("foam") else "Lit sphere")
        self.build_fields()
        self.gate()
        self.render()

    def gate(self):
        pid, idle = self.pid, not self.busy
        dirty = bool(pid) and self.library.dirty(pid)
        on = lambda ok: "normal" if ok and idle else "disabled"
        for name, item in self.buttons.items():
            item.configure(state=on(pid and (dirty if name == "Save" else
                                             not dirty or name in ("Find uses", "Use"))))
        self.buttons["Use"].configure(text=("Save and use" if dirty else "Use") + " on building  ▾")
        self.new_button.configure(state=on(True))
        self.scan_button.configure(state=on(True))
        self.undo_button.configure(state=on(self.library.can_undo))
        self.redo_button.configure(state=on(self.library.can_redo))
        if not pid:
            self.title.configure(text="No material matches this search.")
            self.source.configure(text="")
            return
        self.title.configure(text=self.library.fields(pid)["label"] + (" *" if dirty else ""))
        own = mt.hand_made_maps(pid)
        f = self.library.fields(pid)
        mode = "Picture" if "albedo" in own else PATTERNS.get(f["generator"], f["generator"])
        roles = [f"Water {name}" for name, used in self.roles.items() if used == pid]
        text = "   ·   ".join([pid, mode, f["surface_type"], *roles])
        if dirty:
            text += "\nUnsaved changes. Save to update the game files and external editors."
        self.source.configure(text=text)

    # ---- fields --------------------------------------------------------------------------

    def build_fields(self):
        for child in self.fields.winfo_children():
            child.destroy()
        self.pending.clear()
        if not self.pid:
            return
        pid, f = self.pid, self.library.fields(self.pid)
        edit = lambda key: lambda value: self.library.set_field(pid, key, value)
        for tab, button in self.tabs.items():
            on = tab == self.section
            button.configure(bg=self.ui.ACTIVE if on else self.ui.BG, fg=self.ui.INK,
                             font=("Segoe UI", 10, "bold underline" if on else "normal"))
        if self.section == "Water":
            self._heading("From this texture", "Separate the dark marks and bright crests into curves or layers.")
            self._action(self.fields, "Wave finder & layer motion…", self.waves)
            self._heading("World water", "These slots affect every river, lake and sea on the next game start. "
                          "The material type alone does not assign a slot.")
            for role, label in (("strokes", "Water strokes"), ("foam", "Foam mask")):
                current = self.roles.get(role)
                self._heading(label, current or "Missing or invalid water configuration")
                if current and current != pid:
                    self._action(self.fields, "Assign " + label.lower() + "…",
                                 lambda r=role, old=current: self.assign_water(r, old))
                elif current:
                    self._note(self.fields, "Assigned to this material", color=self.ui.INK)
            self._heading("Strokes  /  3D water", "The strokes slot also reads roughness, metal and specular "
                          "from Surface and Shading. Depth supplies the water colour.")
            for key, title in (("stroke_strength", "Stroke contrast"), ("ripple_strength", "Ripple strength"),
                               ("foam_strength", "Foam mask gain")):
                if key == "foam_strength":
                    self._heading("Foam  /  3D water", "Uses the foam slot only. The simulation determines where water breaks.")
                self.amount(title, key, f)
            return
        if self.section == "Shading":
            self._heading("Specular highlights", "Reflection strength and colour on non-metals. "
                          "Metals reflect their base colour.")
            self.amount("Specular", "specular", f)
            tint = "#%02x%02x%02x" % tuple(round(c**(1/2.2)*255) for c in f["specular_tint"])
            self._action(self.fields, "Highlight tint  " + tint, lambda: self.highlight(tint))
            self._heading("Clearcoat", "A second glossy layer for lacquer or varnish.")
            self.amount("Coat strength", "clearcoat", f)
            self.amount("Coat roughness", "coat_roughness", f)
            self._heading("Directional highlights", "Stretch reflections along brushed metal or woven fibres.")
            self.amount("Anisotropy", "anisotropy", f)
            self.amount("Direction (°)", "grain_angle", f, 360)
            self._heading("Surface detail", "Relief uses the normal map. Occlusion darkens ambient light.")
            self.amount("Normal strength", "normal_strength", f)
            self.amount("Occlusion", "occlusion", f)
            self._heading("3D walls and equipment", "Coat, direction and detail apply to solid finishes. "
                          "Use Water for moving surfaces.")
            return
        self._heading("Material library", "Type describes the surface. Group organises the library.")
        self._entry(self.fields, "Name", f["label"], edit("label"), kind=str).configure(width=21)
        for key, title in (("surface_type", "Material type"), ("category", "Group")):
            values = self.library.choices(key)
            def change(value, k=key, caption=title):
                if value is None:
                    value = simpledialog.askstring("Add " + caption.lower(), "New " + caption.lower(), parent=self)
                if value:
                    self.library.set_field(pid, k, value)
            self._choice(self.fields, title, f[key], [(c, c) for c in values] + [("+ Add " + title.lower() + "…", None)], change)
        self._heading("Image source")
        if "albedo" in mt.hand_made_maps(pid):
            row = self.library._rows().get(pid, {})
            self._note(self.fields, "Picture  ·  " + (row.get("source") or "albedo.png"),
                       wraplength=305, justify="left")
            self._note(self.fields, "Your artwork supplies the pattern. Use picture to replace it, or duplicate to make a variation.",
                       wraplength=305, color=self.ui.MUTED, size=9, justify="left")
        else:
            self.generator_fields(f, edit)
        self._heading("3D surface", "Roughness spreads highlights. Metallic changes what colour they reflect.")
        kind = f["surface_type"]
        if kind in ml.PRESETS:
            self._action(self.fields, "Use " + kind.lower() + " starting values", lambda: self.apply(
                lambda: self.library.preset(pid, kind)))
        self.amount("Roughness (0 to 1)", "roughness_base", f)
        self.amount("Metallic (0 to 1)", "metallic", f)
        self._heading("Game use", "Apply to a building and export, or assign a slot under Water. "
                      "Save and restart the game to reload finishes.")
        self._action(self.fields, "Make a pattern copy…", self.duplicate)

    def generator_fields(self, f, edit):
        self._choice(self.fields, "Generate pattern", f["generator"], [(PATTERNS.get(g, g), g) for g in mt.GENERATOR_NAMES],
                     edit("generator"))
        if ml.takes_tint(f["generator"]):
            row = tk.Frame(self.fields, bg=self.ui.CARD)
            row.pack(fill="x", pady=2)
            self.ui.label(row, "Colour", size=9, width=19).pack(side="left")
            colour = "#%02x%02x%02x" % tuple(round(255 * c) for c in f["tint"]) if f["tint"] else ""
            self.colour_button = self.ui.button(row, "" if colour else "Pattern's own", self.colour, pady=2)
            if colour:
                self.colour_button.configure(bg=colour, activebackground=colour, width=8)
            self.colour_button.pack(side="right")
            if colour:
                self.ui.button(row, "Reset", lambda: self.apply(lambda: edit("tint")(None)), pady=2).pack(
                    side="right", padx=4)
        self._entry(self.fields, "Seed", f["seed"], edit("seed"), kind=int)
        self.ui.button(self.fields, "Try another seed",
                       lambda: self.apply(lambda: edit("seed")((f["seed"] + 1) % 1_000_000)), pady=2).pack(
            anchor="e", pady=2)

    def amount(self, title, key, fields, maximum=1):
        pid = self.pid
        entry = self._entry(self.fields, title, fields[key], lambda v: self.library.set_field(pid, key, v))
        slider = ttk.Scale(self.fields, from_=0, to=maximum, value=fields[key])
        slider.pack(fill="x", pady=(0, 3))
        def slide(value):
            entry.delete(0, "end")
            entry.insert(0, f"{float(value):.2f}")
        slider.configure(command=slide)
        slider.bind("<ButtonRelease-1>", lambda _e: self.flush())
        slider.bind("<KeyRelease>", lambda _e: self.flush())

    def highlight(self, colour):
        rgb, _ = colorchooser.askcolor(colour, title="Specular tint", parent=self)
        if rgb:
            self.apply(lambda: self.library.set_field(self.pid, "specular_tint", tuple((c / 255)**2.2 for c in rgb)))

    def open_section(self, section):
        if not self.flush():
            return
        self.section = section
        self.inspector._canvas.yview_moveto(0)
        self.view.set(("Breaking foam" if self.roles.get("foam") == self.pid else "Water strokes")
                      if section == "Water" else "Lit sphere")
        self.show()

    def waves(self):
        from .wave_dialog import WaveDialog

        if self.busy or not self.flush() or not self.pid:
            return
        pid = self.pid
        def open_dialog(source, error):
            if error:
                self.message.configure(text=str(error))
            elif pid == self.pid:
                self.wave_dialog = WaveDialog(self, pid, source)

        self._background(lambda: self.library.albedo(pid), open_dialog)

    def assign_water(self, role, old):
        pid = self.pid
        if self.busy or not self.flush():
            return
        if self.library.dirty(pid):
            self.message.configure(text="Save the material before assigning it to water.")
            return
        if messagebox.askyesno("Change world water?", f"Replace {old} with {pid} for {role} on all water? "
                               "This takes effect on the next game start.", parent=self, default="no"):
            self.view.set("Water strokes" if role == "strokes" else "Breaking foam")
            self.apply(lambda: self.library.assign_water(pid, role, old))

    def apply(self, action):
        try:
            action()
        except (OSError, ValueError) as err:
            self.message.configure(text=str(err))
            return
        self.message.configure(text="")
        # A field that is losing focus must finish its event before the panel is rebuilt.
        self.after_idle(self.refresh)

    def refresh(self):
        if self.winfo_exists():
            self.populate()

    def colour(self):
        tint = self.library.fields(self.pid)["tint"] or (.6, .6, .6)
        picked, _name = colorchooser.askcolor("#%02x%02x%02x" % tuple(round(255 * c) for c in tint),
                                              title="Base colour", parent=self)
        if picked and self.flush():
            self.apply(lambda: self.library.set_field(self.pid, "tint", tuple(c / 255 for c in picked)))

    def travel(self, redo):
        if not self.busy:
            self.pending.clear()
            self.apply(lambda: self.library.travel(redo))
            self.touched()

    # ---- preview -------------------------------------------------------------------------

    def _background(self, work, done):
        """Run ``work`` on the preview worker, then ``done(result, error)`` here."""
        job = self.lab.preview_pool.submit(work)

        def poll():
            if not self.winfo_exists():
                return
            if not job.done():
                self.after(30, poll)
                return
            done(None if job.exception() else job.result(), job.exception())

        self.after(10, poll)

    def render(self):
        self.request += 1
        request, pid = self.request, self.pid
        if not pid:
            self.image = None
            self.draw()
            return

        view, light = self.view.get(), self.light.get()
        detail = "128 px • game colour" if view == "Wall / 128 px" else (
            "Approximate lighting" if view in ("Lit sphere", "Water strokes", "Breaking foam") else "Map")
        self.caption.configure(text=f"{view}  ·  {detail}")

        def study():
            if request != self.request:
                return None
            maps = self.library.preview_maps(pid)
            return maps["albedo"], mv.preview(maps, self.library.fields(pid), view, light)

        def done(result, error):
            if request == self.request:
                self.image, self.study = result or (None, None)
                if error:
                    self.message.configure(text=f"No preview: {error}")
                self.draw()

        self._background(study, done)

    def draw(self):
        self.photos = []
        for view, game in zip(self.views, (False, True)):
            view.delete("all")
            if self.image is None:
                continue
            side = max(32, min(view.winfo_width(), view.winfo_height()))
            if game:
                resample = Image.Resampling.NEAREST if self.study.width == GAME_PX else Image.Resampling.BILINEAR
                picture = self.study.resize((side, side), resample)
            else:
                count = int(self.repeat.get()[0])
                unit = side // count
                tile = self.image.resize((unit, unit), Image.Resampling.LANCZOS)
                picture = Image.new("RGB", (unit * count, unit * count))
                for x in range(count):
                    for y in range(count):
                        picture.paste(tile, (x * unit, y * unit))
            self.photos.append(ImageTk.PhotoImage(picture, master=self))
            view.create_image(view.winfo_width() // 2, view.winfo_height() // 2, image=self.photos[-1])

    # ---- files ---------------------------------------------------------------------------

    def touched(self):
        """Finishes changed on disk: draw the open design again with the new pixels."""
        self.lab.visible_key = None
        self.lab.refresh()

    def write(self, work, pid=None, text="", then=None):
        """File work off the UI thread, then show ``pid``."""
        if self.busy or not self.flush():
            return
        self.busy = True
        self.message.configure(text="Working…")
        self.gate()

        def done(_result, error):
            self.busy = False
            if not error:
                self.pid = pid or self.pid
                self.group_filter.current(0)
                self.query.set("") if self.query.get() else self.populate()
                self.touched()
            else:
                self.gate()
            self.message.configure(text=str(error) if error else text)
            if then and not error:
                then()

        self._background(work, done)

    def save(self, then=None):
        if self.busy or not self.pid or not self.flush() or not self.library.dirty(self.pid):
            return
        pid, swap = self.pid, False
        own = mt.hand_made_maps(pid)
        changed_pattern = any(self.library.fields(pid)[k] != self.library.saved(pid)[k] for k in ml.PATTERN)
        if own and changed_pattern and self.library.redraws(pid):
            swap = messagebox.askyesnocancel(
                "Replace pictures?", f"{pid} has pictures these settings did not draw: {', '.join(own)}.\n\nReplace them? "
                "Choose No to keep them and save the settings.", default="no", icon="warning", parent=self)
            if swap is None:
                return
        self.write(lambda: self.library.save(pid, replace_hand_made=swap), text=f"Saved {pid}.", then=then)

    def _ask_id(self, title, start):
        answer = simpledialog.askstring(title, "ID: lower-case letters, numbers and underscores", parent=self,
                                        initialvalue=start)
        return answer.strip() if answer else None

    def new(self):
        """Any saved material is a reusable pattern. A copy is independent of its source."""
        if self.busy or not self.flush():
            return
        dialog = tk.Toplevel(self)
        dialog.title("New material")
        dialog.transient(self.winfo_toplevel())
        dialog.configure(bg=self.ui.CARD, padx=18, pady=14)
        self.ui.label(dialog, "Material ID", bold=True).pack(anchor="w")
        name = ttk.Entry(dialog, width=42)
        name.pack(fill="x", pady=(2, 10))
        self.ui.label(dialog, "Start with a generated pattern or saved material", bold=True).pack(anchor="w")
        sources = {f"Generate   /   {label}": (gen, None) for gen, label in PATTERNS.items()}
        sources.update({f"Copy   /   {self.library.saved(pid)['label']}   ({pid})": (None, pid)
                        for pid in self.library.ids() if not self.library.dirty(pid)})
        choice = ttk.Combobox(dialog, values=list(sources), state="readonly", width=48)
        choice.current(0)
        choice.pack(fill="x", pady=6)
        note = self.ui.label(dialog, "Use lower-case letters, numbers and underscores.", color=self.ui.MUTED)
        note.pack(anchor="w", pady=4)

        def create(_event=None):
            new = name.get().strip()
            try:
                self.library._new_id(new)
            except ValueError as err:
                note.configure(text=str(err), color=self.ui.WARN)
                return
            generator, source = sources[choice.get()]
            dialog.destroy()
            self.section = "Surface"
            work = (lambda: self.library.duplicate(source, new)) if source else (
                lambda: self.library.create(new, generator))
            self.write(work, new, f"Created {new}.")

        self.ui.button(dialog, "Create material", create, primary=True).pack(side="right")
        self.ui.button(dialog, "Cancel", dialog.destroy).pack(side="right", padx=5)
        dialog.bind("<Escape>", lambda _e: dialog.destroy())
        name.bind("<Return>", create)
        name.focus_set()
        dialog.grab_set()

    def duplicate(self):
        pid = self.pid
        if self.library.dirty(pid):
            self.message.configure(text="Save before making a new pattern from this material.")
            return
        if pid and (new := self._ask_id("Duplicate material", f"{pid}_copy")):
            self.write(lambda: self.library.duplicate(pid, new), new, f"Created {new}.")

    def rename(self):
        pid = self.pid
        if pid and (new := self._ask_id("Change material ID", pid)) and new != pid:
            drafts = self.drafts()
            self.write(lambda: self.library.rename(pid, new, drafts), new, f"{pid} is now {new}.")

    def delete(self):
        pid = self.pid
        if pid and not self.library.dirty(pid) and messagebox.askyesno(
                "Delete material", f"Delete {pid} and its maps? You can undo this until the Studio closes.",
                default="no", parent=self):
            drafts = self.drafts()
            self.write(lambda: self.library.delete(pid, drafts), text=f"Deleted {pid}.")

    def picture(self):
        pid = self.pid
        path = filedialog.askopenfilename(parent=self, title="Square, repeating picture",
                                          filetypes=[("Pictures", ts.TYPES)])
        if pid and path:
            self.write(lambda: self.library.use_image(pid, Path(path)), text=f"{pid} now uses your picture.")

    def scan(self):
        path = filedialog.askopenfilename(parent=self, title="Scanned sheet of swatches",
                                          filetypes=[("Pictures", ts.TYPES)])
        if path:
            self.scan_dialog = ScanDialog(self, Path(path))

    def gimp(self):
        self.launch(lambda: dcc_bridge.open_in_gimp(self.pid),
                    "Opening in GIMP. Use File > Overwrite albedo.png there; the Studio picks it up by itself.")

    def blender(self):
        pids = next((own for own in self.library.packs().values() if self.pid in own), [self.pid])
        self.launch(lambda: dcc_bridge.open_in_blender(pids), f"Opening {len(pids)} in Blender. "
                    "Paint there and save the image; the Studio picks it up by itself.")

    def launch(self, start, text):
        try:
            start()
        except OSError as err:
            text = str(err)
        self.message.configure(text=text)

    def watch(self):
        """Take in pictures another program saved. A picture counts once its time holds for one round."""
        if not self.winfo_exists():
            return
        self.after(WATCH_MS, self.watch)
        root = mt.texture_dir("x").parent
        times = {p.parent.name: p.stat().st_mtime_ns for p in root.glob("*/albedo.png")}
        settled, self.disk_times = times == self.disk_times, times
        if self.busy or self.pending or not settled or times == self.read_times:
            return
        self.read_times = times
        if changed := self.library.outside_edits():
            self.write(lambda: self.library.follow_edits(changed), text=f"Read your changes to {', '.join(changed)}.")

    def folder(self):
        mp.open_profile_folder(self.pid)

    def drafts(self):
        """Open designs, and vehicles with changes that are not saved yet."""
        from .vehicle_editor import names

        docs = getattr(self.lab, "vehicle_docs", {})
        kit = getattr(self.lab, "kit_doc", None)
        kits = {f"kit {kit.name or kit.piece['piece_id']}": kit.piece} if kit is not None and kit.dirty else {}
        return {**self.lab.drafts, **kits, **{names(f): d.value for f, d in docs.items() if d.dirty}}

    def find_uses(self):
        pid, drafts = self.pid, self.drafts()
        self.message.configure(text="Searching…")

        def done(found, error):
            if pid == self.pid:
                self.message.configure(text=str(error) if error else "Not used anywhere." if not found else
                                       "Used by: " + ", ".join(found[:8]) + (f" and {len(found) - 8} more"
                                                                             if len(found) > 8 else ""))
                from .studio_shell import open_popup
                from .vehicle_editor import vehicle_link_rows

                if rows := vehicle_link_rows(self.lab, found or []):
                    open_popup(self.buttons["Find uses"], rows)

        self._background(lambda: self.library.users(pid, drafts), done)

    # ---- use -----------------------------------------------------------------------------

    def fill_use_menu(self):
        menu, study = self.use_menu, self.lab.drafts["Building"]
        menu.delete(0, "end")
        menu.add_command(label="All walls", command=self.use_on_walls)
        if study.equipment:
            menu.add_separator()
        for i, (x, y, pid, *_rest) in enumerate(study.equipment):
            menu.add_command(label=f"{se.piece_label(pid)} at bay {x + 1}, {y + 1}",
                             command=lambda i=i: self.use_on_piece(i))

    def _saved_first(self, use):
        """Use a finish only as saved: save unsaved settings, then run ``use``. Both can be undone."""
        if not self.flush():
            return
        if self.library.dirty(self.pid):
            self.save(then=lambda: use(saved=True))
        else:
            use(saved=False)

    def use_on_walls(self):
        self._saved_first(self._walls)

    def use_on_piece(self, index):
        self._saved_first(lambda saved: self._piece(index, saved))

    def _walls(self, saved):
        study = self.lab.drafts["Building"]
        self._use(replace(study, surface=replace(study.surface, material=self.pid)), "The building's walls", saved)

    def _piece(self, index, saved):
        study = self.lab.drafts["Building"]
        x, y, pid, turn, *_rest = study.equipment[index]
        self._use(se.revise(study, index, x, y, pid, turn, self.pid), se.piece_label(pid), saved)

    def _use(self, study, what, saved):
        name = self.library.fields(self.pid)["label"]
        if not self.lab.commit_page(study):
            self.message.configure(text=self.lab.status.get())
            return
        self.message.configure(text=f"{'Saved. ' if saved else ''}{what} now use{'' if what.endswith('walls') else 's'} "
                                    f"{name}. Undo on the Designs tab takes it off the building"
                                    + ("; Undo here takes back the save." if saved else "."))
