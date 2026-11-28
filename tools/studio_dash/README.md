# Studio dashboards

Static HTML from JSON for APS, mission tools, and world-builder — same loop as `tools/sim_review/` (JSON artifact → `debug_runs/studio_dash/*.html`).

## Vehicle family (PLAN-ARTIST-STUDIO-VEHICLE-REFINE-v1)

Reuse on-disk fleet sheets — do **not** bake new AI art.

| Asset | Path |
|:---|:---|
| Catalog (engine) | `assets/configs/vehicles/vehicle_atlas_catalog.ron` |
| Config | `assets/configs/vehicles/vehicle_configs.json` |
| Sheets | `assets/textures/vehicles/civ_truck_01/`, `ural_01/`, `bus_01/` |
| Atlas meta | `…/atlas_meta.json` per family |
| Runtime bind | `src/presentation/vehicle_atlas.rs` + `truck_view.rs` |

Studio next (S1): Variants picker over catalog families; promote gates already use keyframe_pack spine.

## Frame QC + massing QC

| Kind | Helper | Example input |
|:---|:---|:---|
| **Param frame** | `frame_qc.frame_qc_view` | `tools/mcp/schemas/examples/param_frame_rail_warehouse_v1.json` |
| **Massing preview** | `massing_qc.massing_qc_view` | `assets/configs/buildings/examples/massing_preview_pilot_rail_warehouse_v1.json` |
| **HTML** | `render_report.write_report` | self-contained dark-theme table report |

```text
python tools/studio_dash/render_report.py <report.json> -o debug_runs/studio_dash/out.html
python tools/studio_dash/qc_smoke.py
python -m rust_engine_mcp.cli studio-dash-render <report.json> -o debug_runs/studio_dash/out.html
```

Smoke (checked-in examples → HTML):

```powershell
python tools/studio_dash/qc_smoke.py
# wrote debug_runs/studio_dash/frame_qc_smoke.html
# wrote debug_runs/studio_dash/massing_qc_smoke.html
```

Mission / worldgen / QC adapters:

```python
from studio_dash.mission_adapter import (
    emit_frame_qc_dashboard,
    emit_massing_qc_dashboard,
    emit_mission_dashboard,
    emit_worldgen_dashboard,
)
emit_frame_qc_dashboard(payload)  # ParamFrame dict
emit_massing_qc_dashboard(massing_preview_dict)
```

Tests: `python -m pytest tools/studio_dash/tests/test_render_report.py -q`

Voxel presentation demo: [`demo_massing_override.md`](demo_massing_override.md) · parent plan slice **S3** (`plan_ref_books_upgrade_v3.md`).

Charter: `src/dev/plan_artist_studio_expansion_v1.md` · dual-cite **IO-09** · **ECS-15** · **PCG-06** + `asset_pipeline` · `shape_grammars`.