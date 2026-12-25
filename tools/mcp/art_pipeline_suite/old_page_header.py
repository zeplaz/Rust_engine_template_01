"""One header for every old tool page: what it is, what it is for, where it belongs and the way back."""

from __future__ import annotations

import tkinter as tk
from typing import Callable

from . import aps_theme
from .aps_theme import track_wraplength

# Studio names of the pages a header can lead to.
PART_NAMES = {"Library": "Designs"}


class PageHeader(tk.Frame):
    def __init__(self, parent: tk.Misc, page, *, on_part: Callable[[str], None], on_back: Callable[[], None]):
        bg = aps_theme.COLOR_PANEL_BG
        super().__init__(parent, bg=bg, padx=12, pady=4)
        buttons = tk.Frame(self, bg=bg)
        buttons.pack(side="right", anchor="n")
        part = PART_NAMES.get(page.part_of, page.part_of)
        self.part = self._button(buttons, f"Part of {part}", lambda: on_part(page.part_of))
        self.back = self._button(buttons, "‹ Back", on_back)
        self.title = tk.Label(self, text=page.title, bg=bg, fg=aps_theme.COLOR_TEXT_BODY, anchor="w",
                              font=("Segoe UI", 20, "bold"))
        self.title.pack(fill="x")
        self.purpose = tk.Label(self, text=page.purpose, bg=bg, fg=aps_theme.COLOR_MUTED, anchor="w",
                                justify="left", font=("Segoe UI", 10))
        self.purpose.pack(fill="x")
        track_wraplength(self, self.purpose, fraction=0.6)

    def _button(self, parent, text, command):
        item = tk.Button(parent, text=text, command=command, relief="flat", bd=0, padx=12, pady=4,
                         cursor="hand2", takefocus=1, font=("Segoe UI", 10),
                         bg=aps_theme.COLOR_INPUT_BG, fg=aps_theme.COLOR_TEXT_BODY,
                         activebackground=aps_theme.COLOR_SELECT_ACTIVE, activeforeground=aps_theme.COLOR_TEXT_BODY,
                         highlightthickness=2, highlightbackground=aps_theme.COLOR_OUTLINE,
                         highlightcolor=aps_theme.COLOR_ACCENT)
        item.pack(side="left", padx=(8, 0))
        item.bind("<Return>", lambda _e: item.invoke())
        return item
