"""APS-MAT-001 — Materials tab (library studio + preview modes)."""

from __future__ import annotations

import tkinter as tk
from tkinter import ttk

from .aps_paned import add_pane, horizontal_paned
from .aps_tooltips import bind_aps_tooltip
from .aps_theme import COLOR_MUTED, FONT_SMALL
from .aps_workflow_layout import workflow_intro, workflow_lane_banner, workflow_primary_row
from .material_browser import mount_material_library
from .material_preview_modes import MaterialPreviewModesPanel
from .state import ArtDomain, SuiteState


class MaterialsPanel(ttk.Frame):
    def __init__(
        self,
        master: tk.Misc,
        state: SuiteState,
        *,
        on_log,
        on_open_in_assembly=None,
        start_job=None,
    ) -> None:
        super().__init__(master, padding=8)
        self.state = state
        self._on_log = on_log

        workflow_intro(
            self,
            "Pick a material, preview it on the right, then assign on Assembly — that assignment is what ships.",
        )
        self._lane_banner = workflow_lane_banner(self)

        primary = workflow_primary_row(self)
        ttk.Label(
            primary,
            text="Studio library",
            font=("Segoe UI", 9, "bold"),
        ).pack(side=tk.LEFT)
        ttk.Label(
            primary,
            text="  ·  Drop PNGs in each profile folder, Reload preview, Use in Assembly when ready",
            foreground=COLOR_MUTED,
            font=FONT_SMALL,
        ).pack(side=tk.LEFT)

        body = horizontal_paned(self)
        body.pack(fill=tk.BOTH, expand=True, pady=4)
        lib_wrap = ttk.Frame(body, padding=2)
        add_pane(body, lib_wrap, weight=3, minsize=320)
        self.library = mount_material_library(
            lib_wrap,
            mount="studio",
            on_log=on_log,
            on_open_in_assembly=on_open_in_assembly,
            on_profile_selected=self._on_profile_selected,
            start_job=start_job,
        )
        self.library.pack(fill=tk.BOTH, expand=True)

        preview_wrap = ttk.Frame(body, padding=2)
        add_pane(body, preview_wrap, weight=2, minsize=240)
        self.preview_modes = MaterialPreviewModesPanel(preview_wrap, on_log=on_log)
        self.preview_modes.pack(fill=tk.BOTH, expand=True)
        bind_aps_tooltip(self.preview_modes, "mat_preview_modes")
        self.library.bind_tooltips()

    def set_domain(self, lane: str) -> None:
        if lane == ArtDomain.LANDSCAPE.value:
            self._lane_banner.configure(
                text="Landscape lane — material profiles remain buildings-only until E3 cross-lane profiles."
            )
        else:
            self._lane_banner.configure(text="Buildings lane — materials you assign on Assembly are what ships.")

    def _on_profile_selected(self, profile_id: str) -> None:
        self.preview_modes.set_profile(profile_id)

    def highlight_profile(self, profile_id: str | None) -> None:
        self.library.highlight_profile(profile_id)
        if profile_id:
            self.preview_modes.set_profile(profile_id)

    # -- Studio landing: keep the selected surface and channel; Apply returns a material reference
    def land(self, ctx):
        from .studio_landing import Landing

        lib = self.library
        self._landing_ctx = ctx
        self._landing_base = (lib._selected_id, self.preview_modes._mode_var.get())
        material = (ctx.surface or "").split(" · ")[0].strip().lower()
        slug = material.replace(" ", "_")
        match = next((e.profile_id for e in lib._entries
                      if material and (e.label.lower() == material or slug in e.profile_id.lower())), None)
        if match:
            self.highlight_profile(match)
        if ctx.kind == "Building":
            self.preview_modes._mode_var.set("wall_strip")
        landing = Landing(scope=f"Material for {ctx.surface or 'the draft surface'} · channel {ctx.channel or 'Lit'}",
                          apply_label="Use material")
        landing.facts.append(f"Preselected profile {match}" if match else
                             f"No profile matches {material or 'the draft finish'} · pick one; the surface is kept")
        if ctx.channel and ctx.channel != "Lit":
            landing.unavailable.append(f"{ctx.channel} map preview is Studio-only; this preview is Lit and the "
                                       "channel is returned unchanged")
        if not lib._entries:
            landing.unavailable.append("Material library is empty · add profile folders, then Reload")
            landing.apply_reason = "No material profiles to choose from"
        return landing

    def landing_value(self):
        ctx = getattr(self, "_landing_ctx", None)
        pid = self.library._selected_id
        if ctx is None or not pid:
            return None
        return {"material_ref": pid, "surface": ctx.surface, "channel": ctx.channel}

    def end_landing(self, action):
        base = getattr(self, "_landing_base", None)
        if action == "cancel" and base:
            if base[0] and base[0] != self.library._selected_id:
                self.highlight_profile(base[0])
            self.preview_modes._mode_var.set(base[1])
        self._landing_ctx = self._landing_base = None
