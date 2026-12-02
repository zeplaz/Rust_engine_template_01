"""Agent-facing validators — structured reports, not raw logs."""

from __future__ import annotations

from pathlib import Path

from .asset import validate_asset_glb
from .bevy import validate_bevy
from .cargo import validate_cargo
from .mcp_schema import validate_mcp_job, validate_mcp_spec
from .atlas_meta import validate_atlas_meta_v2
from .tile_batch import validate_tile_batch
from .visual_config import validate_visual_config
from .effect_spec import validate_effect_spec
from .sound_cue import validate_sound_cue_path
from .assembly_production import validate_assembly_snapshot, validate_assembly_snapshot_path
from .assembly_grammar_verify import (
    validate_assembly_grammar_verify,
    validate_assembly_grammar_verify_path,
    validate_assembly_p0_gate,
)
from .material_textures import validate_material_textures, validate_material_textures_path
from .tile_promotion import validate_tile_promotion
from .site_zone_grid import validate_site_zone_grid_path
from .studio_dcc import (
    validate_building_grammar_path,
    validate_massing_preview_path,
    validate_param_frame_path,
    validate_veg_species_path,
    validate_vehicle_grammar_path,
)
from .report import ValidationReport

__all__ = [
    "validate_cargo",
    "validate_bevy",
    "validate_mcp_spec",
    "validate_mcp_job",
    "validate_asset_glb",
    "validate_tile_batch",
    "validate_atlas_meta_v2",
    "validate_visual_config",
    "validate_effect_spec",
    "validate_sound_cue_path",
    "validate_assembly_snapshot",
    "validate_assembly_snapshot_path",
    "validate_assembly_grammar_verify",
    "validate_assembly_grammar_verify_path",
    "validate_assembly_p0_gate",
    "validate_material_textures",
    "validate_material_textures_path",
    "validate_tile_promotion",
    "validate_param_frame_path",
    "validate_massing_preview_path",
    "validate_building_grammar_path",
    "validate_vehicle_grammar_path",
    "run_validator",
]


def run_validator(
    name: str,
    target: str | None = None,
    *,
    package: str | None = None,
    compression_level: int = 3,
    use_cached: bool = False,
) -> ValidationReport:
    from rust_engine_mcp.paths import repo_root

    def _resolve(p: str | None) -> Path | None:
        if not p:
            return None
        path = Path(p)
        if not path.is_absolute():
            path = (repo_root() / path).resolve()
        else:
            path = path.resolve()
        return path

    if name == "cargo":
        return validate_cargo(
            package=package,
            use_cached_orchestrator=use_cached,
            compression_level=compression_level,
        )
    if name == "bevy":
        return validate_bevy(package=package, compression_level=compression_level)
    if name == "mcp_spec":
        if not target:
            raise ValueError("target path required for mcp_spec")
        return validate_mcp_spec(_resolve(target), compression_level=compression_level)
    if name == "mcp_job":
        if not target:
            raise ValueError("target path required for mcp_job")
        return validate_mcp_job(_resolve(target), compression_level=compression_level)
    if name == "asset_glb":
        if not target:
            raise ValueError("target path required for asset_glb")
        return validate_asset_glb(_resolve(target), compression_level=compression_level)
    if name == "tile_batch":
        if not target:
            raise ValueError("target path required for tile_batch")
        return validate_tile_batch(_resolve(target), compression_level=compression_level)
    if name == "atlas_meta_v2":
        if not target:
            raise ValueError("target path required for atlas_meta_v2")
        resolved = _resolve(target)
        vc: Path | None = None
        if resolved and resolved.is_file():
            try:
                import json

                meta = json.loads(resolved.read_text(encoding="utf-8"))
                vc_rel = str(meta.get("visual_config") or "")
                if vc_rel:
                    vc = _resolve(vc_rel)
            except (OSError, json.JSONDecodeError):
                pass
        return validate_atlas_meta_v2(resolved, visual_config_path=vc, compression_level=compression_level)
    if name == "visual_config":
        if not target:
            raise ValueError("target path required for visual_config")
        return validate_visual_config(_resolve(target), compression_level=compression_level)
    if name == "effect_spec":
        if not target:
            raise ValueError("target path required for effect_spec")
        return validate_effect_spec(_resolve(target), compression_level=compression_level)
    if name == "tile_promotion":
        if not target:
            raise ValueError("target path required for tile_promotion (building_definition JSON)")
        return validate_tile_promotion(
            building_definition_path=_resolve(target),
            ship=True,
            compression_level=compression_level,
        )
    if name == "assembly_grammar":
        if not target:
            raise ValueError("target path required for assembly_grammar (assembly snapshot JSON)")
        return validate_assembly_grammar_verify_path(
            _resolve(target), ship=True, compression_level=compression_level, full_p0=False
        )
    if name == "assembly_p0":
        if not target:
            raise ValueError("target path required for assembly_p0 (assembly snapshot JSON)")
        return validate_assembly_grammar_verify_path(
            _resolve(target), ship=True, compression_level=compression_level, full_p0=True
        )
    if name == "assembly_production":
        if not target:
            raise ValueError("target path required for assembly_production (assembly snapshot JSON)")
        return validate_assembly_snapshot_path(_resolve(target), ship=True, compression_level=compression_level)
    if name == "building_set_coverage":
        from rust_engine_mcp.grammar_build_set import validate_building_set_coverage

        return validate_building_set_coverage(compression_level=compression_level)
    if name == "grammar_integration":
        if not target:
            raise ValueError("target path required for grammar_integration (assembly snapshot JSON)")
        from rust_engine_mcp.grammar_integration import validate_grammar_integration_path

        return validate_grammar_integration_path(_resolve(target), ship=True, compression_level=compression_level)
    if name == "landscape_grammar":
        if not target:
            raise ValueError("target path required for landscape_grammar (LAND-DNA preset JSON)")
        from .landscape_grammar import validate_landscape_grammar_path

        return validate_landscape_grammar_path(_resolve(target), compression_level=compression_level)
    if name == "landscape_grammar_presets":
        from rust_engine_mcp.landscape_grammar_presets import validate_landscape_grammar_presets

        return validate_landscape_grammar_presets(compression_level=compression_level)
    if name == "arch_build_grammar":
        if not target:
            raise ValueError("target path required for arch_build_grammar (ARCH-DNA preset JSON)")
        from .arch_build_grammar import validate_arch_build_grammar_path

        return validate_arch_build_grammar_path(_resolve(target), compression_level=compression_level)
    if name == "site_zone_grid":
        if not target:
            raise ValueError("target path required for site_zone_grid (site_zone_grid_v1 JSON)")
        return validate_site_zone_grid_path(_resolve(target), compression_level=compression_level)
    if name == "render_variant":
        if not target:
            raise ValueError("target path required for render_variant (render_variant_job JSON)")
        from rust_engine_mcp.spine_render_contract import validate_render_variant_path

        return validate_render_variant_path(_resolve(target), compression_level=compression_level)
    if name == "build_graph":
        if not target:
            raise ValueError("target path required for build_graph (build_graph_v1 JSON)")
        from rust_engine_mcp.spine_build_graph import validate_build_graph_path
        from rust_engine_mcp.validators.report import ValidationIssue, ValidationReport

        try:
            classified = validate_build_graph_path(_resolve(target))
            ok = bool(classified.get("ok"))
            errs = classified.get("errors") or []
            issues = [
                ValidationIssue(
                    kind="BuildGraphContract",
                    severity="error",
                    file=str(_resolve(target)),
                    hint=e,
                    signature="build_graph_contract",
                )
                for e in errs
            ]
            return ValidationReport(
                validator="build_graph",  # type: ignore[arg-type]
                status="passed" if ok else "failed",
                compression_level=compression_level,
                summary=(
                    f"build_graph: {classified.get('topo_order')}"
                    if ok
                    else f"build_graph blocked: {errs[0] if errs else 'probe failed'}"
                ),
                error_count=len(issues),
                warning_count=0,
                errors=issues,
            ).compress(compression_level)
        except Exception as exc:  # noqa: BLE001
            return ValidationReport(
                validator="build_graph",  # type: ignore[arg-type]
                status="failed",
                compression_level=compression_level,
                summary=f"build_graph load/validate failed: {exc}",
                error_count=1,
                warning_count=0,
                errors=[
                    ValidationIssue(
                        kind="BuildGraphLoadError",
                        severity="error",
                        file=str(_resolve(target) or ""),
                        hint=str(exc),
                        signature="build_graph_load_error",
                    )
                ],
            ).compress(compression_level)
    if name == "tile_promotion_honest":
        if not target:
            raise ValueError("target path required for tile_promotion_honest (tile_batch JSON)")
        from rust_engine_mcp.tile_promotion_honest import validate_tile_promotion_honest_path

        return validate_tile_promotion_honest_path(
            _resolve(target), ship=True, honest_bake=True, compression_level=compression_level
        )
    if name == "sound_cue":
        if not target:
            raise ValueError("target path required for sound_cue (sound_cue_groups_v1 JSON)")
        return validate_sound_cue_path(_resolve(target), compression_level=compression_level)
    if name == "param_frame":
        if not target:
            raise ValueError("target path required for param_frame (param_frame_v1 JSON)")
        return validate_param_frame_path(_resolve(target), compression_level=compression_level)
    if name in ("massing_preview", "massing"):
        if not target:
            raise ValueError("target path required for massing_preview (massing_preview_v1 JSON)")
        return validate_massing_preview_path(_resolve(target), compression_level=compression_level)
    if name == "building_grammar":
        if not target:
            raise ValueError("target path required for building_grammar (building_grammar_v1 JSON)")
        return validate_building_grammar_path(_resolve(target), compression_level=compression_level)
    if name == "vehicle_grammar":
        if not target:
            raise ValueError(
                "target path required for vehicle_grammar (vehicle_grammar_v1 RON/JSON or grammar dir)"
            )
        return validate_vehicle_grammar_path(_resolve(target), compression_level=compression_level)
    if name == "veg_species":
        return validate_veg_species_path(
            _resolve(target) if target else None,
            compression_level=compression_level,
        )
    raise ValueError(f"unknown validator: {name}")
