"""APS-UI-003b — footprint grid heatmap (W/D/C/R/Y tokens)."""

from __future__ import annotations

import tkinter as tk
from tkinter import ttk
from typing import Any, Callable

from . import aps_theme
from .aps_collapsible import CollapsibleSection
from .aps_theme import COLOR_EXPLAINER_BG, COLOR_OUTLINE, COLOR_TEXT_HINT, COLOR_TEXT_SUBTLE, FONT_SMALL

TOKEN_COLORS = {
    "W": aps_theme.COLOR_CELL_WALL,
    "D": aps_theme.COLOR_CELL_DOOR,
    "C": aps_theme.COLOR_CELL_CORNER,
    "R": aps_theme.COLOR_CELL_ROOF,
    "Y": aps_theme.COLOR_CELL_YARD,
}

TOKEN_LABELS = {
    "W": "Wall",
    "D": "Door",
    "C": "Corner",
    "R": "Roof",
    "Y": "Yard / empty",
}

# GRAMMAR-ITER-001 footprint diff legend (designer wireframe)
DIFF_COLORS = {
    "added": aps_theme.COLOR_CELL_DOOR,
    "removed": aps_theme.COLOR_CELL_ROOF,
    "changed": aps_theme.COLOR_CELL_CORNER,
}

DIFF_LABELS = {
    "added": "Added",
    "removed": "Removed",
    "changed": "Changed",
}


class FootprintCanvas(ttk.Frame):
    def __init__(
        self,
        master: tk.Misc,
        *,
        cell_px: int = 28,
        on_cell_select: Callable[[int, int, int], None] | None = None,
    ) -> None:
        super().__init__(master)
        self._cell_px = cell_px
        self._on_cell_select = on_cell_select
        self._cells: list[dict[str, Any]] = []
        self._placements: list[dict[str, Any]] = []
        self._floor = 0
        self._selected: tuple[int, int, int] | None = None
        self._cell_diff: dict[tuple[int, int, int], str] = {}
        self._removed_ghosts: list[tuple[int, int, int]] = []
        self._rule_highlight_cells: set[tuple[int, int, int]] = set()

        header = ttk.Frame(self)
        header.pack(fill=tk.X)
        ttk.Label(header, text="Footprint grid (plan view)").pack(side=tk.LEFT)
        ttk.Label(header, text="Floor").pack(side=tk.LEFT, padx=(12, 0))
        self.floor_var = tk.IntVar(value=0)
        self.floor_spin = ttk.Spinbox(
            header, from_=0, to=8, textvariable=self.floor_var, width=4, command=self.redraw
        )
        self.floor_spin.pack(side=tk.LEFT, padx=4)

        self._selection_var = tk.StringVar(value="Click a cell to select a placement")
        ttk.Label(header, textvariable=self._selection_var, foreground=COLOR_TEXT_SUBTLE).pack(
            side=tk.RIGHT, padx=4
        )

        canvas_wrap = ttk.Frame(self)
        canvas_wrap.pack(fill=tk.BOTH, expand=True, pady=4)
        self.canvas = tk.Canvas(
            canvas_wrap,
            height=160,
            bg=COLOR_EXPLAINER_BG,
            highlightthickness=2,
            highlightbackground=COLOR_OUTLINE,
            highlightcolor=aps_theme.COLOR_ACCENT,
            takefocus=1,
        )
        self.canvas.pack(fill=tk.BOTH, expand=True)
        self.canvas.bind("<Button-1>", self._on_click)
        for key, move in (("<Left>", (-1, 0)), ("<Right>", (1, 0)), ("<Up>", (0, -1)), ("<Down>", (0, 1))):
            self.canvas.bind(key, lambda _e, m=move: self._move_selection(*m))
        self._px = cell_px
        self.canvas.bind("<Configure>", self.redraw)

        legend = ttk.LabelFrame(self, text="Cell tokens", padding=6)
        legend.pack(fill=tk.X)
        legend_row = ttk.Frame(legend)
        legend_row.pack(fill=tk.X)
        for token in ("W", "D", "C", "R", "Y"):
            row = ttk.Frame(legend_row)
            row.pack(side=tk.LEFT, padx=(0, 8))
            color = TOKEN_COLORS[token]
            swatch = tk.Label(
                row,
                text="  ",
                bg=color,
                width=2,
                relief=tk.RIDGE,
                borderwidth=1,
            )
            swatch.pack(side=tk.LEFT, padx=(0, 4))
            ttk.Label(row, text=f"{token} — {TOKEN_LABELS[token]}", font=FONT_SMALL).pack(side=tk.LEFT)

        self._diff_section = CollapsibleSection(self, "Iteration diff", expanded=False, padding=4)
        self._diff_section.pack(fill=tk.X)
        diff_body = self._diff_section.body
        for state in ("added", "removed", "changed"):
            row = ttk.Frame(diff_body)
            row.pack(side=tk.LEFT, padx=(0, 12))
            swatch = tk.Label(
                row,
                text="  ",
                bg=DIFF_COLORS[state],
                width=2,
                relief=tk.RIDGE,
                borderwidth=1,
            )
            swatch.pack(side=tk.LEFT, padx=(0, 4))
            ttk.Label(row, text=DIFF_LABELS[state], font=FONT_SMALL).pack(side=tk.LEFT)

        ttk.Label(
            self,
            text="Letter + color show each cell's role (W/D/C/R/Y). Selected cell has a thick outline; arrow keys move it.",
            foreground=COLOR_TEXT_HINT,
            font=FONT_SMALL,
            wraplength=420,
        ).pack(anchor=tk.W, pady=(2, 0))

    def set_cells(
        self,
        cells: list[dict[str, Any]],
        placements: list[dict[str, Any]] | None = None,
        *,
        floor: int | None = None,
    ) -> None:
        self._cells = list(cells)
        self._placements = list(placements or [])
        if floor is not None:
            self._floor = floor
            self.floor_var.set(floor)
        if self._cells:
            max_floor = max(int(c.get("floor") or 0) for c in self._cells)
            self.floor_spin.configure(to=max_floor)
        self.redraw()

    def set_cell_diff(
        self,
        diff_map: dict[tuple[int, int, int], str] | None,
        *,
        removed_ghosts: list[tuple[int, int, int]] | None = None,
    ) -> None:
        """Highlight added/removed/changed cells after grammar iteration."""
        self._cell_diff = dict(diff_map or {})
        self._removed_ghosts = list(removed_ghosts or [])
        if (self._cell_diff or self._removed_ghosts) and not self._diff_section.is_expanded:
            self._diff_section._expanded = True
            self._diff_section._head_btn.configure(text=self._diff_section._header_text())
            self._diff_section._sync_body()
        self.redraw()

    def clear_cell_diff(self) -> None:
        self._cell_diff = {}
        self._removed_ghosts = []
        self.redraw()

    def clear_rule_highlight(self) -> None:
        self._rule_highlight_cells = set()
        self.redraw()

    def highlight_for_rule(self, rule_id: str) -> int:
        """APS-GRAM-P3-001 — emphasize footprint cells for an inspector rule id."""
        rule = str(rule_id or "").strip()
        self._rule_highlight_cells = set()
        if not rule or not self._cells:
            self.redraw()
            return 0
        for cell in self._cells:
            floor = int(cell.get("floor") or 0)
            x, y = int(cell["x"]), int(cell["y"])
            self._rule_highlight_cells.add((x, y, floor))
        self._selection_var.set(f"Grammar rule highlight: {rule} ({len(self._rule_highlight_cells)} cells)")
        self.redraw()
        return len(self._rule_highlight_cells)

    def set_selection(self, grid_x: int, grid_y: int, floor: int) -> None:
        self._selected = (grid_x, grid_y, floor)
        self._floor = floor
        self.floor_var.set(floor)
        token = self._token_at(grid_x, grid_y, floor)
        label = TOKEN_LABELS.get(token, token)
        self._selection_var.set(f"Selected: floor {floor} · cell ({grid_x},{grid_y}) · {token} {label}")
        self.redraw()

    def _token_at(self, gx: int, gy: int, floor: int) -> str:
        for p in self._placements:
            if (
                int(p.get("floor") or 0) == floor
                and int(p.get("grid_x") or 0) == gx
                and int(p.get("grid_y") or 0) == gy
            ):
                return str(p.get("token") or "W")
        for cell in self._cells:
            if (
                int(cell.get("floor") or 0) == floor
                and int(cell["x"]) == gx
                and int(cell["y"]) == gy
            ):
                return str(cell.get("token") or "W")
        return "?"

    def redraw(self, _event=None) -> None:
        self._floor = int(self.floor_var.get())
        self.canvas.delete("all")
        if not self._cells:
            self.canvas.create_text(12, 12, anchor=tk.NW, text="Generate Assembly to show grid")
            return
        width, depth = self._footprint_dims()
        if not width or not depth:
            return
        px = self._cell_px
        avail_w = max(self.canvas.winfo_width(), 80)
        avail_h = max(self.canvas.winfo_height(), 80)
        max_px_w = max(12, (avail_w - 12) // max(width, 1) - 2)
        max_px_h = max(12, (avail_h - 12) // max(depth, 1) - 2)
        px = self._px = min(px, max_px_w, max_px_h)
        heat: dict[tuple[int, int], str] = {}
        for p in self._placements:
            if int(p.get("floor") or 0) != self._floor:
                continue
            gx, gy = int(p.get("grid_x") or 0), int(p.get("grid_y") or 0)
            heat[(gx, gy)] = str(p.get("token") or "W")
        for cell in self._cells:
            if int(cell.get("floor") or 0) != self._floor:
                continue
            x, y = int(cell["x"]), int(cell["y"])
            token = str(cell.get("token") or "W")
            color = TOKEN_COLORS.get(token, aps_theme.COLOR_CELL_YARD)
            if (x, y) in heat:
                color = TOKEN_COLORS.get(heat[(x, y)], color)
            key = (self._floor, x, y)
            diff_state = self._cell_diff.get(key)
            if diff_state:
                color = DIFF_COLORS.get(diff_state, color)
            x0, y0 = x * px + 6, y * px + 6
            x1, y1 = x0 + px - 3, y0 + px - 3
            selected = self._selected == (x, y, self._floor)
            rule_hit = (x, y, self._floor) in self._rule_highlight_cells
            if selected:
                outline = aps_theme.COLOR_TEXT_BODY
                width_line = 3
            elif rule_hit:
                outline = aps_theme.COLOR_WARN
                width_line = 3
            else:
                outline = aps_theme.COLOR_OUTLINE
                width_line = 1
            self.canvas.create_rectangle(x0, y0, x1, y1, fill=color, outline=outline, width=width_line)
            # APS-UX-NONCOLOR — always draw the role glyph (W/D/C/R/Y) so cell role
            # survives grayscale / colorblind at every cell size, not color-only.
            glyph_size = 9 if px >= 22 else max(7, px // 3)
            self.canvas.create_text(
                (x0 + x1) // 2,
                (y0 + y1) // 2,
                text=token,
                fill=aps_theme.COLOR_CELL_INK,
                font=("Consolas", glyph_size, "bold"),
            )
        for key in self._removed_ghosts:
            if key[0] != self._floor:
                continue
            _, x, y = key
            x0, y0 = x * px + 6, y * px + 6
            x1, y1 = x0 + px - 3, y0 + px - 3
            self.canvas.create_rectangle(
                x0,
                y0,
                x1,
                y1,
                fill="",
                outline=DIFF_COLORS["removed"],
                width=2,
                dash=(3, 2),
            )

    def _footprint_dims(self) -> tuple[int, int]:
        if not self._cells:
            return 0, 0
        max_x = max(int(c["x"]) for c in self._cells)
        max_y = max(int(c["y"]) for c in self._cells)
        return max_x + 1, max_y + 1

    def _on_click(self, event: tk.Event) -> None:
        if not self._cells or not self._on_cell_select:
            return
        self.canvas.focus_set()
        gx = max(0, (event.x - 6) // self._px)
        gy = max(0, (event.y - 6) // self._px)
        self.set_selection(gx, gy, self._floor)
        self._on_cell_select(gx, gy, self._floor)

    def _move_selection(self, dx: int, dy: int) -> str:
        width, depth = self._footprint_dims()
        if width and depth:
            if self._selected and self._selected[2] == self._floor:
                gx = min(width - 1, max(0, self._selected[0] + dx))
                gy = min(depth - 1, max(0, self._selected[1] + dy))
            else:
                gx = gy = 0
            self.set_selection(gx, gy, self._floor)
            if self._on_cell_select:
                self._on_cell_select(gx, gy, self._floor)
        return "break"
