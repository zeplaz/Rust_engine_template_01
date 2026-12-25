"""Small, themed comparison window for Studio game captures."""
from __future__ import annotations

import os
import tkinter as tk
from typing import Any, Iterable

from PIL import Image, ImageTk

from . import aps_theme
from .studio_shell import follow_popup_rules


def _capture_path(shot: dict[str, Any]) -> str | None:
    run = shot.get("run") or {}
    value = run.get("capture") or shot.get("capture")
    return os.fspath(value) if value else None


def open_capture_review(parent: tk.Misc, shots: Iterable[dict[str, Any]]) -> tk.Toplevel:
    """Open a side-by-side capture review; missing captures remain legible placeholders."""
    window = tk.Toplevel(parent)
    window.title("Game capture review")
    window.configure(bg=aps_theme.COLOR_PANEL_BG)
    window.transient(parent.winfo_toplevel())
    window.bind("<Escape>", lambda _event: window.destroy())
    body = tk.Frame(window, bg=aps_theme.COLOR_PANEL_BG, padx=aps_theme.INSET_PANEL, pady=aps_theme.INSET_PANEL)
    body.pack(fill="both", expand=True)
    tk.Label(body, text="Game captures", bg=aps_theme.COLOR_PANEL_BG, fg=aps_theme.COLOR_TEXT_BODY,
             font=aps_theme.FONT_SECTION).pack(anchor="w", pady=(0, aps_theme.GAP_SM))
    tk.Label(body, text="Select a capture to enlarge. Press Esc to close.", bg=aps_theme.COLOR_PANEL_BG,
             fg=aps_theme.COLOR_TEXT_HINT, font=aps_theme.FONT_SMALL).pack(anchor="w", pady=(0, aps_theme.GAP_SM))
    grid = tk.Frame(body, bg=aps_theme.COLOR_PANEL_BG)
    grid.pack(fill="both", expand=True)
    photos: list[ImageTk.PhotoImage] = []
    shots = list(shots)
    cols = 2 if len(shots) in (2, 4) else 3
    pictures: list[tk.Label] = []
    for index, shot in enumerate(shots):
        cell = tk.Frame(grid, bg=aps_theme.COLOR_INPUT_BG, padx=aps_theme.GAP_SM, pady=aps_theme.GAP_SM)
        cell.grid(row=index // cols, column=index % cols, sticky="nsew", padx=aps_theme.GAP_XS, pady=aps_theme.GAP_XS)
        grid.columnconfigure(index % cols, weight=1)
        label = str(shot.get("label") or shot.get("name") or f"Capture {index + 1}")
        path = _capture_path(shot)
        image_label = tk.Label(cell, bg=aps_theme.COLOR_INPUT_BG, fg=aps_theme.COLOR_TEXT_HINT,
                               text="Capture missing", width=28, height=8)
        if path and os.path.isfile(path):
            try:
                with Image.open(path) as image:
                    image.thumbnail((360, 240))
                    photo = ImageTk.PhotoImage(image.copy(), master=image_label)
                photos.append(photo)
                image_label.configure(image=photo, width=0, height=0, text="", cursor="hand2", takefocus=True,
                                      highlightthickness=2, highlightbackground=aps_theme.COLOR_INPUT_BG,
                                      highlightcolor=aps_theme.COLOR_ACCENT)
                pictures.append(image_label)
                for event in ("<Button-1>", "<Return>", "<space>"):
                    image_label.bind(event, lambda _event, p=path, title=label: _enlarge(window, p, title))
            except (OSError, ValueError):
                pass
        image_label.pack(fill="both", expand=True)
        tk.Label(cell, text=label, bg=aps_theme.COLOR_INPUT_BG, fg=aps_theme.COLOR_TEXT_BODY,
                 font=aps_theme.FONT_SMALL, wraplength=360).pack(fill="x", pady=(aps_theme.GAP_XS, 0))
    window._capture_review_photos = photos  # type: ignore[attr-defined]
    follow_popup_rules(window, focus=pictures[0] if pictures else window)
    return window


def _enlarge(parent: tk.Toplevel, path: str, title: str) -> None:
    detail = tk.Toplevel(parent)
    detail.title(title)
    detail.configure(bg=aps_theme.COLOR_PANEL_BG)
    detail.transient(parent)
    detail.bind("<Escape>", lambda _event: detail.destroy())
    try:
        with Image.open(path) as image:
            image.thumbnail((1100, 760))
            photo = ImageTk.PhotoImage(image.copy(), master=detail)
    except (OSError, ValueError):
        tk.Label(detail, text="Capture unavailable", bg=aps_theme.COLOR_PANEL_BG,
                 fg=aps_theme.COLOR_TEXT_HINT).pack(padx=24, pady=24)
        follow_popup_rules(detail, focus=detail)
        return
    view = tk.Label(detail, image=photo, bg=aps_theme.COLOR_PANEL_BG)
    view.image = photo  # type: ignore[attr-defined]
    view.pack(padx=aps_theme.INSET_PANEL, pady=aps_theme.INSET_PANEL)
    follow_popup_rules(detail, focus=detail)
