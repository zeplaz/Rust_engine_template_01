"""The Vehicles page's right column: the numbers of the selected tree row, and the folding sections.

A mixin of ``vehicle_editor.VehiclePage`` (a ``FieldPage``). Every edit goes through ``apply``.
"""
from __future__ import annotations

import tkinter as tk
from tkinter import colorchooser

from rust_engine_mcp import vehicle_chamfer, vehicle_document as vd
from rust_engine_mcp import vehicle_tree as vt

from .vehicle_picture import PIVOTS

SIZES = (("length_m", "Length (m)"), ("width_m", "Width (m)"), ("height_m", "Height (m)"))
AXES = ("Forward (m)", "Up (m)", "Right (m)")
BOX_SIZE = ("Length (m)", "Height (m)", "Width (m)")
GEAR = {"wheels": (("count", "Wheels", int), ("diameter_m", "Diameter (m)", float),
                   ("axle_spacing_m", "Axle spacing (m)", float), ("track_width_m", "From middle (m)", float)),
        "tracks": (("run_length_m", "Length (m)", float), ("height_m", "Height (m)", float),
                   ("road_wheels", "Wheels per side", int), ("track_width_m", "From middle (m)", float))}
ANGLES = ("Lowest angle (°)", "Rest angle (°)", "Highest angle (°)")
# vehicle_voxel_mesher.rs reads these always, and the lamp points a state lights. Fire and smoke wait for U-4.
LIVE_POINTS = {"cargo_bed", "wreck_pivot"}


def _moving(data, name):
    return next(row for row in data["implements"] if row["name"] == name)


def set_angle(row: dict, which: int, value: float) -> None:
    """Lowest, rest or highest, refused when the three would be out of order."""
    angles = [row["range_deg"][0], row["rest_deg"], row["range_deg"][1]]
    angles[which] = float(value)
    low, rest, high = angles
    if not -180 <= low <= rest <= high <= 180:
        raise ValueError("Angles run from -180° to 180°: lowest, then rest, then highest.")
    row["range_deg"], row["rest_deg"] = [low, high], rest


class Inspector:
    def build_fields(self):
        for child in self.fields.winfo_children():
            child.destroy()
        self.pending.clear()
        self.swatches = {}
        ui, ref = self.ui, self.ref()
        if self.doc is None:
            ui.label(self.fields, "Pick a vehicle, or copy one.", color=ui.MUTED).pack(fill="x")
            return
        data, sel = self.doc.value, self.view_state.sel
        row = self.tree_rows.get(sel)
        if row:
            state = [w for w, on in (("hidden", row.toggles and self.layers.hidden(sel)),
                                     ("locked", row.toggles and self.layers.locked(sel))) if on]
            title = row.label
            if ref.kind == "box":
                title = f"{vd.label(ref.name)}, {row.label.lower()}"
            self.heading_label = ui.label(self.fields, title + "".join(f" ({w})" for w in state), size=12, bold=True)
            self.heading_label.pack(fill="x")
            names = {ref.name} | ({"implements"} if ref.kind == "moving" else set())
            for problem in (p for p in self.problems() if p.row in names):
                ui.label(self.fields, ("✖ " if problem.blocks else "▲ ") + problem.text, size=9, color=ui.WARN,
                         justify="left", wraplength=self.field_wrap).pack(fill="x")
            locked = row.toggles and self.layers.locked(sel)
            if locked:
                ui.label(self.fields, "Unlock to edit (L in the parts list).", size=9, color=ui.MUTED).pack(fill="x")
            holder = tk.Frame(self.fields, bg=ui.CARD)
            holder.pack(fill="x")
            getattr(self, f"_{ref.kind}_fields")(holder, data, ref)
            if locked:
                _disable(holder)

        step = f"{data['voxel_resolution_m']:g}"
        self._heading("Whole vehicle", f"Scales every part. The game rounds shapes to {step} m steps.")
        for key, title in SIZES:
            self._entry(self.fields, title, data["proportions"][key], lambda v, key=key: self.doc.resize(key, v))

        if ref and ref.kind == "moving":
            if body := self._section("Boxes"):
                for i in range(len(_moving(data, ref.name)["parts"])):
                    key = f"{sel}/box{i}"
                    self.button(body, f"Box {i + 1}", lambda key=key: self.select(key), pady=1).pack(anchor="w")
        if body := self._section("Paint"):
            for key in vd.COLOURS:
                if data["livery"].get(key):
                    self._swatch_row(body, key)
        if not (ref and ref.kind == "point") and (body := self._section("Attach point")):
            points = [s["name"] for s in data["sockets"]]
            if self.point not in points:
                self.point = points[0]
            self._choice(body, "Point", self.point, [(vd.label(n), n) for n in points], self.select_point)
            self._point_fields(body, data, vt.Ref("point", self.point))
        if self.size_class == "wide":
            blocks = sum(p.blocks for p in self.problems())
            looks = len(self.problems()) - blocks
            self._heading("Checks", f"✖ {blocks} block · ▲ {looks} to look at" if blocks or looks
                          else "● The shape is fine")

    def _section(self, title):
        """A folding section. Returns its frame when open, else None."""
        ui, folds = self.ui, self.lab.vehicle_folds
        open_ = folds.get(title, self.size_class == "wide")

        def flip():
            folds[title] = not open_
            if self.flush():
                self.build_fields()
                self.sections[title].focus_set()
        head = self.button(self.fields, f"{'▾' if open_ else '▸'} {title}", flip, pady=1)
        head.configure(anchor="w", fg=ui.ACCENT)
        head.pack(fill="x", pady=(8, 2))
        self.sections[title] = head
        if not open_:
            return None
        body = tk.Frame(self.fields, bg=ui.CARD)
        body.pack(fill="x")
        return body

    # ---- by kind of row ------------------------------------------------------------------

    def _part_fields(self, parent, data, ref):
        name, part = ref.name, data[ref.name]
        if name in vd.BOXES:
            for title, key, axis in (*((t, "size_m", i) for i, t in enumerate(BOX_SIZE)),
                                     *((t, "center_m", i) for i, t in enumerate(AXES))):
                self._entry(parent, title, part[key][axis],
                            lambda v, key=key, axis=axis: self.doc.set_part(name, key, v, axis))
        else:
            for key, title, kind in GEAR[name]:
                self._entry(parent, title, part[key], lambda v, key=key: self.doc.set_part(name, key, v), kind=kind)
        if name == "wheels" and part["count"] == 6:
            self._entry(parent, "Middle axle (0-1)", part.get("middle_fraction", .5),
                        lambda v: self.doc.set_part(name, "middle_fraction", v), kind=float)
        if name in PIVOTS:
            key = PIVOTS[name]
            for axis, title in enumerate(AXES):
                self._entry(parent, f"Pivot {title.lower()}", part[key][axis],
                            lambda v, key=key, axis=axis: self.doc.set_part(name, key, v, axis))
        self._choice(parent, "Painted with", part.get("color_slot", "body"), [(vd.label(s), s) for s in vd.SLOTS],
                     lambda v: self.doc.set_part(name, "color_slot", v))
        if name != "barrel":
            self._chamfer_fields(parent, name, part)
        self._material_fields(parent, part.get("color_slot", "body"))

    def _chamfer_fields(self, parent, name, part, implement=None):
        rows = list(part.get("chamfers") or [])
        self.ui.label(parent, "Chamfers cut an edge. The box around the part stays the same.", size=8,
                 color=self.ui.MUTED, justify="left", wraplength=self.field_wrap).pack(fill="x")
        for index, row in enumerate(rows):
            edge = row.get("edge", "x+y+")
            setback = row.get("setback_m") or [0.1, 0.1]
            self._choice(parent, f"Edge {index + 1}", edge, [(item, item) for item in vehicle_chamfer.EDGES],
                         lambda v, index=index: self._set_chamfer(name, index, "edge", v, implement))
            self._entry(parent, "Set-back along the first face (m)", setback[0],
                        lambda v, index=index: self._set_chamfer(name, index, 0, v, implement))
            self._entry(parent, "Set-back along the second face (m)", setback[1],
                        lambda v, index=index: self._set_chamfer(name, index, 1, v, implement))
            self.button(parent, f"Remove chamfer {index + 1}", lambda index=index: self._drop_chamfer(name, index, implement),
                        pady=1).pack(anchor="w")
        if len(rows) < 4:
            self.button(parent, "Add chamfer", lambda: self._add_chamfer(name, implement), pady=1).pack(anchor="w")

    def _chamfer_part(self, data, name, implement):
        if implement is None:
            return data[name]
        return _moving(data, implement[0])["parts"][implement[1]]

    def _chamfer_rows(self, name, implement=None):
        return list(self._chamfer_part(self.doc.value, name, implement).get("chamfers") or [])

    def _write_chamfers(self, name, rows, implement=None):
        def mutate():
            def edit(data):
                part = self._chamfer_part(data, name, implement)
                if rows:
                    data["schema_version"] = 2
                    part["chamfers"] = rows
                else:
                    part.pop("chamfers", None)
                    used = any((data.get(part_name) or {}).get("chamfers") for part_name in vd.BOXES)
                    used = used or any(item.get("chamfers") for row in data.get("implements") or [] for item in row.get("parts") or [])
                    if not used:
                        data["schema_version"] = 1
            self.doc.change(edit)
        self.apply(mutate)

    def _add_chamfer(self, name, implement=None):
        rows = self._chamfer_rows(name, implement)
        used = {row.get("edge") for row in rows}
        edge = next(item for item in vehicle_chamfer.EDGES if item not in used)
        rows.append({"edge": edge, "setback_m": [0.1, 0.1]})
        self._write_chamfers(name, rows, implement)

    def _drop_chamfer(self, name, index, implement=None):
        rows = self._chamfer_rows(name, implement)
        if 0 <= index < len(rows):
            rows.pop(index)
            self._write_chamfers(name, rows, implement)

    def _set_chamfer(self, name, index, key, value, implement=None):
        rows = self._chamfer_rows(name, implement)
        if not (0 <= index < len(rows)):
            return
        if key == "edge":
            rows[index]["edge"] = value
        else:
            rows[index].setdefault("setback_m", [0.1, 0.1])
            rows[index]["setback_m"][key] = float(value)
        self._write_chamfers(name, rows, implement)

    def _moving_fields(self, parent, data, ref):
        name, row = ref.name, _moving(data, ref.name)

        def rename(text):
            self.pick_ref = vt.rename(self.doc, ref, text)
        self._entry(parent, "Name", vd.label(name), rename, kind=str)
        self._choice(parent, "Carried by", row.get("parent"), [(w, c) for c, w in vt.carriers(self.doc, ref)],
                     lambda carrier: vt.nest(self.doc, ref, carrier))

        def put(mutate):
            self.doc.change(lambda d: mutate(_moving(d, name)))
        for axis, title in enumerate(AXES):
            self._entry(parent, f"Pivot {title.lower()}", row["pivot_m"][axis],
                        lambda v, axis=axis: put(lambda r: r["pivot_m"].__setitem__(axis, v)))
        if list(row["range_deg"]) == [0, 0]:
            self.ui.label(parent, "Does not move.", size=9, color=self.ui.MUTED).pack(fill="x")
            return
        values = (row["range_deg"][0], row["rest_deg"], row["range_deg"][1])
        for which, (title, value) in enumerate(zip(ANGLES, values)):
            self._entry(parent, title, float(value), lambda v, which=which: put(lambda r: set_angle(r, which, v)))

    def _box_fields(self, parent, data, ref):
        box = _moving(data, ref.name)["parts"][ref.index]

        def put(key, value, axis=None):
            def mutate(d):
                spec = _moving(d, ref.name)["parts"][ref.index]
                if axis is None:
                    spec[key] = value
                elif key == "size_m" and not value > 0:
                    raise ValueError("Size must be above zero.")
                else:
                    spec[key][axis] = float(value)
            self.doc.change(mutate)
        for title, key, axis in (*((t, "size_m", i) for i, t in enumerate(BOX_SIZE)),
                                 *((t, "center_m", i) for i, t in enumerate(AXES))):
            self._entry(parent, title, box[key][axis], lambda v, key=key, axis=axis: put(key, v, axis))
        self._choice(parent, "Painted with", box.get("color_slot", "body"), [(vd.label(s), s) for s in vd.SLOTS],
                     lambda v: put("color_slot", v))
        self._chamfer_fields(parent, None, box, implement=(ref.name, ref.index))
        self._material_fields(parent, box.get("color_slot", "body"))

    def _point_fields(self, parent, data, ref):
        ui = self.ui
        at = next(s["translation_m"] for s in data["sockets"] if s["name"] == ref.name)
        lit = ref.name in data["state_rules"]["night"].get("lit_sockets", ())
        note = "" if ref.name in LIVE_POINTS else "Lamps show here at night." if lit and ref.name in vd.LAMPS else (
            "Saved in the file. The game does not draw it on this vehicle yet.")
        if note:
            ui.label(parent, note, size=9, color=ui.MUTED, justify="left", wraplength=self.field_wrap).pack(fill="x")
        for axis, title in enumerate(AXES):
            self._entry(parent, title, at[axis], lambda v, axis=axis: self.doc.set_socket(ref.name, axis, v))

    def _colour_fields(self, parent, _data, ref):
        self._swatch_row(parent, ref.name)
        self._material_fields(parent, ref.name)

    def _group_fields(self, parent, _data, _ref):
        self.ui.label(parent, "Open the group in the parts list and pick one.", size=9,
                      color=self.ui.MUTED).pack(fill="x")

    # ---- colours -------------------------------------------------------------------------

    def _swatch_row(self, parent, key):
        ui, data = self.ui, self.doc.value
        colour = data["livery"][key]
        row = tk.Frame(parent, bg=ui.CARD)
        row.pack(fill="x", pady=2)
        name = "Burnt" if key == "charred" else vd.label(key)
        ui.label(row, name, size=9, width=12).pack(side="left")
        shade = "#%02x%02x%02x" % tuple(round(255 * c) for c in colour[:3])
        button = self.swatches[key] = self.button(row, shade, lambda: self.colour(key), pady=1)
        ink = ui.BG if sum(colour[:3]) > 1.3 else ui.INK
        button.configure(bg=shade, fg=ink, activebackground=shade, activeforeground=ink)
        button.pack(side="right")
        boxes = [data[p] for p in vd.PARTS if data.get(p)]
        boxes += [b for r in data.get("implements") or [] for b in r["parts"]]
        used = sum(b.get("color_slot", "body") == key for b in boxes)
        ui.label(row, f"paints {used}", size=8, color=ui.MUTED).pack(side="right", padx=6)
        if pid := data.get("material_links", {}).get(key):
            ui.label(parent, f"Colour of {self.material_name(pid)}", size=8, color=ui.MUTED, justify="left",
                     wraplength=self.field_wrap).pack(fill="x")

    # ---- materials -----------------------------------------------------------------------

    def materials(self) -> list[tuple[str, str]]:
        """Read once for each visit to a vehicle."""
        if self._materials is None:
            self._materials = vd.materials()
        return self._materials

    def material_name(self, pid: str) -> str:
        return next((name for name, own in self.materials() if own == pid), f"{pid} (missing)")

    def _material_fields(self, parent, slot):
        """Take this colour from a material. The colour is shared, so say what else it paints."""
        ui, data = self.ui, self.doc.value
        if slot not in vd.COLOURS:
            return
        linked = data.get("material_links", {}).get(slot)
        choices = [("None", None), *self.materials()]
        if linked and linked not in (pid for _, pid in choices):
            choices.append((self.material_name(linked), linked))

        def take(pid):
            self.doc.paint_from(slot, pid) if pid else self.doc.set_colour(slot)
        self._choice(parent, "Colour from material", linked, choices, take)

        def note(text, colour=ui.MUTED):
            ui.label(parent, text, size=8, color=colour, justify="left", wraplength=self.field_wrap).pack(fill="x")
        named = "Burnt" if slot == "charred" else vd.label(slot)
        note(f"Vehicles use the material's colour, not its texture. It changes every surface painted {named}.")
        if linked and linked in (pid for _, pid in self.materials()):
            now = data["livery"].get(slot) or [0, 0, 0]
            try:
                if any(abs(a - b) > .002 for a, b in zip(now, vd.material_colour(linked))):
                    note("The material's colour has changed since. Pick it again to take the new one.", ui.WARN)
            except (OSError, ValueError) as err:
                note(str(err), ui.WARN)
            self.button(parent, "Open material", lambda: self.open_material(linked), pady=1).pack(anchor="w")

    def open_material(self, pid):
        from .material_workspace import open_materials

        if self.flush():
            open_materials(self.lab, pid)

    def select_point(self, name):
        self.point = name

    def colour(self, key):
        now = self.doc.value["livery"][key]
        picked, _name = colorchooser.askcolor("#%02x%02x%02x" % tuple(round(255 * c) for c in now[:3]),
                                              title=vd.label(key), parent=self)
        if picked and self.flush():
            value = [round(c / 255, 3) for c in picked] + list(now[3:])
            self.apply(lambda: self.doc.set_colour(key, value))


def _disable(widget):
    for child in widget.winfo_children():
        if child.winfo_class() in ("TEntry", "TCombobox", "Button"):
            child.configure(state="disabled")
        _disable(child)
