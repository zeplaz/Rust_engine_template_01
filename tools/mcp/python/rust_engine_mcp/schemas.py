"""JSON schema validation for AssetSpec and GeometryJob."""

from __future__ import annotations

import json
from functools import lru_cache
from pathlib import Path
from typing import Any

import jsonschema

from .paths import schemas_dir


def _load_schema(name: str) -> dict[str, Any]:
    path = schemas_dir() / name
    return json.loads(path.read_text(encoding="utf-8"))


def validate_asset_spec(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("asset_spec_v1.schema.json"))


def validate_geometry_job(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("geometry_job_v1.schema.json"))


def validate_studio_task(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("studio_task_v1.schema.json"))


def validate_param_frame(data: dict[str, Any]) -> None:
    """S0 ParamFrame — Studio DCC parametric frame (IO-09 / ECS-15 / PCG-06). No sim occupation."""
    jsonschema.validate(instance=data, schema=_load_schema("param_frame_v1.schema.json"))


def validate_massing_preview(data: dict[str, Any]) -> None:
    """VOXEL-MASSING-PRES-001 / IO-09 — presentation-only columns; no sim occupation."""
    jsonschema.validate(instance=data, schema=_load_schema("massing_preview_v1.schema.json"))


def validate_module_contract(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("module_contract_v1.schema.json"))


@lru_cache(maxsize=4)
def _building_validator(source: str):
    schema = json.loads(source)
    cls = jsonschema.validators.validator_for(schema)
    cls.check_schema(schema)
    return cls(schema)


def validate_building_grammar(data: dict[str, Any]) -> None:
    source = (schemas_dir() / "building_grammar_v1.schema.json").read_text(encoding="utf-8")
    _building_validator(source).validate(data)


def validate_vehicle_grammar(data: dict[str, Any]) -> None:
    """PLAN-3D-UNITS-v1 U-1 — vehicle_grammar_v1 (RON interchange as dict)."""
    jsonschema.validate(instance=data, schema=_load_schema("vehicle_grammar_v1.schema.json"))


def vehicle_grammar_errors(data: dict[str, Any]) -> list:
    """Every schema error, for editors that show them all."""
    return list(jsonschema.Draft202012Validator(_load_schema("vehicle_grammar_v1.schema.json")).iter_errors(data))


def validate_assembly_snapshot(data: dict[str, Any]) -> None:
    snap = _load_schema("assembly_snapshot_v1.schema.json")
    node = _load_schema("assembly_graph_node_v1.schema.json")
    tags = _load_schema("aps_tag_taxonomy_v1.schema.json")
    base = schemas_dir().as_uri() + "/"
    store = {
        snap.get("$id", ""): snap,
        node.get("$id", ""): node,
        tags.get("$id", ""): tags,
        f"{base}assembly_graph_node_v1.schema.json": node,
        f"{base}aps_tag_taxonomy_v1.schema.json": tags,
    }
    resolver = jsonschema.RefResolver(base_uri=base, referrer=snap, store=store)
    jsonschema.validate(instance=data, schema=snap, resolver=resolver)


def validate_aps_tag_taxonomy(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("aps_tag_taxonomy_v1.schema.json"))


def validate_assembly_build_job(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("assembly_build_job_v1.schema.json"))


def validate_tile_variant_bake_job(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("tile_variant_bake_job_v1.schema.json"))


def validate_render_variant_job(data: dict[str, Any]) -> None:
    """SPINE-RENDER-001 — schema + production/smoke role contract."""
    from rust_engine_mcp.spine_render_contract import validate_render_variant_job as _validate

    _validate(data)


def validate_build_graph(data: dict[str, Any]) -> None:
    """SPINE-BUILD-001 — schema + DAG depends_on contract."""
    from rust_engine_mcp.spine_build_graph import validate_build_graph as _validate

    _validate(data)


def validate_variant_set(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("variant_set_v1.schema.json"))


def validate_variant_graph(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("variant_graph_v1.schema.json"))


def validate_variant_catalog(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("variant_catalog_v1.schema.json"))


def validate_atlas_meta_v2(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("atlas_meta_v2.schema.json"))


def validate_visual_config(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("visual_config_v1.schema.json"))


def validate_arch_build_grammar(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("arch_build_grammar_v0.schema.json"))


def validate_landscape_grammar(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("landscape_grammar_v0.schema.json"))


def validate_sound_cue_groups(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("sound_cue_groups_v1.schema.json"))


def validate_effect_spec(data: dict[str, Any]) -> None:
    """Draft 2020-12 — required for effect_spec_v1 allOf spawn_hook conditionals (R-SCHEMA-1)."""
    from jsonschema import Draft202012Validator

    schema = _load_schema("effect_spec_v1.schema.json")
    Draft202012Validator(schema).validate(data)


def validate_witness_integrity_catalog(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("witness_integrity_rules_v1.schema.json"))


def validate_heatmap_ramp(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("heatmap_ramp_v1.schema.json"))


def load_json_file(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))
