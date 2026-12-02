"""Vehicles lane — Workspace tab. Preview + promote notes for selected family."""

from __future__ import annotations

import json
import tkinter as tk
from pathlib import Path
from tkinter import ttk
from typing import Callable

from rust_engine_mcp.paths import repo_root

from .aps_theme import COLOR_MUTED, FONT_HINT, FONT_UI_BOLD, GAP_MD
from .state import SuiteState
from .vehicle_families_panel import discover_vehicle_families

try:
    from PIL import Image, ImageTk
except ImportError:  # pragma: no cover — preview soft-fails without Pillow
    Image = None  # type: ignore
    ImageTk = None  # type: ignore


class VehicleWorkspacePanel(ttk.Frame):
    """Workspace for the selected vehicle family: meta JSON + optional sheet preview."""

    def __init__(
        self,
        master: tk.Misc,
        *,
        state: SuiteState,
        on_log: Callable[[str], None] | None = None,
        **_kwargs,
    ) -> None:
        super().__init__(master)
        self.state = state
        self._on_log = on_log or (lambda _l: None)
        self._photo = None

        head = ttk.Frame(self)
        head.pack(fill=tk.X, padx=GAP_MD, pady=(GAP_MD, 4))
        ttk.Label(head, text="Vehicle workspace", font=FONT_UI_BOLD).pack(side=tk.LEFT)
        ttk.Button(head, text="Reload selection", command=self.refresh).pack(side=tk.RIGHT)

        self._title = tk.StringVar(value="No family selected — pick one in Families.")
        ttk.Label(self, textvariable=self._title, font=FONT_HINT, wraplength=520).pack(
            anchor=tk.W, padx=GAP_MD
        )

        body = ttk.Frame(self)
        body.pack(fill=tk.BOTH, expand=True, padx=GAP_MD, pady=4)

        left = ttk.Frame(body)
        left.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        ttk.Label(left, text="atlas_meta.json", font=FONT_UI_BOLD).pack(anchor=tk.W)
        self._meta = tk.Text(left, height=18, width=56, wrap=tk.NONE)
        self._meta.pack(fill=tk.BOTH, expand=True, pady=(2, 0))

        right = ttk.Frame(body)
        right.pack(side=tk.LEFT, fill=tk.BOTH, expand=True, padx=(GAP_MD, 0))
        ttk.Label(right, text="Sheet preview", font=FONT_UI_BOLD).pack(anchor=tk.W)
        self._canvas = tk.Label(right, text="(no preview)", foreground=COLOR_MUTED)
        self._canvas.pack(fill=tk.BOTH, expand=True, pady=(2, 0))

        ttk.Label(
            self,
            text="Ship path: promote atlas → engine registry → truck_view bind (PLAN-ARTIST-STUDIO-VEHICLE-REFINE V2).",
            font=FONT_HINT,
            foreground=COLOR_MUTED,
            wraplength=560,
        ).pack(anchor=tk.W, padx=GAP_MD, pady=(4, GAP_MD))

        self.refresh()

    def refresh(self) -> None:
        family_id = self.state.selected_vehicle_family_id
        if not family_id:
            self._title.set("No family selected — pick one in Families.")
            self._meta.delete("1.0", tk.END)
            self._canvas.configure(image="", text="(no preview)")
            self._photo = None
            return

        fams = discover_vehicle_families()
        fam = next((f for f in fams if f["family_id"] == family_id), None)
        if not fam:
            self._title.set(f"{family_id} — not found on disk")
            return

        root = repo_root()
        meta_path = root / Path(fam["folder"]) / "atlas_meta.json"
        self._title.set(f"{family_id} · {fam.get('folder')}")
        self._meta.delete("1.0", tk.END)
        if meta_path.is_file():
            try:
                raw = meta_path.read_text(encoding="utf-8")
                pretty = json.dumps(json.loads(raw), indent=2)
                self._meta.insert("1.0", pretty)
            except (OSError, json.JSONDecodeError) as exc:
                self._meta.insert("1.0", f"(read error: {exc})")
        else:
            self._meta.insert("1.0", "(no atlas_meta.json)")

        png_rel = fam.get("atlas_png")
        png_path = root / png_rel if png_rel else None
        if png_path and png_path.is_file() and Image is not None and ImageTk is not None:
            try:
                img = Image.open(png_path)
                img.thumbnail((360, 360))
                self._photo = ImageTk.PhotoImage(img)
                self._canvas.configure(image=self._photo, text="")
            except OSError as exc:
                self._canvas.configure(image="", text=f"preview failed: {exc}")
                self._photo = None
        else:
            hint = "Pillow missing" if Image is None else "no atlas_png"
            self._canvas.configure(image="", text=f"({hint})")
            self._photo = None
        self._on_log(f"vehicles workspace · {family_id}")
