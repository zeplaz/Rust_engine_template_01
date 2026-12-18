"""Artist Studio page: Game buildings.

The game places *game buildings*: one JSON row each in ``assets/configs/buildings``. A row sets
what the simulation does with the building (footprint, storeys, build cost, power, workers,
production). A Studio *design* sets how it looks and links to one row. This page lists the rows,
explains each field in game terms, shows what the engine derives from them, and saves edits or
new rows through ``rust_engine_mcp.game_catalog`` (fields the engine does not read stay as they
are). Saving changes the game's catalog, so it asks first and names the fields that change.
"""
from __future__ import annotations

import tkinter as tk
from tkinter import messagebox, simpledialog, ttk

from rust_engine_mcp import game_catalog as gc
from rust_engine_mcp.studio_projects import list_projects

from .aps_tooltips import bind_aps_tooltip
from .scrollable import ScrollableFrame

STEPS = (
    ("1  Game building", "A row in the game catalog. It sets what the game simulates: footprint, "
     "storeys, build cost, power, workers and production. Edit it on this page."),
    ("2  Design", "How the building looks: plan, materials, lights. Made on Create. "
     "A design changes nothing in the game by itself."),
    ("3  Link", "A design names one game building. The Studio then shows that row's real power, "
     "footprint and damage while you design. The link never changes the row."),
    ("4  In game", "The game reads catalog rows when it starts: restart it after saving. Design "
     "art reaches the game by promotion (card APS-PROMO-MASK), which is not automatic yet."),
)
GROUPS = (
    ("Identity", (("asset_name", "Name"), ("description", "Description"), ("segment", "Segment"),
                  ("library_subcategory", "Menu placement"), ("library_visibility", "Shown to"))),
    ("Footprint and build", (("building_size_x", "Width · tiles"), ("building_size_y", "Depth · tiles"),
                             ("building_height", "Storeys"), ("construction_cost", "Build cost"))),
    ("Power", (("power_consumption", "Draws · units"), ("power_generation", "Generates · MW"),
               ("is_power", "Power building"), ("utility_role", "Utility role"))),
    ("Production", (("is_productive", "Productive (4 workers)"), ("supply_chain_role", "Supply-chain role"),
                    ("produces_resources", "Produces"), ("consumes_resources", "Consumes"),
                    ("concrete_type", "Concrete type"))),
)


class GameBuildingsPage:
    """Builds the page into ``lab.page``; ``lab`` is the DesignLab (widgets, theme, navigation)."""

    def __init__(self, lab, theme, select=None):
        self.lab = lab
        self.t = theme
        self.rows = gc.row_ids()
        self.names = self.read_names()
        self.links = gc.linked_designs(list_projects())
        self.roles = gc.role_choices()
        self.known = gc.known_values()
        self.rid = None
        self.base = {}
        self.work = {}
        self.new = False
        self.vars = {}
        self.build(lab.page)
        pick = select if select in self.rows else (self.rows[0] if self.rows else None)
        if pick:
            self.open_row(pick)

    # ---- layout -----------------------------------------------------------------------------
    def build(self, page):
        label, button = self.t["label"], self.t["button"]
        BG, CARD, MUTED = self.t["BG"], self.t["CARD"], self.t["MUTED"]
        head = tk.Frame(page, bg=BG)
        head.pack(fill="x", pady=(0, 8))
        label(head, "Roles · game buildings", size=20, bold=True).pack(side="left")
        new = button(head, "+  New game building", self.start_new, primary=True)
        new.pack(side="right")
        bind_aps_tooltip(new, "studio_gb_new")
        dup = button(head, "Duplicate selected", self.duplicate)
        dup.pack(side="right", padx=6)
        bind_aps_tooltip(dup, "studio_gb_new")
        steps = tk.Frame(page, bg=BG)
        steps.pack(fill="x", pady=(0, 12))
        for i, (title, text) in enumerate(STEPS):
            steps.columnconfigure(i, weight=1, uniform="step")
            box = tk.Frame(steps, bg=CARD, padx=12, pady=8)
            box.grid(row=0, column=i, sticky="nsew", padx=(0, 6))
            label(box, title, bold=True, size=11).pack(fill="x")
            label(box, text, color=MUTED, size=9, wraplength=250, justify="left").pack(fill="x", pady=(4, 0))
        body = tk.Frame(page, bg=BG)
        body.pack(fill="both", expand=True)
        left = tk.Frame(body, bg=CARD, padx=10, pady=10)
        left.pack(side="left", fill="y")
        label(left, "Roles", bold=True).pack(fill="x")
        self.search = tk.StringVar(self.lab)
        entry = ttk.Entry(left, textvariable=self.search, width=34)
        entry.pack(fill="x", pady=(4, 6))
        bind_aps_tooltip(entry, "studio_gb_search")
        self.search.trace_add("write", lambda *_: self.fill_list())
        self.listbox = tk.Listbox(left, width=44, height=24, activestyle="none", exportselection=False,
                                  bg=self.t["ACTIVE"], fg=self.t["INK"], selectbackground=self.t["ACCENT"],
                                  selectforeground=BG, highlightthickness=0, relief="flat")
        self.listbox.pack(fill="both", expand=True)
        self.listbox.bind("<<ListboxSelect>>", self.list_pick)
        label(left, "●  linked to a design", color=MUTED, size=9).pack(fill="x", pady=(6, 0))
        self.fill_list()
        self.area = ScrollableFrame(body)
        self.area.pack(side="left", fill="both", expand=True, padx=(12, 0))
        self.area._canvas.configure(bg=BG)
        # The scroll interior is a ttk frame; the form needs a tk frame with a background.
        self.form = tk.Frame(self.area.interior, bg=BG, padx=4)
        self.form.pack(fill="both", expand=True)

    def read_names(self):
        """Display names, read once per page (and after a save), not on every keystroke."""
        names = {}
        for rid in self.rows:
            try:
                names[rid] = str(gc.read_row(rid).get("asset_name") or rid)
            except (OSError, ValueError):
                continue
        return names

    def fill_list(self):
        text = self.search.get().strip().lower()
        self.shown = []
        self.listbox.delete(0, "end")
        for rid in self.rows:
            if rid not in self.names:
                continue
            name = self.names[rid]
            if text and text not in rid.lower() and text not in name.lower():
                continue
            mark = "●" if rid in self.links else "  "
            self.listbox.insert("end", f"{mark} {name}  ·  {rid}")
            self.shown.append(rid)
        if self.rid in self.shown:
            self.listbox.selection_set(self.shown.index(self.rid))

    def list_pick(self, *_):
        sel = self.listbox.curselection()
        if not sel:
            return
        rid = self.shown[sel[0]]
        if rid != self.rid and self.confirm_discard():
            self.open_row(rid)
        elif rid != self.rid and self.rid in self.shown:
            self.listbox.selection_clear(0, "end")
            self.listbox.selection_set(self.shown.index(self.rid))

    # ---- rows -------------------------------------------------------------------------------
    def dirty(self):
        return self.new or gc.changed_fields(self.base, self.work)

    def confirm_discard(self):
        if not self.dirty():
            return True
        return messagebox.askyesno("Discard changes?", f"{self.rid} has unsaved changes. Discard them?",
                                   parent=self.lab)

    def open_row(self, rid):
        self.rid, self.new = rid, False
        self.base = gc.read_row(rid)
        self.work = dict(self.base)
        self.draw_form()

    def start_new(self, copy_of=None):
        if not self.confirm_discard():
            return
        rid = simpledialog.askstring(
            "New game building",
            "Id for the new game building (file name; lower case, digits and _ ).\n"
            "The game uses it as the catalog id, so pick one that will not change.",
            parent=self.lab)
        if not rid:
            return
        rid = rid.strip().lower().replace(" ", "_").replace("-", "_")
        if rid in self.rows:
            messagebox.showerror("Id taken", f"{rid} already exists. Choose another id.", parent=self.lab)
            return
        if not gc.ID.fullmatch(rid):
            messagebox.showerror("Invalid id", "Use lower-case letters, digits and _ only.", parent=self.lab)
            return
        self.rid, self.new = rid, True
        self.base = {}
        self.work = gc.new_row(copy_of)
        self.draw_form()

    def duplicate(self):
        if self.rid and not self.new:
            self.start_new(copy_of=self.rid)

    # ---- form -------------------------------------------------------------------------------
    def draw_form(self):
        label, button = self.t["label"], self.t["button"]
        CARD, MUTED, BG = self.t["CARD"], self.t["MUTED"], self.t["BG"]
        for child in self.form.winfo_children():
            child.destroy()
        self.vars = {}
        top = tk.Frame(self.form, bg=BG)
        top.pack(fill="x")
        self.title = label(top, "", size=16, bold=True)
        self.title.pack(side="left")
        self.save_button = button(top, "Save to game", self.save, primary=True)
        self.save_button.pack(side="right")
        bind_aps_tooltip(self.save_button, "studio_gb_save")
        button(top, "Revert", self.revert).pack(side="right", padx=6)
        label(self.form, f"assets / configs / buildings / {self.rid}.json"
              + ("   ·   new, not saved yet" if self.new else ""), color=MUTED, size=9).pack(fill="x")
        cols = tk.Frame(self.form, bg=BG)
        cols.pack(fill="x", pady=(10, 0))
        for i, (group, fields) in enumerate(GROUPS):
            cols.columnconfigure(i % 2, weight=1, uniform="col")
            box = tk.Frame(cols, bg=CARD, padx=12, pady=10)
            box.grid(row=i // 2, column=i % 2, sticky="nsew", padx=(0, 8), pady=(0, 8))
            label(box, group.upper(), color=MUTED, size=9, bold=True).pack(fill="x")
            for key, title in fields:
                self.field(box, key, title)
        lower = tk.Frame(self.form, bg=BG)
        lower.pack(fill="x")
        lower.columnconfigure(0, weight=1, uniform="col")
        lower.columnconfigure(1, weight=1, uniform="col")
        self.derived = tk.Frame(lower, bg=CARD, padx=12, pady=10)
        self.derived.grid(row=0, column=0, sticky="nsew", padx=(0, 8))
        links = tk.Frame(lower, bg=CARD, padx=12, pady=10)
        links.grid(row=0, column=1, sticky="nsew", padx=(0, 8))
        self.draw_links(links)
        self.refresh()

    def field(self, box, key, title):
        label = self.t["label"]
        kind, default = gc.ENGINE_FIELDS[key]
        value = self.work.get(key, default)
        line = tk.Frame(box, bg=box.cget("bg"))
        line.pack(fill="x", pady=3)
        tip = f"studio_gb_{key}"
        if kind == "bool":
            var = tk.BooleanVar(self.lab, bool(value))
            widget = tk.Checkbutton(line, text=title, variable=var, bg=box.cget("bg"), fg=self.t["INK"],
                                    selectcolor=self.t["ACTIVE"], activebackground=box.cget("bg"),
                                    activeforeground=self.t["INK"], anchor="w", relief="flat")
            widget.pack(fill="x")
        else:
            label(line, title, width=18).pack(side="left")
            if kind == "list":
                var = tk.StringVar(self.lab, ", ".join(value or []))
                widget = ttk.Entry(line, textvariable=var, width=30)
            elif kind == "choice":
                var = tk.StringVar(self.lab, value or "")
                widget = ttk.Combobox(line, textvariable=var, values=("",) + self.roles[key],
                                      state="readonly", width=28)
            elif key == "segment":
                var = tk.StringVar(self.lab, value or "")
                widget = ttk.Combobox(line, textvariable=var, values=self.known["segment"], width=28)
            elif kind in ("int", "float"):
                var = tk.StringVar(self.lab, f"{value:g}" if kind == "float" else str(value))
                top = 64 if key.startswith("building_size") else 99 if key == "building_height" else 10**7
                widget = ttk.Spinbox(line, from_=0, to=top, increment=1, textvariable=var, width=12)
            else:
                var = tk.StringVar(self.lab, value or "")
                widget = ttk.Entry(line, textvariable=var, width=30)
            widget.pack(side="left", fill="x", expand=True)
        bind_aps_tooltip(widget, tip)
        self.vars[key] = var
        var.trace_add("write", lambda *_: self.read_form())
        if key == "consumes_resources":
            label(box, "Comma-separated. In use: " + ", ".join(self.known["resources"]), color=self.t["MUTED"],
                  size=9, wraplength=330, justify="left").pack(fill="x")

    def read_form(self):
        errors = []
        for key, var in self.vars.items():
            kind, default = gc.ENGINE_FIELDS[key]
            raw = var.get()
            if kind == "bool":
                value = bool(raw)
            elif kind == "list":
                value = [v.strip() for v in str(raw).split(",") if v.strip()]
            elif kind == "int":
                try:
                    value = int(str(raw).strip())
                except ValueError:
                    errors.append(key)
                    continue
            elif kind == "float":
                try:
                    value = float(str(raw).strip())
                except ValueError:
                    errors.append(key)
                    continue
            else:
                value = str(raw).strip() or (None if kind == "choice" else "")
            if value is None and key not in self.base:
                self.work.pop(key, None)
            else:
                self.work[key] = value
        self.refresh(errors)

    def refresh(self, bad=()):
        label = self.t["label"]
        for child in self.derived.winfo_children():
            child.destroy()
        name = self.work.get("asset_name") or self.rid
        changed = gc.changed_fields(self.base, self.work) if not self.new else ["new"]
        self.title.configure(text=f"{name}" + ("   •   unsaved" if changed else ""))
        d = gc.derive(self.rid, self.work)
        label(self.derived, "WHAT THE GAME MAKES OF IT", color=self.t["MUTED"], size=9, bold=True).pack(fill="x")
        lines = (
            ("Kind", f"{d['archetype']}  ·  {d['family']} family"),
            ("Footprint", f"{d['footprint_tiles'][0]} × {d['footprint_tiles'][1]} tiles  =  "
                          f"{d['footprint_m'][0]} × {d['footprint_m'][1]} m"),
            ("Workers", str(d["workers"])),
            ("Build time", f"{d['construction_ticks']} sim ticks"),
            ("Grid load", f"{d['load_mw']:g} MW" if d["load_mw"] else "none"),
            ("Generates", f"{d['generation_mw']:g} MW" if d["generation_mw"] else "none"),
        )
        for k, v in lines:
            row = tk.Frame(self.derived, bg=self.derived.cget("bg"))
            row.pack(fill="x", pady=1)
            label(row, k, color=self.t["MUTED"], width=11).pack(side="left")
            label(row, v).pack(side="left")
        problems = [f"{k}: enter a number" for k in bad] + gc.check_row(self.rid, self.work) + d["warnings"]
        for text in problems:
            label(self.derived, "⚠  " + text, color=self.t["WARN"], size=9, wraplength=330,
                  justify="left").pack(fill="x", pady=(4, 0))
        if not problems:
            label(self.derived, "✓  The game reads this row without warnings.", color=self.t["ACCENT"],
                  size=9).pack(fill="x", pady=(4, 0))
        extra = [k for k in self.work if k not in gc.ENGINE_FIELDS]
        if extra:
            label(self.derived, f"{len(extra)} other fields ({', '.join(extra[:6])}{' …' if len(extra) > 6 else ''}) "
                  "are kept as they are; the building loader does not read them.", color=self.t["MUTED"],
                  size=9, wraplength=330, justify="left").pack(fill="x", pady=(6, 0))
        blocked = bool(bad or gc.check_row(self.rid, self.work)) or not changed
        self.save_button.configure(state="disabled" if blocked else "normal")

    def draw_links(self, box):
        label, button = self.t["label"], self.t["button"]
        label(box, "LINKED DESIGNS", color=self.t["MUTED"], size=9, bold=True).pack(fill="x")
        designs = self.links.get(self.rid, [])
        if not designs:
            label(box, "No design links to this game building yet.", color=self.t["MUTED"], size=9).pack(fill="x")
        for path, name in designs:
            row = tk.Frame(box, bg=box.cget("bg"))
            row.pack(fill="x", pady=1)
            label(row, name[:34]).pack(side="left")
            button(row, "Open", lambda p=path, n=name: self.lab.load_path(p, n), padx=6, pady=2).pack(side="right")
        actions = tk.Frame(box, bg=box.cget("bg"))
        actions.pack(fill="x", pady=(8, 0))
        make = button(actions, "New design from this building", lambda: self.lab.import_game_building(self.rid))
        make.pack(fill="x")
        bind_aps_tooltip(make, "studio_game_import")
        draft = self.lab.drafts.get("Building")
        name = self.lab.names.get("Building")
        if name and draft is not None:
            here = draft.catalog_id == self.rid
            link = button(actions, f"Linked: {name[:24]}" if here else f"Link open design “{name[:20]}” here",
                          lambda: self.lab.link_design(self.rid), selected=here)
            link.pack(fill="x", pady=(4, 0))
            if here:
                link.configure(state="disabled")
            bind_aps_tooltip(link, "studio_game_building")
        if self.new:
            make.configure(state="disabled")

    # ---- save -------------------------------------------------------------------------------
    def revert(self):
        if self.new:
            self.new = False
            self.open_row(self.rows[0]) if self.rows else None
        else:
            self.open_row(self.rid)

    def save(self):
        changes = ["new file"] if self.new else gc.changed_fields(self.base, self.work)
        if not changes:
            return
        msg = (f"Write assets/configs/buildings/{self.rid}.json?\n\n"
               f"{'Creates a new game building.' if self.new else 'Changes: ' + ', '.join(changes)}\n\n"
               "The game reads catalog rows when it starts, so restart it to see the change. "
               "Undo with git if needed.")
        if not messagebox.askyesno("Save to game catalog", msg, parent=self.lab):
            return
        try:
            gc.write_row(self.rid, self.work, new=self.new)
        except (OSError, ValueError) as exc:
            messagebox.showerror("Could not save", str(exc), parent=self.lab)
            return
        self.rows = gc.row_ids()
        self.names = self.read_names()
        self.known = gc.known_values()
        self.lab.status.set(f"Saved {self.rid} to the game catalog. Restart the game to load it.")
        self.open_row(self.rid)
        self.fill_list()
