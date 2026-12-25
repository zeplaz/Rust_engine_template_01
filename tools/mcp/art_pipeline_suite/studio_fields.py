"""Typed fields shared by the Studio document pages (kits, materials, vehicles).

A page sets ``ui`` (the design_lab palette), ``fields`` (the inspector frame) and ``pending``, and supplies
``apply(action)``, which runs one edit and shows the result or the refusal.
"""

import tkinter as tk
from contextlib import contextmanager
from tkinter import ttk


def _drop(kept: list, start: int) -> None:
    for _sign, widgets, _result, _fill in kept[start:]:
        for widget in widgets:
            widget.destroy()
    del kept[start:]


def _text(value) -> str:
    return "" if value is None else f"{value:g}" if isinstance(value, float) else str(value)


class FieldPage(tk.Frame):
    _slots = None  # [parent, rows kept from the last build, next row] while ``reusing``

    @contextmanager
    def reusing(self, parent):
        """Rebuild ``parent``, keeping the leading rows that are still the same kind of row.

        Destroying and making widgets is nearly all the time an edit takes, so rows are refilled instead.
        """
        kept = self.__dict__.setdefault("_kept_rows", [])
        self._slots = [parent, kept, 0]
        try:
            yield
        finally:
            _drop(kept, self._slots[2])
            self._slots = None

    def _slot(self, parent, sign, make, *values):
        """One row. ``make()`` gives its widgets, what the caller gets back, and how to fill it."""
        if self._slots is None or parent is not self._slots[0]:
            _widgets, result, fill = make()
            fill(*values)
            return result
        _, kept, at = self._slots
        if at >= len(kept) or kept[at][0] != sign or not all(w.winfo_exists() for w in kept[at][1]):
            _drop(kept, at)
            kept.append((sign, *make()))
        self._slots[2] = at + 1
        _, _, result, fill = kept[at]
        fill(*values)
        return result

    def _entry(self, parent, title, value, apply, *, kind=float, optional=False):
        """A typed field. It applies on Enter or when focus leaves, and shows why it cannot."""
        def make():
            ui = self.ui
            row = tk.Frame(parent, bg=ui.CARD)
            row.pack(fill="x", pady=2)
            ui.label(row, title, size=9, width=19).pack(side="left")
            var = tk.StringVar(self)
            entry = ttk.Entry(row, textvariable=var, width=14)
            entry.pack(side="right")
            error = ui.label(parent, "", color=ui.WARN, size=9)
            now = {"shown": "", "apply": None}

            def commit(_event=None):
                raw = var.get().strip()
                if raw == now["shown"]:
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
                self.apply(lambda: now["apply"](parsed))
                return True

            def typing(*_):
                if var.get().strip() != now["shown"]:
                    self.pending[entry] = commit

            def fill(value, apply):
                now.update(shown=_text(value), apply=apply)
                var.set(now["shown"])
                entry.configure(state="normal")
                error.pack_forget()

            var.trace_add("write", typing)
            entry.bind("<Return>", commit)
            entry.bind("<FocusOut>", commit)
            entry.bind("<Escape>", lambda _e: var.set(now["shown"]))
            return (row, error), entry, fill

        return self._slot(parent, ("entry", title, kind, optional), make, value, apply)

    def _choice(self, parent, title, value, choices, apply):
        def make():
            ui = self.ui
            row = tk.Frame(parent, bg=ui.CARD)
            row.pack(fill="x", pady=2)
            ui.label(row, title, size=9, width=19).pack(side="left")
            box = ttk.Combobox(row, state="readonly", width=20)
            box.pack(side="right")
            now = {}
            box.bind("<<ComboboxSelected>>",
                     lambda _e: self.apply(lambda: now["apply"](now["choices"][box.get()])))

            def fill(value, choices, apply):
                now.update(choices=dict(choices), apply=apply)
                box.configure(values=[text for text, _ in choices])
                box.set(next((text for text, own in choices if own == value), _text(value)))

            return (row,), box, fill

        return self._slot(parent, ("choice", title), make, value, choices, apply)

    def _note(self, parent, text, **style):
        """A line of words between fields."""
        def make():
            item = self.ui.label(parent, text, **style)
            item.pack(fill="x")
            return (item,), item, lambda: None

        return self._slot(parent, ("note", text, tuple(sorted(style.items()))), make)

    def _action(self, parent, title, command):
        """A small button under a field."""
        def make():
            item = self.ui.button(parent, title, None, pady=2)
            item.pack(anchor="e", pady=2)
            return (item,), item, lambda command: item.configure(command=command)

        return self._slot(parent, ("action", title), make, command)

    def _heading(self, text, note=""):
        def make():
            ui = self.ui
            made = [ui.label(self.fields, text, size=11, bold=True, color=ui.ACCENT)]
            made[0].pack(fill="x", pady=(8, 2))
            if note:
                made.append(ui.label(self.fields, note, size=9, color=ui.MUTED, justify="left", wraplength=270))
                made[1].pack(fill="x")
            return made, None, lambda: None

        self._slot(self.fields, ("heading", text, note), make)

    def flush(self) -> bool:
        """Apply every typed value. False when one cannot be used."""
        for commit in list(self.pending.values()):
            if not commit():
                return False
        return True
