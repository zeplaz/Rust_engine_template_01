# UI-DEV-SWEEP: debug-named files in `src/gui`

Review only. Nothing was deleted or renamed. All nine rows were read in code; none was run, so each is **Traced**. Paths are under `src/`.

## Table

| File | Player sees or presses | Readers (symbol) | Runs in a normal game | Verdict | Card |
|---|---|---|---|---|---|
| `gui/hud/debug_cursor_readout.rs` | Nothing | Only `gui/hud/mod.rs` `pub mod`; a comment in `gui/hud/dock_shell.rs` | No. `DebugCursorReadoutPlugin` is never added | unused (remove) | UID-1 |
| `gui/hud/frame_budget_diagnostics.rs` | Nothing on screen; `warn!` log lines on anomalies | `render/probes/frame_perf.rs` (`bucket_ms`, schedules `finalize_frame_budget_diagnostics` in `Last`), `render/visual_perf_budget.rs` `sync_tile_raster_spike_feedback_system`, `engine/ux_orchestration.rs` `ux_frame_spike_watchdog`, `render/tile_world_fallback.rs`, `render/stage6_virtualization.rs` | Yes | debug only (move out of `src/gui`). Do not gate: the raster bucket sets `TileRasterSpikeFeedback::defer_zoom_dirty` | UID-2 |
| `gui/hud/context_tray_build_egui.rs` | With a build tool armed, the context tray drops to Peek and opens the Build tab | `construction/mod.rs` schedules `ensure_context_tray_peek_when_build_armed`; `gui/hud/sim_road_power_sheets_bevy.rs` test reads `CONTEXT_TRAY_BUILD_USE_BEVY` | Yes, that one system | play feature (rename). Remove the unused rest | UID-3 |
| `gui/hud/engineering_console.rs` | Engineering tray tab shows an overview. Pressing the open tab again opens the Engineering window: Close, Mass, Iterate, Prototype, +Qual, +Spare, +Std | `gui/hud/mod.rs` `SimHudPlugin`, `gui/hud/context_tray.rs` (`sync_engineering_tray_overview_system`, `context_tray_tab_click_system`) | Yes | play feature (rename) | UID-4 |
| `gui/camera_focus_debug.rs` | Nothing. The squares need `CAMERA_FOCUS_DEBUG=1` **and** `CameraFocusDebug::enabled`, and no code outside tests sets `enabled` true | `gui/gpu_tile_debug.rs` `build_tile_debug_instances`, `gui/hud/simulation_session.rs` `suppress_simulation_visual_debug_chrome`, `engine/test_harness.rs` `apply_test_scene_defaults`, `sim/effects/producers.rs` (`DEBUG_CHUNK_SPACING_WORLD`) | Plugin yes; update, trace and draw never | unused (remove), after the constant moves | UID-5 |
| `gui/gpu_tile_debug.rs` | Nothing. Rows are only pushed under `lod_paint_active()`, which is never true (above) | `engine/engine_with_worldgen.rs` adds `GpuTileDebugPlugin`; `construction/mod.rs` orders after `build_tile_debug_instances`; `render/pipelines/gpu_tile_debug_buffer.rs`, `gpu_tile_debug_draw.rs` | Yes, but clears an empty map each frame | unused (remove). Keep `TileDebugRenderHost` in `gui/tile_debug_types.rs`: fire, water and vegetation draws need it | UID-5 |
| `gui/map_presentation_diagnostics.rs` | Nothing | `gui/map_view/plugin.rs`, `gui/map_view/debug/map_fit_validator.rs` `validate_map_fit_system`, `gui/map_view/projection/mod.rs` (writes `viewport_extent`), `render/probes/visual_diagnostics.rs` (log) | Yes, but `record` and `record_fit_truth` have no outside caller, so `transform` stays `None` and the validator compares default values | unused (remove) | UID-6 |
| `gui/vfx_fire_test_focus.rs` | In `--test` scenes only, the camera jumps once to the fire, the towns or the dam flood area | `engine/engine_with_worldgen.rs` (adds `VfxFireTestFocusPlugin` only when `test_mode`), `engine/test_harness.rs` | No | debug only (move out of `src/gui`, into the engine harness) | UID-7 |
| `gui/lod_zone_authoring.rs` | No direct control. Changes detail level and update rate near settlements, objectives, hubs and junctions | `gui/world_representation.rs` schedules `refresh_lod_zone_registry`; `gui/representation_policy.rs` `apply_zone_policy`, `gui/camera_focus_debug.rs` | Yes | play feature (rename) | UID-8 |

## Follow-up cards (for the integrator)

| ID | Work | Smallest test |
|---|---|---|
| UID-1 | Delete the file, its `pub mod` and the two-line comment in `dock_shell.rs`. The file header still says it is registered in debug builds. Or register it behind `cfg(debug_assertions)` if the operator wants the readout | `cargo check`; lib tests `gui::` |
| UID-2 | Move to `src/render/probes/` as `frame_budget.rs`; update the re-export in `gui/hud/mod.rs` | `cargo test --lib -- visual_perf_budget frame_budget` |
| UID-3 | Rename to `context_tray_build.rs`. Remove `ContextTrayBuildDrawParams`, `CONTEXT_TRAY_BUILD_USE_BEVY` and the four `*_wired` / `*_line` helpers (test-shaped code). The test `peek_when_armed_clamps_expanded_to_peek` copies the logic; make it run the system | `App` test: armed tool, tray Expanded, one update, tray is Peek |
| UID-4 | Rename to `engineering_window.rs` | `App` test: set `EngineeringWindowRequest::open`, one update, one `EngineeringConsoleRoot` |
| UID-5 | Move `DEBUG_CHUNK_SPACING_WORLD` to a sim-side module (simulation code now imports a GUI constant). Then remove both debug files, the upload and draw pipelines, and the `CameraFocusDebug` writes in the harness and HUD | `cargo check`; `playcheck.py --scene dam` shows fire and water as before |
| UID-6 | Remove the file, `MapFitValidationLog`, `validate_map_fit_system`, the two tag entities and `MapDisplayTransform` if nothing else needs it | `cargo test --lib gui::` |
| UID-7 | Move to `src/engine/` next to `test_harness.rs` | `playcheck.py --scene dam` still frames the flood |
| UID-8 | Rename to `lod_zone_sources.rs` | `cargo test --lib lod_zone` |

## Hypotheses found on the way (not proven)

1. **Traced, LOD zone units.** `gui/representation_policy.rs` `apply_zone_policy` measures from `zone.center` (tiles, `lod_zone_authoring.rs` `world_center_from_chunk`, radius in tiles) to `frame.focus_chunk` (chunk index, `gui/world_representation.rs`). Zones would then act near the map origin, not under the camera. Smallest test: one zone at chunk (10, 10), camera on it, assert it changes `RepresentationResult`. Own card: LOD-ZONE-UNITS.
2. **Traced, Engineering window.** In `engineering_console.rs`, `engineering_doctrine_click_system` always changes `frame.designs.first()`, and the three nudge buttons always use the Military stream. The window does not say which design or stream. Smallest test: two designs, press Mass, check which one changed.

## Not covered

No test or playcheck was run (review ticket; the integrator runs them).
