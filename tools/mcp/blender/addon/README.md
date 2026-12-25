# Rust Engine Studio — Blender addon

Shared operators for the Artist Studio task bus (PLAN-ARTIST-STUDIO-EXPANSION-v1).

## Enable

From `tools/mcp/python`, `python -m rust_engine_mcp.cli install-art-plugins blender` copies and enables it. By hand:

1. Symlink or copy `rust_engine_studio/` into Blender’s addons folder, **or**
2. Preferences → Add-ons → Install → select a zip of `rust_engine_studio/`.
3. Enable **Import-Export: Rust Engine Studio**.

For a copied or zipped install, point `RUST_ENGINE_REPO` at the checkout before
starting Blender. The symlink install discovers it automatically. StudioTask
operators also need the MCP Python dependencies available to Blender. The two
study imports use Blender's bundled Python and the checkout alone.

## Operators

| Operator | Action |
|:---|:---|
| Consume APS Handoff | Read latest `*.blender_handoff` from `tools/mcp/jobs/studio_tasks/` |
| Poll Studio Task | Print/status of `StudioTask` JSON (same `rust_engine_mcp.studio_task.read_task` as CLI `studio-task-status`) |
| Escalate ParamFrame Hints | Enqueue child StudioTasks from `escalate.*_path` on a ParamFrame (parity with `studio-task-escalate`) |
| Run Geometry Job JSON | Enqueue a StudioTask and wait for an isolated background Blender worker. Keep the current scene open. |
| Import Studio Material | Choose a staged `recipe.json` to create a new material without assigning it. |
| Import Texture Pack | Add the materials cut from a scan as assets, with optional 4 m sample planes. Painting and saving the image edits the Studio's own file. |
| Import Building Study | Choose the same recipe to add an editable mesh at the origin. Enable **Add study key and sky lights** in the file browser for a separate light collection. |
| Open Staging | Open `assets/staging` |

APS writes handoffs via `python -m rust_engine_mcp.cli studio-task-handoff <task_id>`.
See the [design and lighting workflow](../../../../docs/artist_studio_workflow.md) for study exports.

Headless escalate (IO-09 · LEGACY `pipeline_app_layer`):

```powershell
python -m rust_engine_mcp.cli studio-task-enqueue --kind param_frame --seed 1 --payload tools/mcp/schemas/examples/param_frame_rail_warehouse_v1.json --task-id my_pf
python -m rust_engine_mcp.cli studio-task-escalate --task-id my_pf
python -m rust_engine_mcp.cli studio-task-status my_pf_esc_massing_export
```
