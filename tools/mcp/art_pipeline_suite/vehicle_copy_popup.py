"""The pop-up beside *Copy vehicle*: a name, the role the copy should take, and Create."""
from __future__ import annotations

import tkinter as tk

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_roles as vr

from .studio_shell import Popup
from .vehicle_role_panel import too_big

FLAT_MAP = "Without its own sprite sheets the flat map draws a plain block."


class CopyPopup(Popup):
    def __init__(self, page, control):
        super().__init__(control, [])
        from .vehicle_editor import names

        self.page, ui = page, page.ui
        body = tk.Frame(self, bg=ui.CARD, padx=10, pady=8)
        body.pack()
        say = lambda text, **kw: ui.label(body, text, justify="left", wraplength=320, **kw)
        say("Name", bold=True).pack(fill="x")
        self.name = tk.Entry(body, width=34, bg=ui.BG, fg=ui.INK, insertbackground=ui.INK, relief="flat",
                             highlightthickness=2, highlightcolor=ui.ACCENT, highlightbackground=ui.ACTIVE)
        self.name.insert(0, vd.proposed_name(page.family))
        self.name.pack(fill="x", pady=2)
        self.file = say("", size=9, color=ui.MUTED)
        self.file.pack(fill="x")

        say("Role", bold=True).pack(fill="x", pady=(6, 0))
        doc, kind = page.role_doc, page.doc.value.get("kind")
        self.roles = [None] + ([r for r in doc.roles if not vr.refusal(doc.roles[r], kind)] if doc else [])
        self.listing = tk.Listbox(body, bg=ui.BG, fg=ui.INK, selectbackground=ui.ACCENT, selectforeground=ui.BG,
                                  exportselection=False, highlightthickness=2, highlightcolor=ui.ACCENT,
                                  highlightbackground=ui.ACTIVE, borderwidth=0, activestyle="none",
                                  height=min(6, len(self.roles)), font=("Segoe UI", 10))
        for role in self.roles:
            self.listing.insert("end", " None yet" if role is None else
                                f" {vr.role_label(role)}  —  {names(doc.family(role))} holds it")
        self.listing.selection_set(0)
        self.listing.pack(fill="x", pady=2)
        if warning := too_big(page.doc.value):
            say(f"▲ {warning}", size=9, color=ui.WARN).pack(fill="x", pady=(4, 0))
        say(FLAT_MAP, size=9, color=ui.MUTED).pack(fill="x", pady=(4, 0))
        self.create = page.button(body, "Create", self.make, primary=True)
        self.create.pack(anchor="e", pady=(6, 0))
        self.name.bind("<KeyRelease>", lambda _e: self.check())
        for widget in (self.name, self.listing):
            widget.bind("<Return>", lambda _e: self.make())
        self.check()
        self.place_beside()
        self.name.select_range(0, "end")
        self.name.focus_force()

    def check(self) -> str | None:
        """The file name the copy would get, or None with the reason on screen."""
        try:
            found = vd.copy_id(self.name.get())
        except ValueError as err:
            self.file.configure(text=str(err), fg=self.page.ui.WARN)
            self.create.configure(state="disabled")
            return None
        self.file.configure(text=f"File name: {found}", fg=self.page.ui.MUTED)
        self.create.configure(state="normal")
        return found

    def make(self):
        if not self.check():
            return "break"
        picked = self.listing.curselection()
        name, role = self.name.get(), self.roles[picked[0]] if picked else None
        self.close()
        self.page.make_copy(name, role)
        return "break"
