"""Undo and redo for the old tool pages: one history per page, over that page's document."""

from __future__ import annotations

import copy
import functools
import tkinter as tk
from tkinter import ttk
from typing import Any, Callable

# Text boxes keep their own undo; the page's keys leave them alone.
_TYPING = ("Text", "Entry", "TEntry", "TCombobox", "Spinbox", "TSpinbox")


class History:
    def __init__(self, take: Callable[[], Any], put: Callable[[Any], None], *, limit: int = 50) -> None:
        self._take, self._put, self._limit = take, put, limit
        self._back: list[Any] = []
        self._ahead: list[Any] = []
        self._depth = 0
        self._buttons: tuple[ttk.Button, ttk.Button] | None = None

    def run(self, action: Callable[[], Any]) -> Any:
        """Run one user action; remember the document from before if the action changed it."""
        if self._depth:
            return action()
        before = copy.deepcopy(self._take())
        self._depth += 1
        try:
            return action()
        finally:
            self._depth -= 1
            if before is not None and before != self._take():
                self._back = (self._back + [before])[-self._limit:]
                self._ahead.clear()
                self._refresh()

    def reset(self) -> None:
        """A different document is on the page: there is nothing to go back to."""
        self._back.clear()
        self._ahead.clear()
        self._refresh()

    def undo(self) -> None:
        self._travel(self._back, self._ahead)

    def redo(self) -> None:
        self._travel(self._ahead, self._back)

    def _travel(self, source: list, target: list) -> None:
        if source:
            target.append(copy.deepcopy(self._take()))
            self._put(source.pop())
            self._refresh()

    def _refresh(self) -> None:
        if self._buttons:
            for button, stack in zip(self._buttons, (self._back, self._ahead)):
                button.state(["!disabled"] if stack else ["disabled"])

    def bar(self, parent: tk.Misc, page: tk.Misc) -> ttk.Frame:
        """Undo and Redo buttons, plus Ctrl+Z and Ctrl+Y while ``page`` is on screen."""
        frame = ttk.Frame(parent)
        self._buttons = (ttk.Button(frame, text="Undo", command=self.undo, takefocus=1),
                         ttk.Button(frame, text="Redo", command=self.redo, takefocus=1))
        for button in self._buttons:
            button.pack(side=tk.LEFT, padx=2)
        for sequence, move in (("<Control-z>", self.undo), ("<Control-y>", self.redo)):
            page.winfo_toplevel().bind(sequence, lambda e, m=move: self._key(e, page, m), add="+")
        self._refresh()
        return frame

    def _key(self, event, page: tk.Misc, move: Callable[[], None]):
        widget = event.widget
        typing = not isinstance(widget, str) and widget.winfo_class() in _TYPING
        if page.winfo_viewable() and not typing:  # ismapped stays true on hidden tabs
            move()
            return "break"
        return None


def undoable(method):
    """Mark a panel action as one undo step of ``self.history``."""

    @functools.wraps(method)
    def step(self, *args, **kwargs):
        history = getattr(self, "history", None)
        if history is None:
            return method(self, *args, **kwargs)
        return history.run(lambda: method(self, *args, **kwargs))

    return step
