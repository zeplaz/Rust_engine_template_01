"""Studio page for the game's vehicles: shape, colours, attach points and sprite sheets.

View layer over ``vehicle_document.VehicleDocument``. Open documents live on the lab, so unsaved edits and
undo survive a visit to another page. Only ``publish`` writes the file the game loads.
"""
from __future__ import annotations

import math
import re
import tkinter as tk
from tkinter import colorchooser, messagebox, ttk

import numpy as np
from PIL import Image, ImageTk

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp.paths import repo_root

from .scrollable import ScrollableFrame
from .studio_fields import FieldPage

SECTION = "Vehicles"
STATES = {"Empty": "empty", "Loaded": "full", "Night": "night", "Night, loaded": "night_full",
          "Damaged": "damaged", "Burning": "burning", "Wreck": "wreck"}
SIZES = (("length_m", "Length (m)"), ("width_m", "Width (m)"), ("height_m", "Height (m)"))
AXES = ("Forward (m)", "Up (m)", "Right (m)")
BOX_SIZE = ("Length (m)", "Height (m)", "Width (m)")
PIVOTS = {"turret": "pivot_m", "barrel": "elevation_pivot_m"}
# Preview only: part, label, lowest and highest degrees.
POSES = (("turret", "Turret, + left (°)", -180, 180), ("barrel", "Gun raise (°)", -10, 45))
GEAR = {"wheels": (("count", "Wheels", int), ("diameter_m", "Diameter (m)", float),
                   ("axle_spacing_m", "Axle spacing (m)", float), ("track_width_m", "From middle (m)", float)),
        "tracks": (("run_length_m", "Length (m)", float), ("height_m", "Height (m)", float),
                   ("road_wheels", "Wheels per side", int), ("track_width_m", "From middle (m)", float))}
# vehicle_voxel_mesher.rs reads these always, and the lamp points a state lights. Fire and smoke wait for U-4.
LIVE_POINTS = {"cargo_bed", "wreck_pivot"}
FACINGS = ("Away", "Away, right", "Right", "Toward, right", "Toward", "Toward, left", "Left", "Away, left")


def names(family: str) -> str:
    return {"aa_01": "Anti-air", "bus_01": "Bus", "civ_truck_01": "Civilian truck", "ifv_01": "Infantry vehicle",
            "mbt_01": "Battle tank", "recon_01": "Recon car", "spg_01": "Self-propelled gun",
            "train_engine_01": "Train engine", "train_wagon_01": "Train wagon",
            "ural_01": "Ural truck"}.get(family, vd.label(family))


def sheets(family: str) -> list[dict]:
    """Every sprite sheet of one family: title, path, grid and what the game does with it.

    Raises ValueError naming the file when the sheet list or the game's catalog cannot be read.
    """
    from .vehicle_families_panel import VEHICLE_SPEC_REL, load_vehicle_catalog, load_vehicle_family_spec

    spec = load_vehicle_family_spec()
    if spec is None:
        raise ValueError(f"{VEHICLE_SPEC_REL.name} is missing, so the sheets cannot be listed.")
    catalog = load_vehicle_catalog(spec)
    if not catalog:
        raise ValueError(f"No vehicles can be read from {spec.get('engine_catalog') or 'the game catalog'}.")
    own = next((f for f in spec["families"] if f["family_id"] == family), None)
    game: dict[str, list[str]] = {}
    for (load, light), path in catalog.get(family, {}).get("sheets", {}).items():
        game.setdefault(path, []).append(f"{'loaded' if load.lower() == 'full' else 'empty'} {light.lower()}")
    grids = {s["path"]: f["grid"] for f in spec["families"] for s in f["sheets"]}
    rows = [dict(title=re.sub(r"_", " ", s["variant"]).capitalize(), path=s["path"]) for s in (own or {}).get("sheets", ())]
    rows += [dict(title="Borrowed sheet", path=p) for p in game if p not in {r["path"] for r in rows}]
    turret = (own or {}).get("turret")
    for sheet in turret["sheets"] if turret else ():
        rows.append(dict(title=f"Turret {sheet['lighting']}", path=sheet["path"], grid=turret["grid"],
                         note="The game turns this toward the enemy, on top of the hull."))
    for row in rows:
        if "note" in row:
            continue
        used = game.get(row["path"])
        row["grid"] = grids.get(row["path"]) or dict(columns=3, rows=3, facings=8)
        row["note"] = f"The game uses it for: {', '.join(used)}." if used else "The game does not load this sheet."
        owner = row["path"].split("/")[-2]
        if owner != family:
            row["note"] += f" It is the {names(owner)}'s, because this vehicle has no art of its own."
    return rows


def confirm_leave(lab) -> bool:
    """Offer to keep edited vehicles as drafts. True when it is safe to close."""
    page, docs = getattr(lab, "vehicle_page", None), getattr(lab, "vehicle_docs", {})
    if page is not None and page.winfo_exists() and not page.flush():
        return messagebox.askyesno("Unfinished value", "A field holds a value that cannot be used. Leave without it?",
                                   parent=lab)
    edited = [doc for doc in docs.values() if doc.dirty]
    if not edited:
        return True
    choice = messagebox.askyesnocancel(
        "Unsaved vehicles", f"Keep drafts of {', '.join(names(d.family) for d in edited)}?", parent=lab)
    if not choice:
        return choice is False
    try:
        for doc in edited:
            doc.save_draft()
    except OSError as err:
        messagebox.showerror("Draft not saved", str(err), parent=lab)
        return False
    return True


def open_vehicles(lab, family=None):
    if not hasattr(lab, "vehicle_docs"):
        lab.vehicle_docs = {}
    lab.show_section(SECTION)
    lab.vehicle_page = VehiclePage(lab.page, lab, family)
    lab.vehicle_page.pack(fill="both", expand=True)
    return lab.vehicle_page


class VehiclePage(FieldPage):
    """Vehicles on the left, the 3D shape or the sheets in the center, fields on the right."""

    def __init__(self, parent, lab, family=None):
        from . import design_lab as ui

        super().__init__(parent, bg=ui.BG)
        self.lab, self.ui, self.docs = lab, ui, lab.vehicle_docs
        self.family = family or getattr(lab, "vehicle_picked", None) or "civ_truck_01"
        self.pending, self.photos, self.rows, self.part_at = {}, [], [], None
        self.doc, self.part, self.point, self.facing = None, "chassis", "headlights", 3
        self.state = tk.StringVar(self, "Empty")
        self.view = tk.StringVar(self, "3D shape")
        self.sheet = tk.StringVar(self)
        self.poses = {part: tk.DoubleVar(self, 0) for part, *_ in POSES}
        self._build()
        self.open(self.family)

    def _build(self):
        ui = self.ui
        head = tk.Frame(self, bg=ui.BG)
        head.pack(fill="x", pady=(0, 6))
        ui.label(head, "Vehicles", size=20, bold=True).pack(side="left")
        self.buttons = {}
        for name, action in (("Publish to game…", self.publish), ("Save draft", self.save_draft),
                             ("Discard changes…", self.discard), ("Redo", lambda: self.travel(True)),
                             ("Undo", lambda: self.travel(False))):
            self.buttons[name] = ui.button(head, name, action, primary=name.startswith("Publish"))
            self.buttons[name].pack(side="right", padx=(4, 0))

        self.listing = tk.Listbox(self, bg=ui.CARD, fg=ui.INK, selectbackground=ui.ACCENT, selectforeground=ui.BG,
                                  exportselection=False, highlightthickness=1, highlightbackground=ui.CARD,
                                  highlightcolor=ui.ACCENT, borderwidth=0, width=22,
                                  font=("Segoe UI", 11), activestyle="none")
        self.listing.pack(side="left", fill="y")
        self.families = vd.families()
        self.listing.bind("<<ListboxSelect>>", self.pick)

        right = ScrollableFrame(self)
        right.pack(side="right", fill="y", padx=(10, 0))
        right._canvas.configure(width=310, bg=ui.CARD)
        self.fields = tk.Frame(right.interior, bg=ui.CARD, padx=10, pady=8)
        self.fields.pack(fill="both", expand=True)

        center = tk.Frame(self, bg=ui.BG)
        center.pack(side="left", fill="both", expand=True, padx=(10, 0))
        self.title = ui.label(center, "", size=14, bold=True)
        self.title.pack(fill="x")
        bar = tk.Frame(center, bg=ui.BG)
        bar.pack(fill="x", pady=(4, 6))
        for text in ("3D shape", "Sprite sheets"):
            tk.Radiobutton(bar, text=text, value=text, variable=self.view, command=self.show_view, bg=ui.BG, fg=ui.INK,
                           selectcolor=ui.CARD, activebackground=ui.BG, activeforeground=ui.ACCENT).pack(
                side="left", padx=(0, 8))
        self.state_box = ttk.Combobox(bar, textvariable=self.state, values=list(STATES), state="readonly", width=14)
        self.state_box.bind("<<ComboboxSelected>>", lambda _e: self.draw())
        self.sheet_box = ttk.Combobox(bar, textvariable=self.sheet, state="readonly", width=30)
        self.sheet_box.bind("<<ComboboxSelected>>", lambda _e: self.draw())
        self.pose_bar = tk.Frame(center, bg=ui.BG)
        self.pose_bar.pack(fill="x")
        self.sliders = {}
        for part, title, low, high in POSES:
            self.sliders[part] = tk.Scale(self.pose_bar, label=title, variable=self.poses[part], from_=low, to=high,
                                          orient="horizontal", length=180, takefocus=1, bg=ui.BG, fg=ui.INK,
                                          troughcolor=ui.CARD, activebackground=ui.ACCENT, highlightthickness=1,
                                          highlightbackground=ui.BG, highlightcolor=ui.ACCENT,
                                          command=lambda _v: self.draw())
        ui.button(self.pose_bar, "Rest pose", self.rest, pady=2).pack(side="right")
        self.message = ui.label(center, "", color=ui.WARN, justify="left", wraplength=620)
        self.message.pack(side="bottom", fill="x", pady=(6, 0))
        self.note = ui.label(center, "", color=ui.MUTED, size=9, justify="left", wraplength=620)
        self.note.pack(side="bottom", fill="x", pady=(4, 0))
        self.strip = tk.Canvas(center, bg=ui.CARD, height=84, highlightthickness=1, takefocus=1,
                               highlightbackground=ui.CARD, highlightcolor=ui.ACCENT)
        self.strip.pack(side="bottom", fill="x", pady=(4, 0))
        self.strip.bind("<Button-1>", self.pick_facing)
        self.strip.bind("<Left>", lambda _e: self.turn(-1))
        self.strip.bind("<Right>", lambda _e: self.turn(1))
        self.canvas = tk.Canvas(center, bg=ui.CARD, width=420, height=300, highlightthickness=0)
        self.canvas.pack(fill="both", expand=True)
        self.canvas.bind("<Configure>", lambda _e: self.draw())
        self.canvas.bind("<Button-1>", self.pick_part)
        for sequence, redo in (("<Control-z>", False), ("<Control-y>", True)):
            for widget in (self.listing, self.strip):
                widget.bind(sequence, lambda _e, redo=redo: self.travel(redo))

    # ---- vehicle -------------------------------------------------------------------------

    def open(self, family):
        self.family = self.lab.vehicle_picked = family
        for value in self.poses.values():
            value.set(0)
        self.message.configure(text="")
        self.doc = self.docs.get(family)
        if self.doc is None:
            try:
                self.doc = self.docs[family] = vd.VehicleDocument.open(family)
            except (OSError, ValueError, KeyError, TypeError) as err:
                self.message.configure(text=f"{names(family)} cannot be opened: {err}")
        try:
            self.rows = sheets(family)
            self.sheet_error = ""
        except (ValueError, KeyError, TypeError) as err:
            self.rows, self.sheet_error = [], str(err)
        titles = [f"{i}. {row['title']}" for i, row in enumerate(self.rows, 1)]
        self.sheet_box.configure(values=titles)
        self.sheet.set(titles[0] if titles else "")
        self.refresh()
        self.show_view()

    def pick(self, _event=None):
        picked = self.listing.curselection()
        if not picked or self.families[picked[0]] == self.family:
            return
        if self.flush():
            self.open(self.families[picked[0]])
        else:
            self.refresh_list()

    def refresh_list(self):
        self.listing.delete(0, "end")
        for i, family in enumerate(self.families):
            doc = self.docs.get(family)
            edited = doc.dirty or doc.from_draft if doc else (vd.drafts_root() / f"{family}.json").is_file()
            self.listing.insert("end", f" {names(family)}{'  (draft)' if edited else ''}")
            if family == self.family:
                self.listing.selection_set(i)
                self.listing.see(i)

    def refresh(self):
        """Everything that follows the document: list marks, fields, buttons, notes and picture."""
        if not self.winfo_exists():
            return
        self.refresh_list()
        self.build_fields()
        doc = self.doc
        changes = doc.changes() if doc else []
        on = lambda ok: "normal" if ok else "disabled"
        for name, ok in (("Publish to game…", changes), ("Save draft", doc and doc.dirty),
                         ("Discard changes…", doc and (doc.dirty or doc.from_draft)),
                         ("Undo", doc and doc.can_undo), ("Redo", doc and doc.can_redo)):
            self.buttons[name].configure(state=on(ok))
        count = f"{len(changes)} change{'' if len(changes) == 1 else 's'} the game does not have yet"
        self.title.configure(text=f"{names(self.family)}   ·   {count if changes else 'Same as the game'}")
        self.draw()

    def apply(self, action):
        try:
            action()
        except (OSError, ValueError) as err:
            self.message.configure(text=str(err))
            return
        self.message.configure(text="")
        self.after_idle(self.refresh)

    # ---- fields --------------------------------------------------------------------------

    def build_fields(self):
        for child in self.fields.winfo_children():
            child.destroy()
        self.pending.clear()
        if self.doc is None:
            return
        doc, data, ui = self.doc, self.doc.value, self.ui
        problems = doc.problems()
        if problems:
            self._heading("Check")
            for problem in problems:
                ui.label(self.fields, ("Must fix: " if problem.blocks else "Look at: ") + problem.text, size=9,
                         color=ui.WARN, justify="left", wraplength=280).pack(fill="x", pady=1)
        step = f"{data['voxel_resolution_m']:g}"
        self._heading("Whole vehicle", f"Scales every part. The game rounds shapes to {step} m steps.")
        for key, title in SIZES:
            self._entry(self.fields, title, data["proportions"][key], lambda v, key=key: doc.resize(key, v))

        self._heading("Part")
        have = [p for p in vd.PARTS if data.get(p) is not None]
        if self.part not in have:
            self.part = "chassis"
        self._choice(self.fields, "Part", self.part, [(vd.label(p), p) for p in have], self.select_part)
        part, name = data[self.part], self.part
        if name in vd.BOXES:
            for title, key, axis in (*((t, "size_m", i) for i, t in enumerate(BOX_SIZE)),
                                     *((t, "center_m", i) for i, t in enumerate(AXES))):
                self._entry(self.fields, title, part[key][axis],
                            lambda v, key=key, axis=axis: doc.set_part(name, key, v, axis))
        else:
            for key, title, kind in GEAR[name]:
                self._entry(self.fields, title, part[key], lambda v, key=key: doc.set_part(name, key, v), kind=kind)
        if name in PIVOTS:
            key = PIVOTS[name]
            for axis, title in enumerate(AXES):
                self._entry(self.fields, f"Pivot {title.lower()}", part[key][axis],
                            lambda v, key=key, axis=axis: doc.set_part(name, key, v, axis))
        self._choice(self.fields, "Painted with", part.get("color_slot", "body"),
                     [(vd.label(s), s) for s in vd.SLOTS], lambda v: doc.set_part(name, "color_slot", v))
        row = tk.Frame(self.fields, bg=ui.CARD)
        row.pack(fill="x", pady=4)
        missing = [p for p in vd.PARTS if p not in have]
        if missing:
            add = tk.Menubutton(row, text="Add part  ▾", bg=ui.CARD, fg=ui.INK, takefocus=1, padx=8, pady=3,
                                activebackground=ui.ACTIVE, activeforeground=ui.ACCENT)
            menu = tk.Menu(add, tearoff=False)
            for p in missing:
                menu.add_command(label=vd.label(p), command=lambda p=p: self.apply(lambda: self.add_part(p)))
            add.configure(menu=menu)
            add.pack(side="left")
        if name != "chassis":
            ui.button(row, f"Remove {vd.label(name).lower()}", lambda: self.apply(lambda: doc.remove_part(name)),
                      pady=3).pack(side="right")

        self._heading("Colours")
        self.swatches = {}
        for key in vd.COLOURS:
            colour = data["livery"].get(key)
            if not colour:
                continue
            row = tk.Frame(self.fields, bg=ui.CARD)
            row.pack(fill="x", pady=2)
            ui.label(row, "Burnt" if key == "charred" else vd.label(key), size=9, width=19).pack(side="left")
            shade = "#%02x%02x%02x" % tuple(round(255 * c) for c in colour[:3])
            self.swatches[key] = ui.button(row, shade, lambda key=key: self.colour(key), pady=2)
            ink = ui.BG if sum(colour[:3]) > 1.3 else ui.INK
            self.swatches[key].configure(bg=shade, fg=ink, activebackground=shade, activeforeground=ink)
            self.swatches[key].pack(side="right")

        points = {s["name"]: s["translation_m"] for s in data["sockets"]}
        if self.point not in points:
            self.point = next(iter(points))
        lit = self.point in doc.value["state_rules"]["night"].get("lit_sockets", ())
        note = "" if self.point in LIVE_POINTS else "Lamps show here at night." if lit and self.point in vd.LAMPS else (
            "Saved in the file. The game does not draw it on this vehicle yet.")
        self._heading("Attach point", note)
        self._choice(self.fields, "Point", self.point, [(vd.label(n), n) for n in points], self.select_point)
        for axis, title in enumerate(AXES):
            self._entry(self.fields, title, points[self.point][axis],
                        lambda v, axis=axis: doc.set_socket(self.point, axis, v))

    def add_part(self, name):
        self.doc.add_part(name)
        self.part = name

    def select_part(self, name):
        self.part = name

    def select_point(self, name):
        self.point = name

    def colour(self, key):
        now = self.doc.value["livery"][key]
        picked, _name = colorchooser.askcolor("#%02x%02x%02x" % tuple(round(255 * c) for c in now[:3]),
                                              title=vd.label(key), parent=self)
        if picked and self.flush():
            value = [round(c / 255, 3) for c in picked] + list(now[3:])
            self.apply(lambda: self.doc.set_value("livery", key, value))

    def travel(self, redo):
        self.pending.clear()
        self.apply(self.doc.redo if redo else self.doc.undo)

    # ---- files ---------------------------------------------------------------------------

    def save_draft(self):
        if self.flush():
            self.apply(self.doc.save_draft)

    def discard(self):
        if messagebox.askyesno("Discard changes", f"Go back to the game's version of {names(self.family)}? "
                               "The draft is deleted and this cannot be undone.", default="no", parent=self):
            self.pending.clear()

            def back():
                self.docs[self.family] = self.doc = self.doc.discard_draft()
            self.apply(back)

    def publish(self):
        if not self.flush():
            return
        doc = self.doc
        if blocked := [p.text for p in doc.problems() if p.blocks]:
            self.message.configure(text=blocked[0])
            return
        changes = doc.changes()
        newer = doc.changed_elsewhere
        text = "\n".join(changes[:14]) + (f"\nand {len(changes) - 14} more" if len(changes) > 14 else "")
        if newer:
            text += "\n\nThe game's file changed after you started. Publishing replaces those changes."
        if not messagebox.askokcancel(f"Publish {names(self.family)}", text + "\n\nThe game shows it after "
                                      "a restart.", default="cancel" if newer else "ok", parent=self):
            return

        def write():
            doc.publish(replace_newer=newer)
            self.after_idle(lambda: self.message.configure(text="Published. Restart the game to see it."))
        self.apply(write)

    # ---- picture -------------------------------------------------------------------------

    def show_view(self):
        shape = self.view.get() == "3D shape"
        for box in (self.state_box, self.sheet_box):
            box.pack_forget()
        (self.state_box if shape else self.sheet_box).pack(side="left")
        self.draw()

    def rest(self):
        for value in self.poses.values():
            value.set(0)
        self.draw()

    def posed(self):
        """The preview's quads at rest and as posed. The pose never reaches the document."""
        data = self.doc.value
        quads = vd.mesh(data, STATES[self.state.get()])
        yaw, pitch = (math.radians(self.poses[part].get()) for part, *_ in POSES)
        return quads, vd.pose(data, quads, yaw, pitch)

    def turn(self, by):
        self.facing = (self.facing + by) % 8
        self.draw()

    def pick_facing(self, event):
        self.strip.focus_set()
        self.facing = min(7, max(0, event.x * 8 // max(1, self.strip.winfo_width())))
        self.draw()

    def pick_part(self, event):
        """Click a part of the 3D shape to edit it."""
        if self.view.get() != "3D shape" or self.doc is None:
            return
        x, y = event.x, event.y
        inside = self.part_at is not None and 0 <= y < self.part_at.shape[0] and 0 <= x < self.part_at.shape[1]
        index = self.part_at[y, x] if inside else -1
        if 0 <= index < len(vd.PARTS) and vd.PARTS[index] != self.part and self.flush():
            self.part = vd.PARTS[index]
            self.refresh()

    def draw(self):
        for canvas in (self.canvas, self.strip):
            canvas.delete("all")
        self.photos = []
        self.show_sliders()
        if self.view.get() == "3D shape":
            self.draw_shape()
        else:
            self.draw_sheet()
        cell = max(1, self.strip.winfo_width()) / 8
        self.strip.create_rectangle(self.facing * cell + 2, 2, (self.facing + 1) * cell - 2,
                                    self.strip.winfo_height() - 3, outline=self.ui.ACCENT, width=2)

    def show_sliders(self):
        """A slider for each moving part the vehicle has, on the 3D shape only."""
        shape = self.view.get() == "3D shape" and self.doc is not None
        have = [part for part, *_ in POSES if shape and self.doc.value.get(part)]
        for part, slider in self.sliders.items():
            if part in have:
                slider.pack(side="left", padx=(0, 8))
            else:
                slider.pack_forget()
        if have:
            self.pose_bar.pack(fill="x", before=self.canvas)
        else:
            self.pose_bar.pack_forget()

    def draw_pivot(self, scale, origin):
        """A cross where the picked turret or gun turns."""
        data = self.doc.value
        if self.part not in PIVOTS or not data.get(self.part):
            return
        at = np.array([data[self.part][PIVOTS[self.part]]] * 4, float)
        if self.part == "barrel" and data.get("turret"):  # The gun's pivot rides on the turret.
            at = vd.pose(data, [(at, (0, 1, 0), (0, 0, 0), "turret")], math.radians(self.poses["turret"].get()))[0][0]
        x, y = vd.project([(at, (0, 1, 0), (0, 0, 0), self.part)], self.facing)[0][0][0][:2] * scale + origin
        for line in ((x - 8, y, x + 8, y), (x, y - 8, x, y + 8)):
            self.canvas.create_line(*line, fill=self.ui.WARN, width=2, tags="pivot")

    def draw_shape(self):
        if self.doc is None:
            return
        try:
            rest, quads = self.posed()
        except (KeyError, TypeError, ValueError, IndexError) as err:
            self.note.configure(text=f"No picture: {err}")
            return
        if not quads:
            return
        shapes = [vd.project(quads, f) for f in range(8)]
        # One scale for all angles, so turning never changes the vehicle's size.
        # The frame covers the rest shape and the sliders' reach, so posing never changes the size either.
        reach = [
            [vd.project(vd.pose(self.doc.value, rest, *angles), f) for f in range(8)]
            for angles in ((0, 0), (math.pi / 2, 0), (math.pi, 0), (-math.pi / 2, 0), (0, math.pi / 4))]
        points = np.concatenate([face[0][:, :2] for view in reach for faces in view for face in faces])
        low, high = points.min(0), points.max(0)
        middle, span = (low + high) / 2, high - low

        def place(canvas, faces, x, wide, tall, picked=None):
            wide, tall = max(8, int(wide)), max(8, int(tall))
            scale = .88 * min(wide / span[0], tall / span[1])
            pixels, parts = vd.render(faces, (wide, tall), (wide / 2 - middle[0] * scale, tall / 2 - middle[1] * scale),
                                      scale, picked)
            self.photos.append(ImageTk.PhotoImage(Image.fromarray(pixels), master=self))
            canvas.create_image(x, 0, image=self.photos[-1], anchor="nw")
            return scale, parts, (wide / 2 - middle[0] * scale, tall / 2 - middle[1] * scale)

        wide, tall = self.canvas.winfo_width(), self.canvas.winfo_height()
        scale, self.part_at, origin = place(self.canvas, shapes[self.facing], 0, wide, tall, self.part)
        self.draw_pivot(scale, origin)
        self.canvas.create_line(16, tall - 14, 16 + scale, tall - 14, fill=self.ui.INK, width=2)
        self.canvas.create_text(16, tall - 18, text="1 m", anchor="sw", fill=self.ui.INK, font=("Segoe UI", 9))
        cell = self.strip.winfo_width() / 8
        for f, faces in enumerate(shapes):
            place(self.strip, faces, f * cell, cell, self.strip.winfo_height())
        hit = " The gun is inside the hull in this pose." if vd.gun_in_hull(quads) else ""
        self.note.configure(
            text=f"{FACINGS[self.facing]}. Click a part to edit it, or an angle below to turn the vehicle.{hit}")

    def draw_sheet(self):
        index = self.sheet_box.current()
        if not self.rows or index < 0:
            self.note.configure(text=self.sheet_error or "This vehicle has no sprite sheets.")
            return
        row = self.rows[index]
        try:
            with Image.open(repo_root() / row["path"]) as picture:
                sheet = picture.convert("RGBA")
        except OSError as err:
            self.note.configure(text=f"The sheet cannot be opened: {err}")
            return
        cols, lines = row["grid"]["columns"], row["grid"]["rows"]
        w, h = sheet.width // cols, sheet.height // lines
        cells = [sheet.crop((f % cols * w, f // cols * h, (f % cols + 1) * w, (f // cols + 1) * h)) for f in range(8)]
        boxes = [c.getbbox() for c in cells if c.getbbox()]
        if boxes:  # The same crop for every angle, so sizes stay comparable.
            frame = (min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes), max(b[3] for b in boxes))
            cells = [c.crop(frame) for c in cells]

        def place(canvas, image, x, wide, tall):
            image = image.copy()
            image.thumbnail((max(8, int(wide) - 8), max(8, int(tall) - 8)))
            self.photos.append(ImageTk.PhotoImage(image, master=self))
            canvas.create_image(x, tall / 2, image=self.photos[-1])

        place(self.canvas, cells[self.facing], self.canvas.winfo_width() / 2, self.canvas.winfo_width(),
              self.canvas.winfo_height())
        cell = self.strip.winfo_width() / 8
        for f, image in enumerate(cells):
            place(self.strip, image, (f + .5) * cell, cell, self.strip.winfo_height())
        self.note.configure(text=f"{FACINGS[self.facing]}. {row['note']}")
