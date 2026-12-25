"""Assembly Editor (APS-UI-003b) — footprint grid, grammar, categorized semantic tags."""

from __future__ import annotations

import tkinter as tk
from tkinter import ttk

from .aps_history import History
from .assembly_footprint_section import AssemblyFootprintSectionMixin
from .assembly_grammar_section import AssemblyGrammarSectionMixin
from .assembly_metadata_section import AssemblyMetadataSectionMixin
from .assembly_panel_layout import AssemblyPanelLayoutMixin
from .assembly_preview_section import AssemblyPreviewSectionMixin
from .assembly_validation_section import AssemblyValidationSectionMixin
from .state import ArtDomain, SuiteState


class AssemblyPanel(
    AssemblyFootprintSectionMixin,
    AssemblyValidationSectionMixin,
    AssemblyPreviewSectionMixin,
    AssemblyMetadataSectionMixin,
    AssemblyGrammarSectionMixin,
    AssemblyPanelLayoutMixin,
    ttk.Frame,
):
    def __init__(
        self,
        master: tk.Misc,
        state: SuiteState,
        *,
        on_log,
        on_open_in_materials=None,
        start_job=None,
        assembly_service,
    ) -> None:
        super().__init__(master, padding=8)
        self.state = state
        self._on_log = on_log
        self._on_open_in_materials = on_open_in_materials
        self._start_job = start_job
        if assembly_service is None:
            raise ValueError("AssemblyPanel requires assembly_service (APSR-S2)")
        self._assembly = assembly_service
        self._selected_node_id: str | None = None
        self._semantic_tag_vars: dict[str, dict[str, tk.BooleanVar]] = {}
        self._variant_tag_vars: dict[str, tk.BooleanVar] = {}
        self._tag_category_frames: dict[str, ttk.LabelFrame] = {}
        self._material_profiles: list[str] = []
        self._grammar_set_tier = "G0"
        self.history = History(lambda: self._snapshot, self._restore_snapshot)
        self._build()

    @property
    def _snapshot(self) -> dict | None:
        return self._assembly.snapshot

    def _commit_snapshot(self, snap: dict) -> None:
        self._assembly.set_snapshot_data(snap)

    def _restore_snapshot(self, snap: dict) -> None:
        self._load_snapshot_into_ui(snap, path_hint=str(snap.get("written_path") or ""))
        self._set_validation_result("Assembly restored · press Save to keep it", ok=None)

    def set_domain(self, lane: str) -> None:
        if not hasattr(self, "_lane_banner"):
            from .aps_theme import COLOR_MUTED, FONT_UI

            self._lane_banner = ttk.Label(self, text="", font=FONT_UI, foreground=COLOR_MUTED)
            self._lane_banner.pack(anchor=tk.W, before=self.metadata_flow, pady=(0, 4))
        if lane == ArtDomain.LANDSCAPE.value:
            self._lane_banner.configure(text="Landscape page — the landscape preset decides what ships.")
        else:
            self._lane_banner.configure(text="What you save here is what ships.")

    # -- Studio landing: assembly tree for the draft's asset; Apply returns a copy + change list
    def land(self, ctx):
        from .studio_landing import Landing, snapshot_copy, terms

        self._landing_ctx = ctx
        self._landing_base = snapshot_copy(self._snapshot)
        snap = self._snapshot or {}
        aid = self.state.assembly_id or snap.get("assembly_id") or ""
        landing = Landing(scope=f"Assembly {aid or '(none loaded)'} for {ctx.asset}", apply_label="Apply to a copy")
        if not snap:
            landing.unavailable.append("No assembly loaded · pick a kit in Browse building kits and Send to assembly")
            landing.apply_reason = "Load or send an assembly first"
            return landing
        nodes = snap.get("nodes") or snap.get("modules") or []
        landing.facts.append(f"Assembly tree: {len(nodes)} nodes · {len(self.state.module_ids_in_assembly)} kit modules")
        words = terms(ctx)
        if words and not any(w in f"{aid} {snap.get('archetype_id', '')}".lower() for w in words):
            landing.facts.append(f"{aid or 'This assembly'} is not linked to {ctx.asset}; Apply makes a copy for it")
        return landing

    def landing_value(self):
        from .studio_landing import change_list, snapshot_copy

        ctx = getattr(self, "_landing_ctx", None)
        if ctx is None or not self._snapshot:
            return None
        changes = change_list(self._landing_base or {}, self._snapshot)
        return {"copy_of": ctx.asset, "assembly_id": self.state.assembly_id,
                "assembly": snapshot_copy(self._snapshot), "changes": changes or ["no edits · copy matches the assembly"]}

    def end_landing(self, action):
        base = getattr(self, "_landing_base", None)
        if action == "cancel" and base is not None and base != self._snapshot:
            self._commit_snapshot(base)
        self._landing_ctx = self._landing_base = None
