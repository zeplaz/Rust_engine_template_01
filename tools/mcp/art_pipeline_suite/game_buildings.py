"""Edit catalog roles and find the Studio designs that reference them."""
from __future__ import annotations

import tkinter as tk
from tkinter import messagebox, simpledialog, ttk

from rust_engine_mcp import game_catalog as gc
from rust_engine_mcp.studio_projects import list_projects

from .aps_tooltips import bind_aps_tooltip
from .scrollable import ScrollableFrame
from .studio_shell import explain_disabled

GROUPS = (
    ("Identity", (("asset_name", "Name"), ("description", "Description"), ("segment", "Segment"))),
    ("Merchandising", (("library_subcategory", "Library category"), ("library_visibility", "Role visibility"))),
    ("Construction", ((gc.COST_RATE, "Cost per tile-floor (16 bay floors)"),)),
    ("Power", (("power_consumption", "Power draw (role units)"), ("power_generation", "Power generation (MW)"),
               ("is_power", "Power building"), ("utility_role", "Utility role"))),
    ("Production recipe", (("equipment_recipe_id", "Equipment recipe (stock role)"),
                           ("is_productive", "Productive"), ("supply_chain", "Supply chain"),
                           ("supply_chain_role", "Chain step"), ("consumes_resources", "Inputs"),
                           ("produces_resources", "Outputs"), ("concrete_type", "Concrete type"))),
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
        label(head, "Building roles", size=20, bold=True).pack(side="left")
        new = button(head, "New role", self.start_new, primary=True)
        new.pack(side="right")
        bind_aps_tooltip(new, "studio_gb_new")
        dup = button(head, "Duplicate role", self.duplicate)
        dup.pack(side="right", padx=6)
        bind_aps_tooltip(dup, "studio_gb_new")
        body = tk.Frame(page, bg=BG)
        body.pack(fill="both", expand=True)
        left = tk.Frame(body, bg=CARD, padx=10, pady=10)
        left.pack(side="left", fill="y")
        label(left, "Roles", bold=True).pack(fill="x")
        label(left, "Search by role or design name", color=MUTED, size=9).pack(fill="x", pady=(4, 0))
        self.search = tk.StringVar(self.lab)
        entry = ttk.Entry(left, textvariable=self.search, width=23)
        entry.pack(fill="x", pady=(4, 6))
        bind_aps_tooltip(entry, "studio_gb_search")
        self.search.trace_add("write", lambda *_: self.fill_list())
        list_frame = tk.Frame(left, bg=CARD)
        list_frame.pack(fill="both", expand=True)
        self.listbox = tk.Listbox(list_frame, width=29, height=14, activestyle="none", exportselection=False,
                                  bg=self.t["ACTIVE"], fg=self.t["INK"], selectbackground=self.t["ACCENT"],
                                  selectforeground=BG, highlightthickness=0, relief="flat")
        self.listbox.pack(side="left", fill="both", expand=True)
        scroll = ttk.Scrollbar(list_frame, orient="vertical", command=self.listbox.yview)
        scroll.pack(side="right", fill="y")
        self.listbox.configure(yscrollcommand=scroll.set)
        self.listbox.bind("<<ListboxSelect>>", self.list_pick)
        self.fill_list()
        self.tabs = ttk.Notebook(body)
        self.tabs.pack(side="left", fill="both", expand=True, padx=(12, 0))
        self.area = ScrollableFrame(self.tabs)
        self.design_area = ScrollableFrame(self.tabs)
        self.tabs.add(self.area, text="Role editor")
        self.tabs.add(self.design_area, text="Authored designs")
        self.design_area._canvas.configure(bg=BG)
        self.designs_panel = tk.Frame(self.design_area.interior, bg=CARD, padx=12, pady=10)
        self.designs_panel.pack(fill="x")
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
            designs = self.links.get(rid, [])
            if text and not any(text in value.lower() for value in (rid, name, *(name for _, name in designs))):
                continue
            label = f"{name}  ({len(designs)})" if designs else name
            self.listbox.insert("end", label)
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
        self.fill_list()

    def start_new(self, copy_of=None):
        if not self.confirm_discard():
            return
        rid = simpledialog.askstring(
            "New role",
            "Id for the new role (file name; lower case, digits and _ ).\n"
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
        self.tabs.select(self.area)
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
        self.production_rows = {}
        self.visible_production = None
        self.initial_values = {}
        self.initial_work = dict(self.work)
        top = tk.Frame(self.form, bg=BG)
        top.pack(fill="x")
        self.title = label(top, "", size=16, bold=True)
        self.title.pack(side="left")
        self.save_button = button(top, "Save role", self.save, primary=True)
        self.save_button.pack(side="right")
        bind_aps_tooltip(self.save_button, "studio_gb_save")
        button(top, "Revert", self.revert).pack(side="right", padx=6)
        label(self.form, f"assets / configs / buildings / {self.rid}.json"
              + ("   ·   new, not saved yet" if self.new else ""), color=MUTED, size=9).pack(fill="x")
        label(self.form, "The role supplies simulation settings and Library defaults. "
              "Plan sets published footprint and height. Build cost uses the number of occupied bay floors "
              "and the role's rate per 16 bay floors.", color=MUTED, wraplength=460,
              justify="left").pack(fill="x", pady=(8, 0))
        cols = tk.Frame(self.form, bg=BG)
        cols.pack(fill="x", pady=(10, 0))
        for i, (group, fields) in enumerate(GROUPS):
            cols.columnconfigure(i % 2, weight=1, uniform="col")
            box = tk.Frame(cols, bg=CARD, padx=12, pady=10)
            box.grid(row=i // 2, column=i % 2, columnspan=2 if group == "Production recipe" else 1, sticky="nsew", padx=(0, 8), pady=(0, 8))
            label(box, group.upper(), color=MUTED, size=9, bold=True).pack(fill="x")
            for key, title in fields:
                line = self.field(box, key, title)
                if group == "Production recipe" and key not in {"is_productive", "equipment_recipe_id"}:
                    self.production_rows[key] = line
            if group == "Production recipe":
                self.resource_hint = label(box, "Use comma-separated resource names.", color=MUTED, size=9)
        self.update_production()
        self.derived = tk.Frame(self.form, bg=CARD, padx=12, pady=10)
        self.derived.pack(fill="x")
        self.draw_links(self.designs_panel)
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
            label(line, title).pack(anchor="w")
            if kind == "list":
                var = tk.StringVar(self.lab, ", ".join(value or []))
                widget = ttk.Entry(line, textvariable=var, width=16)
            elif kind == "choice":
                var = tk.StringVar(self.lab, value or "")
                widget = ttk.Combobox(line, textvariable=var, values=("",) + self.roles[key],
                                      state="readonly", width=16)
            elif key == "segment":
                var = tk.StringVar(self.lab, value or "")
                widget = ttk.Combobox(line, textvariable=var, values=self.known["segment"], width=16)
            elif kind in ("int", "float"):
                var = tk.StringVar(self.lab, f"{value:g}" if kind == "float" else str(value))
                widget = ttk.Spinbox(line, from_=1 if key == gc.COST_RATE else 0,
                                     to=2**32 - 1 if key == gc.COST_RATE else 10**7, increment=1, textvariable=var, width=12)
            else:
                var = tk.StringVar(self.lab, value or "")
                widget = ttk.Entry(line, textvariable=var, width=16)
            widget.pack(fill="x")
        bind_aps_tooltip(widget, tip)
        self.vars[key] = var
        self.initial_values[key] = var.get()
        var.trace_add("write", lambda *_: self.read_form())
        return line

    def update_production(self):
        fields = gc.production_fields(self.rid, self.work)
        if fields == self.visible_production:
            return
        self.visible_production = fields
        for key, line in self.production_rows.items():
            line.pack_forget()
            if key in fields:
                line.pack(fill="x", pady=3)
        self.resource_hint.pack_forget()
        if "consumes_resources" in fields:
            self.resource_hint.pack(fill="x")

    def read_form(self):
        errors = []
        for key, var in self.vars.items():
            kind, default = gc.ENGINE_FIELDS[key]
            raw = var.get()
            if raw == self.initial_values[key]:
                if key in self.initial_work:
                    self.work[key] = self.initial_work[key]
                else:
                    self.work.pop(key, None)
                continue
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
        self.update_production()
        self.refresh(errors)

    def refresh(self, bad=()):
        label = self.t["label"]
        for child in self.derived.winfo_children():
            child.destroy()
        name = self.work.get("asset_name") or self.rid
        changed = gc.changed_fields(self.base, self.work) if not self.new else ["new"]
        self.title.configure(text=f"{name}" + ("   •   unsaved" if changed else ""))
        d = gc.derive(self.rid, self.work)
        label(self.derived, "BASE ROLE IN GAME", color=self.t["MUTED"], size=9, bold=True).pack(fill="x")
        lines = (
            ("Kind", f"{d['archetype']}  ·  {d['family']} family"),
            ("Workers", str(d["workers"])),
            ("Grid load", f"{d['load_mw']:g} MW"),
            ("Generates", f"{d['generation_mw']:g} MW"),
        )
        for k, v in lines:
            row = tk.Frame(self.derived, bg=self.derived.cget("bg"))
            row.pack(fill="x", pady=1)
            label(row, k, color=self.t["MUTED"], width=11).pack(side="left")
            label(row, v).pack(side="left")
        errors = gc.check_row(self.rid, self.work) + gc.proposal_errors(self.base, self.work, new=self.new)
        problems = [f"{k}: enter a number" for k in bad] + errors + d["warnings"]
        for text in problems:
            label(self.derived, "⚠  " + text, color=self.t["WARN"], size=9, wraplength=330,
                  justify="left").pack(fill="x", pady=(4, 0))
        blocked = bool(bad or errors) or not changed
        self.save_button.configure(state="disabled" if blocked else "normal")

    def draw_links(self, box):
        label, button = self.t["label"], self.t["button"]
        for child in box.winfo_children():
            child.destroy()
        title = self.work.get("asset_name") or self.rid
        label(box, f"Designs using {title}", size=14, bold=True).pack(fill="x")
        label(box, self.rid, color=self.t["MUTED"], size=9).pack(fill="x")
        designs = self.links.get(self.rid, [])
        if not designs:
            label(box, "No saved Studio designs reference this role.", color=self.t["MUTED"], size=9).pack(fill="x")
        for path, name in designs:
            row = tk.Frame(box, bg=box.cget("bg"))
            row.pack(fill="x", pady=1)
            label(row, name, wraplength=320, justify="left").pack(side="left")
            button(row, "Open Plan", lambda p=path, n=name: self.open_design(p, n), padx=6, pady=2).pack(side="right")
        actions = tk.Frame(box, bg=box.cget("bg"))
        actions.pack(fill="x", pady=(8, 0))
        make = button(actions, "Start design with this role", self.start_design)
        make.pack(fill="x")
        bind_aps_tooltip(make, "studio_game_import")
        draft = self.lab.drafts.get("Building")
        name = self.lab.names.get("Building")
        if name and draft is not None:
            here = draft.catalog_id == self.rid
            link = button(actions, f"Linked: {name[:24]}" if here else f"Link open design “{name[:20]}” here",
                          self.link_draft, selected=here)
            link.pack(fill="x", pady=(4, 0))
            if here or self.new:
                link.configure(state="disabled")
                explain_disabled(link, "This role is already linked to the open design." if here
                                 else "Save the new role before linking it.",
                                 self.lab.status_line.show_hint)
            bind_aps_tooltip(link, "studio_game_building")
        if self.new:
            make.configure(state="disabled")
            explain_disabled(make, "Save the new role before starting a design.",
                             self.lab.status_line.show_hint)

    def open_design(self, path, name):
        if self.confirm_discard():
            self.lab.load_path(path, name)

    def start_design(self):
        if self.confirm_discard():
            self.lab.import_game_building(self.rid)

    def link_draft(self):
        if self.confirm_discard():
            self.lab.link_design(self.rid)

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
               f"{'Creates a new role.' if self.new else 'Changes: ' + ', '.join(changes)}\n\n"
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
