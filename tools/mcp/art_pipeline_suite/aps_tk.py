"""Themed classic tk widgets — use for Listbox, Text, Canvas chrome."""

from __future__ import annotations

import tkinter as tk
from typing import Any

from . import aps_theme


def themed_listbox(master: tk.Misc, **kwargs: Any) -> tk.Listbox:
    defaults: dict[str, Any] = {
        "bg": aps_theme.COLOR_INPUT_BG,
        "fg": aps_theme.COLOR_TEXT_BODY,
        "selectbackground": aps_theme.COLOR_SELECT_BG,
        "selectforeground": aps_theme.COLOR_TREE_SELECT_FG,
        "highlightbackground": aps_theme.COLOR_OUTLINE,
        "highlightcolor": aps_theme.COLOR_ACCENT,
        "activestyle": "none",
    }
    defaults.update(kwargs)
    return tk.Listbox(master, **defaults)


def themed_text(master: tk.Misc, **kwargs: Any) -> tk.Text:
    defaults: dict[str, Any] = {
        "bg": aps_theme.COLOR_EXPLAINER_BG,
        "fg": aps_theme.COLOR_TEXT_BODY,
        "insertbackground": aps_theme.COLOR_TEXT_BODY,
        "selectbackground": aps_theme.COLOR_SELECT_BG,
        "selectforeground": aps_theme.COLOR_TREE_SELECT_FG,
        "highlightbackground": aps_theme.COLOR_OUTLINE,
        "highlightcolor": aps_theme.COLOR_ACCENT,
        "relief": tk.FLAT,
    }
    defaults.update(kwargs)
    return tk.Text(master, **defaults)


def themed_label(master: tk.Misc, **kwargs: Any) -> tk.Label:
    defaults: dict[str, Any] = {
        "bg": aps_theme.COLOR_PANEL_BG,
        "fg": aps_theme.COLOR_TEXT_BODY,
    }
    if "background" in kwargs:
        defaults["bg"] = kwargs.pop("background")
    if "foreground" in kwargs:
        defaults["fg"] = kwargs.pop("foreground")
    defaults.update(kwargs)
    return tk.Label(master, **defaults)


def mark_choice(buttons, variable, size: int = 9) -> None:
    """Underline the chosen one of a row of flat radio buttons, so the choice does not rest on colour."""
    def mark(*_args) -> None:
        chosen = str(variable.get())
        for button in buttons:
            if button.winfo_exists():
                on = str(button.cget("value")) == chosen
                button.configure(font=("Segoe UI", size, "bold underline" if on else "normal"))

    trace = variable.trace_add("write", mark)
    buttons[0].bind("<Destroy>", lambda _e: variable.trace_remove("write", trace), add="+")
    mark()


def focus_item(widget: tk.Widget, activate) -> None:
    """Make a clickable classic widget a keyboard item: ring, Enter/Space, arrows to its neighbours."""
    widget.configure(takefocus=1, highlightthickness=2, highlightcolor=aps_theme.COLOR_ACCENT,
                     highlightbackground=aps_theme.COLOR_PANEL_BG)
    for key in ("<Return>", "<space>"):
        widget.bind(key, lambda _e: (activate(), "break")[1])
    widget.bind("<Button-1>", lambda _e: (widget.focus_set(), activate()), add="+")
    for key, step in (("<Up>", -1), ("<Left>", -1), ("<Down>", 1), ("<Right>", 1)):
        widget.bind(key, lambda _e, s=step: (_focus_sibling(widget, s), "break")[1])


def _focus_sibling(widget: tk.Widget, step: int) -> None:
    """Focus the item ``step`` rows away: the same kind of item in the neighbouring row or cell."""
    holder = widget.master
    items = [w for w in holder.winfo_children() if _takes_focus(w)]
    if len(items) < 2:  # one item per cell: walk the cells instead
        cells = holder.master.winfo_children()
        items = [w for cell in cells for w in cell.winfo_children() if _takes_focus(w)]
    index = items.index(widget) + step
    if 0 <= index < len(items):
        items[index].focus_set()


def _takes_focus(widget: tk.Misc) -> bool:
    try:
        return str(widget.cget("takefocus")) == "1"
    except tk.TclError:
        return False
