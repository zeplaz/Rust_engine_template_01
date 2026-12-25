"""Studio page for equipment kits: browse, edit, draft, publish and swap.

View layer over ``kit_document.KitDocument``. The open document lives on the lab, so moving to another
Studio page and back keeps the work. Source kits are never written; publishing adds a new kit.
"""
from __future__ import annotations

import tkinter as tk
from tkinter import messagebox, ttk

from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp import kit_document as kd
from rust_engine_mcp import process_kits as pk
from rust_engine_mcp import study_equipment as se
from rust_engine_mcp import study_equipment_browser as eb
from rust_engine_mcp.study_instances import instances, row_of

from .layer_list import LayerList, LayerView, Row, RowKeys
from .scrollable import ScrollableFrame
from .studio_fields import FieldPage

SECTION = "Equipment kits"
GROUPS = (("parts", "Parts", tuple(kd.SHAPES)), ("ports", "Ports", ("Pipe", "Conveyor", "Power", "Rail")),
          ("outlets", "Smoke and steam", tuple(sorted(pk.OUTLET_KINDS))),
          ("lights", "Lights", tuple(sorted(pk.LIGHT_KINDS))))
ARROWS = {"North": (0, -1), "East": (1, 0), "South": (0, 1), "West": (-1, 0)}
MARKER_COLOURS = {"ports": "#f2b866", "outlets": "#f16a61", "lights": "#ffe08a"}
CLEARANCE_COLOUR = "#9275c5"
FIELD_ROWS = (("placement", "Placement"), ("looks", "Looks"), ("simulation", "Simulation"))
SIMULATION = (("workers_required", "Workers", int), ("power_draw", "Power draw", float),
              ("rated_capacity_per_tick", "Output per tick", float),
              ("install_cost", "Install cost", float), ("install_labour", "Install labour", float))
NOT_SET = "Not set"


def _size(canvas):
    """Canvas size in pixels, or the requested size before it is first shown."""
    width, height = canvas.winfo_width(), canvas.winfo_height()
    return (width, height) if width > 1 and height > 1 else (canvas.winfo_reqwidth(), canvas.winfo_reqheight())


class KitLayers:
    """View state of one open kit. It is kept on the lab, never in the document."""

    def __init__(self, doc):
        self.doc, self.view, self.ids = doc, LayerView(), RowKeys()


# equipment_kits.rs box_finish: which finish each box wears. Only the albedo picture is read.
LOOKS_NOTE = ("The game wraps the material's picture on the kit, not only its colour, shrunk to 128 pixels. "
              "A part with its own finish keeps it. A building can give one placed kit another body finish. "
              "Trim takes only the trim finish. Plain colour means no picture.")


def draw_piece(canvas, piece, turn, finish=None):
    """Shaded view of a kit, scaled to the canvas."""
    from .design_lab import ACCENT, CARD

    canvas.delete("all")
    width, height = _size(canvas)
    w, d = (n * se.BAY_M for n in se.footprint(piece, turn))
    base = [(0, 0, 0), (w, 0, 0), (w, -d, 0), (0, -d, 0)]
    faces = list(se.piece_quads(piece, 0, 0, turn, 0, finish or True))

    def project(x, y, z):
        return (x + y) * .866, (x - y) * .5 - z

    xs, ys = zip(*(project(*p) for p in base + [v for _, face in faces for v in face]))
    scale = min((width - 24) / max(max(xs) - min(xs), .1), (height - 24) / max(max(ys) - min(ys), .1))
    mid_x, mid_y = (min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2

    def screen(p):
        x, y = project(*p)
        return width / 2 + scale * (x - mid_x), height / 2 + scale * (y - mid_y)

    canvas.create_polygon([screen(p) for p in base], fill=CARD, outline=ACCENT)
    for material, face in sorted(faces, key=lambda f: sum(x - y + z for x, y, z in f[1])):
        a, b, c = face[:3]
        u, v = [[p[i] - a[i] for i in range(3)] for p in (b, c)]
        normal = [u[i - 2] * v[i - 1] - u[i - 1] * v[i - 2] for i in range(3)]
        shade = .62 + .55 * abs(normal[2] - .6 * normal[1]) / (sum(map(abs, normal)) or 1)
        rgb = se.finish_rgb(material if isinstance(material, str) else None)
        canvas.create_polygon([screen(p) for p in face],
                              fill="#%02x%02x%02x" % tuple(min(255, int(k * shade)) for k in rgb))
    for group, colour in MARKER_COLOURS.items():
        for row in piece.get(group, []):
            x, y, z = row["local_m"]
            x, y = se.rotate_point(piece, x, y, turn)
            a, b = screen((x, -y, z))
            canvas.create_oval(a - 3, b - 3, a + 3, b + 3, fill=colour, outline=CARD)


def confirm_leave(lab) -> bool:
    """Offer to save an edited kit. True when it is safe to close or replace the document."""
    doc = getattr(lab, "kit_doc", None)
    page = getattr(lab, "kit_page", None)
    if doc is not None and page is not None and page.winfo_exists() and not page.flush():
        return messagebox.askyesno("Unfinished value", "A field holds a value that cannot be used. Leave without it?",
                                   parent=lab)
    if doc is None or not doc.dirty:
        return True
    name = doc.name or se.piece_label(doc.piece["piece_id"])
    choice = messagebox.askyesnocancel("Unsaved kit", f"Save {name} as a draft first?", parent=lab)
    if not choice:
        return choice is False
    try:
        doc.save_draft(name)
    except (OSError, ValueError) as err:
        messagebox.showerror("Draft not saved", str(err), parent=lab)
        return False
    return True


def open_kits(lab, piece_id=None, instance=None):
    """Show the page. ``piece_id`` opens that kit; ``instance`` marks the placed piece to swap."""
    if piece_id is not None:
        if not confirm_leave(lab):
            return None
        lab.kit_doc = kd.KitDocument.from_kit(se.library()[0], piece_id)
        lab.kit_instance = instance
    lab.show_section(SECTION)
    lab.kit_page = (KitEditor if getattr(lab, "kit_doc", None) else KitChooser)(lab.page, lab)
    lab.kit_page.pack(fill="both", expand=True)
    return lab.kit_page


class KitChooser(tk.Frame):
    """Drafts and published kits, with search."""

    def __init__(self, parent, lab):
        from .design_lab import ACCENT, BG, CARD, INK, MUTED, WARN, button, label

        super().__init__(parent, bg=BG)
        self.lab, self.label = lab, label
        head = tk.Frame(self, bg=BG)
        head.pack(fill="x")
        label(head, "Equipment kits", size=20, bold=True).pack(side="left")
        self.family = tk.StringVar(self, se.families()[0])
        button(head, "New kit", self.new, primary=True).pack(side="right")
        ttk.Combobox(head, textvariable=self.family, values=se.families(), state="readonly",
                     width=14).pack(side="right", padx=6)
        label(head, "Family", color=MUTED).pack(side="right")
        label(self, "Open a kit to change it. Publishing adds a new version, and buildings already using "
                    "the old one keep it.", color=MUTED).pack(fill="x", pady=(4, 8))
        row = tk.Frame(self, bg=BG)
        row.pack(fill="x", pady=(0, 6))
        label(row, "Search").pack(side="left")
        self.query = tk.StringVar(self)
        self.entry = ttk.Entry(row, textvariable=self.query, width=40)
        self.entry.pack(side="left", padx=8)
        body = tk.Frame(self, bg=BG)
        body.pack(fill="both", expand=True)
        self.listing = tk.Listbox(body, bg=CARD, fg=INK, selectbackground=ACCENT, selectforeground=BG,
                                  exportselection=False, relief="flat", font=("Segoe UI", 11))
        scroll = ttk.Scrollbar(body, command=self.listing.yview)
        self.listing.configure(yscrollcommand=scroll.set)
        side = tk.Frame(body, bg=BG)
        side.pack(side="right", fill="both", padx=(12, 0))
        self.listing.pack(side="left", fill="both", expand=True)
        scroll.pack(side="left", fill="y")
        self.view = tk.Canvas(side, width=360, height=300, bg=CARD, highlightthickness=0)
        self.view.pack()
        self.detail = label(side, "", color=MUTED, justify="left", wraplength=350)
        self.detail.pack(fill="x", pady=6)
        self.open_button = button(side, "Open kit", self.open, primary=True)
        self.open_button.pack(anchor="w")
        self.message = label(self, "", color=WARN, justify="left", wraplength=800)
        self.message.pack(fill="x", pady=(6, 0))
        self.query.trace_add("write", self.populate)
        self.listing.bind("<<ListboxSelect>>", self.preview)
        self.listing.bind("<Double-Button-1>", lambda _e: self.open())
        self.listing.bind("<Return>", lambda _e: self.open())
        self.rows = []
        self.populate()
        self.entry.focus_set()

    def populate(self, *_):
        words = self.query.get().casefold().split()
        drafts, unreadable = kd.list_drafts()
        rows = [("draft", path, f"Draft   ·   {name}   ·   {family}") for name, family, path in drafts]
        rows += [("kit", piece["piece_id"], f"{family}   ·   {se.piece_label(piece['piece_id'])}")
                 for family, kit in se.library()[0].items() for piece in kit["pieces"]]
        self.rows = [row for row in rows if all(word in f"{row[2]} {row[1]}".casefold() for word in words)]
        self.listing.delete(0, "end")
        self.listing.insert("end", *(row[2] for row in self.rows))
        if self.rows:
            self.listing.selection_set(0)
        self.message.configure(text="Drafts that could not be read: " + ", ".join(unreadable) if unreadable else
                               "" if self.rows else "No kit matches this search.")
        self.preview()

    def _selected(self):
        picked = self.listing.curselection()
        return self.rows[picked[0]] if picked else None

    def _document(self, row):
        return kd.open_draft(row[1]) if row[0] == "draft" else kd.KitDocument.from_kit(se.library()[0], row[1])

    def preview(self, *_):
        self.view.delete("all")
        row = self._selected()
        self.open_button.configure(state="normal" if row else "disabled")
        self.detail.configure(text="")
        if not row:
            return
        try:
            piece = self._document(row).piece
            draw_piece(self.view, piece, 0)
        except (OSError, ValueError, KeyError, TypeError, ZeroDivisionError) as err:
            self.detail.configure(text=f"No preview: {err}")
            return
        w, d = piece["footprint_bays"]
        self.detail.configure(text=f"{piece['piece_id']}\n{w * pk.BAY_M:g} × {d * pk.BAY_M:g} m, "
                                   f"{piece['game_height_m']:g} m tall\n{len(piece['primitive']['Group'])} parts, "
                                   f"{len(piece.get('ports', []))} ports")

    def new(self):
        self._show(kd.KitDocument.new(self.family.get()))

    def open(self):
        if row := self._selected():
            try:
                self._show(self._document(row))
            except (OSError, ValueError, KeyError, TypeError) as err:
                self.message.configure(text=f"Could not open it: {err}")

    def _show(self, doc):
        self.lab.kit_doc, self.lab.kit_instance = doc, None
        open_kits(self.lab)

    def flush(self):
        return True


class KitEditor(FieldPage):
    """Rows on the left, plan and 3D in the center, fields on the right, publishing below."""

    def __init__(self, parent, lab):
        from . import design_lab as ui

        super().__init__(parent, bg=ui.BG)
        self.lab, self.ui, self.doc = lab, ui, lab.kit_doc
        self.kits = se.library()[0]
        self.selected = ("parts", 0)
        self.turn = 0
        self.pending = {}
        self.problems = []
        self.drag = None
        self.focus_row = None  # a group or field row highlighted in the list, not one part or marker
        self.where = {}
        kept = getattr(lab, "kit_layers", None)
        if kept is None or kept.doc is not self.doc:
            kept = lab.kit_layers = KitLayers(self.doc)
        self.kept = kept
        self._build()
        self.refresh()

    # ---- layout --------------------------------------------------------------------------

    def _build(self):
        ui = self.ui
        head = tk.Frame(self, bg=ui.BG)
        head.pack(fill="x", pady=(0, 6))
        ui.button(head, "All kits", self.leave).pack(side="left")
        self.title = ui.label(head, "", size=14, bold=True)
        self.title.pack(side="left", padx=12)
        self.save_button = ui.button(head, "Save draft", self.save)
        self.save_button.pack(side="right")
        self.name = tk.StringVar(self, self.doc.name or se.piece_label(self.doc.piece["piece_id"]))
        self.name_entry = ttk.Entry(head, textvariable=self.name, width=24)
        self.name_entry.pack(side="right", padx=6)
        ui.label(head, "Draft name", color=ui.MUTED, size=9).pack(side="right")
        self.redo_button = ui.button(head, "Redo", lambda: self.travel(True))
        self.redo_button.pack(side="right", padx=(2, 12))
        self.undo_button = ui.button(head, "Undo", lambda: self.travel(False))
        self.undo_button.pack(side="right")

        self._build_publish()
        left = tk.Frame(self, bg=ui.BG)
        left.pack(side="left", fill="y")
        below = tk.Frame(left, bg=ui.BG)
        below.pack(side="bottom", fill="x")
        self.layers = LayerList(left, ui, self.kept.view, on_select=self.pick_row,
                                on_visibility=self.draw, on_lock=self.lock_changed)
        self.layers.pack(fill="both", expand=True)
        add = tk.Menubutton(below, text="Add  ▾", bg=ui.CARD, fg=ui.INK, takefocus=1, padx=10, pady=5,
                            activebackground=ui.ACTIVE, activeforeground=ui.ACCENT)
        self.add_menu = tk.Menu(add, tearoff=False)
        for group, title, kinds in GROUPS:
            sub = tk.Menu(self.add_menu, tearoff=False)
            for kind in kinds:
                sub.add_command(label=kind.replace("_", " ").capitalize(),
                                command=lambda g=group, k=kind: self.add(g, k))
            self.add_menu.add_cascade(label=title, menu=sub)
        add.configure(menu=self.add_menu)
        add.pack(fill="x", pady=(6, 2))
        row = tk.Frame(below, bg=ui.BG)
        row.pack(fill="x")
        self.copy_button = ui.button(row, "Duplicate", self.duplicate, pady=3)
        self.copy_button.pack(side="left", fill="x", expand=True, padx=(0, 2))
        self.remove_button = ui.button(row, "Remove", self.remove, pady=3)
        self.remove_button.pack(side="left", fill="x", expand=True)

        right = ScrollableFrame(self)
        right.pack(side="right", fill="y", padx=(10, 0))
        right._canvas.configure(width=300, bg=ui.CARD)
        self.fields = tk.Frame(right.interior, bg=ui.CARD, padx=10, pady=8)
        self.fields.pack(fill="both", expand=True)

        center = tk.Frame(self, bg=ui.BG)
        center.pack(side="left", fill="both", expand=True, padx=(10, 0))
        self.message = ui.label(center, "", color=ui.WARN, justify="left", wraplength=640)
        self.message.pack(side="bottom", fill="x")
        hint = ui.label(center, "Drag a part or marker to move it. Drag the corner to resize. Arrow keys move the "
                                "selection by 0.25 m.", color=ui.MUTED, size=9, justify="left")
        hint.pack(side="bottom", fill="x")
        hint.bind("<Configure>", lambda e: hint.configure(wraplength=max(120, e.width - 8)))
        views = tk.Frame(center, bg=ui.BG)
        views.pack(fill="both", expand=True)
        views.columnconfigure((0, 1), weight=1, uniform="view")
        views.rowconfigure(0, weight=1)
        self.plan = tk.Canvas(views, bg=ui.CARD, width=280, height=280, takefocus=1, highlightthickness=2,
                              highlightbackground=ui.BG, highlightcolor=ui.ACCENT)
        self.plan.grid(row=0, column=0, sticky="nsew", padx=(0, 5))
        self.view = tk.Canvas(views, bg=ui.STAGE_BG, width=280, height=280, highlightthickness=0)
        self.view.grid(row=0, column=1, sticky="nsew")
        ui.button(views, "Turn view", self.turn_view, pady=3).grid(row=1, column=1, sticky="e", pady=3)

        self.layers.tree.bind("<Delete>", lambda _e: self.remove())
        self.plan.bind("<Button-1>", self.press)
        self.plan.bind("<B1-Motion>", self.move)
        self.plan.bind("<ButtonRelease-1>", self.release)
        self.plan.bind("<Configure>", lambda _e: self.draw())
        self.view.bind("<Configure>", lambda _e: self.draw())
        for key, step in (("Left", (-1, 0)), ("Right", (1, 0)), ("Up", (0, -1)), ("Down", (0, 1))):
            self.plan.bind(f"<{key}>", lambda _e, s=step: self.nudge(*s))
        self.plan.bind("<Delete>", lambda _e: self.remove())
        for widget in (self.plan, self.layers.tree):
            widget.bind("<Control-z>", lambda _e: self.travel(False))
            widget.bind("<Control-y>", lambda _e: self.travel(True))

    def _build_publish(self):
        ui = self.ui
        bar = tk.Frame(self, bg=ui.CARD, padx=12, pady=8)
        bar.pack(side="bottom", fill="x", pady=(8, 0))
        row = tk.Frame(bar, bg=ui.CARD)
        row.pack(fill="x")
        ui.label(row, "Update kit" if self.doc.base else "Publish new kit", size=12, bold=True).pack(side="left")
        ui.label(row, "New version name" if self.doc.base else "Kit ID", color=ui.MUTED).pack(side="left", padx=(16, 6))
        self.slug = tk.StringVar(self)
        self.slug_entry = ttk.Entry(row, textvariable=self.slug, width=22)
        self.slug_entry.pack(side="left")
        self.publish_button = ui.button(row, "Publish", self.publish, primary=True)
        self.publish_button.pack(side="right")
        self.target = ui.label(row, "", color=ui.MUTED, size=9)
        self.target.pack(side="left", padx=10)
        self.changes = ui.label(bar, "", color=ui.INK, size=9, justify="left", wraplength=1100)
        self.changes.pack(fill="x", pady=(4, 0))
        self.accept_clearance = tk.BooleanVar(self)
        self.clearance_check = ttk.Checkbutton(bar, variable=self.accept_clearance, command=self.gate)
        self.swaps = {}
        self.swap_row = tk.Frame(bar, bg=ui.CARD)
        study = self.lab.drafts["Building"]
        placed = [(iid, row) for iid, row in instances(study)
                  if self.doc.base and row[2] == self.doc.base["piece_id"]]
        if placed:
            self.swap_row.pack(fill="x", pady=(4, 0))
            ui.label(self.swap_row, "Swap on the open building", color=ui.MUTED, size=9).pack(side="left", padx=(0, 6))
            for iid, (x, y, *_rest) in placed:
                self.swaps[iid] = tk.BooleanVar(self, iid == self.lab.kit_instance)
                ttk.Checkbutton(self.swap_row, text=f"{iid} (bay {x + 1}, {y + 1})",
                                variable=self.swaps[iid]).pack(side="left", padx=4)
        self.problem_list = tk.Listbox(bar, bg=ui.CARD, fg=ui.WARN, height=3, relief="flat", exportselection=False,
                                       highlightthickness=0, font=("Segoe UI", 9))
        self.problem_list.pack(fill="x", pady=(4, 0))
        self.problem_list.bind("<<ListboxSelect>>", self.pick_problem)
        self.slug.trace_add("write", lambda *_: self.gate())

    # ---- fields --------------------------------------------------------------------------

    def build_fields(self):
        self.pending.clear()
        section = self.focus_row.partition("#") if self.focus_row else ("", "", "")
        with self.reusing(self.fields):
            if section[0] != "fields":
                self._row_fields()
            self._kit_fields(section[2])

    def _finishes(self, first):
        return [(first, None)] + [(se.finish_label(m), m) for m in se.finish_choices()]

    def _row_fields(self):
        group, index = self.selected
        row = self.doc.rows(group)[index]
        edit = lambda changes: self.doc.edit_row(group, index, changes)
        locked = self.layers.lock_reason(self._key(group, index))

        def shift(changes):
            if reason := self.layers.lock_reason(self._key(group, index)):
                raise ValueError(reason)
            return edit(changes)
        if group == "parts":
            shape, size = next(iter(row["shape"].items()))
            self._heading(f"Part {index + 1}")
            self._choice(self.fields, "Shape", shape, [(s, s) for s in kd.SHAPES],
                         lambda new: edit({"shape": {new: {**kd.SHAPES[new], **{
                             k: v for k, v in size.items() if k in kd.SHAPES[new]}}}}))
            for key, value in {**kd.SHAPES[shape], **size}.items():
                title = kd.size_label(shape, key)
                if key == "axis":
                    self._choice(self.fields, title, value, [("Left to right", "X"), ("Front to back", "Y")],
                                 lambda v: edit({"size": {"axis": v}}))
                else:
                    self._entry(self.fields, title, value, lambda v, k=key: edit({"size": {k: v}}),
                                kind=int if key == "platforms" else float)
            self._choice(self.fields, "Finish", row.get("material"), self._finishes("Same as body"),
                         lambda v: edit({"material": v}))
        else:
            title = next(t for g, t, _ in GROUPS if g == group)
            kinds = next(k for g, _, k in GROUPS if g == group)
            self._heading(f"{title} {index + 1}")
            if id_key := kd.MARKER_ID.get(group):
                self._entry(self.fields, "ID", row.get(id_key), lambda v: edit({id_key: v}), kind=str)
            self._choice(self.fields, "Kind", row["kind"],
                         [(k.replace("_", " ").capitalize(), k) for k in kinds], lambda v: edit({"kind": v}))
            if group == "ports":
                self._choice(self.fields, "Faces", row["facing"], [(f, f) for f in (*ARROWS, "Up")],
                             lambda v: edit({"facing": v}))
                self._choice(self.fields, "Direction", row.get("direction"),
                             [(NOT_SET, None), ("Input", "input"), ("Output", "output"), ("Both", "bidirectional")],
                             lambda v: edit({"direction": v}))
                self._entry(self.fields, "Resource ID", row.get("resource_id"),
                            lambda v: edit({"resource_id": v}), kind=str, optional=True)
                for key, name in (("capacity_per_tick", "Capacity per tick"), ("clearance_m", "Clear space (m)")):
                    self._entry(self.fields, name, row.get(key), lambda v, k=key: edit({k: v}), optional=True)
                if note := self.doc.port_note(index):
                    self._note(self.fields, note, color=self.ui.WARN, size=9)
            elif group == "outlets":
                self._entry(self.fields, "Particles per second", row.get("particles_per_s"),
                            lambda v: edit({"particles_per_s": v}))
        place = "offset_m" if group == "parts" else "local_m"
        for axis, name in enumerate(("Across (m)", "Along (m)", "Above base (m)")):
            entry = self._entry(self.fields, name, row[place][axis],
                                lambda v, a=axis: shift({place: [v if i == a else n
                                                                 for i, n in enumerate(row[place])]}))
            if locked:
                entry.configure(state="disabled")
        if locked:
            self._note(self.fields, locked, color=self.ui.WARN, size=9, justify="left", wraplength=270)

    def _kit_fields(self, only=""):
        """The kit's own values: every section, or the one picked under Fields."""
        if only in ("", "placement"):
            self._placement_fields()
        if only in ("", "looks"):
            self._looks_fields()
        if only in ("", "simulation"):
            self._simulation_fields()

    def _placement_fields(self):
        doc, piece = self.doc, self.doc.piece
        w, d = piece["footprint_bays"]
        self._heading("Placement")
        held = self._resize_block()

        def resize(width, depth):
            if reason := self._resize_block():
                raise ValueError(reason)
            return doc.resize(width, depth)

        for entry in (
                self._entry(self.fields, "Width (bays)", w,
                            lambda v: resize(v, piece["footprint_bays"][1]), kind=int),
                self._entry(self.fields, "Depth (bays)", d,
                            lambda v: resize(piece["footprint_bays"][0], v), kind=int)):
            if held:
                entry.configure(state="disabled")
        if held:
            self._note(self.fields, held, color=self.ui.WARN, size=9, justify="left", wraplength=270)
        self._entry(self.fields, "Overall height (m)", piece["game_height_m"], lambda v: doc.set_field("game_height_m", v))
        self._action(self.fields, "Match height to parts", lambda: self.apply(doc.match_height))
        self._choice(self.fields, "Stands on", piece["mount"],
                     [("Ground", "Ground"), ("Roof", "Roof"), ("Ground or roof", "Either")],
                     lambda v: doc.set_field("mount", v))
        clearance = variants.CLEARANCE_OVERRIDE if doc.base else "studio_clearance_bays"
        self._entry(self.fields, "Clearance (bays)", piece.get(clearance), lambda v: doc.set_field(clearance, v),
                    kind=int, optional=True)
        if doc.base:
            self._note(self.fields, "Leave clearance empty to follow the building's recipe.", size=9,
                       color=self.ui.MUTED, justify="left", wraplength=270)

    def _looks_fields(self):
        doc, piece = self.doc, self.doc.piece
        self._heading("Looks")
        self._choice(self.fields, "Body finish", piece.get("material"), self._finishes("Plain colour"),
                     lambda v: doc.set_field("material", v))
        self._choice(self.fields, "Trim finish", piece.get("trim_material"), self._finishes("Plain colour"),
                     lambda v: doc.set_field("trim_material", v))
        self._note(self.fields, LOOKS_NOTE, size=9, color=self.ui.MUTED, justify="left", wraplength=270)
        self._choice(self.fields, "Breaks like", piece["damage"],
                     [("Open frame", "OpenFrame"), ("Pressure vessel", "PressureVessel"), ("Tank", "Tank"),
                      ("Building", "Building")], lambda v: doc.set_field("damage", v))

    def _simulation_fields(self):
        doc, piece = self.doc, self.doc.piece
        self._heading("Simulation", "These numbers change play once a building using this kit is published.")
        for key, name, kind in SIMULATION:
            self._entry(self.fields, name, piece.get(key), lambda v, k=key: doc.set_field(k, v),
                        kind=kind, optional=True)

    # ---- editing -------------------------------------------------------------------------

    def apply(self, action):
        """Run one edit, then show the result or the reason it was refused."""
        self.doc.seal()
        try:
            result = action()
        except ValueError as err:
            self.message.configure(text=str(err))
            return None
        self.message.configure(text="")
        # A field that is losing focus must finish its event before the panel is rebuilt.
        self.after_idle(self.refresh)
        return result

    def add(self, group, kind):
        if self.flush():
            index = self.apply(lambda: self.doc.add(group, kind))
            if index is not None:
                self.selected, self.focus_row = (group, index), None

    def duplicate(self):
        if self._one_row() and self.flush():
            group, index = self.selected
            new = self.apply(lambda: self.doc.duplicate(group, index))
            if new is not None:
                self.selected = (group, new)

    def remove(self):
        if not self._one_row():
            return
        group, index = self.selected
        if reason := self.layers.lock_reason(self._key(group, index)):
            self.message.configure(text=reason)
            return
        self.pending.clear()
        self.apply(lambda: self.doc.remove(group, index))

    def travel(self, redo):
        self.pending.clear()
        self.apply(self.doc.redo if redo else self.doc.undo)

    def nudge(self, dx, dy):
        if not self._one_row():
            return "break"
        group, index = self.selected
        key = self._key(group, index)
        reason = self.layers.lock_reason(key) or (
            "Hidden: show it in the list before moving it." if self.layers.hidden(key) else "")
        if reason:
            self.message.configure(text=reason)
            return "break"
        x, y, _ = self.doc.rows(group)[index]["offset_m" if group == "parts" else "local_m"]
        if self.flush():
            self.doc.move(group, index, x + dx * .25, y + dy * .25, merge=("nudge", group, index))
            self.refresh()
        return "break"

    def turn_view(self):
        self.turn = (self.turn + 1) % 4
        self.draw()

    def select(self, group, index):
        if ((group, index) != self.selected or self.focus_row) and self.flush():
            self.selected, self.focus_row = (group, index), None
            self.message.configure(text="")
            self.refresh()

    def pick_row(self, key):
        """The list highlight moved to a part, a marker, a group or a field section."""
        if key in self.where:
            self.select(*self.where[key])
        elif self.flush():
            self.focus_row = key
            self.message.configure(text="")
            self.refresh()
            return
        if not self.focus_row and self.where.get(key) != self.selected:
            self.layers.select(self._key(*self.selected))

    def pick_problem(self, _event):
        picked = self.problem_list.curselection()
        if picked and picked[0] < len(self.problems) and self.problems[picked[0]].group:
            self.select(self.problems[picked[0]].group, self.problems[picked[0]].index)

    # ---- layers --------------------------------------------------------------------------

    def _key(self, group, index):
        """The list key of a part or marker. It follows the row through edits."""
        return self.kept.ids.keys(group, self.doc.rows(group))[index]

    def _fill_layers(self):
        rows, self.where = [], {}
        for group, title, _ in GROUPS:
            items = self.doc.rows(group)
            rows.append(Row(group, title))
            for i, (key, item) in enumerate(zip(self.kept.ids.keys(group, items), items)):
                if group == "parts":
                    name = next(iter(item["shape"]))
                    rgb = se.finish_rgb(item.get("material") or self.doc.piece.get("material"))
                    colour = "#%02x%02x%02x" % tuple(rgb)
                else:
                    name = item.get(kd.MARKER_ID.get(group, "")) or item["kind"]
                    colour = MARKER_COLOURS[group]
                rows.append(Row(key, f"{i + 1}   {name}", group, colour))
                self.where[key] = (group, i)
        rows.append(Row("fields", "Fields", show=False, lock=False, only=False))
        rows += [Row(f"fields#{key}", title, "fields", show=False, lock=False, only=False) for key, title in FIELD_ROWS]
        self.layers.set_rows(rows, self.focus_row or self._key(*self.selected))

    def _shown(self, group):
        """``(index, row)`` of the rows the previews draw."""
        rows = self.doc.rows(group)
        keys = self.kept.ids.keys(group, rows)
        return [(i, row) for i, row in enumerate(rows) if not self.layers.hidden(keys[i])]

    def _resize_block(self):
        """Resizing recentres everything, so one locked row holds the footprint."""
        if any(self.layers.locked(key) for key in self.where):
            return "Locked rows would move. Unlock them to change the footprint."
        return ""

    def _one_row(self):
        if not self.focus_row:
            return True
        self.message.configure(text="Pick one part or marker in the list first.")
        return False

    def lock_changed(self):
        if self.flush():
            self.message.configure(text="")
            self.refresh()

    # ---- plan ----------------------------------------------------------------------------

    def _frame(self):
        """Pixels per metre and the plan origin. Held still during a drag."""
        if self.drag and "frame" in self.drag:
            return self.drag["frame"]
        w, d = self.doc.piece["footprint_bays"]
        width, height = _size(self.plan)
        scale = min(width / ((w + 2) * pk.BAY_M), height / ((d + 2) * pk.BAY_M))
        return scale, (width - scale * w * pk.BAY_M) / 2, (height - scale * d * pk.BAY_M) / 2

    def _hit(self, px, py):
        """The row under the pointer. The selected row wins where several overlap."""
        scale, ox, oy = self._frame()
        near, inside = [], []
        for group in MARKER_COLOURS:
            for i, row in self._shown(group):
                x, y, _ = row["local_m"]
                gap = max(abs(ox + x * scale - px), abs(oy + y * scale - py))
                if gap <= 7:
                    near.append((gap, (group, i)))
        x, y = (px - ox) / scale, (py - oy) / scale
        for i, part in self._shown("parts"):
            x0, y0, x1, y1, _ = pk.shape_extent(part["shape"], tuple(part["offset_m"]))
            if x0 <= x <= x1 and y0 <= y <= y1:
                inside.append(((x1 - x0) * (y1 - y0), ("parts", i)))
        if self.selected in [row for _, row in near + inside]:
            return self.selected
        return min(near or inside)[1] if near or inside else None

    def press(self, event):
        self.plan.focus_set()
        if not self.flush():
            return
        frame = scale, ox, oy = self._frame()
        w, d = self.doc.piece["footprint_bays"]
        if abs(ox + w * pk.BAY_M * scale - event.x) <= 8 and abs(oy + d * pk.BAY_M * scale - event.y) <= 8:
            if reason := self._resize_block():
                self.message.configure(text=reason)
                return
            self.doc.seal()
            self.drag = dict(frame=frame, corner=True)
            return
        hit = self._hit(event.x, event.y)
        if not hit:
            return
        self.select(*hit)
        if reason := self.layers.lock_reason(self._key(*hit)):
            self.message.configure(text=reason)
            return
        x, y, _ = self.doc.rows(hit[0])[hit[1]]["offset_m" if hit[0] == "parts" else "local_m"]
        self.doc.seal()
        self.drag = dict(frame=frame, row=hit, grab=(x - (event.x - ox) / scale, y - (event.y - oy) / scale))

    def move(self, event):
        if not self.drag:
            return
        scale, ox, oy = self.drag["frame"]
        x, y = (event.x - ox) / scale, (event.y - oy) / scale
        if "corner" in self.drag:
            size = [min(variants.MAX_BAYS, max(1, round(n / pk.BAY_M))) for n in (x, y)]
            try:
                self.doc.resize(*size)
            except ValueError as err:
                self.message.configure(text=str(err))
                return
        else:
            gx, gy = self.drag["grab"]
            snap = lambda n: round(n * 4) / 4
            self.doc.move(*self.drag["row"], snap(x + gx), snap(y + gy), merge="drag")
        self.draw()

    def release(self, _event):
        if self.drag:
            self.drag = None
            self.doc.seal()
            self.refresh()

    def draw(self, *_):
        canvas, ui, piece = self.plan, self.ui, self.doc.piece
        canvas.delete("all")
        scale, ox, oy = self._frame()
        px, py = (lambda x: ox + x * scale), (lambda y: oy + y * scale)
        w, d = (n * pk.BAY_M for n in piece["footprint_bays"])
        canvas.create_rectangle(px(0), py(0), px(w), py(d), fill=ui.ACTIVE, outline=ui.ACCENT, width=2)
        for i in range(1, piece["footprint_bays"][0]):
            canvas.create_line(px(i * pk.BAY_M), py(0), px(i * pk.BAY_M), py(d), fill=ui.CARD)
        for i in range(1, piece["footprint_bays"][1]):
            canvas.create_line(px(0), py(i * pk.BAY_M), px(w), py(i * pk.BAY_M), fill=ui.CARD)
        radius = se.clearance_rule(piece, None)[0]
        if type(radius) is int and radius > 0:
            r = radius * pk.BAY_M
            canvas.create_rectangle(px(-r), py(-r), px(w + r), py(d + r), outline=CLEARANCE_COLOUR, dash=(4, 3))
        try:
            tops = [(pk.shape_extent(part["shape"], tuple(part["offset_m"])), i, part)
                    for i, part in self._shown("parts")]
        except (TypeError, KeyError):
            tops = []
        for (x0, y0, x1, y1, _), i, part in sorted(tops, key=lambda row: row[0][4]):
            shape = next(iter(part["shape"]))
            chosen = self.selected == ("parts", i)
            fits = x0 >= -.01 and y0 >= -.01 and x1 <= w + .01 and y1 <= d + .01
            make = canvas.create_rectangle if shape in ("Box", "Lattice", "Drum") else canvas.create_oval
            rgb = se.finish_rgb(part.get("material") or piece.get("material"))
            make(px(x0), py(y0), px(x1), py(y1), fill="#%02x%02x%02x" % tuple(rgb),
                 outline=ui.ACCENT if chosen else ui.WARN if not fits else ui.BG, width=3 if chosen else 2 if not fits else 1)
        for group, colour in MARKER_COLOURS.items():
            for i, row in self._shown(group):
                x, y = px(row["local_m"][0]), py(row["local_m"][1])
                dx, dy = ARROWS.get(row.get("facing"), (0, 0))
                if dx or dy:
                    canvas.create_line(x, y, x + 16 * dx, y + 16 * dy, fill=colour, arrow="last", width=2)
                size = 6 if self.selected == (group, i) else 4
                canvas.create_oval(x - size, y - size, x + size, y + size, fill=colour,
                                   outline=ui.INK if size == 6 else ui.BG, width=2 if size == 6 else 1)
        canvas.create_rectangle(px(w) - 5, py(d) - 5, px(w) + 5, py(d) + 5, fill=ui.ACCENT, outline=ui.BG)
        try:
            seen = dict(piece, primitive={"Group": [part for _, part in self._shown("parts")]},
                        **{group: [row for _, row in self._shown(group)] for group in MARKER_COLOURS})
            draw_piece(self.view, seen, self.turn)
        except (TypeError, KeyError, ZeroDivisionError, OverflowError):
            self.view.delete("all")
            self.view.create_text(12, 12, anchor="nw", fill=ui.WARN, text="Fix the marked part to see it in 3D.")

    # ---- state ---------------------------------------------------------------------------

    def refresh(self):
        if not self.winfo_exists():
            return
        group, index = self.selected
        count = len(self.doc.rows(group))
        self.selected = (group, min(index, count - 1)) if count else ("parts", 0)
        self._fill_layers()
        self.build_fields()
        self.draw()
        self.problems = self.doc.problems(self.kits)
        self.problem_list.delete(0, "end")
        self.problem_list.insert("end", *(p.text for p in self.problems))
        self.changes.configure(text="Changes: " + ("   ·   ".join(self.doc.changes()) or "none yet")
                               if self.doc.base else f"New kit in the {self.doc.family} family.")
        source = f"from {se.piece_label(self.doc.base['piece_id'])}" if self.doc.base else "new kit"
        self.title.configure(text=f"{self.doc.name or 'Unsaved draft'}{' *' if self.doc.dirty else ''}   ·   {source}")
        for item, on in ((self.undo_button, self.doc.can_undo), (self.redo_button, self.doc.can_redo),
                         (self.copy_button, not self.focus_row),
                         (self.remove_button, not self.focus_row
                          and not self.layers.locked(self._key(*self.selected))
                          and (self.selected[0] != "parts" or len(self.doc.parts()) > 1))):
            item.configure(state="normal" if on else "disabled")
        self.gate()

    def gate(self):
        """Enable publishing, or say what is missing."""
        slug = self.slug.get().strip()
        conflicts = self.doc.clearance_conflicts(self.kits)
        if conflicts:
            self.clearance_check.configure(text="Allow less clearance than the recipe: " + "; ".join(conflicts))
            self.clearance_check.pack(fill="x", before=self.problem_list)
        else:
            self.accept_clearance.set(False)
            self.clearance_check.pack_forget()
        taken = {p["piece_id"] for kit in self.kits.values() for p in kit["pieces"]}
        if self.problems:
            reason = "Fix the problems below first."
        elif self.doc.base and self.doc.piece == self.doc.base:
            reason = "Change something to publish a new version."
        elif not slug:
            reason = "Enter a name to publish."
        elif not variants._SLUG.fullmatch(slug):
            reason = "Use lowercase letters, digits and underscores, starting with a letter."
        elif self.doc.target_id(slug) in taken:
            reason = f"{self.doc.target_id(slug)} already exists."
        elif conflicts and not self.accept_clearance.get():
            reason = "Confirm the smaller clearance first."
        else:
            reason = ""
        self.target.configure(text=reason or f"Creates {self.doc.target_id(slug)}")
        self.publish_button.configure(state="disabled" if reason else "normal")

    def save(self) -> bool:
        if not self.flush():
            return False
        try:
            self.doc.save_draft(self.name.get())
        except (OSError, ValueError) as err:
            self.message.configure(text=f"Draft not saved. {err}")
            return False
        self.refresh()
        self.message.configure(text="Draft saved.")
        return True

    def leave(self):
        if confirm_leave(self.lab):
            self.lab.kit_doc = self.lab.kit_instance = None
            open_kits(self.lab)

    def publish(self):
        if not self.flush():
            return
        self.refresh()
        if str(self.publish_button.cget("state")) == "disabled":
            return
        slug, chosen = self.slug.get().strip(), [iid for iid, on in self.swaps.items() if on.get()]
        try:
            pid = self.doc.publish(slug)
        except (OSError, ValueError) as err:
            self.message.configure(text=f"Not published. {err}")
            return
        swapped, refused = self.swap(pid, chosen)
        lines = [f"Published {pid}."]
        if swapped:
            lines.append(f"Swapped {', '.join(swapped)}. Undo on the plan restores them together.")
        lines += refused
        # Continue from the published kit, so the next update follows it.
        name, path = self.doc.name, self.doc.path
        self.lab.kit_doc = kd.KitDocument.from_kit(se.library()[0], pid)
        self.lab.kit_doc.path, self.lab.kit_doc.name = path, name
        self.lab.kit_doc._saved = (self.lab.kit_doc.piece, name)
        self.kept.doc = self.lab.kit_doc  # the same kit goes on, so the view stays
        self.lab.kit_instance = None
        page = open_kits(self.lab)
        page.message.configure(text="\n".join(lines))

    def swap(self, pid, chosen):
        """Replace the chosen placed pieces as one undo step. Refusals leave that piece alone."""
        study, swapped, refused = self.lab.drafts["Building"], [], []
        for iid in chosen:
            try:
                study, _ = eb.replace_with_variant(study, iid, pid, expected_piece_id=self.doc.base["piece_id"])
                swapped.append(iid)
            except (ValueError, KeyError) as err:
                refused.append(f"{iid} was not swapped: {err}")
        if swapped and self.lab.commit_page(study) is False:
            swapped, refused = [], [*refused, "Nothing was swapped: the plan's Equipment layer is locked."]
        return swapped, refused
