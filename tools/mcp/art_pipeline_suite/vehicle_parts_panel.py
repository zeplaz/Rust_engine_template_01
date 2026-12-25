"""The Vehicles page's parts tree: the shared layer list, the tree buttons and their keys.

The page owns the document and the view state. This widget edits through ``page.apply``, so every
action is one undo step and a locked part refuses it.
"""
from __future__ import annotations

import tkinter as tk
from tkinter import messagebox, ttk

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_tree as vt

from .aps_tooltips import _Tooltip
from .layer_list import KEYS_HINT, LayerList, Row
from .studio_shell import open_popup

STILL = " · does not move"


class PartsPanel(tk.Frame):
    def __init__(self, parent, page):
        ui = page.ui
        super().__init__(parent, bg=ui.BG)
        self.page, self.ui = page, ui
        self.buttons = {}
        foot = tk.Frame(self, bg=ui.BG)
        foot.pack(side="bottom", fill="x")
        self.reason = ui.label(self, "", size=9, color=ui.MUTED, justify="left", wraplength=220)
        self.reason.pack(side="bottom", fill="x")
        for i, (key, title, action) in enumerate((("add", "Add ▾", self.add_menu), ("copy", "Copy", self.copy),
                                                  ("mirror", "Mirror", self.mirror), ("remove", "Remove", self.remove),
                                                  ("all", "Show all", self.show_all))):
            self.buttons[key] = page.button(foot, title, action, pady=2, padx=4)
            self.buttons[key].grid(row=i // 3, column=i % 3, sticky="ew", padx=1, pady=1)
            foot.columnconfigure(i % 3, weight=1, uniform="tree")

        for button in self.buttons.values():
            button.bind("<Enter>", self._why, add="+")
            button.bind("<Leave>", lambda _e: _Tooltip.hide(), add="+")

        self.list = LayerList(self, ui, on_select=page.select, on_visibility=self.visibility, on_lock=self.locked,
                              on_rename=self.rename, height=6, width=90)
        self.list.pack(fill="both", expand=True)
        ttk.Style(self).configure("Layers.Treeview", indent=10)
        for name in ("show", "lock", "only"):
            self.list.tree.column(name, width=38, minwidth=36)
        for child in self.list.winfo_children():
            if isinstance(child, tk.Label) and child.cget("text") == KEYS_HINT:
                child.configure(text="Space show · L lock · O only")
        self.list.tip = ("Space show, L lock, O only.  F2 rename, Insert add, Delete remove.\n"
                         "Ctrl+D copy, Ctrl+M mirror, Alt+Left and Alt+Right change what carries it.")
        for sequence, action in (("<space>", self.list.toggle_show), ("<o>", self.list.toggle_alone),
                                 ("<Insert>", self.add_menu), ("<Control-d>", self.copy),
                                 ("<Control-m>", self.mirror), ("<Delete>", self.remove),
                                 ("<Alt-Left>", lambda: self.nest(-1)), ("<Alt-Right>", lambda: self.nest(1))):
            self.list.tree.bind(sequence, lambda _e, run=action: (run(), "break")[1])

    def fit(self, width: int, unit: float, short: bool = False) -> None:
        """Column widths and wrapping for a column ``width`` pixels wide at ``unit`` times text size."""
        for name in ("show", "lock", "only"):
            # 38 px at 100 percent; the glyph and word need less than the full text growth.
            self.list.tree.column(name, width=round(38 + 26 * (unit - 1)), minwidth=round(36 + 26 * (unit - 1)))
        for label in (self.reason, self.list.status):
            label.configure(wraplength=width - 8)
        self.keep_room_for_rows(short)

    def keep_room_for_rows(self, short: bool) -> None:
        """In a short window the key help and button reasons move to tooltips, so the rows stay."""
        hint = next(c for c in self.list.winfo_children()
                    if isinstance(c, tk.Label) and c is not self.list.status)
        if short == (not self.reason.winfo_manager()):
            return
        if short:
            hint.pack_forget()
            self.reason.pack_forget()
        else:
            hint.pack(side="bottom", fill="x", before=self.list.box)
            self.reason.pack(side="bottom", fill="x", before=self.list)

    def _why(self, event) -> None:
        if not self.reason.winfo_manager() and str(event.widget.cget("state")) == "disabled" and self.reason.cget("text"):
            _Tooltip.show_for(event.widget, self.reason.cget("text"))

    # ---- rows ----------------------------------------------------------------------------

    def use(self, view) -> None:
        """Another vehicle: keep the folds of the one on screen, then show the new one's state."""
        if self.list.view is view.layers:
            return
        self.list._read_folds()
        self.list.tree.delete(*self.list.tree.get_children())
        self.list.rows, self.list.view = {}, view.layers

    def set_rows(self, rows, selected) -> None:
        self.list.set_rows([Row(r.key, r.label + (STILL if r.mark else ""), r.parent, show=r.toggles, lock=r.toggles,
                                only=r.toggles) for r in rows], selected)

    def refresh_buttons(self) -> None:
        doc, ref = self.page.doc, self.page.ref()
        hidden = self.list.view.hidden or self.list.view.alone
        self.buttons["all"].configure(state="normal" if hidden else "disabled")
        self.buttons["add"].configure(state="normal" if doc else "disabled")
        lock = self.list.lock_reason(self.page.view_state.sel) if ref and ref.kind in ("part", "moving", "box") else ""
        reasons = []
        for key, title in (("copy", "Copy"), ("mirror", "Mirror"), ("remove", "Remove")):
            why = vt.refusal(doc, key, ref) if doc and ref else "Pick a part first."
            why = why or (lock if key != "copy" else "")
            self.buttons[key].configure(state="disabled" if why else "normal")
            if why and why not in (w for _, w in reasons):
                reasons.append((title, why))
        self.reason.configure(text="\n".join(f"{title}: {why}" for title, why in reasons[:2]))

    def visibility(self) -> None:
        self.refresh_buttons()
        self.page.build_fields()
        self.page.draw()

    locked = visibility

    def show_all(self) -> None:
        self.list.view.hidden.clear()
        self.list.view.alone = None
        self.list._paint()
        self.visibility()
        self.list.tree.focus_set()

    # ---- actions -------------------------------------------------------------------------

    def _run(self, edit) -> None:
        """One tree edit; the row it returns becomes the selection."""
        if not self.page.doc or not self.page.ref() or not self.page.flush():
            return

        def action():
            self.page.pick_ref = edit(self.page.doc, self.page.ref())
        self.page.apply(action)

    def copy(self):
        self._run(vt.copy)

    def mirror(self):
        self._run(vt.mirror)

    def nest(self, step):
        self._run(lambda doc, ref: vt.nest(doc, ref, vt.step_carrier(doc, ref, step)))

    def rename(self, key, text):
        ref = self.page.tree_rows[key].ref
        if self.page.flush():
            def action():
                self.page.pick_ref = vt.rename(self.page.doc, ref, text.removesuffix(STILL.strip()).strip(" ·"))
            self.page.apply(action)

    def remove(self):
        doc, ref = self.page.doc, self.page.ref()
        if not doc or not ref:
            return
        takes = vt.removal_takes(doc, ref) if ref.kind in ("part", "moving") else []
        if takes and not messagebox.askokcancel(
                "Remove", f"This also removes {', '.join(takes)}.", parent=self.page):
            self.list.tree.focus_set()
            return
        keys = list(self.page.tree_rows)
        before = keys[max(0, keys.index(self.page.view_state.sel) - 1)]

        def edit(doc, ref):
            following = vt.remove(doc, ref)
            if following is None:
                self.page.view_state.sel = before
            return following
        self._run(edit)
        self.list.tree.focus_set()

    def add_menu(self):
        doc, ref = self.page.doc, self.page.ref()
        if not doc:
            return
        rows = [(vd.label(p), lambda p=p: self.add_part(p), False) for p in vt.missing_parts(doc)]
        rows += [None] if rows else []
        rows.append(("Moving part", lambda: self._add(vt.add_moving), False))
        if ref and ref.kind in ("moving", "box"):
            rows.append(("Box", lambda: self._add(vt.add_box), False))
        return open_popup(self.buttons["add"], rows)

    def _add(self, edit):
        if not self.page.flush():
            return

        def action():
            self.page.pick_ref = edit(self.page.doc, self.page.ref())
        self.page.apply(action)

    def add_part(self, name):
        if not self.page.flush():
            return

        def action():
            self.page.doc.add_part(name)
            self.page.pick_ref = vt.Ref("part", name)
        self.page.apply(action)
