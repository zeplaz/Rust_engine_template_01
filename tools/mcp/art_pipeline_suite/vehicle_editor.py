"""Studio page for the game's vehicles: one page with Shape, Role, Check and Sheets views.

View layer over ``vehicle_document.VehicleDocument``. Open documents live on the lab, so unsaved edits and
undo survive a visit to another page. Only ``publish`` writes the files the game loads.
The parts tree, inspector, picture and publishing live in their own ``vehicle_*`` modules.
"""
from __future__ import annotations

import re
import tkinter as tk
from copy import deepcopy
from tkinter import messagebox, ttk
from types import SimpleNamespace

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_tree as vt

from .layer_list import LayerView
from .scrollable import ScrollableFrame
from .studio_fields import FieldPage
from .vehicle_handles import Handles
from .vehicle_inspector import Inspector
from .vehicle_parts_panel import PartsPanel
from .vehicle_picture import FACINGS, SIDE, STATES, Picture
from .vehicle_publish import Publishing

SECTION = "Vehicles"
VIEWS = (("3D shape", "1 Shape"), ("Role", "2 Role"), ("Check", "3 Check"), ("Sprite sheets", "Sheets"))
# Window width from which the list shows and every section is open, and below which buttons fold.
WIDE_PX, NARROW_PX, SHORT_PX = 1500, 1100, 700
COLUMNS = {"wide": (300, 380), "mid": (256, 320), "narrow": (232, 280)}
LOAD_ERRORS = (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError)


def names(family: str) -> str:
    return {"aa_01": "Anti-air", "bus_01": "Bus", "civ_truck_01": "Civilian truck", "ifv_01": "Infantry vehicle",
            "mbt_01": "Battle tank", "recon_01": "Recon car", "spg_01": "Self-propelled gun",
            "train_engine_01": "Train engine", "train_wagon_01": "Train wagon",
            "tanker_01": "Fuel tanker", "ural_01": "Ural truck"}.get(family, vd.label(family))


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
    """Offer to keep edited vehicles and roles as drafts. True when it is safe to close."""
    page, docs = getattr(lab, "vehicle_page", None), getattr(lab, "vehicle_docs", {})
    if page is not None and page.winfo_exists() and not page.flush():
        return messagebox.askyesno("Unfinished value", "A field holds a value that cannot be used. Leave without it?",
                                   parent=lab)
    edited = [doc for doc in docs.values() if doc.dirty]
    roles = getattr(lab, "role_doc", None)
    what = [names(d.family) for d in edited]
    if roles is not None and roles.dirty:
        edited.append(roles)
        what.append("vehicle roles")
    if not edited:
        return True
    choice = messagebox.askyesnocancel("Unsaved vehicles", f"Keep drafts of {', '.join(what)}?", parent=lab)
    if not choice:
        return choice is False
    try:
        for doc in edited:
            doc.save_draft()
    except OSError as err:
        messagebox.showerror("Draft not saved", str(err), parent=lab)
        return False
    return True


def vehicle_link_rows(lab, found: list[str]) -> list[tuple]:
    """Popup rows that open each vehicle named in what ``MaterialLibrary.users`` found."""
    drafts = vd.drafts_root().name
    open_names = {f"Open {names(family)}": family for family in vd.families()}
    hits = [open_names.get(text) or (m[1] if (m := re.search(rf"(?:vehicles/grammar|{drafts})/(\w+)\.(?:ron|json)$",
                                                             text)) else None) for text in found]
    return [(f"Go to {names(f)}", lambda f=f: open_vehicles(lab, f), False) for f in dict.fromkeys(hits) if f]


def open_vehicles(lab, family=None):
    for name in ("vehicle_docs", "vehicle_views", "vehicle_folds"):
        if not hasattr(lab, name):
            setattr(lab, name, {})
    lab.vehicle_previous = getattr(lab, "vehicle_previous", None)
    lab.show_section(SECTION)
    lab.vehicle_page = VehiclePage(lab.page, lab, family)
    lab.vehicle_page.pack(fill="both", expand=True)
    return lab.vehicle_page


def _locked_change(before: dict, after: dict, ref: vt.Ref) -> bool:
    """Whether an edit would alter what a locked row stands for."""
    if ref.kind == "part":
        return before.get(ref.name) != after.get(ref.name)
    rows = [{r["name"]: r for r in data.get("implements") or []} for data in (before, after)]
    old, new = rows[0][ref.name], rows[1].get(ref.name)
    if new is None:
        return True
    if ref.kind == "box":
        return old["parts"][ref.index] not in new["parts"]
    keys = ("pivot_m", "rest_deg", "range_deg", "parts")
    return any(old[k] != new[k] for k in keys)


class VehiclePage(Picture, Inspector, Publishing, FieldPage):
    """Vehicle list and parts tree on the left, the picture in the middle, the selection's numbers right."""

    def __init__(self, parent, lab, family=None):
        from . import design_lab as ui

        super().__init__(parent, bg=ui.BG)
        self.lab, self.ui, self.docs = lab, ui, lab.vehicle_docs
        self.family = family or getattr(lab, "vehicle_picked", None) or "civ_truck_01"
        self.pending, self.rows, self.tree_rows, self.swatches, self.sections = {}, [], {}, {}, {}
        self.doc, self.view_state, self.pick_ref, self.point, self.facing = None, None, None, "headlights", 3
        self._materials = None
        self.failed, self.open_error, self.role_error, self.kept, self.broken = "", "", "", set(), set()
        self.poser = self.role_panel = self.checks = self.popup = self.primary = self.role_scroll = None
        self.size_class, self.short, self.field_wrap, self._check_job = "mid", False, 280, None
        self.unit = 1.0  # text size against 100 percent
        self.state = tk.StringVar(self, "Empty")
        self.view = tk.StringVar(self, "3D shape")
        self.sheet = tk.StringVar(self)
        self.init_picture()
        self._problems = (None, [])
        self.role_doc = self.open_roles()
        self._build()
        self.open(self.family)
        self.bind("<Configure>", lambda _e: self.relayout(), add="+")
        self.bind("<Destroy>", lambda e: e.widget is self and self.cancel_jobs(), add="+")

    @property
    def layers(self):
        return self.parts.list

    # ---- selection -----------------------------------------------------------------------

    def ref(self) -> vt.Ref | None:
        row = self.tree_rows.get(self.view_state.sel) if self.view_state else None
        return row.ref if row else None

    @property
    def part(self) -> str:
        """The selected fixed part by name, else the tree key of what is selected."""
        sel = self.view_state.sel
        return sel.removeprefix("part:")

    @part.setter
    def part(self, value: str):
        self.view_state.sel = f"part:{value}" if value in vd.PARTS else value

    def select(self, key: str):
        if not self.flush():
            self.layers.select(self.view_state.sel)
            return
        self.view_state.sel = key
        if key.startswith("point:"):
            self.point = key.removeprefix("point:")
        if key in self.tree_rows:
            self.layers.select(key)
        self.parts.refresh_buttons()
        self.build_fields()
        self.load_pose()
        self.draw()
        self._tag_keys(self)

    # ---- building ------------------------------------------------------------------------

    def button(self, parent, title, action, **kw):
        button = self.ui.button(parent, title, action, **kw)
        button.configure(highlightthickness=2, takefocus=1)
        button.bind("<Return>", lambda _e: button.invoke())
        return button

    def _build(self):
        ui = self.ui
        bar = self.bar = tk.Frame(self, bg=ui.BG)
        bar.pack(fill="x", pady=(0, 6))
        actions = tk.Frame(bar, bg=ui.BG)
        actions.pack(side="right")
        self.buttons = {}
        for name, title, action in (
                ("Undo", "Undo", lambda: self.travel(False)), ("Redo", "Redo", lambda: self.travel(True)),
                ("Discard changes…", "Discard…", self.discard), ("Save draft", "Save draft", self.save_draft),
                ("Publish to game…", "Publish…", self.press_publish)):
            self.buttons[name] = self.button(actions, title, action, padx=8, pady=4)
            self.buttons[name].pack(side="left", padx=(4, 0))
        self.more = self.button(actions, "More ▾", self.more_menu, padx=8, pady=4)
        views = tk.Frame(bar, bg=ui.BG)
        views.pack(side="right", padx=10)
        self.view_buttons = {}
        for value, title in VIEWS:
            made = tk.Radiobutton(views, text=title, value=value, variable=self.view, command=self.show_view,
                                  indicatoron=False, bg=ui.CARD, fg=ui.INK, selectcolor=ui.ACTIVE, bd=0,
                                  activebackground=ui.CARD_PRESSED, activeforeground=ui.INK, padx=8, pady=4,
                                  highlightthickness=2, highlightbackground=ui.BG, highlightcolor=ui.ACCENT)
            made.bind("<Return>", lambda e: e.widget.invoke())
            made.pack(side="left", padx=(0, 2))
            self.view_buttons[value] = made
        heading = tk.Frame(bar, bg=ui.BG)
        heading.pack(side="left", fill="x", expand=True)
        self.title = ui.label(heading, "", size=14, bold=True)
        self.title.pack(fill="x")
        self.state_line = ui.label(heading, "", size=9, color=ui.MUTED)
        self.state_line.pack(fill="x")

        self.banner_bar = tk.Frame(self, bg=ui.CARD)
        self.banner_buttons = {}
        self.body = tk.Frame(self, bg=ui.BG)
        self.body.pack(fill="both", expand=True)
        self.message = ui.label(self, "", color=ui.WARN, justify="left", wraplength=900)
        self.message.pack(side="bottom", fill="x", pady=(4, 0), before=self.body)
        self._build_left()
        self._build_center()

        self.right = tk.Frame(self.body, bg=ui.CARD)
        self.right.pack_propagate(False)
        scroll = ScrollableFrame(self.right)
        scroll.pack(fill="both", expand=True)
        scroll._canvas.configure(bg=ui.CARD)
        self.fields = tk.Frame(scroll.interior, bg=ui.CARD, padx=10, pady=8)
        self.fields.pack(fill="both", expand=True)
        self.wide = tk.Frame(self.body, bg=ui.BG)

        self.keys_tag = f"VehiclePage{id(self)}"
        for sequence, action in (("<Control-z>", lambda: self.travel(False)), ("<Control-y>", lambda: self.travel(True)),
                                 ("<Control-s>", self.save_draft), ("<Control-p>", self.press_publish),
                                 ("<F6>", self.next_area),
                                 *((f"<Alt-Key-{i}>", lambda v=v: self.go(v)) for i, (v, _) in enumerate(VIEWS, 1))):
            self.bind_class(self.keys_tag, sequence, lambda _e, run=action: (run(), "break")[1])

    def _build_left(self):
        ui = self.ui
        self.left = tk.Frame(self.body, bg=ui.BG)
        self.left.pack_propagate(False)
        self.left.pack(side="left", fill="y")
        self.families = vd.families()
        choose = self.choose = tk.Frame(self.left, bg=ui.BG)
        choose.pack(fill="x")
        self.listing = tk.Listbox(choose, bg=ui.CARD, fg=ui.INK, selectbackground=ui.INK, selectforeground=ui.BG,
                                  exportselection=False, highlightthickness=2, highlightbackground=ui.BG,
                                  highlightcolor=ui.ACCENT, borderwidth=0, height=7, font=("Segoe UI", 11),
                                  activestyle="none")
        self.listing.bind("<<ListboxSelect>>", self.pick)
        self.picker = ttk.Combobox(choose, state="readonly", width=16)
        self.picker.bind("<<ComboboxSelected>>", self.pick)
        self.copy_button = self.button(choose, "Copy vehicle…", self.copy_menu, pady=3)
        self.button(self.left, "Equipment...", self.equipment, pady=4).pack(side="bottom", fill="x", pady=3)
        from .sheet_review_window import new_art_button
        new_art_button(self.left, self.button).pack(side="bottom", fill="x", pady=(6, 0))
        self.parts = PartsPanel(self.left, self)
        self.parts.pack(fill="both", expand=True, pady=(6, 0))

    def equipment(self):
        from rust_engine_mcp.vehicle_equipment import KITS, fit
        if not (self.doc and self.flush()):
            return
        win = tk.Toplevel(self)
        win.title("Vehicle equipment")
        win.transient(self.winfo_toplevel())
        frame = ttk.Frame(win, padding=16)
        frame.pack(fill="both", expand=True)
        data = self.doc.value
        variant = self.family if self.family.endswith("_refit") else self.family + "_refit"
        ttk.Label(frame, text=f"{self.family}   /   Equipment", font=("Segoe UI", 13, "bold")).grid(
            row=0, columnspan=2, sticky="w", pady=(0, 10))
        boxes = {}
        for i, (slot, options) in enumerate(KITS.items(), 1):
            if slot == "Barrel" and not data.get("barrel"):
                continue
            current = next((r["name"].split("_")[-1].title() for r in data.get("implements", [])
                            if r["name"].startswith("kit_" + slot.lower() + "_")), "as built")
            if slot == "Running gear":
                current = "Tracks" if data.get("tracks") else str((data.get("wheels") or {}).get("count", 0)) + " wheels"
            ttk.Label(frame, text=slot).grid(row=i, column=0, sticky="w", padx=(0, 14))
            box = boxes[slot] = ttk.Combobox(frame, state="readonly", values=["Keep " + current, *options], width=24)
            box.current(0)
            box.grid(row=i, column=1, sticky="ew", pady=4)
        ttk.Label(frame, wraplength=310, text=f"Apply changes to this draft in one undo step. For the researched "
                  f"3D model, edit and publish {variant}. Equipment shapes do not set combat stats.").grid(
                      row=6, columnspan=2, sticky="w", pady=12)

        def accept():
            selected = {k: b.get() for k, b in boxes.items() if b.current() > 0}
            win.destroy()
            if selected:
                self.apply(lambda: fit(self.doc, selected))

        ttk.Button(frame, text="Cancel", command=win.destroy).grid(row=7, column=0)
        ttk.Button(frame, text="Apply to draft", command=accept).grid(row=7, column=1, sticky="e")
        win.bind("<Escape>", lambda _: win.destroy())
        win.grab_set()

    def _build_center(self):
        ui = self.ui
        center = self.center = tk.Frame(self.body, bg=ui.BG)
        center.pack(side="left", fill="both", expand=True, padx=(10, 10))
        bar = tk.Frame(center, bg=ui.BG)
        bar.pack(fill="x", pady=(0, 4))
        self.state_box = ttk.Combobox(bar, textvariable=self.state, values=list(STATES), state="readonly", width=14)
        self.state_box.bind("<<ComboboxSelected>>", lambda _e: self.draw())
        self.sheet_box = ttk.Combobox(bar, textvariable=self.sheet, state="readonly", width=30)
        self.sheet_box.bind("<<ComboboxSelected>>", lambda _e: self.draw())
        turns = tk.Frame(bar, bg=ui.BG)
        turns.pack(side="right")
        for title, action in (("◂", lambda: self.turn(-1)), ("▸", lambda: self.turn(1)),
                              ("Side view", lambda: self.face(SIDE))):
            self.button(turns, title, action, padx=8, pady=1).pack(side="left", padx=(4, 0))
        self.canvas = tk.Canvas(center, bg=ui.CARD, width=200, height=120)
        # Bound before the handles' keys, so a nudge never lands in a sweeping pose.
        self.canvas.bind("<KeyPress>", lambda _e: self.poser and self.poser.stop() and None, add="+")
        self.handles = Handles(self.canvas, on_preview=self.drag_preview, on_commit=self.drag_commit,
                               on_cancel=self.drag_cancel, on_click=self.click_at)
        self.note = ui.label(center, "", color=ui.MUTED, size=9, justify="left", wraplength=620)
        self.note.pack(side="bottom", fill="x", pady=(4, 0))
        center.bind("<Configure>", lambda e: self.note.configure(wraplength=max(200, e.width - 8)), add="+")
        self.angles_row = tk.Frame(center, bg=ui.BG)
        self.angles = tk.Canvas(center, bg=ui.CARD, width=200, height=66, highlightthickness=1, takefocus=1,
                                highlightbackground=ui.CARD, highlightcolor=ui.ACCENT)
        self.angles.pack(side="bottom", fill="x", pady=(4, 0))
        self.angles_row.pack(side="bottom", fill="x")
        self.canvas.pack(fill="both", expand=True)
        self.canvas.bind("<Configure>", self.canvas_resized)
        self.canvas.bind("<Button-1>", self.pick_part, add="+")
        for sequence, action in (("<bracketleft>", lambda: self.turn(-1)), ("<bracketright>", lambda: self.turn(1)),
                                 ("<n>", lambda: self.step_part(1)), ("<p>", lambda: self.step_part(-1))):
            self.canvas.bind(sequence, lambda _e, run=action: run())
        self.angles.bind("<Button-1>", self.pick_facing)
        self.angles.bind("<Left>", lambda _e: self.turn(-1))
        self.angles.bind("<Right>", lambda _e: self.turn(1))

    def _tag_keys(self, widget):
        """The page's shortcuts work from every control on it."""
        tags = widget.bindtags()
        if self.keys_tag not in tags:
            widget.bindtags((self.keys_tag, *tags))
        for child in widget.winfo_children():
            self._tag_keys(child)

    def next_area(self):
        areas = [self.buttons["Publish to game…"], self.listing if self.listing.winfo_ismapped() else self.picker,
                 self.layers.tree, self.canvas, self.fields]
        now = self.focus_get()
        at = next((i for i, area in enumerate(areas) if now is not None and str(now).startswith(str(area))), -1)
        for step in range(1, len(areas) + 1):
            area = areas[(at + step) % len(areas)]
            if area is self.fields:
                area = next(_focusable(area), None)
            if area is not None and area.winfo_ismapped() and str(area.cget("takefocus")) != "0":
                area.focus_set()
                return

    def more_menu(self):
        from .studio_shell import open_popup

        rows = [(title, self.buttons[name].invoke, False) for name, title in
                (("Undo", "Undo"), ("Redo", "Redo"), ("Discard changes…", "Discard…"), ("Save draft", "Save draft"))
                if str(self.buttons[name].cget("state")) != "disabled"]
        return open_popup(self.more, rows or [("Nothing to undo or save", lambda: None, False)])

    def relayout(self):
        """Fold by window size: the list to a drop-down, then buttons under More, then the eight angles."""
        top = self.winfo_toplevel()
        width, height = top.winfo_width(), top.winfo_height()
        if width <= 1:
            return
        unit = self.unit = max(1.0, self.winfo_fpixels("1i") / 96)
        size = "wide" if width / unit >= WIDE_PX else "narrow" if width / unit < NARROW_PX else "mid"
        short = height / unit < SHORT_PX
        if (size, short) == (self.size_class, self.short) and self.copy_button.winfo_manager():
            return
        changed = size != self.size_class
        self.size_class, self.short = size, short
        self._place_columns()
        if changed and self.flush():
            self.build_fields()
            self.load_pose()
            self._tag_keys(self)

    def _place_columns(self):
        size = self.size_class
        left, right = COLUMNS[size]
        # The side columns grow with the text, but leave the picture two fifths of the window.
        grow = max(1.0, min(self.unit, 0.6 * self.winfo_toplevel().winfo_width() / (left + right)))
        left, right = round(left * grow), round(right * grow)
        self.field_wrap = right - round(40 * grow)
        self.parts.fit(left, self.unit, self.short)
        self.left.configure(width=left)
        self.right.configure(width=right)
        for widget in (self.listing, self.picker, self.copy_button):
            widget.pack_forget()
        (self.listing if size == "wide" else self.picker).pack(fill="x")
        self.copy_button.pack(fill="x", pady=(4, 0))
        folded = ("Undo", "Redo", "Discard changes…", "Save draft")
        for button in (*self.buttons.values(), self.more):
            button.pack_forget()
        for name, button in self.buttons.items():
            if not (size == "narrow" and name in folded):
                button.pack(side="left", padx=(4, 0))
        if size == "narrow":
            self.more.pack(side="left", padx=(4, 0))
        if self.short:
            self.angles.pack_forget()
        elif not self.angles.winfo_manager():
            self.angles.pack(side="bottom", fill="x", pady=(4, 0), before=self.angles_row)

    # ---- vehicle -------------------------------------------------------------------------

    def open(self, family):
        if family != self.family:
            self.lab.vehicle_previous = self.family
        self.family = self.lab.vehicle_picked = family
        self.failed, self.preview, self.open_error = "", None, ""
        self._materials = None
        self.handles.cancel()
        if self.poser:
            self.poser.load(None)
        self.message.configure(text="")
        self.view_state = self.lab.vehicle_views.get(family)
        if self.view_state is None:
            self.view_state = self.lab.vehicle_views[family] = SimpleNamespace(
                layers=LayerView(folded={"group:points", "group:colours"}), keys=vt.TreeKeys(), sel="part:chassis",
                seen=set())
        self.parts.use(self.view_state)
        self.doc = self.docs.get(family)
        try:
            if self.doc and not (self.doc.dirty or self.doc.from_draft) and self.doc.changed_elsewhere:
                self.doc = None  # Nothing of the artist's to lose: read the newer file.
            if self.doc is None:
                self.doc = vd.VehicleDocument.open(family)
            vt.rows(self.doc, vt.TreeKeys())
            self.docs[family] = self.doc
            self.broken.discard(family)
        except LOAD_ERRORS as err:
            self.doc, self.open_error = None, str(err)
            self.docs.pop(family, None)
            self.broken.add(family)
            self.message.configure(text=f"{names(family)} cannot be opened: {err}")
        try:
            self.rows, self.sheet_error = sheets(family), ""
        except (ValueError, KeyError, TypeError) as err:
            self.rows, self.sheet_error = [], str(err)
        titles = [f"{i}. {row['title']}" for i, row in enumerate(self.rows, 1)]
        self.sheet_box.configure(values=titles)
        self.sheet.set(titles[0] if titles else "")
        none = not self.rows and not self.sheet_error
        self.view_buttons["Sprite sheets"].configure(text="Sheets: none" if none else "Sheets",
                                                     state="disabled" if none else "normal")
        if none and self.view.get() == "Sprite sheets":
            self.view.set("3D shape")
        if not self.copy_button.winfo_manager():
            self._place_columns()
        self.show_view(draw=False)
        self.refresh()

    def pick(self, event=None):
        if event is not None and event.widget is self.picker:
            index = self.picker.current()
        else:
            picked = self.listing.curselection()
            index = picked[0] if picked else -1
        if index < 0 or self.families[index] == self.family:
            return
        if self.flush():
            self.open(self.families[index])
        else:
            self.refresh_list()

    def refresh_list(self):
        self.listing.delete(0, "end")
        texts = []
        for i, family in enumerate(self.families):
            doc = self.docs.get(family)
            edited = doc.dirty or doc.from_draft if doc else (vd.drafts_root() / f"{family}.json").is_file()
            mark = "  ✖ cannot be read" if family in self.broken else "  (draft)" if edited else ""
            texts.append(f"{names(family)}{mark}")
            self.listing.insert("end", f" {texts[-1]}")
            if family == self.family:
                self.listing.selection_set(i)
                self.listing.see(i)
        self.picker.configure(values=texts)
        if self.family in self.families:
            self.picker.current(self.families.index(self.family))

    def refresh_tree(self):
        state = self.view_state
        rows = vt.rows(self.doc, state.keys) if self.doc else []
        self.tree_rows = {row.key: row for row in rows}
        carriers = {row.parent for row in rows if row.ref.kind == "moving"}
        for row in rows:  # A moving part's boxes stay folded until opened.
            if row.ref.kind == "moving" and row.key not in state.seen and row.key not in carriers:
                state.layers.folded.add(row.key)
            state.seen.add(row.key)
        if self.pick_ref is not None:
            state.sel = next((r.key for r in rows if r.ref == self.pick_ref), state.sel)
            self.pick_ref = None
        if rows and state.sel not in self.tree_rows:
            state.sel = rows[0].key
        self.parts.set_rows(rows, state.sel if rows else None)
        self.parts.refresh_buttons()

    def refresh(self, strip_later=False):
        """Everything that follows the document: list marks, tree, fields, buttons, notes and picture."""
        if not self.winfo_exists():
            return
        self.refresh_tree()
        if strip_later:  # Show the edit before the slower columns are rebuilt.
            self.load_pose()
            self.draw(strip=False)
            self.update_idletasks()
            if not self.winfo_exists():
                return
        self.refresh_list()
        self.build_fields()
        self.refresh_header()
        self.state_banner()
        self.load_pose()
        if self.view.get() == "Role":
            self.show_role()
        elif self.view.get() == "Check":
            self.count_checks()
        if not strip_later:  # An edit drew the main picture above; the eight angles follow on their own.
            self.draw()
        self._tag_keys(self)
        self._schedule_checks()

    def apply(self, action):
        """One edit: refused in words, and never on a locked part."""
        if self.doc is None:
            return
        if self.poser:
            self.poser.stop()
        try:
            locked = [r for r in self.tree_rows.values() if r.toggles and self.layers.locked(r.key)]
            if locked:
                real, self.doc, ref = self.doc, deepcopy(self.doc), self.pick_ref
                try:
                    action()
                    after = self.doc.value
                finally:
                    self.doc, self.pick_ref = real, ref
                for row in locked:
                    if _locked_change(real.value, after, row.ref):
                        raise ValueError(self.layers.lock_reason(row.key))
            action()
        except (OSError, ValueError) as err:
            self.message.configure(text=str(err))
            self.draw()
            return
        self.message.configure(text="")
        self.failed = ""
        self.after_idle(lambda: self.refresh(strip_later=True))

    def travel(self, redo):
        if self.doc is None:
            return
        self.pending.clear()
        if self.poser:
            self.poser.stop()
        if self.doc.redo() if redo else self.doc.undo():
            self.failed = ""
            self.message.configure(text="")
            self.after_idle(lambda: self.refresh(strip_later=True))

    # ---- views ---------------------------------------------------------------------------

    def go(self, view):
        if str(self.view_buttons[view].cget("state")) != "disabled" and self.flush():
            self.view.set(view)
            self.show_view()

    def show_view(self, draw=True):
        view = self.view.get()
        for widget in (self.center, self.right, self.wide, self.state_box, self.sheet_box):
            widget.pack_forget()
        if view in ("Role", "Check"):
            self.wide.pack(side="left", fill="both", expand=True, padx=(10, 0))
            for child in self.wide.winfo_children():
                child.pack_forget()
            if self.tree_rows or self.doc is None:
                self.show_role() if view == "Role" else self.count_checks()
        else:
            if view == "3D shape":
                self.right.pack(side="right", fill="y")
                self.state_box.pack(side="left")
            else:
                self.sheet_box.pack(side="left")
            self.center.pack(side="left", fill="both", expand=True, padx=10)
        if draw:
            self.load_pose()
            self.drawn_size = None
            self.draw()
            self.refresh_header()
        if hasattr(self, "keys_tag"):
            self._tag_keys(self)

    def show_role(self):
        from .vehicle_role_panel import RolePanel

        if self.role_doc is None or self.doc is None:
            self.message.configure(text=self.role_error or "Open a vehicle first.")
            return
        if self.role_panel is None:
            self.role_scroll = ScrollableFrame(self.wide)
            self.role_scroll._canvas.configure(bg=self.ui.BG)
            self.role_panel = RolePanel(self.role_scroll.interior, self.role_doc, on_changed=self.roles_changed,
                                        on_picked=self.role_picked, publish_button=False)
            self.role_panel.pack(fill="both", expand=True)
        self.role_scroll.pack(fill="both", expand=True)
        self.role_panel.show(self.family, self.doc.value)

    def role_picked(self):
        if self.role_panel is not None:
            self.highlight()

    def roles_changed(self):
        self.failed = ""
        self.refresh_header()
        self._schedule_checks()

    # ---- checks --------------------------------------------------------------------------

    def role_items(self):
        from .vehicle_checks_panel import CheckItem
        from .vehicle_role_panel import too_big

        if self.doc is None:
            return []
        held = self.role_doc and self.role_doc.held_by(self.family)
        out = [CheckItem("passes" if held else "missing", "Role", self.used_as() + ".",
                         target=("role", self.family) if self.role_doc and not held else None)]
        try:
            if warning := too_big(self.doc.value):
                out.append(CheckItem("missing", "Parking bay", warning))
        except LOAD_ERRORS:
            pass  # The shape section already says what is wrong.
        return out

    def count_checks(self, reload=False):
        """Fill the check list and put its count in the view's name."""
        from .vehicle_checks_panel import VehicleChecksPanel, mark

        if self._check_job:
            self.after_cancel(self._check_job)
            self._check_job = None
        if self.checks is None:
            self.checks = VehicleChecksPanel(self.wide, on_select=self.show_problem)
        if self.view.get() == "Check":
            self.checks.pack(fill="both", expand=True)
        roles = self.role_items()
        self.checks.show(self.family, self.doc, reload=reload, roles=roles)
        marks = [mark(item) for item in (*self.checks.result["items"], *roles)]
        blocks, looks = (sum(m.startswith(sign) for m in marks) for sign in "✖▲")
        count = f" ✖{blocks}" if blocks else f" ▲{looks}" if looks else ""
        self.view_buttons["Check"].configure(text=f"3 Check{count}")
        self._tag_keys(self.checks)

    def reload_checks(self):
        if self.checks is not None:
            self.count_checks(reload=True)

    def _schedule_checks(self):
        """Reading the sheets takes a moment, so it waits until the vehicle is on screen."""
        if self._check_job:
            self.after_cancel(self._check_job)
        # Counted from the next idle moment, so building the page does not use up the wait.
        self._check_job = self.after_idle(self._wait_checks)

    def _wait_checks(self):
        self._check_job = self.after(250, self.count_checks)

    def show_problem(self, kind, target):
        if kind == "sheet":
            index = next((i for i, row in enumerate(self.rows) if row["path"] == target), None)
            if index is not None:
                self.sheet_box.current(index)
                self.go("Sprite sheets")
        elif kind == "role":
            self.go("Role")
        elif self.flush():
            self.view.set("3D shape")
            self.show_view()
            self.select(f"{kind}:{target}")
            self.layers.tree.focus_set()


def _focusable(widget):
    for child in widget.winfo_children():
        if child.winfo_class() in ("TEntry", "TCombobox", "Button"):
            yield child
        yield from _focusable(child)
