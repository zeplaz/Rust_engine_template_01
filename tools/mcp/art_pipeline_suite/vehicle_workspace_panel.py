"""Vehicles lane — Workspace tab. Status, tags, generation history and promotion checks for one family.

Headless helpers (no Tk) carry all logic; the panel only renders their output:

- ``VEHICLE_TAG_VOCAB`` / ``vehicle_sheet_tags`` / ``vehicle_tag_vocabulary_audit`` — artist labels for
  load, lighting and glow tags (no raw snake_case on screen)
- ``vehicle_generation_history`` — provenance, seed, grammar massing in metres, sheet lineage, reuse, gaps
- ``vehicle_promotion_checks`` — gate list (pass / warn / fail / skip) + verdict; the engine reads only
  families whose verdict is not Blocked
- ``vehicle_game_read_notes`` — promote-down / bubble-up lines (what the game cannot show yet)
"""

from __future__ import annotations

import hashlib
import tkinter as tk
from pathlib import Path
from tkinter import ttk
from typing import Any, Callable

from rust_engine_mcp.paths import repo_root

from .aps_theme import COLOR_MUTED, FONT_HINT, FONT_MONO_SMALL, FONT_UI_BOLD, GAP_MD
from .state import SuiteState
from .vehicle_families_panel import (
    ENGINE_STATES,
    GRAMMAR_DIR_REL,
    JOB_STATUS_LABELS,
    grammar_expected_spread,
    load_vehicle_catalog,
    load_vehicle_family_spec,
    load_vehicle_grammar_summary,
    massing_qc_line,
    vehicle_family_rows,
    vehicle_job_status,
    vehicle_massing_qc,
)

try:
    from PIL import Image, ImageTk
except ImportError:  # pragma: no cover — preview soft-fails without Pillow
    Image = None  # type: ignore
    ImageTk = None  # type: ignore

# ---------------------------------------------------------------- tag vocabulary

# tag_id → (artist label, one-line context). Glow tags are keyed by emission band.
VEHICLE_TAG_VOCAB: dict[str, tuple[str, str]] = {
    "load_empty": ("Empty", "No cargo — the truck returns or waits for a pickup."),
    "load_full": ("Loaded", "Carrying cargo — players read a delivery under way."),
    "light_midday": ("Midday", "Neutral daylight sheet."),
    "light_night": ("Night", "Night sheet — headlights and cab glow."),
    "glow_off": ("No glow", "No emissive lights on this sheet."),
    "glow_engine": ("Engine glow", "Night emission level the engine ships (about 3–4)."),
    "glow_strong": ("Strong glow · off-catalog", "Bright study sheet; kept in the spec, not shipped."),
    "status_authored": ("Authored", "Own sheet drawn for this state."),
    "status_baked": ("Baked", "Drawn from the vehicle's own shape file."),
    "status_reused": ("Reused", "Copied from another sheet until this state is drawn."),
    "engine_on": ("In engine", "The engine catalog loads this sheet."),
    "engine_off": ("Studio only", "Pinned in the spec; the engine never loads it."),
}

GLOW_STRONG_MIN = 8.0


def vehicle_sheet_tag_ids(sheet: dict[str, Any]) -> list[str]:
    emission = float(sheet.get("emission_level") or 0.0)
    if emission <= 0.0:
        glow = "glow_off"
    elif emission >= GLOW_STRONG_MIN:
        glow = "glow_strong"
    else:
        glow = "glow_engine"
    return [
        f"load_{sheet['load']}",
        f"light_{sheet['lighting']}",
        glow,
        f"status_{sheet.get('status', 'authored')}",
        "engine_on" if sheet.get("engine_catalog") else "engine_off",
    ]


def vehicle_tag_label(tag_id: str) -> str:
    return VEHICLE_TAG_VOCAB.get(tag_id, (tag_id.replace("_", " ").capitalize(), ""))[0]


def vehicle_sheet_tags(sheet: dict[str, Any]) -> list[tuple[str, str]]:
    """``[(label, hint), …]`` for one spec sheet — what the chips/tooltips show."""
    out = []
    for tid in vehicle_sheet_tag_ids(sheet):
        label, hint = VEHICLE_TAG_VOCAB.get(tid, (vehicle_tag_label(tid), ""))
        out.append((label, hint))
    return out


def vehicle_tag_vocabulary_audit(spec: dict[str, Any] | None = None) -> dict[str, Any]:
    """Every tag the spec produces has an artist label + hint, and no label is raw snake_case."""
    if spec is None:
        spec = load_vehicle_family_spec() or {}
    used: set[str] = set()
    for fam in spec.get("families", []):
        for sh in fam.get("sheets", []):
            used.update(vehicle_sheet_tag_ids(sh))
    missing = sorted(t for t in used if t not in VEHICLE_TAG_VOCAB)
    snake = sorted(t for t, (label, _h) in VEHICLE_TAG_VOCAB.items() if "_" in label)
    no_hint = sorted(t for t, (_l, hint) in VEHICLE_TAG_VOCAB.items() if not hint.strip())
    return {
        "used": sorted(used),
        "missing": missing,
        "snake_case_labels": snake,
        "missing_hints": no_hint,
        "green": not (missing or snake or no_hint),
    }


# ---------------------------------------------------------------- generation history


def vehicle_spec_family(family_id: str, spec: dict[str, Any] | None) -> dict[str, Any] | None:
    """The family's entry in the sheet list, or None."""
    return next((f for f in (spec or {}).get("families", []) if f["family_id"] == family_id), None)


def vehicle_sheet_frame(family_id: str, index: int, *, repo: Path | None = None) -> tuple[dict | None, int, int]:
    """``(sheet, index held to range, sheet count)`` for one family. The sheet is None when it has none."""
    fam = vehicle_spec_family(family_id, load_vehicle_family_spec(repo=repo))
    sheets = (fam or {}).get("sheets") or []
    if not sheets:
        return None, index, 0
    index = max(0, min(index, len(sheets) - 1))
    return sheets[index], index, len(sheets)


def vehicle_sheet_tag_line(sheet: dict[str, Any]) -> str:
    return " / ".join(label for label, _h in vehicle_sheet_tags(sheet))


def vehicle_generation_history(
    family_id: str,
    *,
    spec: dict[str, Any] | None = None,
    repo: Path | None = None,
    jobs_dir: Path | None = None,
    plain: bool = False,
) -> list[str]:
    """Read-only lineage lines, newest decision last. ``plain`` leaves out code names and hashes."""
    root = repo or repo_root()
    if spec is None:
        spec = load_vehicle_family_spec(repo=root) or {}
    fam = vehicle_spec_family(family_id, spec)
    lines: list[str] = []
    grammar = load_vehicle_grammar_summary(family_id, repo=root)
    if grammar:
        dims = " × ".join(
            f"{grammar[k]:.1f} m" for k in ("length_m", "width_m", "height_m") if grammar[k] is not None
        )
        wheels = f", {grammar['wheels']} wheels" if grammar.get("wheels") else ""
        lines.append(
            f"Shape: {dims}{wheels}"
            if plain
            else f"Grammar seed {grammar['seed']} · massing {dims}{wheels} ({grammar['path']})"
        )
    else:
        lines.append("No shape file yet" if plain else "No vehicle grammar file — massing proportions unknown")
    if fam is None:
        lines.append(
            "No sprite sheets have been made for it"
            if plain
            else "Not in the family spec — no pinned sheets, no provenance"
        )
        return lines
    prov = {"legacy_prebaked": "Legacy pre-baked sheets", "keyframe_pack_rebake": "Keyframe-pack re-bake"}
    seed = spec.get("seed")
    if plain:
        baked = "Sheets drawn from the shape" if fam.get("bake") else "Sheets made before the Studio"
        lines.append(baked)
    else:
        lines.append(
            f"{prov.get(spec.get('provenance'), spec.get('provenance'))} · "
            + (f"render seed {seed}" if seed is not None else "no render seed recorded; identity pinned by sha256")
        )
    for sh in fam.get("sheets", []):
        tags = ", ".join(label for label, _h in vehicle_sheet_tags(sh))
        lines.append(
            f"Sheet {Path(sh['path']).name} · {tags}" + ("" if plain else f" · sha {sh['sha256'][:10]}")
        )
    for r in fam.get("engine_reuse", []):
        state = f"{vehicle_tag_label('load_' + r['load'])} · {vehicle_tag_label('light_' + r['lighting'])}"
        source = r["reuses_variant"]
        lines.append(
            f"{state}: the game shows the {source.replace('_', ' ')} picture"
            if plain
            else f"Engine reuses {source} for {state}"
        )
    job = vehicle_job_status(family_id, jobs_dir=jobs_dir)
    if plain:
        word = "none recorded" if job["state"] == "legacy" else JOB_STATUS_LABELS.get(job["state"], job["state"])
        lines.append(f"Last sheet job: {word}" + (f" — {job['error']}" if job.get("error") else ""))
        return lines  # The open gaps are the checks' job; the sheet list words them in code names.
    lines.append(f"Bake job: {job['label']}")
    for gap in spec.get("gaps", []):
        if gap.startswith(family_id) or f" {family_id} " in f" {gap} ":
            lines.append(f"Open gap: {gap}")
    return lines


# ---------------------------------------------------------------- promotion checks

CHECK_ORDER = (
    "in_spec",
    "sheets_pinned",
    "massing_qc",
    "atlas_meta",
    "engine_bound",
    "catalog_matches_spec",
    "own_art",
    "off_catalog_excluded",
    "load_visible",
    "night_read",
)

CHECK_LABELS = {
    "in_spec": "Family has a spec entry",
    "sheets_pinned": "Sheets on disk match pinned sha256",
    "massing_qc": "Massing QC (grid, facings, silhouette)",
    "atlas_meta": "atlas_meta validates",
    "engine_bound": "Engine catalog binds all four states",
    "catalog_matches_spec": "Engine catalog matches the spec",
    "own_art": "Uses its own art (not a stand-in)",
    "off_catalog_excluded": "Studio-only sheets stay out of the engine",
    "load_visible": "Loaded state has its own sheet",
    "night_read": "Night state has its own sheet",
}


def _check(cid: str, status: str, detail: str, sheet: str | None = None) -> dict[str, str]:
    """``sheet`` is the repo path of the sheet to look at, when the check is about one."""
    out = {"id": cid, "label": CHECK_LABELS[cid], "status": status, "detail": detail}
    if sheet and status in ("fail", "warn"):
        out["sheet"] = sheet
    return out


def vehicle_promotion_checks(family_id: str, *, repo: Path | None = None) -> dict[str, Any]:
    """Promotion gate for one family.

    ``verdict`` ∈ Blocked | Promoted with gaps | Promoted. Any ``fail`` blocks; ``warn`` = player-visible
    gap the engine papers over with reuse. Checks after a failed prerequisite are ``skip``.
    A vehicle with a shape file and no sheets anywhere is ``shape_only``: the game draws it from its
    shape, so nothing about sheets blocks it.
    """
    from rust_engine_mcp.validators.atlas_meta import validate_atlas_meta_v2

    root = repo or repo_root()
    spec = load_vehicle_family_spec(repo=root) or {}
    catalog = load_vehicle_catalog(spec, repo=root)
    fam = vehicle_spec_family(family_id, spec)
    cat = catalog.get(family_id)
    # Only when both lists could be read: an unreadable list must not pass a vehicle.
    if catalog and fam is None and cat is None and (root / GRAMMAR_DIR_REL / f"{family_id}.ron").is_file():
        checks = [_check("in_spec", "pass", "No sprite sheets: the game draws it from its shape")]
        checks += [_check(cid, "skip", "not needed without sprite sheets") for cid in CHECK_ORDER[1:]]
        return {"family_id": family_id, "verdict": "Promoted", "checks": checks, "shape_only": True}
    row = next((r for r in vehicle_family_rows(repo=root) if r["family_id"] == family_id), None)
    checks: list[dict[str, str]] = []

    if fam is None:
        checks.append(_check("in_spec", "fail", "Add a family entry with pinned sheets before promotion."))
    else:
        checks.append(_check("in_spec", "pass", f"{len(fam['sheets'])} sheet(s) pinned"))

    if fam is not None:
        bad = []
        bad_paths = []
        for sh in fam["sheets"]:
            p = root / sh["path"]
            if not p.is_file():
                bad.append(f"{Path(sh['path']).name} missing")
                bad_paths.append(sh["path"])
            elif hashlib.sha256(p.read_bytes()).hexdigest() != sh["sha256"]:
                bad.append(f"{Path(sh['path']).name} changed on disk")
                bad_paths.append(sh["path"])
        checks.append(
            _check("sheets_pinned", "fail" if bad else "pass", "; ".join(bad) or "all match", next(iter(bad_paths), None))
        )
        qc = vehicle_massing_qc(
            fam, repo=root, expected_spread=grammar_expected_spread(load_vehicle_grammar_summary(family_id, repo=root))
        )
        flagged = next((s["path"] for s in fam["sheets"] for i in qc["issues"] if i.startswith(f"{s['variant']}:")), None)
        checks.append(_check("massing_qc", qc["status"], massing_qc_line(qc), flagged))
        rep = validate_atlas_meta_v2(root / fam["atlas_meta"])
        checks.append(
            _check("atlas_meta", "pass" if rep.status == "passed" else "fail", str(rep.summary or rep.status))
        )
    else:
        for cid in ("sheets_pinned", "massing_qc", "atlas_meta"):
            checks.append(_check(cid, "skip", "needs a spec entry"))

    if cat is None:
        checks.append(_check("engine_bound", "fail", "Not in vehicle_atlas_catalog.ron"))
    else:
        have = set(cat["sheets"])
        missing = [f"{a}/{b}" for a, b in ENGINE_STATES if (a, b) not in have]
        checks.append(_check("engine_bound", "fail" if missing else "pass", ", ".join(missing) or "4/4 states"))

    if fam is not None and cat is not None:
        expected = {(s["load"], s["lighting"]): s["path"] for s in fam["sheets"] if s["engine_catalog"]}
        by_variant = {s["variant"]: s["path"] for s in fam["sheets"]}
        for r in fam.get("engine_reuse", []):
            expected[(r["load"], r["lighting"])] = by_variant.get(r["reuses_variant"], "?")
        diff = [f"{a}/{b}" for (a, b), p in expected.items() if cat["sheets"].get((a, b)) != p]
        checks.append(_check("catalog_matches_spec", "fail" if diff else "pass", ", ".join(diff) or "agrees"))
    else:
        checks.append(_check("catalog_matches_spec", "skip", "needs spec and engine entries"))

    stand_in = (row or {}).get("stand_in_of")
    if stand_in:
        checks.append(_check("own_art", "fail", f"Borrows {stand_in} sheets until its own art is baked"))
    elif fam is not None:
        checks.append(_check("own_art", "pass", "sheets live in its own folder"))
    else:
        checks.append(_check("own_art", "skip", "needs a spec entry"))

    if fam is not None:
        off = {s["path"] for s in fam["sheets"] if not s["engine_catalog"]}
        leaked = sorted(Path(p).name for p in off & set((cat or {}).get("sheets", {}).values()))
        checks.append(
            _check("off_catalog_excluded", "fail" if leaked else "pass", ", ".join(leaked) or f"{len(off)} kept out")
        )
        reused = {(r["load"], r["lighting"]) for r in fam.get("engine_reuse", [])}
        full_reused = sorted(f"{a}/{b}" for a, b in reused if a == "full")
        night_reused = sorted(f"{a}/{b}" for a, b in reused if b == "night")

        def stood_in(axis: str, value: str) -> str | None:
            by_variant = {s["variant"]: s["path"] for s in fam["sheets"]}
            rows = (r for r in fam.get("engine_reuse", []) if r[axis] == value)
            return next((by_variant.get(r["reuses_variant"]) for r in rows), None)

        checks.append(
            _check(
                "load_visible",
                "warn" if full_reused else "pass",
                f"reuses another sheet for {', '.join(full_reused)} — players cannot see cargo"
                if full_reused
                else "empty and loaded differ",
                stood_in("load", "full"),
            )
        )
        checks.append(
            _check(
                "night_read",
                "warn" if night_reused else "pass",
                f"reuses another sheet for {', '.join(night_reused)} — no lights at night"
                if night_reused
                else "own night sheets",
                stood_in("lighting", "night"),
            )
        )
    else:
        for cid in ("off_catalog_excluded", "load_visible", "night_read"):
            checks.append(_check(cid, "skip", "needs a spec entry"))

    statuses = {c["status"] for c in checks}
    verdict = "Blocked" if "fail" in statuses else ("Promoted with gaps" if "warn" in statuses else "Promoted")
    return {"family_id": family_id, "verdict": verdict, "checks": checks}


def vehicle_game_read_notes(promotion: dict[str, Any]) -> list[str]:
    """Promote-down / bubble-up lines derived from the gate (studio ⇄ game balance)."""
    by_id = {c["id"]: c for c in promotion["checks"]}
    notes: list[str] = []
    if promotion.get("shape_only"):
        return ["No sprite sheets: the game draws this vehicle from its shape."]
    if by_id.get("load_visible", {}).get("status") == "warn":
        notes.append(
            "Bubble up: the game tracks cargo load, but this family shows no difference — author a loaded sheet."
        )
    if by_id.get("night_read", {}).get("status") == "warn":
        notes.append("Bubble up: night convoys read as daytime — author a night sheet.")
    if by_id.get("own_art", {}).get("status") == "fail":
        notes.append("Bubble up: the game spawns this unit kind but draws borrowed art — bake its own family.")
    if promotion["verdict"] == "Promoted":
        notes.append("Promote down: all four load × light states ship — check them on trucks in play.")
    return notes


# ---------------------------------------------------------------- Tk panel


class VehicleWorkspacePanel(ttk.Frame):
    """Workspace for the selected vehicle family: status, tags, history, promotion gate, preview."""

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
        self.last_promotion: dict[str, Any] | None = None
        self.sheet_index = 0  # selected sheet frame, kept across refreshes and Studio landings
        self.sheet_count = 0

        head = ttk.Frame(self)
        head.pack(fill=tk.X, padx=GAP_MD, pady=(GAP_MD, 4))
        ttk.Label(head, text="Vehicle workspace", font=FONT_UI_BOLD).pack(side=tk.LEFT)
        ttk.Button(head, text="Reload selection", command=self.refresh).pack(side=tk.RIGHT)

        self._title = tk.StringVar(value="No family selected — pick one in Families.")
        ttk.Label(self, textvariable=self._title, font=FONT_HINT, wraplength=560).pack(anchor=tk.W, padx=GAP_MD)
        self._status = tk.StringVar(value="")
        ttk.Label(self, textvariable=self._status, font=FONT_HINT, wraplength=560).pack(anchor=tk.W, padx=GAP_MD)

        body = ttk.Frame(self)
        body.pack(fill=tk.BOTH, expand=True, padx=GAP_MD, pady=4)

        left = ttk.Frame(body)
        left.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        ttk.Label(left, text="Promotion checks", font=FONT_UI_BOLD).pack(anchor=tk.W)
        self._checks = ttk.Treeview(left, columns=("check", "result", "detail"), show="headings", height=10)
        for col, text, width in (("check", "Check", 200), ("result", "Result", 60), ("detail", "Detail", 260)):
            self._checks.heading(col, text=text)
            self._checks.column(col, width=width, stretch=col == "detail")
        self._checks.pack(fill=tk.BOTH, expand=True, pady=(2, 4))
        ttk.Label(left, text="Generation history", font=FONT_UI_BOLD).pack(anchor=tk.W)
        self._history = tk.Text(left, height=9, width=64, wrap=tk.WORD, font=FONT_MONO_SMALL)
        self._history.pack(fill=tk.BOTH, expand=True, pady=(2, 0))

        right = ttk.Frame(body)
        right.pack(side=tk.LEFT, fill=tk.BOTH, expand=True, padx=(GAP_MD, 0))
        ttk.Label(right, text="Sheet preview", font=FONT_UI_BOLD).pack(anchor=tk.W)
        self._canvas = tk.Label(right, text="(no preview)", foreground=COLOR_MUTED)
        self._canvas.pack(fill=tk.BOTH, expand=True, pady=(2, 0))
        self._tags = tk.StringVar(value="")
        ttk.Label(right, textvariable=self._tags, font=FONT_HINT, wraplength=300).pack(anchor=tk.W, pady=(4, 0))

        self._notes = tk.StringVar(value="")
        ttk.Label(self, textvariable=self._notes, font=FONT_HINT, wraplength=560).pack(anchor=tk.W, padx=GAP_MD)
        ttk.Label(
            self,
            text="Ship path: spec → atlas_meta → vehicle_atlas_catalog.ron → truck_view bind. "
            "The engine loads only catalog sheets; Blocked families stay out.",
            font=FONT_HINT,
            foreground=COLOR_MUTED,
            wraplength=560,
        ).pack(anchor=tk.W, padx=GAP_MD, pady=(4, GAP_MD))

        self.refresh()

    def _clear(self) -> None:
        self._status.set("")
        self._tags.set("")
        self._notes.set("")
        self._history.delete("1.0", tk.END)
        for iid in self._checks.get_children():
            self._checks.delete(iid)
        self._canvas.configure(image="", text="(no preview)")
        self._photo = None
        self.last_promotion = None

    def refresh(self) -> None:
        self._clear()
        family_id = self.state.selected_vehicle_family_id
        if not family_id:
            self._title.set("No family selected — pick one in Families.")
            return
        try:
            row = next((r for r in vehicle_family_rows() if r["family_id"] == family_id), None)
        except ValueError as err:
            self._title.set(str(err))
            return
        if row is None:
            self._title.set(f"{family_id} — not found on disk, in the spec or in the engine catalog")
            return

        promo = vehicle_promotion_checks(family_id)
        self.last_promotion = promo
        job = vehicle_job_status(family_id, batch_id=row.get("batch_id"))
        self._title.set(f"{family_id} · {row['kind']} · {promo['verdict']}")
        self._status.set(f"{row['stage_label']} · job: {job['label']}")
        word = {"pass": "Pass", "warn": "Review", "fail": "Fail", "skip": "—"}
        for c in promo["checks"]:
            self._checks.insert("", tk.END, iid=c["id"], values=(c["label"], word[c["status"]], c["detail"]))
        self._history.insert("1.0", "\n".join(vehicle_generation_history(family_id)))
        self._notes.set("\n".join(vehicle_game_read_notes(promo)))

        preview = row.get("atlas_png")
        sheet, self.sheet_index, self.sheet_count = vehicle_sheet_frame(family_id, self.sheet_index)
        if sheet:
            preview = sheet["path"]
            tags = vehicle_sheet_tag_line(sheet)
            self._tags.set(f"Tags: {tags} | Sheet {self.sheet_index + 1}/{self.sheet_count}")
        self._show_preview(preview)
        self._on_log(f"vehicles workspace · {family_id} · {promo['verdict']}")

    def _show_preview(self, png_rel: str | None) -> None:
        png_path = repo_root() / png_rel if png_rel else None
        if not (png_path and png_path.is_file() and Image is not None and ImageTk is not None):
            hint = "Pillow missing" if Image is None else "no sheet on disk"
            self._canvas.configure(image="", text=f"({hint})")
            return
        try:
            img = Image.open(png_path)
            img.thumbnail((360, 360))
            self._photo = ImageTk.PhotoImage(img)
            self._canvas.configure(image=self._photo, text="")
        except OSError as exc:
            self._canvas.configure(image="", text=f"preview failed: {exc}")
            self._photo = None

    # -- Studio landing: preserve the selected vehicle, sheet frame and metadata
    def land(self, ctx):
        from .studio_landing import Landing

        self._landing_base = (self.state.selected_vehicle_family_id, self.sheet_index)
        if ctx.vehicle:
            self.state.selected_vehicle_family_id = ctx.vehicle
        self.sheet_index = max(0, ctx.sheet_frame)
        self.refresh()
        fam = self.state.selected_vehicle_family_id
        landing = Landing(scope=f"Vehicle sheets · {fam or 'no vehicle selected'}", apply_label="Use sheet")
        landing.facts += [f"Sheet frame {self.sheet_index + 1} of {self.sheet_count or 0} · {self._title.get()}",
                          f"Metadata: {self._tags.get() or 'no sheet tags'}",
                          f"{ctx.asset} is unchanged: vehicle sheets and texture drafts stay independent"]
        if not fam:
            landing.unavailable.append("No vehicle selected · choose one in Browse vehicle families")
            landing.apply_reason = "Select a vehicle first"
        elif not self.last_promotion:
            landing.unavailable.append(f"{fam} is not on disk, in the spec or in the engine catalog")
            landing.apply_reason = "The selected vehicle has no sheets to use"
        return landing

    def landing_value(self):
        fam = self.state.selected_vehicle_family_id
        if not fam or not self.last_promotion:
            return None
        return {"vehicle_family": fam, "sheet_frame": self.sheet_index,
                "verdict": self.last_promotion.get("verdict"), "tags": self._tags.get()}

    def end_landing(self, action):
        base = getattr(self, "_landing_base", None)
        if action == "cancel" and base and base != (self.state.selected_vehicle_family_id, self.sheet_index):
            self.state.selected_vehicle_family_id, self.sheet_index = base
            self.refresh()
        self._landing_base = None
