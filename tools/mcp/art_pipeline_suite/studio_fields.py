"""Typed fields shared by the Studio document pages (kits, materials, vehicles).

A page sets ``ui`` (the design_lab palette), ``fields`` (the inspector frame) and ``pending``, and supplies
``apply(action)``, which runs one edit and shows the result or the refusal.
"""

import tkinter as tk
from tkinter import ttk


def _text(value) -> str:
    return "" if value is None else f"{value:g}" if isinstance(value, float) else str(value)


class FieldPage(tk.Frame):
    def _entry(self, parent, title, value, apply, *, kind=float, optional=False):
        """A typed field. It applies on Enter or when focus leaves, and shows why it cannot."""
        ui = self.ui
        row = tk.Frame(parent, bg=ui.CARD)
        row.pack(fill="x", pady=2)
        ui.label(row, title, size=9, width=19).pack(side="left")
        shown = _text(value)
        var = tk.StringVar(self, shown)
        entry = ttk.Entry(row, textvariable=var, width=14)
        entry.pack(side="right")
        error = ui.label(parent, "", color=ui.WARN, size=9)

        def commit(_event=None):
            raw = var.get().strip()
            if raw == shown:
                self.pending.pop(entry, None)
                error.pack_forget()
                return True
            try:
                if not raw and not optional:
                    raise ValueError
                parsed = None if not raw else kind(raw)
            except ValueError:
                need = "a whole number" if kind is int else "a number" if kind is float else "a value"
                error.configure(text=f"{title} needs {need}.")
                error.pack(fill="x", after=row)
                self.pending[entry] = commit
                return False
            self.pending.pop(entry, None)
            self.apply(lambda: apply(parsed))
            return True

        def typing(*_):
            if var.get().strip() != shown:
                self.pending[entry] = commit

        var.trace_add("write", typing)
        entry.bind("<Return>", commit)
        entry.bind("<FocusOut>", commit)
        entry.bind("<Escape>", lambda _e: var.set(shown))
        return entry

    def _choice(self, parent, title, value, choices, apply):
        ui = self.ui
        row = tk.Frame(parent, bg=ui.CARD)
        row.pack(fill="x", pady=2)
        ui.label(row, title, size=9, width=19).pack(side="left")
        box = ttk.Combobox(row, values=[text for text, _ in choices], state="readonly", width=20)
        box.set(next((text for text, own in choices if own == value), _text(value)))
        box.pack(side="right")
        box.bind("<<ComboboxSelected>>", lambda _e: self.apply(lambda: apply(dict(choices)[box.get()])))
        return box

    def _heading(self, text, note=""):
        ui = self.ui
        ui.label(self.fields, text, size=11, bold=True, color=ui.ACCENT).pack(fill="x", pady=(8, 2))
        if note:
            ui.label(self.fields, note, size=9, color=ui.MUTED, justify="left", wraplength=270).pack(fill="x")

    def flush(self) -> bool:
        """Apply every typed value. False when one cannot be used."""
        for commit in list(self.pending.values()):
            if not commit():
                return False
        return True
