"""Production destination landing contract (W "Production destinations", "Quality and refresh checks").

The Studio hands a destination a read-only :class:`LandingContext` built from the open draft.
The destination panel answers ``land(context) -> Landing`` (what it shows, scope, units, losses
and which commands are unavailable, with the reason inline), ``landing_value()`` (what Apply
returns: a reference or a change list for a copy, never an in-place edit of the draft) and
``end_landing(action)`` (Cancel restores what the landing changed). The app returns a
:class:`LandingResult` to the Studio and the draft itself is never written here.

Shared kernel only: panels stay small adapters over these helpers.
"""
from __future__ import annotations

import copy
from dataclasses import dataclass, field
import re
import tkinter as tk
from tkinter import ttk
from typing import Any, Callable

KITS, MATERIALS, LAYOUT, LANDSCAPE, VEHICLES, DELIVERY = (
    "kits", "materials", "layout", "landscape", "vehicles", "delivery")

GROUPS = {
    "Browse building kits": KITS, "Edit an assembly": KITS, "Edit variants": KITS,
    "Browse material profiles": MATERIALS, "Edit effects": MATERIALS,
    "Edit parameter frames": LAYOUT, "Edit massing": LAYOUT,
    "Build landscapes": LANDSCAPE, "Landscape rules": LANDSCAPE, "Landscape states": LANDSCAPE,
    "Pack landscape atlas": LANDSCAPE,
    "Browse vehicle families": VEHICLES, "Inspect vehicle sheets": VEHICLES,
    "Pack a building atlas": DELIVERY, "Review jobs & handoffs": DELIVERY,
}
ACTIONS = ("apply", "cancel", "back")
# Destinations that hand nothing back to the design: no Apply button, and where the result goes instead.
NOTHING_BACK = {
    "Edit effects": "The effect stays with the scenario marker you assign it to",
    "Edit parameter frames": "Save hints file keeps the hints in their own file",
    "Edit massing": "Export writes the grid to its own file",
    "Build landscapes": "The chosen preset is used by the landscape rules, states and tiles pages",
    "Landscape rules": "Rules are only checked here; change them in the preset file",
    "Landscape states": "Checked states go on to the landscape tile bake",
    "Pack landscape atlas": "The tile sheet is written to staging until it is promoted",
    "Browse vehicle families": "Vehicles are edited and published on the Vehicles tab",
    "Inspect vehicle sheets": "Vehicles are edited and published on the Vehicles tab",
    "Pack a building atlas": "The tile sheet is written to staging until it is promoted",
    "Review jobs & handoffs": "Reports and Blender handoffs stay outside the design",
}
BAY_M = 4  # Studio plan bay edge in metres
STAGING = "assets/staging"
# Asset-name words too generic to filter a library by.
_GENERIC = {"industrial", "building", "studio", "draft", "untitled", "copy", "new", "the", "and"}


@dataclass(frozen=True)
class LandingContext:
    title: str
    group: str
    kind: str = "Building"
    step: str = ""
    asset: str = ""
    catalog_id: str = ""
    family: str | None = None
    dirty: bool = False
    revision: int = 0
    surface: str | None = None
    channel: str | None = None
    plan_bays: tuple[int, int] | None = None
    plan_counts: tuple[tuple[str, int], ...] = ()
    max_storeys: int = 0
    vehicle: str | None = None
    sheet_frame: int = 0
    job: dict | None = None

    def origin(self):
        flag = "unsaved changes kept in the Studio" if self.dirty else "saved"
        return f"From {self.asset or 'an untitled draft'} · {self.step or self.kind} · revision {self.revision} · {flag}"


@dataclass
class Landing:
    scope: str
    facts: list[str] = field(default_factory=list)
    unavailable: list[str] = field(default_factory=list)
    apply_label: str = "Apply"
    apply_reason: str = ""  # non-empty: Apply is disabled and says why

    def lines(self):
        return [self.scope, *self.facts, *(f"Unavailable · {u}" for u in self.unavailable)]


@dataclass(frozen=True)
class LandingResult:
    title: str
    action: str
    value: Any = None

    def describe(self):
        if self.action != "apply":
            return f"{self.title}: {'cancelled' if self.action == 'cancel' else 'back'} · draft unchanged"
        value = self.value or {}
        if "changes" in value:
            changes = value["changes"]
            head = "; ".join(changes[:3]) + (f" (+{len(changes)-3} more)" if len(changes) > 3 else "")
            return f"{self.title}: ready to apply to a copy of {value.get('copy_of')} · {head}"
        ref = next((f"{k.replace('_', ' ')} {v}" for k, v in value.items() if v), "nothing")
        return f"{self.title}: returned {ref}"


# ------------------------------------------------------------------ context

def context_for(lab, title, job=None):
    """Read-only landing context from the open Studio draft. Never mutates the lab."""
    kind = lab.kind
    draft = lab.draft
    catalog_id = str(getattr(draft, "catalog_id", "") or "")
    family = None
    if catalog_id:
        try:
            from rust_engine_mcp import study_equipment
            family = study_equipment.family_for(catalog_id)
        except (KeyError, ValueError, OSError):
            family = None
    names = getattr(lab, "names", {}) or {}
    asset = names.get(kind) or catalog_id or f"Untitled {kind.lower()}"
    surface = getattr(lab, "selected_surface", None)
    if surface is None:
        material = getattr(getattr(draft, "surface", None), "material", None)
        cursor = getattr(getattr(lab, "plan", None), "cursor", None)
        surface = material
        if material and kind == "Building" and cursor:
            surface = f"{material} · bay {cursor[0]+1},{cursor[1]+1}"
    channel_var = getattr(lab, "channel", None)
    plan_bays = counts = None
    storeys = 0
    if kind == "Building":
        plan_bays = (draft.width, draft.depth)
        heights = draft.heights()
        storeys = max(heights.values(), default=0)
        counts = (("bay heights", len(heights)), ("use tags", len(draft.zones)),
                  ("openings and features", len(draft.features)), ("courtyard marks", len(draft.yard)),
                  ("equipment pieces", len(draft.equipment)), ("wall sections", len(draft.wall_finishes)))
    return LandingContext(
        title=title, group=GROUPS.get(title, ""), kind=kind, step=getattr(lab, "step", ""), asset=asset,
        catalog_id=catalog_id, family=family, dirty=draft != lab.saved[kind],
        revision=len(lab.history[kind]), surface=surface,
        channel=channel_var.get() if channel_var is not None else None,
        plan_bays=plan_bays, plan_counts=counts or (), max_storeys=storeys,
        vehicle=catalog_id if kind == "Vehicle" and catalog_id else getattr(lab, "selected_vehicle", None),
        sheet_frame=int(getattr(lab, "sheet_frame", 0) or 0), job=job)


# ------------------------------------------------------------------ shared kernel

def terms(ctx):
    """Search words for filtering a library by the current asset and family."""
    words = [ctx.family] if ctx.family else []
    for word in re.split(r"[^a-z0-9]+", f"{ctx.catalog_id} {ctx.asset}".lower()):
        if len(word) >= 4 and word not in _GENERIC and word not in words:
            words.append(word)
    return [w.lower() for w in words if w]


def filter_rows(rows, words, text_of):
    """(rows shown, note). Rows matching any word; all rows with an inline note when none match."""
    rows = list(rows)
    if not words:
        return rows, "Draft has no catalog row or family · showing the whole library"
    hits = [r for r in rows if any(w in text_of(r).lower() for w in words)]
    if not rows:
        return rows, "Library is empty"
    if not hits:
        return rows, f"Nothing matches {', '.join(words)} · showing all {len(rows)}"
    return hits, f"{len(hits)} of {len(rows)} match {', '.join(words)}"


def change_list(before, after, path="", limit=40):
    """Readable differences between two JSON-like values, for an apply-to-a-copy summary."""
    out: list[str] = []

    def walk(a, b, at):
        if len(out) >= limit or a == b:
            return
        if isinstance(a, dict) and isinstance(b, dict):
            for key in sorted(set(a) | set(b), key=str):
                where = f"{at}.{key}" if at else str(key)
                if key not in a:
                    out.append(f"added {where}")
                elif key not in b:
                    out.append(f"removed {where}")
                else:
                    walk(a[key], b[key], where)
            return
        if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
            for i, (x, y) in enumerate(zip(a, b)):
                walk(x, y, f"{at}[{i}]")
            return
        out.append(f"changed {at or 'value'}")

    walk(before, after, path)
    return out


def snapshot_copy(value):
    return copy.deepcopy(value)


def plan_losses(ctx, kept=()):
    """Plan content a destination cannot carry. ``kept`` names the counts it does carry."""
    return [f"{n} {name}" for name, n in ctx.plan_counts if n and name not in kept]


def plan_scope(ctx):
    if not ctx.plan_bays:
        return f"{ctx.kind} draft · no bay plan"
    w, d = ctx.plan_bays
    return f"Authored plan {w} × {d} bays ({BAY_M} m) = {w*BAY_M} × {d*BAY_M} m"


def landscape_landing(ctx, state, what, *, output=None, comparison=None):
    """Landscape destinations keep preset, validation, state comparison and output in view."""
    preset = getattr(state, "selected_landscape_preset_id", None)
    word = {True: "passed", False: "failed", None: "not run"}
    facts = [
        f"Preset: {preset or 'none selected'}",
        f"Validation: preset {word[getattr(state, 'landscape_preset_validate_ok', None)]}"
        f" · rules {'saved' if getattr(state, 'landscape_grammar_saved', False) else 'not saved'}"
        f" · states catalog {word[getattr(state, 'landscape_catalog_validate_ok', None)]}",
        f"State comparison: {comparison or 'open Landscape states to compare intact and burnt rows'}",
        f"Output: {output or state.atlas_folder or 'not set'} · {staging_note(output or state.atlas_folder)}",
        f"{ctx.asset} stays unchanged; this work stays on the Landscape pages",
    ]
    return Landing(scope=f"Landscape · {what}", facts=facts)


def staging_note(folder):
    if not folder:
        return f"staging under {STAGING} until promoted"
    text = str(folder).replace("\\", "/")
    return "in staging (not promoted)" if STAGING in text else "outside staging: promote explicitly"


def job_lines(job):
    """Progress, failure and retry text for the last or running job."""
    if not job:
        return ["Jobs: none run this session"]
    state = job.get("state", "")
    step = f" · step {job.get('step_index', 0)+1}/{job.get('step_count', 1)}" if state == "RUNNING" else ""
    line = f"Job {job.get('label', '?')}: {state.lower()}{step}"
    if job.get("summary"):
        line += f" · {job['summary']}"
    out = [line]
    if state in ("FAILED", "CANCELLED"):
        out.append("Retry runs the same job again with the same inputs")
    return out


def delivery_landing(ctx, what, output, staging=None):
    facts = [f"Revision {ctx.revision} of {ctx.asset}" + (" · unsaved edits are not in the bake" if ctx.dirty else ""),
             f"Output: {output or 'not set'}", f"Staging: {staging or staging_note(output)}", *job_lines(ctx.job)]
    return Landing(scope=f"{what} · {ctx.asset}", facts=facts)


# ------------------------------------------------------------------ bar shown on the destination

class LandingBar(tk.Frame):
    """Context strip above a destination: origin, scope, facts, inline reasons, Apply/Cancel/Back."""

    def __init__(self, parent, on_action: Callable[[str], None], on_retry: Callable[[], None] | None = None):
        from .studio_shell import SPACE, explain_disabled, tool_colours

        colours = tool_colours()
        bg = colours["bg"]
        super().__init__(parent, bg=bg, padx=SPACE[2], pady=SPACE[1],
                         highlightthickness=1, highlightbackground=colours["edge"])
        self.text = tk.StringVar(self)
        self.reason = tk.StringVar(self)
        tk.Label(self, textvariable=self.text, bg=bg, fg=colours["text"], anchor="w",
                 justify="left", padx=0, pady=0, font=("Segoe UI", 9)).pack(side="left", fill="x", expand=True)
        buttons = tk.Frame(self, bg=bg)
        buttons.pack(side="right")
        self.back = ttk.Button(buttons, text="‹ Back", command=lambda: on_action("back"))
        self.cancel = ttk.Button(buttons, text="Cancel", command=lambda: on_action("cancel"))
        self.apply = ttk.Button(buttons, text="Apply", command=lambda: on_action("apply"))
        self.retry = ttk.Button(buttons, text="Retry job", command=on_retry or (lambda: None))
        # Back lives in the page header above; this strip only decides what happens to the draft.
        for item in (self.apply, self.cancel):
            item.pack(side="left", padx=(SPACE[1], 0))
        self.colours = colours
        self.reason_label = tk.Label(self, textvariable=self.reason, bg=bg, fg=colours["warn"], anchor="w",
                                     padx=0, pady=0, font=("Segoe UI", 9))
        self.reason_label.pack(side="bottom", fill="x")
        explain_disabled(self.apply, lambda: self.landing.apply_reason if self.landing else "", self.reason.set)
        self.landing: Landing | None = None

    def show(self, ctx, landing, can_retry=False):
        self.landing = landing
        self.text.set("\n".join([ctx.origin(), *landing.lines()]))
        self.apply.configure(text=landing.apply_label,
                             state="disabled" if landing.apply_reason else "normal")
        where = NOTHING_BACK.get(ctx.title)
        if where:
            self.apply.pack_forget()
        elif not self.apply.winfo_manager():
            self.apply.pack(side="left", padx=(4, 0), before=self.cancel)
        self.reason_label.configure(fg=self.colours["text" if where else "warn"])
        self.reason.set(where or landing.apply_reason)
        if can_retry:
            self.retry.pack(side="left", padx=(4, 0), before=self.cancel)
        else:
            self.retry.pack_forget()


def fallback_landing(ctx):
    return Landing(scope=f"{ctx.title}", unavailable=["This tool has no draft landing yet; changes stay in the tool"],
                   apply_reason="Nothing returns to the draft from this tool")
