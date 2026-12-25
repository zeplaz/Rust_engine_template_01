"""Layers of the building plan: show, lock and show alone, on the shared Studio layer list.

View state only: nothing here is written into the design, the saved file or an export.
"""
from __future__ import annotations

from dataclasses import asdict
import tkinter as tk

from rust_engine_mcp import study_equipment
from rust_engine_mcp.design_study import YARD_FILLS, ZONES
from rust_engine_mcp.study_geometry import FEATURE_TYPES, entrance_sides
from rust_engine_mcp.study_plan import door_edit_preview, paint_bay
from rust_engine_mcp.study_preview import LIGHT_KINDS

from .layer_list import LayerList, Row

LAYERS = (("height", "Height"), ("rooms", "Rooms"), ("doors", "Doors"), ("equipment", "Equipment"),
          ("lights", "Lights"), ("yard", "Yard marks"))
NAMES = dict(LAYERS)
# How a sentence goes on after the layer name: "Rooms are locked", "Height is locked".
BE = {key: "is" if key in ("height", "equipment") else "are" for key, _ in LAYERS}
ACCESS_BRUSHES = ("Road tie", "Access path", "Service area", "Reserved open")


def layer_of(brush: str) -> str | None:
    """The layer a brush paints on. Clear erases across layers, so it has none of its own."""
    if not brush or brush == "Clear":
        return None
    if brush == "Height":
        return "height"
    if brush in ZONES:
        return "rooms"
    if brush == "Door":
        return "doors"
    if brush == "Select" or brush in LIGHT_KINDS:
        return "lights"
    if brush in YARD_FILLS or brush in ACCESS_BRUSHES:
        return "yard"
    if brush.startswith((study_equipment.BRUSH_PREFIX, "Connect:")) or brush in FEATURE_TYPES:
        return "equipment"
    return None


def contents(study) -> dict:
    """What each layer holds, comparable between two drafts."""
    access = study.access
    heights = study.heights()
    return {
        "height": heights,
        "rooms": sorted(study.zones),
        "doors": (sorted(entrance_sides(heights, asdict(study)).items()), study.primary_door),
        "equipment": (sorted(study.equipment), sorted(study.finishes),
                      sorted(r for r in study.features if r[2] != "Door"),
                      repr(tuple(getattr(study, "connectors", ())))),
        "lights": sorted(study.lights),
        "yard": (sorted(study.yard),
                 (access.ties, access.routes, access.pads, access.reserved_open) if access else ((), (), (), ())),
    }


def changed(before, after) -> list[str]:
    """Layer keys that differ between two drafts, in list order."""
    a, b = contents(before), contents(after)
    return [key for key, _ in LAYERS if a[key] != b[key]]


class PlanLayers:
    """The Layers button and pop-out list on one plan canvas, and the rules brushes follow."""

    def __init__(self, canvas, ui, on_change):
        self.canvas, self.ui, self.on_change = canvas, ui, on_change
        self.opener = None
        self.button = tk.Button(canvas, command=self.toggle, relief="flat", bd=0, bg=ui.CARD, fg=ui.INK,
                                activebackground=ui.ACTIVE, activeforeground=ui.ACCENT, font=("Segoe UI", 9),
                                padx=8, pady=4, cursor="hand2", takefocus=1, highlightthickness=2,
                                highlightbackground=ui.BG, highlightcolor=ui.ACCENT)
        self.button.bind("<Return>", lambda _e: self.button.invoke())
        self.button.place(relx=1, x=-4, y=4, anchor="ne")
        self.panel = tk.Frame(canvas, bg=ui.BG, padx=4, pady=4, cursor="arrow", highlightthickness=1,
                              highlightbackground=ui.ACTIVE)
        self.list = LayerList(self.panel, ui, on_visibility=self._changed, on_lock=self._changed,
                              height=len(LAYERS), width=104)
        self.list.pack(fill="both", expand=True)
        self.list.set_rows([Row(key, name) for key, name in LAYERS], "height")
        ui.button(self.panel, "Close  (Esc)", self.close, padx=8, pady=4).pack(anchor="e", pady=(4, 0))
        for widget in (self.button, self.list.tree, *self.panel.winfo_children()):
            widget.bind("<Escape>", self._escape, add="+")
        self._caption()

    @property
    def is_open(self) -> bool:
        return bool(self.panel.winfo_manager())

    def width(self) -> int:
        """Room the open list takes from the right of the plan."""
        return self.panel.winfo_reqwidth() + 8 if self.is_open else 0

    def toggle(self) -> None:
        self.close() if self.is_open else self.open()

    def open(self, opener=None) -> None:
        self.opener = opener or self.button
        self.panel.place(relx=1, x=-4, y=36, anchor="ne")
        self.panel.lift()
        self.list.tree.focus_set()
        self._resized()

    def close(self) -> None:
        if not self.is_open:
            return
        self.panel.place_forget()
        (self.opener or self.button).focus_set()
        self._resized()

    def _resized(self) -> None:
        """The list opened or closed: the shell may give the plan more room."""
        if self.canvas.on_layers_room:
            self.canvas.on_layers_room()
        self.canvas.draw()

    def _escape(self, _event):
        if self.is_open:
            self.close()
            return "break"  # Esc closes the list; it must not also drop the brush.
        return None

    def _changed(self) -> None:
        self._caption()
        self.on_change()

    def _caption(self) -> None:
        hidden = sum(self.hidden(key) for key, _ in LAYERS)
        locked = sum(self.locked(key) for key, _ in LAYERS)
        state = [f"{n} {word}" for n, word in ((hidden, "hidden"), (locked, "locked")) if n]
        self.button.configure(text="Layers (Y)" + ("  ·  " + ", ".join(state) if state else ""),
                              fg=self.ui.WARN if state else self.ui.INK)

    # ---- state -----------------------------------------------------------------------------

    def hidden(self, key: str) -> bool:
        return self.list.hidden(key)

    def locked(self, key: str) -> bool:
        return self.list.locked(key)

    def usable(self, key: str) -> bool:
        return not (self.hidden(key) or self.locked(key))

    def refusal(self, key: str | None) -> str:
        """Why nothing on this layer can be edited from the plan, or an empty string."""
        if key is None:
            return ""
        if self.locked(key):
            return f"{NAMES[key]} {BE[key]} locked, so the brush does nothing here. Open Layers (Y) and press L to unlock."
        if self.hidden(key):
            alone = self.list.view.alone
            how = f"press S on {NAMES[alone]} to show all" if alone else f"press H on {NAMES[key]}"
            return f"{NAMES[key]} {BE[key]} hidden. Open Layers (Y) and {how} before editing."
        return ""

    def _side_effect(self, keys, clearing=False) -> str:
        """Why an edit that reaches into these layers is refused."""
        for key in keys:
            if self.locked(key):
                return f"Skipped: this would change {NAMES[key]}, which {BE[key]} locked."
            if clearing and self.hidden(key):
                return f"Skipped: this would erase {NAMES[key]}, which {BE[key]} hidden."
        return ""

    def edit_refusal(self, before, after) -> str:
        """The one check for a whole-draft edit: why ``before`` may not become ``after``, or "".

        Undo, Redo and opening another design do not ask: they take nothing away for good.
        """
        if not any(self.locked(key) for key, _ in LAYERS):
            return ""
        keys = [key for key in changed(before, after) if self.locked(key)]
        if not keys:
            return ""
        held = [NAMES[key] for key in keys]
        names = held[0] if len(held) == 1 else ", ".join(held[:-1]) + " and " + held[-1]
        verb, it = ("is", "it") if len(keys) == 1 and BE[keys[0]] == "is" else ("are", "them")
        return f"{names} {verb} locked, so this change was not made. Open Layers (Y) and press L to unlock {it}."

    def paint_refusal(self, study, x, y, brush, remove, turn) -> str:
        """Why this brush may not change this bay: its own layer, or one the edit would reach into."""
        if reason := self.refusal(layer_of(brush)):
            return reason
        if not brush or brush == "Select":
            return ""
        try:
            after = paint_bay(study, x, y, brush, remove, turn=turn)
        except ValueError:
            return ""  # The Studio gives its own reason.
        return self._side_effect(changed(study, after), clearing=brush == "Clear")

    def door_refusal(self, study, x, y, remove, face, move_from=None) -> str:
        if reason := self.refusal("doors"):
            return reason
        after = door_edit_preview(study, x, y, remove=remove, face=face, move_from=move_from)[0]
        return self._side_effect(changed(study, after)) if after is not None else ""
