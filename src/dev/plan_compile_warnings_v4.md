# PLAN-COMPILE-WARNINGS-v4 — Round 3 narrow systems (fat arity)

**Opened:** 2026-12-07 · **CLOSED:** 2026-12-07 · **After:** v2 (rustc 0/0) · v3 (clippy 1099→920)  
**Rule:** [`rule_narrow_systems_v1.md`](rule_narrow_systems_v1.md) · bevy-simulation-grade §6  
**Exit:** rustc **0/0** · TMA **302 → 259** · **no ≥15-arg left** (worst arity **14**, 11 sites residual)

**R3-A result:** `too_many_arguments` **302 → 298**. Cleared the **28-arg** raster helper and **19-arg** preview base sample; `sync_hud_info_live_data` and `map_camera_apply_input` now ≤ 8 system params via one-domain `SystemParam`s. Rustc still **0/0**.

**R3-B result:** TMA **298 → 291**. Four 16-arg systems packed with one-domain `SystemParam`s: fire extract, world representation frame, world-preview raster, tile-fallback dirty. Rustc **0/0**.

**R3-C (gui/render follow-on) result:** TMA **291 → 287**. Packed `tile_world_fallback_rasterize` / sync spawner / raster policy + `apply_representation_result`. Rustc **0/0**.

**R3-D result:** TMA **287 → 284**. Packed `map_camera_wheel_zoom_system`, `run_render_projection_graph`, `emit_world_fire_particles_from_projection`. Rustc **0/0**.

**R3-E result:** TMA **284 → 281**. Packed minimap compositor pass + heat-upload helper + fire-particle draw prepare. Rustc **0/0**.

**R3-F result:** TMA **281 → 279**. Packed 18-arg helpers `normalize_entry` (`ModuleEntryDraft`) + `write_world_gen_debug_report` (`WorldGenDebugReportArgs`). Rustc **0/0**. No remaining 17+/18-arg hits.

**R3-G result:** TMA **279 → 265**. Cleared **all remaining 16-arg** sites (construction execute/undo/redo/zones, combat resolve, logistics routes, site commit, script drain, compute dispatch, test harness logistics proof) plus a 15-arg batch (salvo schedule args, ops strip, power-line input, placement debug). Rustc **0/0**.

**R3-H result:** TMA **265 → 259**. Cleared last **6×15-arg** (road sheet actions, world_gen panel sync, preview readiness, building ghost commit helper, 2× harness logistics seed). Rustc **0/0**.

## Why this round

`too_many_arguments` / `type_complexity` were deferred as “noisy” — wrong label. Here they mark **wide systems and unpackaged helpers**. Clippy threshold is 7; repo gate is **≤ 8 system params**, one domain per `SystemParam`.

**Baseline (gui+render):** 154 `too_many_arguments` hits. Worst: `raster_tile_fallback_subregion` **28**, preview `base_rgba_for_tile` **19**, several systems at **15–16**.

## Slice R3-A (this session)

| Id | Target | Pattern | Accept |
|----|--------|---------|--------|
| R3-A1 | `render/tile_world_fallback.rs` `raster_tile_fallback_subregion` (28) | **Input struct** (helper, not a system) | ≤ 4 params |
| R3-A2 | `gui/editor/world_preview/layers.rs` `base_rgba_for_tile` (19) | **Input struct** | ≤ 6 params |
| R3-A3 | `gui/hud/live_data.rs` `sync_hud_info_live_data` (16) | **One-domain SystemParams** (sim / world / strategic / fire-ecology / presentation) | system ≤ 8 params |
| R3-A4 | `gui/tactical/map_camera.rs` `map_camera_apply_input` (16) | **One-domain SystemParams** (input / viewport / camera-write / pixel-path) | system ≤ 8 params |

Gate: `cargo check -p proc_A_dine01 --all-targets` 0/0 · clippy `too_many_arguments` count drops ≥ 4 (those sites). **Met.**

| Id | Status |
|----|--------|
| R3-A1 `RasterTileFallbackCtx` | **DONE** — was 28 args |
| R3-A2 `PreviewBaseSample` | **DONE** — was 19 args |
| R3-A3 HUD domain SystemParams | **DONE** — was 16 Res |
| R3-A4 MapCam * SystemParams | **DONE** — was 16 |

## Slice R3-B (this session)

| Id | Target | Pattern | Accept |
|----|--------|---------|--------|
| R3-B1 | `render/extraction/fire_visual_extract.rs` `extract_fire_simulation_snapshot` (16) | FireExtractTiming / State / Presence (+ existing OverlayInputs) | ≤ 8 |
| R3-B2 | `gui/world_representation.rs` `compute_world_representation_frame` (16) | WorldReprClockCam / LodInputs / Outputs | ≤ 8 |
| R3-B3 | `gui/editor/world_preview/render_raster.rs` `update_world_preview_texture` (16) | PreviewRasterUiInputs / TerrainAssets (+ existing packs) | ≤ 8 |
| R3-B4 | `render/tile_world_fallback.rs` `mark_tile_world_fallback_dirty_on_changes` (16) | DirtyChangeQueries / OverlayInputs / Writers | ≤ 8 |

| Id | Status |
|----|--------|
| R3-B1 fire extract | **DONE** |
| R3-B2 world representation | **DONE** |
| R3-B3 preview raster | **DONE** |
| R3-B4 tile dirty | **DONE** |

## Slice R3-C (gui/render follow-on)

| Id | Target | Status |
|----|--------|--------|
| R3-C1 | `tile_world_fallback_rasterize` (16) | **DONE** |
| R3-C2 | `tile_world_fallback_sync_spawner` (13) | **DONE** |
| R3-C3 | `sync_tile_fallback_raster_policy` (14) | **DONE** |
| R3-C4 | `apply_representation_result` (11) | **DONE** |

## Slice R3-D (gui/render 15-arg)

| Id | Target | Status |
|----|--------|--------|
| R3-D1 | `map_camera_wheel_zoom_system` (15) | **DONE** |
| R3-D2 | `run_render_projection_graph` (15) | **DONE** |
| R3-D3 | `emit_world_fire_particles_from_projection` (15) | **DONE** |

## Slice R3-E (minimap / particle draw)

| Id | Target | Status |
|----|--------|--------|
| R3-E1 | `run_minimap_compositor_pass` (15) | **DONE** |
| R3-E2 | `upload_minimap_heat_textures` (15 helper) | **DONE** — `MinimapHeatUploadSources` |
| R3-E3 | `prepare_world_fire_particle_draw_bind_group` (15) | **DONE** |

## Slice R3-F (18-arg helpers)

| Id | Target | Status |
|----|--------|--------|
| R3-F1 | `module_index::normalize_entry` (18) | **DONE** — `ModuleEntryDraft` |
| R3-F2 | `write_world_gen_debug_report` (18) | **DONE** — `WorldGenDebugReportArgs` |

## Slice R3-G (16-arg clear + 15-arg start)

| Band | Cleared |
|------|---------|
| 16-arg | construction execute/undo/zones, combat resolve, logistics refresh, site commit, script drain, compute dispatch, harness logistics proof |
| 15-arg (partial) | `SalvoScheduleArgs`, ops strip, power-line path input, placement debug, construction redo |

## Slice R3-H (last 15-arg) — CLOSED

| Id | Target | Status |
|----|--------|--------|
| R3-H1 | `sim_road_sheet_actions` (15) | **DONE** |
| R3-H2 | `sync_world_gen_panel` (15) | **DONE** |
| R3-H3 | `sync_world_preview_ready` (15) | **DONE** |
| R3-H4 | `try_commit_active_building_ghost` (15 helper) | **DONE** — `CommitBuildingGhostCtx` |
| R3-H5/6 | harness logistics seed systems (15) | **DONE** |

## Round 3 close

**Accept met for fat-arity band:** no TMA hits at **15+**. Residual **259** are mostly **8–14** (clip threshold 7); next program can open **v5** for ≤14 sweep + `type_complexity`.

## Anti-patterns (do not)

- One mega `HudSyncParams` spanning all domains to dodge the count
- Changing behavior / schedule order while packaging
- Blanketing `#[allow(clippy::too_many_arguments)]`
