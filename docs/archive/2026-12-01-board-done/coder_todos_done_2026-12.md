# Open work board — done log (through 2026-12-01)

Finished rows moved off [`src/dev/coder_todos_v1.md`](../../../src/dev/coder_todos_v1.md) on 2026-12-01 so the board lists
only open / partial work. Text is as it stood on the board (dates are 2026). Any **residual** a row carried was
kept on the board as its own open item. Do not re-pick these.

Older closed work: [`2026-11-repo-cleanup/src-dev-archive/closed_programs/coder_todos_v1_2026-07.md`](../2026-11-repo-cleanup/src-dev-archive/closed_programs/coder_todos_v1_2026-07.md).

---

## #11 Map editor brush + scenario Load / Run / Stop **DONE** 12-05

| What | Where |
|:---|:---|
| Brush: Terrain tool drag on the editor minimap (`RelativeCursorPosition`, Bresenham between dabs, Shift lowers) sends `MapEditorBrushStroke`; `map_editor_apply_brush_strokes` is the one writer of editor tiles and commits every dab through `emit_editor_tile_commit_for_brush` → `editor_world_commit_to_simulation_system`. Radius / shape / height-biome / next-biome buttons on the palette | `gui/editor/map_editor/brush.rs`, `map_editor/mod.rs` |
| Map Save / Load buttons send `MapEditorMapSnapshotIoRequest` to the existing `map_editor_map_snapshot_io` reader (`assets/saves/maps/last.ron`) | `gui/editor/map_editor/mod.rs` |
| Scenario panel (F10): Next file / Load / Run / Stop → `ScenarioScriptPanelRequest` → `scenario_script_panel_apply_requests` drives `EngineScriptHost` (Load parks paused; Run resumes, or re-queues after completion); status line mirrors the host. Empty egui stubs deleted | `gui/editor/scenario_script_panel.rs` |
| Tests: 12 (stroke → tiles + commit bounds, biome kind, drag dabs, cursor → tile, settings, map-IO button, Load/Run/Stop/error/next-file) — `cargo test -p proc_A_dine01 --lib gui::editor::` 75/75 | |

## 2026-12-01 session (uncommitted at move time)

| What | Where |
|:---|:---|
| Bridge deck ↔ road height step fixed: deck starts on the draped road a ramp before each bank (`DeckProfile` / `DeckSpan`), ends equal the ribbon height; clearance 1.75 → 1.0 display units; trucks + deck picking use the same profile | `render/pixel_world/layers.rs`, `roads.rs` |
| Minimap blank fixed: compositor reads the GPU world bake on the GPU (bake has no CPU pixels → every pass was `UploadFailed`); bind group rebuilt per commit | `render/minimap_compositor/*`, `minimap_composite.wgsl` |
| Minimap north-up (texture rows were south-first) + rotates with the 3D camera yaw, fit-scaled; click / drag inverted through the transform | `gui/hud/minimap_window.rs`, `minimap_bevy_interaction.rs` |
| Minimap markers: roads, rail, sites, formations, trucks as pooled UI nodes (`MinimapMarkers`); live water layer from the voxel field (reservoir / flood) | `gui/hud/minimap_markers.rs`, `render/minimap_compositor/water.rs` |
| Minimap Close / Minimise / MAP stick (shell no longer forced open every frame) | `gui/hud/simulation_session.rs` |
| Hydro powerhouse is part of the dam: `DamBody::powerhouse` from the catalog row (`dam_embankment_hydro_v1`, `dam_gravity_hydro_v1`); per-dam MW (`HydroGenerationState::per_dam_mw`, no double count); powerhouse drawn at the dam toe; separate-site link (`link_dam_hydro_site_system`) deleted; DamFlood commits the hydro dam (`dam.s4_hydro_mw` 14.5 pass) | `construction/dam_barrier.rs`, `systems/water/hydro.rs`, `entities/production/power/systems.rs` |
| Powerhouse retrofit through the funnel: intent → validate → works bill hauled to the toe → build time → dam becomes its hydro variant; "Add powerhouse" on the dam card | `construction/site_upgrade.rs`, `gui/hud/dam_ops_card.rs` |
| Powerhouse flood damage: breach / overtop water over the toe batters it (`powerhouse_integrity_01`), trips turbines; water runs over it (not a wall). Verified `--scene dam`: tailwater 1.6–2.0 m no loss; breach wave 13.4 m → integrity 1.0 → 0 | `construction/dam_barrier.rs` |
| Works supply kernel shared by corridor, power-line and site-upgrade works (`supply_works_bill`) — removed the clone | `construction/corridor_works.rs` |
| Headless Blender: Blender 4.5.10 LTS installed (winget, blender.org MSI); `tools/mcp/config.local.json` (git-ignored) points at it; smoke `run-geometry` (door module) → GLB `validate-glb` valid, clean log | `tools/mcp` |
| Trucks face along the stretch they drive (2D sprite facing + voxel box heading) | `presentation/truck_view.rs`, `render/pixel_world/roads.rs` |

## Lane M — measure (DX-1 + PH-0 + WS-0) **DONE** 12-01

| Id | Result |
|:---|:---|
| DX-1 | `perf.frame_ms` from hitch + `pixel_world` remesh/live counts in dump |
| PH-0 | `system_ms` from `ScopeMsAccum` + `--test bigmap` entry (1408²) |
| WS-0 | `--test bigmap` / `--test hugemap` CLI + extents; multi-front / paging content residual |

Callers: `render/pixel_world/measure.rs`, `dev/sim_run_dump_reporters.rs`, `engine/launch_args.rs`, `engine/test_harness.rs`.

## Primary (NOW #1–#7)

| # | Item | Result |
|:---|:---|:---|
| 1 | DamFlood P1 playcheck score lock | **ACCEPT** 11-30 — S0/S2–S5/S7/S8; fire residual cleared later for DF-10 |
| 2 | DamFlood P2 terrain stamp | **CODE DONE** — `TerrainStampRequest` + `TerrainEdited`; valley stamp live on Accept run (`src/terrain/stamp.rs`) |
| 3 | DamFlood P3 scenario map + `--scenario` | **ACCEPT** 11-30 — `ScenarioMapV1`; formations×4; S0/S2–S5/S7/S8 pass (`s7=6.125`); harness seeding out of `test_harness`; roads peeled |
| 4 | DamFlood P4 domain surfaces | **ACCEPT** 11-30 — cooling intakes from defs, `StandCensus`, gauge surge flag, dump live |
| 5 | DF-3 Accept → DF-10 baseline | **LOCKED** 11-30 — `baseline_dam_v1.json` + multi N=3; `fire_zone_burnt` pass (mean≈2324); S9 skip honest |
| 6 | Delete fake Stage-7 belief seed | **DONE** — retired from `OnEnter(Simulation)`; lib proofs keep explicit seed |
| 7 | Delete fake 8×8 FoW/jamming seed | **DONE** — retired from OnEnter + harness (lib callers residual → board) |

## Next wave (adopted)

| # | Item | Result |
|:---|:---|:---|
| 10 | Placement slope + road-access real checks | **ADOPTED** 11-30 — `PlacementWorldContext`, dense elev grade (`MAX_SITE_GRADE`), road Chebyshev (`ROAD_ACCESS_TILES`); ghost + AI callers; soft-pass with no roads / elev |
| 33 | Faction relations R0 — model + seed + save | **ADOPTED** 11-30 — `FactionRelationBook` + Hostility from Contest+; stance book / legacy pair deleted; save overlay + seed RON |
| 36.0 | Voxel damage VD-0 mask never cleared | **DONE** 11-30 — clear on commit; cancel skips DESTROYED |
| 38 | Auto junctions roads/rail/power + ghost markers + look | **ADOPTED** 12-01 — J-0…J-2/J-4/J-5 (`plan_joins` + pads + `junction_mul`) |
| 37 | Power grid: one grid, placement, pylons/cables, looks | **ADOPTED** 12-01 — PG-0…PG-7; `power_night.rs` publish + night district marks + PixelWorld sites |
| 39 | Military presentation | **ADOPTED** 12-01 — MP-0…MP-7; `formation_view` + symbology + combat present |
| 9 | Town growth reacts to player | **ADOPTED** 12-01 — overlay metrics, `AutoBuildPolicyBook` drain, Build-tray Approve/Reject/Policy |
| 8 | Save/Load from play | **ADOPTED** 12-01 — pause Save flush, Load → `PlayLoadPending`, sites/buffers overlays, relations overlay |
| 36.D1 | VD-D1 dam/site damage read on cards + event log | **DONE** 12-01 — `damage_read.rs` (`8cd903c5`) |
| 36.2 | VD-2 save destruction overlays | **DONE** 12-01 — `destruction_overlay.rs` (`ee467355`) |
| OCC-P5 | Voxel occupation Default-on | **DONE** 12-01 — default on; force off `RUST_ENGINE_VOXEL_OCCUPATION_COMMIT=0` / `_MIRROR=0`; unlocks VD-3 |

## Corridor link intent (§0a, ADOPTED)

L0 gap dump + unit · L1 `CorridorLinkBook` + retry, AI via `CorridorLinkRequest` · L2 player gap row + Retry link · L3
`rearm_corridor_links_on_loss_system` · L4 DamFlood `LinkCorridor` gravel/rail — all **DONE**. Live proof 11-30: tip =
closest-to-goal inside the HQ→dam band; dump tick≈4478 gravel+rail **connected** (open=0 failed=0), `leg_road_share`≈0.14.

## Fire mission control (§0)

| Item | Result |
|:---|:---|
| Play UI P1 (strip overflow, OBJ into tray, window drag) | **DONE** 11-28 — drag on logistics/AI/front; Esc closes FC; strip scroll_x; left stack folded |
| D-7 bridge labour/materials gate | **DONE** 11-28 — `apply_bridge_repairs_system` waits on works `delivered_ratio` |
| Fire tray craft + sheet grid | **LANDED** 11-29 — hybrid palette, jewels, drag/resize FC, target sheet columns + rules |
| DamFlood fire path + logistics visibility | **LANDED** 11-29 — StrikeOrder→FC queue; StandingHaul yard rail; slower build pace; HQ→dam gravel |
| Phase 7 lanes A–F | `b2dab8dc`…`20b1339e` |

## Artist Studio vehicles (§0b)

V2 bind `truck_view` to promoted atlases — **DONE** 11-28 · V3 voxel greybox skip when atlas ready — **DONE** 11-28.

## Roads (§1)

B-3 bridge repair labour/materials gate on repair drain + overpass deck prior — **DONE**. In code (11-25): RD-2, RD-5,
RD-7, RD-8, RD-9, RD-10, road tiers, BPR congestion, bridges (type pick, scour/collapse, fire, blast), works bills, grading,
line tool, ghosts, merged line panel, panel drag.

## Ref-books (§2)

RND-02 **ADOPTED** 11-30 (GPU-C.2 veg instance buffer + Core2d draw, `veg_instance_draw.wgsl`) · RND-12 **ADOPTED** 11-28
(LOD upload → GPU cull compact → indirect dispatch). Ledger at move time: 126 ADOPTED · 2 PARTIAL · 9 DEFER.

## Dam-flood benchmark (§4 / §4a)

| Item | Result |
|:---|:---|
| Full dam playcheck to S4+ | **LANDED** 11-30 (~184 s, tick≈5258): S0/S2–S5/S7/S8 pass; gravel+rail connected |
| DF-3 Accept + DF-10 baseline lock | **LOCKED** 11-30 |
| Forest fire realism dial (3 moisture plots) | **LANDED** 11-30 — production `moisture_spread_mul`; SW plots dry 0.14 / mod 0.38 / moist 0.55 |
| World-gen shore cliffs / river holes | **LANDED** 11-30 — `apply_water_grid` local incision + bank ramp |
| Promote P1–P4 | **ACCEPT** (see primary table) |

## Smaller items (§5)

| Item | Result |
|:---|:---|
| Snapshots record `placement_rule_id` (APS-GRAM-P3-002) | **DONE** 11-28 |
| Split `tile_world_fallback.rs` (RPC-3-001) | **DONE** 11-28 — atlas + minimap modules split out |
| §5c #1 Save/Load, #2 district growth, #3 placement checks | **ADOPTED** (see next wave) |
| §5c rule break: `seed_stage7_behavioral_sim_session` fake beliefs | **DONE** 11-30 |
| §5c #7 Transformer / substation knockout + manual / direct-hit SCRAM + transformer-loss LOOP | **DONE** (PG-6, `plan_power_grid_v2.md`) — node KO blocks incident links; demolish picks pads; node repair jobs; `NuclearScramReason::{Manual,DirectHit}` |

## Closed earlier (was "Closed recently")

| What | Where |
|:---|:---|
| Parked review 11-30: shopfront/bunker tile art dropped · RGR-V2-001 raster migration + Material2d VFX port retired · BQ-Q2 screenshot QC closed · DR-CITY-C6-BSN charter dropped (street furniture kept) | board |
| Lib tests green: Fire Mission save flush optional; 2448 passed / 0 failed | `04116736` |
| CI green: `-D warnings`, lib tests 18 → 0 failed, Python steps fixed | `476ac36d`, `5d0263f2`, `cad07f75`, `d11695fe` |
| Cursor-wave cleanup 70/70 | `plan_cleanup_cursor_wave_v1.md` |
| Bevy 0.20 migration incl. M0 lib-test defer log | `plan_bevy_020_migration_v1.md` |
| GPU stubs kill A–D, mips, array, cull | `plan_gpu_stubs_kill_v1.md` |
| VSS-001, Artist Studio expansion P0–P4, town growth | plans' status lines |
| Nov 16 re-grades: TAC-03, MOVE-05, MOVE-10, TAC-05, PCG-07, NAV-13 | cleanup CQ-50…58 · `adoption.tsv` |

## Retired with the witness system

RTT-C-001..003, DR-RTT-VR16, PERF-INSTR-VFX-002 were "refresh a live JSON" tasks. No witness gates now; a display check
is a normal playcheck.

## Done 12-04 — dam water model for any river direction

Each dam reads which way its river runs when it is installed (`terrain::valley_axis::downstream_by_ground`:
the river bed (lowest ground across the span) 6..24 tiles beyond each face; on flat ground the water already
flowing through the site; else -z). A first version averaged the whole span: DamFlood's long downstream
abutment fade flipped it and the reservoir drained (play24) — caught by the r23/r24 compare, fixed, and
pinned by `dam_flood_dam_reads_its_river_flowing_south`. `DamAxis` on every `DamSite` drives the upstream side
(`is_upstream` / `is_upstream_cell`, replacing `is_upstream_lz`), pool window padding, install water
relocation, face search, overtop tally (`flux_x` too), column-erosion head
(`dam_face_velocities_m_s` via `dam_downstream_of_tiles`) and notch widening along the span
(`widen_breach_notch_along_span`). Rubble washout uses the same helper. Tests: four-direction valley
(release, overtop, breach, level pool), five dam cases of different size/slope/direction, flat-ground
flow case.
