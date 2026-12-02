"""Vehicles lane — Families tab. Lists on-disk vehicle atlas folders (reuse-first)."""

from __future__ import annotations

import json
import tkinter as tk
from pathlib import Path
from tkinter import ttk
from typing import Callable

from rust_engine_mcp.paths import repo_root

from .aps_theme import COLOR_MUTED, FONT_HINT, FONT_UI_BOLD, GAP_MD
from .state import SuiteState

VEHICLES_TEX_REL = Path("assets/textures/vehicles")


def discover_vehicle_families(*, repo: Path | None = None) -> list[dict]:
    """Scan assets/textures/vehicles/*/atlas_meta.json — deterministic path order."""
    root = repo or repo_root()
    base = root / VEHICLES_TEX_REL
    out: list[dict] = []
    if not base.is_dir():
        return out
    for child in sorted(p for p in base.iterdir() if p.is_dir()):
        meta_path = child / "atlas_meta.json"
        entry: dict = {
            "family_id": child.name,
            "folder": str(child.relative_to(root)).replace("\\", "/"),
            "has_meta": meta_path.is_file(),
            "atlas_id": child.name,
            "png_count": len(list(child.glob("*.png"))),
        }
        if meta_path.is_file():
            try:
                meta = json.loads(meta_path.read_text(encoding="utf-8"))
                entry["atlas_id"] = str(meta.get("atlas_id") or child.name)
                entry["tile_id"] = meta.get("tile_id")
                entry["facings"] = (meta.get("render_contract") or {}).get("facings")
                entry["atlas_png"] = meta.get("atlas_png")
            except (OSError, json.JSONDecodeError, TypeError):
                entry["meta_error"] = True
        out.append(entry)
    return out


class VehicleFamiliesPanel(ttk.Frame):
    """Pick a vehicle family from promoted / on-disk atlas folders."""

    def __init__(
        self,
        master: tk.Misc,
        *,
        state: SuiteState,
        on_select: Callable[[str], None] | None = None,
        on_log: Callable[[str], None] | None = None,
        **_kwargs,
    ) -> None:
        super().__init__(master)
        self.state = state
        self._on_select = on_select
        self._on_log = on_log or (lambda _l: None)
        self._families: list[dict] = []

        head = ttk.Frame(self)
        head.pack(fill=tk.X, padx=GAP_MD, pady=(GAP_MD, 4))
        ttk.Label(head, text="Vehicle families", font=FONT_UI_BOLD).pack(side=tk.LEFT)
        ttk.Button(head, text="Refresh", command=self.refresh).pack(side=tk.RIGHT)

        ttk.Label(
            self,
            text="Reuse on-disk atlases (civ_truck / ural / bus). No AI bake from this tab.",
            font=FONT_HINT,
            foreground=COLOR_MUTED,
            wraplength=520,
        ).pack(anchor=tk.W, padx=GAP_MD)

        cols = ("family", "atlas", "pngs", "facings")
        self._tree = ttk.Treeview(self, columns=cols, show="headings", height=12)
        self._tree.heading("family", text="Family")
        self._tree.heading("atlas", text="Atlas id")
        self._tree.heading("pngs", text="PNGs")
        self._tree.heading("facings", text="Facings")
        self._tree.column("family", width=140, stretch=True)
        self._tree.column("atlas", width=140, stretch=True)
        self._tree.column("pngs", width=60, stretch=False)
        self._tree.column("facings", width=70, stretch=False)
        self._tree.pack(fill=tk.BOTH, expand=True, padx=GAP_MD, pady=4)
        self._tree.bind("<<TreeviewSelect>>", self._on_tree_select)

        self._detail = tk.StringVar(value="Select a family to inspect atlas_meta.")
        ttk.Label(self, textvariable=self._detail, font=FONT_HINT, wraplength=520).pack(
            anchor=tk.W, padx=GAP_MD, pady=(0, GAP_MD)
        )
        self.refresh()

    def refresh(self) -> None:
        self._families = discover_vehicle_families()
        for iid in self._tree.get_children():
            self._tree.delete(iid)
        for fam in self._families:
            self._tree.insert(
                "",
                tk.END,
                iid=fam["family_id"],
                values=(
                    fam["family_id"],
                    fam.get("atlas_id") or "—",
                    fam.get("png_count", 0),
                    fam.get("facings") if fam.get("facings") is not None else "—",
                ),
            )
        sel = self.state.selected_vehicle_family_id
        if sel and self._tree.exists(sel):
            self._tree.selection_set(sel)
            self._tree.see(sel)
        self._on_log(f"vehicles · {len(self._families)} families on disk")

    def _on_tree_select(self, _event=None) -> None:
        sel = self._tree.selection()
        if not sel:
            return
        family_id = sel[0]
        self.state.selected_vehicle_family_id = family_id
        fam = next((f for f in self._families if f["family_id"] == family_id), None)
        if fam:
            bits = [
                f"folder={fam.get('folder')}",
                f"meta={'yes' if fam.get('has_meta') else 'missing'}",
            ]
            if fam.get("atlas_png"):
                bits.append(f"png={fam['atlas_png']}")
            if fam.get("tile_id"):
                bits.append(f"tile={fam['tile_id']}")
            self._detail.set(" · ".join(bits))
        if self._on_select:
            self._on_select(family_id)
