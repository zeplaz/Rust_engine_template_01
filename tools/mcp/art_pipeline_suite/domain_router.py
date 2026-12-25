"""Lane config — buildings / landscape / vehicles tab sets (Option D IA + vehicle S1)."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any, NamedTuple

from rust_engine_mcp.paths import repo_root

from .state import ArtDomain, SuiteState

PREFS_REL = "debug_runs/aps_ui_prefs.json"

FLOW_CAVEAT = "Every button here runs the same tools the build pipeline uses."

BUILDINGS_TAB_LABELS = ("Building parts", "Material profiles", "Scenario effects", "Building assembly",
                        "Building variants", "Building tiles")
LANDSCAPE_TAB_LABELS = ("Landscape presets", "Landscape rules", "Landscape states", "Landscape tiles")
VEHICLES_TAB_LABELS = ("Vehicle families", "Vehicle sheets")


class Page(NamedTuple):
    """One old page: artist title, one line of purpose and the Studio page it belongs to."""

    title: str
    purpose: str
    part_of: str  # a DesignLab.nav_commands key


PAGES: dict[str, Page] = {
    "catalog": Page("Building parts", "Find a wall, roof or prop part and edit its details.", "Equipment kits"),
    "materials": Page("Material profiles", "Browse the older material library and make previews.", "Materials"),
    "effects": Page("Scenario effects", "Look at effects and assign one to a scenario marker.", "Toolboxes"),
    "assembly": Page("Building assembly", "Put a building together from parts and check it.", "Library"),
    "variants": Page("Building variants", "Make alternative looks of one assembly.", "Library"),
    "atlas": Page("Building tiles", "Bake a building's pictures and pack them into one sheet.", "Library"),
    "param_frame": Page("Layout hints", "Edit ordinal hints that guide a building layout.", "Toolboxes"),
    "voxel_massing": Page("3D grid", "Try rough building volumes on a small grid.", "Toolboxes"),
    "dashboard": Page("Jobs & reports", "Read reports and pass work to Blender.", "Toolboxes"),
    "landscape_presets": Page("Landscape presets", "Choose a landscape and inspect its layout.", "Toolboxes"),
    "landscape_grammar": Page("Landscape rules", "Read and check the rules of a landscape.", "Toolboxes"),
    "landscape_states": Page("Landscape states", "Compare intact and damaged landscape states.", "Toolboxes"),
    "landscape_atlas": Page("Landscape tiles", "Bake landscape pictures and pack them into one sheet.", "Toolboxes"),
    "vehicle_families": Page("Vehicle families", "See which vehicle families exist and their status.", "Vehicles"),
    "vehicle_workspace": Page("Vehicle sheets", "Inspect a vehicle's picture sheets and tags.", "Vehicles"),
}
# Pages with no pipeline step: tab title to step key.
EXTRA_STEP_KEYS = {PAGES[k].title: v for k, v in
                   (("param_frame", "param_frame"), ("voxel_massing", "massing"), ("dashboard", "dashboard"))}

AUTHORITY_BY_LANE: dict[str, str] = {
    ArtDomain.BUILDINGS.value: (
        "What ships: the Assembly you save here (its materials + tags). "
        "Catalog data and atlas tiles only feed into it."
    ),
    ArtDomain.LANDSCAPE.value: (
        "What ships: the Landscape preset you select here. "
        "Tiles are baked through the keyframe step only."
    ),
    ArtDomain.VEHICLES.value: (
        "What ships: the vehicle atlas folder you promote (facing × load × lighting). "
        "Reuse on-disk sheets first; engine truck_view binds the registry."
    ),
}

PIPELINE_STEPS_BY_LANE: dict[str, tuple[tuple[str, str], ...]] = {
    ArtDomain.BUILDINGS.value: (
        ("catalog", "Building parts"),
        ("materials", "Materials"),
        ("effects", "Effects"),
        ("assembly", "Assembly"),
        ("variants", "Variants"),
        ("atlas", "Tiles"),
    ),
    ArtDomain.LANDSCAPE.value: (
        ("presets", "Presets"),
        ("grammar", "Rules"),
        ("states", "States"),
        ("atlas", "Tiles"),
    ),
    ArtDomain.VEHICLES.value: (
        ("families", "Families"),
        ("workspace", "Sheets"),
    ),
}

FLOW_VERBS_BY_LANE: dict[str, tuple[tuple[str, str], ...]] = {
    ArtDomain.BUILDINGS.value: (
        ("send_to_assembly", "Send to Assembly"),
        ("bake_variants", "Bake variants"),
        ("pack_atlas", "Pack atlas"),
    ),
    ArtDomain.LANDSCAPE.value: (
        ("generate_grammar", "Generate grammar"),
        ("bake_states", "Bake states"),
        ("pack_lg5_atlas", "Pack landscape atlas"),
    ),
    ArtDomain.VEHICLES.value: (
        ("refresh_families", "Refresh families"),
        ("open_workspace", "Open workspace"),
    ),
}

# P7 Slice B — the spine is the ONE place that says "what's next". Each pipeline
# step maps to a single advance action: (next-step guidance, flow-verb key). The
# flow verb is the spine's "advance" button; the old always-on lane flow-verb row
# is dropped. Terminal steps (atlas) have no further advance verb.
NEXT_ACTION_BY_LANE: dict[str, dict[str, tuple[str, str | None]]] = {
    ArtDomain.BUILDINGS.value: {
        "param_frame": ("Edit and export the frame before opening the 3D grid.", None),
        "massing": ("Export a frame, pilot or custom grid to inspect the volume.", None),
        "dashboard": ("Review the report for your latest export.", None),
        "catalog": ("Send your selected module to the Assembly step.", "send_to_assembly"),
        "assembly": ("Assign materials, then run the ship check before you bake.", None),
        "materials": ("Choose a finish and assign it in Assembly.", None),
        "effects": (
            "Inspect effect settings before linking a marker.",
            None,
        ),
        "variants": ("Bake your variants into tiles on the Atlas step.", "bake_variants"),
        "atlas": ("Pack the tiles into the ship atlas.", "pack_atlas"),
    },
    ArtDomain.LANDSCAPE.value: {
        "presets": ("Check the preset and inspect its layout.", "generate_grammar"),
        "grammar": ("Validate states and open the sample batch.", "bake_states"),
        "states": ("Validate states and open the sample batch.", "bake_states"),
        "atlas": ("Pack the tiles into the landscape atlas.", "pack_lg5_atlas"),
    },
    ArtDomain.VEHICLES.value: {
        "families": ("Select a vehicle family, then open Workspace.", "open_workspace"),
        "workspace": ("Check the sheet and metadata before promotion.", None),
    },
}

# Artist label for each flow verb (sentence-case imperative; the spine button).
FLOW_VERB_LABELS: dict[str, str] = {
    "send_to_assembly": "Send to Assembly",
    "bake_variants": "Bake variants",
    "pack_atlas": "Pack atlas",
    "generate_grammar": "Check layout",
    "bake_states": "Prepare sample",
    "pack_lg5_atlas": "Pack landscape atlas",
    "refresh_families": "Refresh families",
    "open_workspace": "Open workspace",
}


def refresh_grammar_set_tier_on_state(state: SuiteState) -> str:
    """Cache grammar_set_tier() on suite state for spine copy."""
    from rust_engine_mcp import grammar_build_set

    body = grammar_build_set.grammar_set_tier()
    tier = str(body.get("tier") or "G0").upper()
    state.grammar_set_tier = tier
    return tier


def assembly_spine_copy_for_tier(tier: str) -> str:
    norm = str(tier or "G0").upper()
    if norm in ("G0", "G1"):
        return "Generate from building type"
    return "Tune shape bias; inspect rule chain"


def pipeline_step_label(lane: str, step_key: str, *, grammar_tier: str | None = None) -> str:
    if normalize_lane(lane) == ArtDomain.BUILDINGS.value and step_key == "assembly":
        return f"Assembly · {assembly_spine_copy_for_tier(grammar_tier or 'G0').lower()}"
    for key, label in pipeline_steps_for(lane):
        if key == step_key:
            return label
    return step_key.replace("_", " ").title()


def next_action_for(
    lane: str,
    step_key: str | None,
    *,
    grammar_tier: str | None = None,
) -> tuple[str, str | None]:
    """Return (guidance, flow_verb_key|None) for the current pipeline step.

    The spine uses this to drive its single "Next step:" line + advance button.
    """
    lane_norm = normalize_lane(lane)
    tier = str(grammar_tier or "G0").upper()
    if lane_norm == ArtDomain.BUILDINGS.value and step_key == "assembly":
        if tier in ("G0", "G1"):
            return ("Generate from your building type and district.", None)
        return ("Tune shape bias; inspect the rule chain after Generate.", None)

    lane_map = NEXT_ACTION_BY_LANE[lane_norm]
    if step_key and step_key in lane_map:
        return lane_map[step_key]
    # default: first step's action
    steps = pipeline_steps_for(lane)
    if steps:
        return lane_map.get(steps[0][0], ("", None))
    return ("", None)


def flow_verb_label(key: str | None) -> str:
    return FLOW_VERB_LABELS.get(key or "", "")


DES_APS_E1_IA_SIGN_ID = "DES-APS-E1-IA-OPTION-D-001"

CATALOG_SOURCE_BY_LANE: dict[str, str] = {
    ArtDomain.BUILDINGS.value: "building_modules",
    ArtDomain.LANDSCAPE.value: "landscape_presets",
    ArtDomain.VEHICLES.value: "vehicle_families",
}


def normalize_lane(raw: str | None) -> str:
    val = str(raw or ArtDomain.BUILDINGS.value).strip().lower()
    if val in (ArtDomain.LANDSCAPE.value, "landscape"):
        return ArtDomain.LANDSCAPE.value
    if val in (ArtDomain.VEHICLES.value, "vehicle", "vehicles"):
        return ArtDomain.VEHICLES.value
    return ArtDomain.BUILDINGS.value


def tab_labels_for(lane: str) -> tuple[str, ...]:
    norm = normalize_lane(lane)
    if norm == ArtDomain.LANDSCAPE.value:
        return LANDSCAPE_TAB_LABELS
    if norm == ArtDomain.VEHICLES.value:
        return VEHICLES_TAB_LABELS
    return BUILDINGS_TAB_LABELS


def catalog_source_for(lane: str) -> str:
    return CATALOG_SOURCE_BY_LANE[normalize_lane(lane)]


def authority_for(lane: str) -> str:
    return AUTHORITY_BY_LANE[normalize_lane(lane)]


def pipeline_steps_for(lane: str) -> tuple[tuple[str, str], ...]:
    return PIPELINE_STEPS_BY_LANE[normalize_lane(lane)]


def flow_verbs_for(lane: str) -> tuple[tuple[str, str], ...]:
    return FLOW_VERBS_BY_LANE[normalize_lane(lane)]


def tab_count_for(lane: str) -> int:
    return len(tab_labels_for(lane))


def verify_option_d_ia_contract() -> dict[str, Any]:
    """Static contract from design_aps_domain_ia_sign_v1.md — tab sets + lane-scoped chrome."""
    buildings_tabs = tab_labels_for(ArtDomain.BUILDINGS.value)
    landscape_tabs = tab_labels_for(ArtDomain.LANDSCAPE.value)
    buildings_flow = [k for k, _ in flow_verbs_for(ArtDomain.BUILDINGS.value)]
    landscape_flow = [k for k, _ in flow_verbs_for(ArtDomain.LANDSCAPE.value)]
    buildings_pipe = [k for k, _ in pipeline_steps_for(ArtDomain.BUILDINGS.value)]
    landscape_pipe = [k for k, _ in pipeline_steps_for(ArtDomain.LANDSCAPE.value)]
    # VSS-T4-005 added Effects after Materials (6 buildings tabs). Landscape stays 4.
    tab_set_swap = len(buildings_tabs) == 6 and len(landscape_tabs) == 4 and buildings_tabs != landscape_tabs
    flow_lane_scoped = buildings_flow == [
        "send_to_assembly",
        "bake_variants",
        "pack_atlas",
    ] and landscape_flow == ["generate_grammar", "bake_states", "pack_lg5_atlas"]
    pipeline_lane_scoped = buildings_pipe == [
        "catalog",
        "materials",
        "effects",
        "assembly",
        "variants",
        "atlas",
    ] and landscape_pipe == ["presets", "grammar", "states", "atlas"]
    ok = tab_set_swap and flow_lane_scoped and pipeline_lane_scoped
    return {
        "option_d_ia_contract_ok": ok,
        "tab_set_swap": tab_set_swap,
        "buildings_tab_count": len(buildings_tabs),
        "landscape_tab_count": len(landscape_tabs),
        "flow_lane_scoped": flow_lane_scoped,
        "pipeline_lane_scoped": pipeline_lane_scoped,
        "buildings_flow_keys": buildings_flow,
        "landscape_flow_keys": landscape_flow,
        "buildings_pipeline_keys": buildings_pipe,
        "landscape_pipeline_keys": landscape_pipe,
    }


def verify_option_d_shell_implementation() -> dict[str, Any]:
    """Runtime shell: dual notebook page sets — not label-rename on one 5-tab notebook."""
    try:
        from . import app as app_mod
    except ImportError as exc:
        return {"option_d_shell_ok": False, "shell_error": str(exc)}
    shell_ok = bool(getattr(app_mod, "OPTION_D_DUAL_NOTEBOOK", False))
    return {
        "option_d_shell_ok": shell_ok,
        "dual_notebook_flag": shell_ok,
        "reuses_building_panels_in_landscape_lane": not shell_ok,
    }


def des_aps_e1_ia_verdict(*, repo: Path | None = None) -> dict[str, Any]:
    """Static contract from design_aps_domain_ia_sign_v1.md — tab sets + lane-scoped chrome."""
    _ = repo
    contract = verify_option_d_ia_contract()
    shell = verify_option_d_shell_implementation()
    ok = bool(contract.get("option_d_ia_contract_ok")) and bool(shell.get("option_d_shell_ok"))
    reasons: list[str] = []
    if not contract.get("tab_set_swap"):
        reasons.append("tab_set_swap: expected 6 buildings + 4 landscape tab labels")
    if not contract.get("flow_lane_scoped"):
        reasons.append("flow_lane_scoped: flow verbs must differ per lane per sign-off")
    if not contract.get("pipeline_lane_scoped"):
        reasons.append("pipeline_lane_scoped: pipeline STEPS must differ per lane per sign-off")
    if not shell.get("option_d_shell_ok"):
        reasons.append("shell: dual notebook page sets required (not rename on shared Assembly/Variants)")
    return {
        "id": DES_APS_E1_IA_SIGN_ID,
        "verdict": "pass" if ok else "fail",
        "design_ref": "src/dev/design_aps_domain_ia_sign_v1.md",
        "reasons": reasons,
        **contract,
        **shell,
    }


def clear_cross_lane_selection(state: SuiteState, lane: str) -> None:
    """Lane switch does not carry selection across lanes."""
    norm = normalize_lane(lane)
    if norm == ArtDomain.LANDSCAPE.value:
        state.selected_module_id = None
        state.selected_module_ids = []
        state.selected_vehicle_family_id = None
    elif norm == ArtDomain.VEHICLES.value:
        state.selected_module_id = None
        state.selected_module_ids = []
        state.select_landscape_preset(None)
    else:
        state.select_landscape_preset(None)
        state.selected_vehicle_family_id = None


def load_active_lane(*, repo: Path | None = None) -> str:
    root = repo or repo_root()
    path = root / PREFS_REL
    if not path.is_file():
        return ArtDomain.BUILDINGS.value
    try:
        body = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return ArtDomain.BUILDINGS.value
    return normalize_lane(body.get("active_lane") or body.get("art_domain"))


def save_active_lane(lane: str, *, repo: Path | None = None) -> dict[str, Any]:
    root = repo or repo_root()
    path = root / PREFS_REL
    path.parent.mkdir(parents=True, exist_ok=True)
    norm = normalize_lane(lane)
    try:
        old = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        old = {}
    body = old if isinstance(old, dict) else {}
    body.update(active_lane=norm, art_domain=norm)
    path.write_text(json.dumps(body, indent=2) + "\n", encoding="utf-8")
    return body
