"""Vehicles lane — Families tab. Lists vehicle families from disk, spec and engine catalog (reuse-first).

Headless helpers (no Tk) own every decision the panel shows; the Tk class only renders them:

- ``vehicle_family_rows``   — disk folders ⋈ ``vehicle_family_spec_v1.json`` ⋈ ``vehicle_atlas_catalog.ron``
- ``vehicle_job_status``    — bake job status (``tools/mcp/jobs/*.status.json``) or the honest legacy label
- ``vehicle_massing_qc``    — per-sheet grid/alpha read: used cells filled, unused empty, silhouette spread
- ``vehicle_dashboard_row`` — one summary line for the Studio dashboard vehicle row
"""

from __future__ import annotations

import hashlib
import io
import json
import re
import tkinter as tk
from pathlib import Path
from tkinter import ttk
from typing import Any, Callable

from rust_engine_mcp.paths import repo_root

from .aps_theme import COLOR_MUTED, FONT_HINT, FONT_UI_BOLD, GAP_MD
from .state import SuiteState

VEHICLES_TEX_REL = Path("assets/textures/vehicles")
VEHICLE_SPEC_REL = Path("assets/configs/vehicles/vehicle_family_spec_v1.json")
GRAMMAR_DIR_REL = Path("assets/configs/vehicles/grammar")
ENGINE_STATES: tuple[tuple[str, str], ...] = (
    ("empty", "midday"),
    ("empty", "night"),
    ("full", "midday"),
    ("full", "night"),
)

# stage id → artist label (ordered worst → best)
STAGE_LABELS: dict[str, str] = {
    "disk_only": "On disk only — not in family spec",
    "spec_only": "In spec — not bound in engine",
    "stand_in": "Engine stand-in — borrows another family's art",
    "promoted_gaps": "In engine — some states reuse another sheet",
    "promoted": "In engine — every state authored",
}

JOB_STATUS_LABELS: dict[str, str] = {
    "queued": "Queued",
    "running": "Running",
    "done": "Done",
    "failed": "Failed",
}

# Silhouette spread = largest / smallest facing bbox area. With a grammar, the sheet should land within
# this factor of length/width; without one, spreads above the fallback are flagged for review.
SILHOUETTE_SPREAD_TOLERANCE = 1.5
SILHOUETTE_SPREAD_WARN = 3.0


# ---------------------------------------------------------------- data sources


def load_vehicle_family_spec(*, repo: Path | None = None) -> dict[str, Any] | None:
    path = (repo or repo_root()) / VEHICLE_SPEC_REL
    if not path.is_file():
        return None
    try:
        spec = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(spec["families"], list):
            raise ValueError("families is not a list")
        return spec
    except (KeyError, TypeError, ValueError) as err:
        raise ValueError(f"{path.name} cannot be read: {err}") from err


def parse_vehicle_catalog(text: str) -> dict[str, dict[str, Any]]:
    """Parse ``vehicle_atlas_catalog.ron`` → ``{id: {kind, sheets: {(load, lighting): assets/…}}}``.

    Regex-only (no RON dependency). Paths gain the ``assets/`` prefix so they compare with the spec.
    """
    text = "\n".join(ln for ln in text.splitlines() if not ln.strip().startswith("//"))
    out: dict[str, dict[str, Any]] = {}
    for block in re.split(r"\(\s*id:\s*", text)[1:]:
        m = re.match(r'"([a-z0-9_]+)"', block)
        if not m:
            continue
        kind = re.search(r'kind:\s*"(\w+)"', block)
        rows = re.findall(r'\(load:\s*"(\w+)",\s*lighting:\s*"(\w+)",\s*path:\s*"([^"]+)"\)', block)
        out[m.group(1)] = {
            "kind": kind.group(1) if kind else None,
            "sheets": {(load, light): "assets/" + path for load, light, path in rows},
        }
    return out


def load_vehicle_catalog(spec: dict[str, Any] | None, *, repo: Path | None = None) -> dict[str, dict[str, Any]]:
    if not spec or not spec.get("engine_catalog"):
        return {}
    try:
        text = ((repo or repo_root()) / spec["engine_catalog"]).read_text(encoding="utf-8")
    except OSError:
        return {}
    return parse_vehicle_catalog(text)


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
                entry["batch_id"] = meta.get("batch_id")
                entry["facings"] = (meta.get("render_contract") or {}).get("facings")
                entry["atlas_png"] = meta.get("atlas_png")
            except (OSError, json.JSONDecodeError, TypeError):
                entry["meta_error"] = True
        out.append(entry)
    return out


def _own_folder(family_id: str) -> str:
    return f"{VEHICLES_TEX_REL.as_posix()}/{family_id}/"


def _stand_in_source(family_id: str, paths: list[str]) -> str | None:
    """Family whose folder the engine paths borrow (engine rule: own art = path names this family)."""
    prefix = VEHICLES_TEX_REL.as_posix() + "/"
    owners = {p[len(prefix):].split("/", 1)[0] for p in paths if p.startswith(prefix)}
    owners.discard(family_id)
    if not owners or any(p.startswith(_own_folder(family_id)) for p in paths):
        return None
    return sorted(owners)[0]


def vehicle_family_rows(*, repo: Path | None = None) -> list[dict[str, Any]]:
    """Merge disk folders, the family spec and the engine catalog into one row per family.

    Row keys: family_id, kind, stage, stage_label, in_spec, in_engine, stand_in_of,
    states_authored (engine states with own authored sheet, 0–4), states_reused,
    png_count, facings, folder, has_meta, atlas_png, batch_id.
    Order: spec families first (spec order), then catalog-only, then disk-only.
    """
    root = repo or repo_root()
    spec = load_vehicle_family_spec(repo=root)
    catalog = load_vehicle_catalog(spec, repo=root)
    disk = {f["family_id"]: f for f in discover_vehicle_families(repo=root)}
    spec_fams = {f["family_id"]: f for f in (spec or {}).get("families", [])}

    order: list[str] = list(spec_fams)
    order += [fid for fid in catalog if fid not in spec_fams]
    order += [fid for fid in disk if fid not in spec_fams and fid not in catalog]

    rows: list[dict[str, Any]] = []
    for fid in order:
        d = disk.get(fid, {})
        sf = spec_fams.get(fid)
        cf = catalog.get(fid)
        row: dict[str, Any] = {
            "family_id": fid,
            "kind": (sf or {}).get("kind") or (cf or {}).get("kind") or "—",
            "in_spec": sf is not None,
            "in_engine": cf is not None,
            "stand_in_of": None,
            "states_authored": 0,
            "states_reused": 0,
            "png_count": d.get("png_count", 0),
            "facings": d.get("facings") or ((sf or {}).get("grid") or {}).get("facings"),
            "folder": d.get("folder"),
            "has_meta": d.get("has_meta", False),
            "atlas_png": d.get("atlas_png"),
            "batch_id": d.get("batch_id"),
        }
        if sf is not None:
            authored = {(s["load"], s["lighting"]) for s in sf.get("sheets", []) if s.get("engine_catalog")}
            row["states_authored"] = len(authored & set(ENGINE_STATES))
            row["states_reused"] = len(sf.get("engine_reuse", []))
        if cf is not None and sf is None:
            row["stand_in_of"] = _stand_in_source(fid, list(cf["sheets"].values()))
        if cf is None:
            stage = "spec_only" if sf is not None else "disk_only"
        elif sf is None:
            stage = "stand_in" if row["stand_in_of"] else "disk_only"
        elif row["states_authored"] == len(ENGINE_STATES):
            stage = "promoted"
        else:
            stage = "promoted_gaps"
        row["stage"] = stage
        row["stage_label"] = STAGE_LABELS[stage]
        rows.append(row)
    return rows


# ---------------------------------------------------------------- job status


def vehicle_job_status(
    family_id: str,
    *,
    batch_id: str | None = None,
    jobs_dir: Path | None = None,
) -> dict[str, Any]:
    """Latest bake job touching this family, or the honest legacy label when none exists.

    Matches ``<jobs_dir>/*.status.json`` whose job_id contains the family id or the atlas batch id.
    Returns ``{state, label, job_id, error}``; state ∈ queued|running|done|failed|legacy.
    """
    if jobs_dir is None:
        jobs_dir = repo_root() / "tools" / "mcp" / "jobs"
    needles = {family_id} | ({batch_id} if batch_id else set())
    best: dict[str, Any] | None = None
    if jobs_dir.is_dir():
        for p in sorted(jobs_dir.glob("*.status.json")):
            job_id = p.name[: -len(".status.json")]
            if not any(n in job_id for n in needles):
                continue
            try:
                body = json.loads(p.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError):
                body = {"status": "failed", "error": "unreadable status file"}
            stamp = float(body.get("updated_at") or 0.0)
            if best is None or stamp >= best["_stamp"]:
                best = {"_stamp": stamp, "job_id": body.get("job_id") or job_id, **body}
    if best is None:
        return {
            "state": "legacy",
            "label": "No bake job — legacy pre-baked sheets, identity pinned by sha256",
            "job_id": None,
            "error": None,
        }
    state = str(best.get("status") or "queued").lower()
    word = JOB_STATUS_LABELS.get(state, state.capitalize())
    label = f"{word} · {best['job_id']}"
    if state == "failed" and best.get("error"):
        label += f" — {best['error']}"
    return {"state": state, "label": label, "job_id": best["job_id"], "error": best.get("error")}


# ---------------------------------------------------------------- massing QC


def load_vehicle_grammar_summary(family_id: str, *, repo: Path | None = None) -> dict[str, Any] | None:
    """Seed + proportions (metres) + wheel count from ``grammar/<family>.ron`` (regex, read-only)."""
    p = (repo or repo_root()) / GRAMMAR_DIR_REL / f"{family_id}.ron"
    try:
        text = p.read_text(encoding="utf-8")
    except OSError:
        return None

    def num(key: str) -> float | None:
        m = re.search(rf"\b{key}:\s*(-?[0-9.]+)", text)
        return float(m.group(1)) if m else None

    wheels = re.search(r"wheels:\s*Some\(\(count:\s*(\d+)", text)
    seed = num("seed")
    return {
        "path": (GRAMMAR_DIR_REL / f"{family_id}.ron").as_posix(),
        "seed": int(seed) if seed is not None else None,
        "length_m": num("length_m"),
        "width_m": num("width_m"),
        "height_m": num("height_m"),
        "wheels": int(wheels.group(1)) if wheels else None,
    }


def grammar_expected_spread(grammar: dict[str, Any] | None) -> float | None:
    """Side-on vs end-on silhouette ratio implied by the grammar (length / width, metres)."""
    if not grammar or not grammar.get("length_m") or not grammar.get("width_m"):
        return None
    return round(grammar["length_m"] / grammar["width_m"], 2)


# Sheet size, alpha flag and cell boxes, by the sheet's content and grid: unchanged sheets are read once.
_SHEET_CELLS: dict[tuple, tuple] = {}


def vehicle_massing_qc(
    family_spec: dict[str, Any],
    *,
    repo: Path | None = None,
    expected_spread: float | None = None,
) -> dict[str, Any]:
    """Grid + alpha read of every sheet in one spec family (Pillow; no Tk).

    Per sheet: size_ok, rgba, empty_used_cells, filled_unused_cells, bbox per facing (px w×h),
    silhouette_spread (largest / smallest bbox area across facings). ``expected_spread`` (grammar
    length / width) turns the spread check into a proportion check against the metric massing.
    Summary: ``status`` pass|warn|fail and plain-language ``issues``.
    """
    from PIL import Image  # local: panel import must not require Pillow

    root = repo or repo_root()
    g = family_spec["grid"]
    cols, rows_, tile = g["columns"], g["rows"], g["tile_px"]
    unused = set(g.get("unused_cells", []))
    want = (cols * tile, rows_ * tile)
    sheets: list[dict[str, Any]] = []
    issues: list[str] = []
    status = "pass"
    for sh in family_spec.get("sheets", []):
        rec: dict[str, Any] = {"variant": sh["variant"], "path": sh["path"]}
        p = root / sh["path"]
        if not p.is_file():
            rec["missing"] = True
            issues.append(f"{sh['variant']}: sheet file missing")
            status = "fail"
            sheets.append(rec)
            continue
        raw = p.read_bytes()
        key = (hashlib.sha256(raw).digest(), cols, rows_, tile)
        if key not in _SHEET_CELLS:
            with Image.open(io.BytesIO(raw)) as im:
                alpha = im.convert("RGBA").getchannel("A")
                cells = []
                for cell in range(cols * rows_):
                    x, y = (cell % cols) * tile, (cell // cols) * tile
                    cells.append(alpha.crop((x, y, x + tile, y + tile)).getbbox())
                if len(_SHEET_CELLS) > 256:
                    _SHEET_CELLS.clear()
                _SHEET_CELLS[key] = (im.size, im.mode == "RGBA", cells)
        size, rgba, cells = _SHEET_CELLS[key]
        rec["size_ok"] = size == want
        rec["rgba"] = rgba
        if not rec["size_ok"]:
            issues.append(f"{sh['variant']}: sheet size does not match the {cols}×{rows_} grid")
            status = "fail"
        if not rec["rgba"]:
            issues.append(f"{sh['variant']}: sheet has no alpha channel")
            status = "fail"
        empty_used: list[int] = []
        filled_unused: list[int] = []
        bboxes: dict[int, tuple[int, int]] = {}
        facing = 0
        for cell, bb in enumerate(cells):
            if cell in unused:
                if bb is not None:
                    filled_unused.append(cell)
                continue
            if bb is None:
                empty_used.append(cell)
            else:
                bboxes[facing] = (bb[2] - bb[0], bb[3] - bb[1])
            facing += 1
        rec["empty_used_cells"] = empty_used
        rec["filled_unused_cells"] = filled_unused
        rec["bbox_px"] = bboxes
        areas = [w * h for w, h in bboxes.values() if w * h > 0]
        rec["silhouette_spread"] = round(max(areas) / min(areas), 2) if areas else None
        if empty_used:
            issues.append(f"{sh['variant']}: facing cells with no pixels {empty_used}")
            status = "fail"
        if filled_unused:
            issues.append(f"{sh['variant']}: pixels in unused cells {filled_unused}")
            status = "fail"
        spread = rec["silhouette_spread"]
        if spread is not None:
            if expected_spread:
                lo, hi = expected_spread / SILHOUETTE_SPREAD_TOLERANCE, expected_spread * SILHOUETTE_SPREAD_TOLERANCE
                off = not (lo <= spread <= hi)
                why = f"silhouette spread ×{spread} vs grammar length/width ×{expected_spread}"
            else:
                off = spread > SILHOUETTE_SPREAD_WARN
                why = f"silhouette size varies ×{spread} across facings"
            if off:
                issues.append(f"{sh['variant']}: {why} — check scale per view")
                if status == "pass":
                    status = "warn"
        sheets.append(rec)
    return {
        "family_id": family_spec.get("family_id"),
        "status": status,
        "issues": issues,
        "sheets": sheets,
        "expected_spread": expected_spread,
    }


def massing_qc_line(qc: dict[str, Any]) -> str:
    word = {"pass": "3D grid check passed", "warn": "3D grid check — review", "fail": "3D grid check failed"}[qc["status"]]
    n = len(qc.get("sheets", []))
    if not qc.get("issues"):
        ratio = f", proportions match grammar ×{qc['expected_spread']}" if qc.get("expected_spread") else ""
        return f"{word} · {n} sheet(s), every facing filled, unused cells clear{ratio}"
    return f"{word} · " + "; ".join(qc["issues"][:3]) + (" …" if len(qc["issues"]) > 3 else "")


# ---------------------------------------------------------------- dashboard row


def vehicle_dashboard_row(
    rows: list[dict[str, Any]] | None = None,
    *,
    spec: dict[str, Any] | None = None,
    repo: Path | None = None,
) -> dict[str, Any]:
    """Summary for the Studio dashboard vehicle row (counts + one artist-facing line)."""
    if rows is None:
        rows = vehicle_family_rows(repo=repo)
    if spec is None:
        spec = load_vehicle_family_spec(repo=repo) or {}
    own = [r for r in rows if r["stage"] in ("promoted", "promoted_gaps")]
    stand_ins = [r for r in rows if r["stage"] == "stand_in"]
    pending = [r for r in rows if r["stage"] in ("spec_only", "disk_only")]
    authored = sum(r["states_authored"] for r in own)
    total = len(own) * len(ENGINE_STATES)
    gaps = list(spec.get("gaps", []))
    line = (
        f"Vehicles · {len(own)} families with own art · {len(stand_ins)} stand-ins"
        f" · {authored}/{total} engine states authored · {len(gaps)} open gaps"
    )
    if pending:
        line += f" · {len(pending)} not in engine"
    return {
        "own_art": len(own),
        "stand_ins": len(stand_ins),
        "pending": len(pending),
        "states_authored": authored,
        "states_total": total,
        "gaps": gaps,
        "line": line,
    }


# ---------------------------------------------------------------- Tk panel


class VehicleFamiliesPanel(ttk.Frame):
    """Pick a vehicle family from spec / engine catalog / on-disk atlas folders."""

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
        ttk.Button(head, text="Refresh", command=self.refresh).pack(side=tk.RIGHT)

        ttk.Label(
            self,
            text="Reuse on-disk atlases (civ_truck / ural / bus). Stand-ins borrow another family's "
            "sheets until their own art is baked. No AI bake from this tab.",
            font=FONT_HINT,
            foreground=COLOR_MUTED,
            wraplength=520,
        ).pack(anchor=tk.W, padx=GAP_MD)

        self._dashboard = tk.StringVar(value="")
        ttk.Label(self, textvariable=self._dashboard, font=FONT_HINT, wraplength=520).pack(
            anchor=tk.W, padx=GAP_MD, pady=(4, 0)
        )

        cols = ("family", "kind", "stage", "states", "pngs", "facings")
        self._tree = ttk.Treeview(self, columns=cols, show="headings", height=12)
        for col, text, width, stretch in (
            ("family", "Family", 110, True),
            ("kind", "Kind", 80, False),
            ("stage", "Engine status", 220, True),
            ("states", "Own states", 80, False),
            ("pngs", "PNGs", 50, False),
            ("facings", "Facings", 60, False),
        ):
            self._tree.heading(col, text=text)
            self._tree.column(col, width=width, stretch=stretch)
        self._tree.pack(fill=tk.BOTH, expand=True, padx=GAP_MD, pady=4)
        self._tree.bind("<<TreeviewSelect>>", self._on_tree_select)

        self._detail = tk.StringVar(value="Select a family to inspect its engine status and bake job.")
        ttk.Label(self, textvariable=self._detail, font=FONT_HINT, wraplength=520).pack(
            anchor=tk.W, padx=GAP_MD, pady=(0, GAP_MD)
        )
        self.refresh()

    def refresh(self) -> None:
        try:
            self._families = vehicle_family_rows()
            self._dashboard.set(vehicle_dashboard_row(self._families)["line"])
        except ValueError as err:
            self._families = []
            self._dashboard.set(str(err))
        for iid in self._tree.get_children():
            self._tree.delete(iid)
        for fam in self._families:
            stage = fam["stage_label"]
            if fam["stand_in_of"]:
                stage = f"Stand-in → {fam['stand_in_of']}"
            self._tree.insert(
                "",
                tk.END,
                iid=fam["family_id"],
                values=(
                    fam["family_id"],
                    fam["kind"],
                    stage,
                    f"{fam['states_authored']}/{len(ENGINE_STATES)}" if fam["in_spec"] else "—",
                    fam.get("png_count", 0),
                    fam.get("facings") if fam.get("facings") is not None else "—",
                ),
            )
        sel = self.state.selected_vehicle_family_id
        if sel and self._tree.exists(sel):
            self._tree.selection_set(sel)
            self._tree.see(sel)
        self._on_log(f"vehicles · {len(self._families)} families")

    def _on_tree_select(self, _event=None) -> None:
        sel = self._tree.selection()
        if not sel:
            return
        family_id = sel[0]
        self.state.selected_vehicle_family_id = family_id
        fam = next((f for f in self._families if f["family_id"] == family_id), None)
        if fam:
            job = vehicle_job_status(family_id, batch_id=fam.get("batch_id"))
            bits = [fam["stage_label"], f"job: {job['label']}"]
            if fam.get("folder"):
                bits.append(f"folder={fam['folder']}")
            self._detail.set(" · ".join(bits))
        if self._on_select:
            self._on_select(family_id)

    # -- Studio landing: preserve the selected vehicle; vehicle and texture flows stay independent
    def land(self, ctx):
        from .studio_landing import Landing

        self._landing_base = self.state.selected_vehicle_family_id
        landing = Landing(scope="Vehicle families", apply_label="Use vehicle")
        known = {f["family_id"] for f in self._families}
        if ctx.vehicle and ctx.vehicle in known and ctx.vehicle != self._landing_base:
            self._tree.selection_set(ctx.vehicle)
            self._tree.see(ctx.vehicle)
            self._on_tree_select()
        elif ctx.vehicle and ctx.vehicle not in known:
            landing.unavailable.append(f"Vehicle {ctx.vehicle} is not on disk, in the spec or in the engine catalog; "
                                       "the previous selection is kept")
        sel = self.state.selected_vehicle_family_id
        landing.facts += [f"Selected vehicle: {sel or 'none'} · sheet frame {ctx.sheet_frame + 1} · metadata in Inspect vehicle sheets",
                          f"{ctx.asset} is unchanged: vehicle sheets and texture drafts stay independent"]
        if not self._families:
            landing.unavailable.append("No vehicle families found · add atlases or the family spec, then Refresh")
            landing.apply_reason = "No vehicles to choose from"
        return landing

    def landing_value(self):
        sel = self.state.selected_vehicle_family_id
        return {"vehicle_family": sel} if sel else None

    def end_landing(self, action):
        base = getattr(self, "_landing_base", None)
        if action == "cancel" and base != self.state.selected_vehicle_family_id:
            self.state.selected_vehicle_family_id = base
            if base and self._tree.exists(base):
                self._tree.selection_set(base)
            elif not base:
                self._tree.selection_remove(*self._tree.selection())
        self._landing_base = None
