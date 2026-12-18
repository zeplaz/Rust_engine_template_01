# Open work board — done log (2026-12)

Finished rows moved off [`src/dev/coder_todos_v1.md`](../../../src/dev/coder_todos_v1.md) so the board lists
only open / partial / parked / next work. First sweep 2026-12-01; cleanup sweep 2026-12-08.
Any **residual** a closed row carried stays on the board as its own open item. Do not re-pick these.

Older closed work: [`2026-11-repo-cleanup/src-dev-archive/closed_programs/coder_todos_v1_2026-07.md`](../2026-11-repo-cleanup/src-dev-archive/closed_programs/coder_todos_v1_2026-07.md).

---

## [BUILD-RERUN] Rebuild the crate only when Rust source changes · [DONE] 2026-12-17

`build.rs` prints `cargo:rerun-if-changed=build.rs` and one line per scanned `.rs` file (legacy skips included). Measured under `tools/heavy.ps1`: no-op `cargo build` 0.8 s (was 48–62 s); touching `src/dev/plan_crate_split_v1.md` then `cargo build -v` shows `Fresh proc_A_dine01`, 0.6 s (was 45–60 s); touching a `.rs` file reruns the scan and rechecks (11.8 s); `// NodeBundle` added to a scanned file fails the build with the banned-import message, and the restored file checks clean.

## [CS-0] Measure the rebuild baseline · [DONE] 2026-12-17

Measured under `tools/heavy.ps1` with the lock held, rustc 1.100.0, dev profile (crate opt 1, deps opt 3), 8 jobs. Check: no-op 10–12 s, crate-cold 43 s, after edit 10 s. Build: crate-cold 377 s (lib front end 77 s, codegen 269 s; three bins link ~30 s in parallel), after edit 45–46 s (lib 25 s, bins ~18 s). Lib test harness from cold 248 s. A fully cold dependency build was not run (shared target). Finding: `build.rs` has no `rerun-if-changed`, so any repository file change rebuilds the crate (45–60 s "no-op" builds); issued BUILD-RERUN. Table in [plan_crate_split_v1.md](../../../src/dev/plan_crate_split_v1.md#cs-0-baseline-measured-2026-12-17).

## [CAT-1] Rename menus, Studio pages and docs to the catalog vocabulary · [DONE] 2026-12-17

Studio top bar *Library* → *Designs*, *Game buildings* → *Roles* (section keys unchanged), APS buildings tab *Catalog* → *Parts* (`app.py`, `domain_router.py`, onboarding step and test), Roles page headings, `studio_gb_segment` tooltip. Glossary rows in `src/dev/codebase_index_v1.md`. Studio pytest 269 passed, 1 skipped. The Ecology rail slot remainder became RAIL-SHOPS (operator: Shops and logistics get their own slot; Ecology keeps firebreak and future land tools).

## [CAT-8] Retire or wire unused catalog indexes · [DONE] 2026-12-17

Cleanup-intelligence classification, recorded in [`docs/archive/2026-12-17-catalog-cleanup/MOVED_LOG.json`](../2026-12-17-catalog-cleanup/MOVED_LOG.json). `BuildingSetManifest` (`src/construction/building_set.rs`) was a dormant Rust reader with no caller: archived; `_building_sets.ron` stays for MCP `grammar_build_set.py`. `PaletteCatalogRegistry` kept, consumer FEAT-9 (and FEAT-18). `_building_types_index.json` kept, consumer the asset_tools Transport page (tool-only). Side finding issued as PILOT-RES (pilot catalog parsed from disk per site per frame). `cargo test -p proc_A_dine01 --lib -- construction:: sim_build_picker entities::production::power ai::faction economy::` → 770 passed, 0 failed.

## [DX-3A] Shared GPU culling interface · [DONE] 2026-12-16

Architecture review only. [Contract](../../../src/dev/plan_destruction_render_extras_v1.md#dx-3a-shared-gpu-culling-contract-2026-12-16) defines typed adapters, visibility, lifecycle, fallback and timing. Wave 8 reserves the shader directory for DX-3 with only the two named files permitted. Implementation and matched captures remain with DX-3.

## [FB-1] Define one owner for factory activity and damage cues · [DONE] 2026-12-16

Track A review only. [Factory activity](../../../src/dev/plan_slice_c_sensory_v1.md#factory-activity) records the competing writers, single resolver, recovery and pause behavior. Studio previews do not establish runtime outlet positions. FB-2 remains blocked on adoption and emitter data. No runtime changes or playtest.

- **Track:** A | **Wave:** 2 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/mod.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/mod.rs`, `src/presentation/visual_asm.rs`, `src/entities/production/core/manufacturing.rs` → `fn sync_plant_visual_from_mfg(mut q: Query<(&ManufacturingNode, &mut VisualActionState)>)` · `fn sync_site_visual_from_fire(mut q: Query<(&SiteFireState, &mut VisualActionState)>)`
- **Hard Constraints (Bevy 0.20):** Astra reviews the existing PresentationAsmPlugin. Preserve production and fire ownership. No new simulation state, global scheduling changes or worker implementation.
- **Acceptance & Verification Gate:** Trace component overlap and define a sole presentation writer, including activity, damage, destruction, missing input, recovery and pause. Confirm which published data can identify an emitting site and its stack. If that interface is absent, document the gap and keep FB-2 blocked. Follow [factory activity](plan_slice_c_sensory_v1.md#factory-activity). The existing phase test is a regression check only. Run these commands after an adopted code change.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib phase_change_resets_age
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## [PH-8] Correct the physics ledger · [DONE] 2026-12-16

Track C · Wave 1. Checked `src/dev/ref_books_index/adoption.tsv` against `src/systems/collision/mod.rs` and `src/systems/navigation/schedule_plugin.rs`. PHYS-11 remains DEFER after CQ-55. MOVE-03 and MOVE-04 remain ADOPTED. Reconciled V4-PHYS11 and the historical CQ-53 diagnosis with the actual steering schedule. Documentation only. Verified with `rg` and `node tools/validators/ticket_board.mjs`.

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

## Moved off board 2026-12-08 (board cleanup)

Finished / closed rows swept from `src/dev/coder_todos_v1.md` so the board is open / partial / parked / next only. Residuals stayed on the board as their own rows.

**Audit 2026-12-08:** re-checked against code / commits / latest `debug_runs/sim_run_dump.json` + plans.

| Claim | Verdict | Evidence |
|:---|:---|:---|
| PG-12 | **VERIFIED** | dump xfmr×4 sub×2; Low/Med/High lengths > 0; `charts/power/power_town/` |
| Play-review truck / minimap / Diag / speed / concrete / hydro | **VERIFIED** | `PlannedLeg::unreachable`, `site_world_centre`, `PixelWorldCameraFrame`, no `Diag` tray tab, ladder to 50, concrete 14000, no `hydro_plant_v1` refs |
| DX-2 / DX-5 / PH-2 / PH-8a / U-1 | **VERIFIED** | `PIXEL_WORLD_CULL`, `heat_shimmer.rs`, `mover_grid.rs`, `FIRE_TILE_METERS = TILE_METRES_GAMEPLAY`, `vehicle_grammar/` |
| AD-0…11 / AD-9 core | **VERIFIED** (residuals stay open) | plan PARTIAL with core DONE; board keeps 3-seed + PW coverage paint |
| DR-0/1/2 | **VERIFIED** | `air_vehicles_v1.ron`, `DroneSortieLaunchQueue` path, `ResearchCommandQueue` |
| EQ-0…5 | **VERIFIED** | plan ADOPTED; `engineering_console.rs` |
| Warnings Round 3 | **VERIFIED** | `plan_compile_warnings_v4.md` CLOSED; ≤14 residual restored to board §4 |
| Commits `9cc200c5` / `91750ba1` / `3fb2ccd9` / `7c587002` / `93f8442b` | **VERIFIED** | git show matches claimed work |
| APS V2 `truck_view` bind | **WAS UNDER-CREDITED on board** | bind already in `vehicle_atlas.rs` / `truck_view.rs` (older done log was right); board now only keeps S1/S2 |

Corrections applied: warnings residual → board §4; AD residual wording; 3D power-line eye on §2; APS V2 demoted from open bind work. No false DONE needed undoing.

### Power PG-12 **DONE** 12-07 — verified dump

Latest dump: `xfmr`×4, `sub`×2, link voltages Low×351 / Medium×8 / High×8 (>0). Charts in `charts/power/power_town/` (P0…P3 network+grids, stage_grid). R1 close on real valley.

### #36 Voxel damage queue **DONE** 12-01

VD-3…VD-8, VD-D2, VD-D3 closed (VD-1 eye pass remains **PARKED** on board). Vehicle shells → #39 / #44; DF-10 re-capture residual stays with DamFlood rows.

### Play-review fixes **DONE** 12-02 / 12-04

| What | Result |
|:---|:---|
| Truck unreachable hold / sideways jump / step motion / footprint centres | **DONE** 12-02 |
| Minimap ground footprint + geographic heat specks | **DONE** 12-02 |
| Diag tab removed from play tray | **DONE** 12-02 |
| `cpu_minimap_raster_skipped_on_main_sim_gpu_path` | **DONE** 12-02 |
| Speed ladder x50 + clock/water honour sim speed | **DONE** 12-04 |
| Dam concrete headroom (11000 → 14000) | **DONE** 12-04 |
| Plant LOD nested thinning + selection halo | **DONE** 12-04 (eye-check residual on board) |
| Hydro catalog prune + upgrade funnel + world-map glyph | **DONE** 12-02 |

### Warnings clean (#24) **DONE**

rustc 0/0 · clippy auto 1099→920 · Round 3 TMA 302→259 (no 15+ arity). Residual ≤14 deferred on board §4.

### Lane slices closed 12-01 / 12-02 / 12-05

| Id | Result |
|:---|:---|
| DX-1 / DX-2 / DX-5 | measure · default cull · heat shimmer |
| UI-0…UI-6 | FC resize · tokens · strip · tray · rail · map chrome · window chrome |
| PH-0 / PH-8a / PH-2 | system_ms + bigmap · fire tile metres · mover spatial grid + NavTileIndex |
| WS-0 | bigmap / hugemap stress scenes |
| U-1 | vehicle_grammar_v1 + voxel mesher |
| AD-0…AD-11 / AD-9 | flights → catalog → radar → SAM → PN → hard threats → present → preview → card → Air UI → scoring |
| DR-0 / DR-1 / DR-2 | air_vehicles catalog · drones as flights · research v2 unlocks |
| EQ-0…5 | PLAN-ENGINEERING-QUALITY-FLOWS **ADOPTED** 12-02 |

### Roads / power audit closed 12-05 / 12-06

| What | Result |
|:---|:---|
| Mode balance (load/unload, yard, capacities, chart) | **DONE** 12-05 |
| AD site power + 600 s backup | **DONE** 12-06 `9cc200c5` |
| 3D power lines always drawn (sag, fin) | **DONE** 12-06 `91750ba1` (eye residual on board) |
| Power tool flags cross-voltage without transformer | **DONE** 12-06 `3fb2ccd9` |
| Auto driveway / corridor HUD dual writer / PG-10 one supply model | **DONE** 12-06 |

### APS V2 engine bind (confirmed 2026-12-08 audit)

`VehicleAtlasCatalog` loads promoted PNGs under `assets/textures/vehicles/`; `truck_view` applies facing/load via `apply_vehicle_sprite` (civ_truck_01 / ural_01). S1/S2 Studio promote-gate polish remains on the open board.


## Done log append — 2026-12-08 board cleanup

Moved off `src/dev/coder_todos_v1.md` so the board keeps **OPEN / PARTIAL / BLOCKED / PARKED** only.
Commit context: power-grid R1–R4 landed (`b67f0aa7`). Detail for older rows stays in prior sections of this file.

### Power grid (PG) closed on board

| Phase | Result |
|:---|:---|
| **PG-12** distribution | **DONE** 12-08 — valley xfmr×4 + sub×2; LV/MV/HV > 0; stage charts; 1 m route + corner compress |
| R1 / R2 / R3 rounds | **DONE** — town playchecks + switch book + `owner_slot` dump; charts multi-page |

### Moved DONE program slices (were still listed on the open board)

| Area | Closed ids (summary) |
|:---|:---|
| §1 Up next | #36 voxel queue · play-review residual · #24 warnings Round 3 |
| §2 DamFlood play review | trucks jump/sideways/steps · site centres · minimap frame/heat · Diag tab · speed ladder · HUD clock/water · dam concrete headroom · plant LOD · selection halo · hydro catalog/glyph |
| §3 Voxel damage | VD-3…VD-8, VD-D2/D3 (VD-1 stays PARKED on board) |
| §3a DX | DX-1, DX-2, DX-5 |
| §3b UI | UI-0…UI-6 |
| §3c PH | PH-0, PH-8a, PH-2 |
| §3d WS | WS-0 |
| §3e U | U-1 |
| §3f AD | AD-0…AD-8, AD-11, AD-9 code (3-seed capture residual stays PARTIAL) |
| §3g DR | DR-0, DR-1, DR-2 |
| §5.1 Roads | mode balance · AD site power · 3D power lines · voltage join flag |


### Formation lib tests **DONE** 12-08

`cargo test -p proc_A_dine01 --lib combat::formation::` — 3/3 ok (move, fortify dig-in + construction rows, three-to-one). Earlier fail was compile-only (`PowerBus` re-export); not a theater harness bug.

### U-2 instanced vehicle layer + look pass **DONE** 12-08

| What | Where |
|:---|:---|
| Cull + U-1 voxel stamp (prior) | `pixel_world/instance_cull.rs`, `roads.rs`, `vehicle_voxel_mesher` |
| Grammar-driven sprite size (not fixed 10×10) | `vehicle_atlas::sprite_size_for_family`, `truck_view`, `formation_view` |
| Honest family map: no ural-as-tank; `own_art` / `has_own_art` | `vehicle_atlas`, `family_for_unit_kind` → `Option` |
| PixelWorld: skip Lego/greybox stamp when atlas has own art (rail still stamps) | `pixel_world/roads.rs` `PixelWorldTruckCtx` |
| Lib: 13/13 — `vehicle_atlas` / `formation_view` / `truck_view` / `roads` / `vehicle_voxel_mesher` | |

### R4 / PG-19 dump + charts **DONE** 12-08

| What | Where |
|:---|:---|
| `power_events` ring (split/merge/trip/reclose/switch/strike) | `entities/production/power/events.rs` |
| Empty fuel buffer ≠ dry (map-start plants stay up) | `thermal_fuel_cover` in `power/systems.rs` |
| Fire-mission assign no longer resets deploy timers | `combat/fire_mission/dispatcher.rs` |
| Town scenario: strike xfmr yards, MarkStage after impact | `dam_valley_power_town.scenario.ron` |
| Playcheck: `fire_strike.completed=2`; P2/P3 served drop; strip shows split+strike | `charts/power/power_town/event_strip.png` · dump `20261208_211232` |

### R5 / PG-15 one model **DONE** 12-08

| What | Where |
|:---|:---|
| Deleted obsolete `ElectricalGrid` rebuild/recalc/purge/host-emit helpers | `grid_topology.rs` now only `emit_grid_overload_from_flow_system` |
| Removed `ElectricalGrid` component + supply_chain inserts | `components.rs`, `supply_chain.rs` |
| Lib: overload UX / bridge / spatial_district / thermal_fuel 7/7 | |

## 2026-12-09 — close-partials round 1/2

| What | Where |
|:---|:---|
| Power attach e2e tests already on a real graph (row was stale) | `game_loop_e2e`, `activation::bridge`, `spatial_district` (ported in `e90ae7d6`) |
| DR-4 sortie launches fly the faction variant | `drone_missions::apply_drone_sortie_launches_system` |
| Tie switch picks the tie, not the AI plant feeder | `scenario/operate_switch.rs::tie_link` |
| Big loads take MV drops (no 15 MW mill on a 10 MVA xfmr) | `hookup.rs::drop_voltage_for_load` |
| AI grid keeping repairs / recloses only its own yards and lines | `ai/faction/power.rs` |

## 2026-12-17 — Wave 26/27 baseline checks (test-only)

`cargo test -p proc_A_dine01 --lib -- grid_builders:: atmosphere::advect:: utility::graph:: relations::book:: sample_grid_tests:: visual_domain_snapshots:: vegetation_visual_extract::` → 32 passed, 0 failed (11 new). No production edits, no capture. Findings and gaps recorded on each parent card.

| Card | Parent | New tests |
|:---|:---|:---|
| GRID-CUT **DONE** | PG-20 | `grid_builders::grid_cut_tests` ×3 — branch cut loses only node 3; trunk cut loses 2, 3, 4; reversed and pre-opened variants match |
| AIR-DRIFT **DONE** | FEAT-6 | `toxicity_pulse_zero_motion_preserved_and_drift_deterministic` |
| PIPE-ISOLATION **DONE** | FEAT-15 | `water_edge_does_not_change_power_reachability` |
| REL-DIRECTION **DONE** | FEAT-16 | `directed_edge_change_leaves_reverse_and_third_party_untouched`, `directed_edge_change_preserves_existing_unrelated_edges` |
| GRID-TARGETS **DONE** | PG-SAMPLE | `sample_grid_every_strike_resolves_to_one_named_target` |
| VEIL-ISOLATION **DONE** | FEAT-5 | `marker_refresh_with_no_sites_or_formations_keeps_samples_empty`, `marker_refresh_leaves_seeded_veil_and_ew_samples_unchanged` |
| SEED-REBIND **DONE** | FEAT-14 | `seed_rebind_uses_authored_seed_each_time_and_restores_salt` |

## 2026-12-17 — Studio plan tools

### [STU-1] **DONE** Fix the Studio plan tools: design generator, Clear brush, Esc
- **Track:** C | **Wave:** 7 | **Status:** [DONE] | **Depends On:** PK-2
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/study_variants.py`, `tools/mcp/python/rust_engine_mcp/study_plan.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/plan_canvas.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `pub fn props(&self) -> impl Iterator<Item = (&Bay, &str)> + '_`
- **Hard Constraints (Bevy 0.20):** Studio tools only; the engine side is read-only. Seeded, repeatable output.
- **Acceptance & Verification Gate:** Operator report 2026-12-17: the seed generator only gave plain square brick boxes and seemed to refresh everything; Clear did nothing on bays; Esc or right click should step out of the current tool. **2026-12-17:** cause 1: *Try another seed* changed only `surface.seed` and *Generate new details* only reshuffled roof props; neither touched massing (map regeneration is 0.09 s and the scene render 0.05 s, so the refresh was the panel rebuild, not slow work). New `study_variants.generate_design(study, seed)` behind *Generate a design* (Plan → Shape): per building type (industrial, residential, commercial from the kit family and catalog id) it varies shape, storeys, wings, setback, façade, entrance and surface material; process plants keep a back block and lay out their required units (and up to two optional) on the yard; same seed same design; undo steps back; the old button is now *Try another surface seed*. Cause 2: Clear only wrote a hidden marker on built bays and refused open bays; `clear_bay` now erases the bay's feature, tag, lights, yard fill and any piece over it, marks built bays (✕ on the plan and in the legend) so generated equipment skips them, right click lifts the mark. Esc (plan or anywhere in the Studio window outside text fields) drops a drag, then a light selection, then the brush; a right click with nothing to remove, or off the grid, drops the brush; "No tool" shows on the plan. Tests: `test_study_plan.py` (Clear erases and marks; designs vary, fit and include every required unit), `test_study_equipment.py` (Esc and empty right click drop the tool; Esc during a drag keeps the piece); Studio suite 215 passed, 1 skipped. Contact sheet: `debug_runs/studio_design_variants.png` (three refinery seeds).

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PAR-NUM] **DONE** Share one fixture for Studio tag numbers
- **Track:** C | **Wave:** 10 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `src/construction/building_definitions.rs`, `tools/mcp/python/tests/test_studio_promote_tags.py`
- **Contract / Entry Points:** `src/construction/building_definitions.rs` → `pub fn studio_power_consumption(` · `pub fn studio_workers_required(` · `pub fn studio_output_buffer_cap(`
- **Hard Constraints (Bevy 0.20):** Tests only plus the fixture. No change to the formulas. Tags stay catalog multipliers (APS-TAG-SIM).
- **Acceptance & Verification Gate:** One golden table (shares → power demand, workers, buffer) read by a Rust unit test in `building_definitions.rs` and by the Python promote-tags test. Both pass with nonzero counts. Record where the Studio should show the numbers (follow-up for the Studio page, not this card).
- **Verified 12-18 UTC:** Five shared cases in tools/mcp/python/tests/fixtures/studio_tag_numbers.json. Wrapped pytest below passed 7/7. Wrapped cargo test -p proc_A_dine01 --lib -- building_definitions:: studio_plot:: day_cycle_tests construction_sites_overlay passed 34/34. Studio refinery at 22:00, playcheck --scene studio --view voxel --frame 300 --ticks 200 --min-secs 20 --secs 300 --no-build, round 20261217_204943_debug, 60 pass / 0 fail / 49 skip.
- **Studio follow-up:** Show demand, workers and buffer beside use-tag shares in Review & export before promotion.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib building_definitions::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_studio_promote_tags.py -q
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## 2026-12-17 — Construction batch (pilot catalog, variants, presets)

### [PILOT-RES] **DONE** Load the pilot catalog once instead of every frame
- **Track:** B | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/pilot_catalog.rs` | **Edit Scope:** `src/construction/pilot_catalog.rs`, `src/gui/map_tile_atlas_stamp.rs`
- **Contract / Entry Points:** `src/construction/pilot_catalog.rs`, `src/gui/map_tile_atlas_stamp.rs` → `pub fn load_from_disk() -> Self`, `pub fn site_zone_grid_for_arch_dna_preset(preset: &str) -> Option<SiteZoneGrid>`, `pub fn resolve_atlas_entry_for_planned_site<'a>(`
- **Hard Constraints (Bevy 0.20):** Found by the CAT-8 classification 2026-12-17. `resolve_atlas_entry_for_planned_site` calls `PilotCatalog::load_from_disk()` (RON parse plus mock-shape index) for every site with a `catalog_id`, every frame, through `sync_procedural_tile_primary_active` (`world_representation.rs`) and `stamp_request_for_site` (`render/tile_world_fallback.rs`); `site_zone_grid_for_arch_dna_preset` repeats the pattern. Load once at Startup into a `PilotCatalog` resource (or a `OnceLock`) and pass `&PilotCatalog` in. Same output; no disk reads per frame. ≤ 8 params per system.
- **Acceptance & Verification Gate:** No call to `load_from_disk` outside Startup or tests (grep). Tests: the resolver returns the same entry with a passed catalog as with the old path for every pilot id. Record a before/after `PerfScope` frame time in a studio playcheck with pilot sites placed.
- **Verified 12-17:** `PilotCatalog::shared()` loads once through a `OnceLock`; production resolvers take `&PilotCatalog`. Grep: `load_from_disk` appears only inside `shared()` and `#[cfg(test)]` modules (`build_readability_harness`, `site_zone_grid`, `map_tile_atlas_stamp`, `pilot_catalog`). Parity test covers every pilot id. Studio pilot scene `PerfScope` frame time before 4.4 ms avg (p95 4.7, `debug_runs/pilot_res_before.log`) → after 3.4 ms avg (p95 3.7, `debug_runs/pilot_res_after.log`). Wrapped focused suite 298 passed, 1 ignored. Studio playcheck round `20261217_213304_debug`: 0 panics, 0 errors, no failed rows.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pilot_catalog
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [LIB-1] **DONE** Place buildings with the footprint of the chosen variant
- **Track:** B | **Wave:** 6 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `src/construction/building_definitions.rs`, `src/construction/supply_chain_role.rs`, `src/economy/resource_flow.rs`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/construction/supply_chain_role.rs` → `fn file_to_definition(`, `pub fn from_catalog_id(catalog_id: &str) -> Option<Self>`
- **Hard Constraints (Bevy 0.20):** Single execute funnel; preview never mutates gameplay. Catalog size is the fallback. Saves carry the variant ID. Implements the adopted [LIB-0 decision](plan_studio_process_kits_v1.md#lib-0-decision-adopted-by-operator-2026-12-17) rules 1–4; no new decision. SEI-1 dependency dropped 2026-12-17: this card edits construction only and tests with a hand-written `library.json` fixture. Competing edit: CAT-2 is changing `building_definitions.rs` (in progress 2026-12-17); rebase onto it before starting. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Per the [LIB-0 draft](plan_studio_process_kits_v1.md#lib-0-decision-adopted-by-operator-2026-12-17): derived definitions with `base_catalog_id`, every process reader switched to it, cost scaled by area. Ghost, validity, reservation, commit and save use the variant footprint; a save naming a missing variant loads as its base. Two refinery variants of different size place, save and load with their own footprints. Start at `file_to_definition` (derived definition = base row plus the `library.json` footprint, display name and height) and `load_building_definitions_from_dir` (scan `assets/buildings/studio/*/library.json`); `IndustrialSupplyChainRole::from_catalog_id` callers switch to `base_catalog_id`. Tests: footprint from variant, fallback, save round trip.
- **Verified 12-17:** `file_to_definition` derives variant rows (base row plus `library.json` footprint, name and height) with `base_catalog_id`; process readers (supply chain role, resource flow, power, activation, concrete batch, building attach) key on the base id; construction cost and time scale by occupied area, rounded up. Saves carry the variant id; a missing variant loads as its base. Tests: two refinery footprints place, save and load with their own footprints (incl. rotated, open cell), invalid package dimensions fall back, petroleum chain links, power shedding priority. Wrapped focused suite 298 passed, 1 ignored. Studio playcheck round `20261217_213304_debug`: 0 panics, 0 errors, no failed rows.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [FEAT-8] **DONE** Blueprint presets · S–M
- **Track:** B | **Wave:** 11 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/blueprint_preset.rs` | **Edit Scope:** `src/gui`
- **Contract / Entry Points:** `src/construction/blueprint_preset.rs`, `src/construction/pending_construction.rs`, `src/gui/hud/context_tray.rs` → `fn pending_entry_from_preset(entry: &BlueprintPresetEntryR8) -> PendingBuildBlueprint` · `pub fn on_tab_pressed(&mut self, tab: ContextTrayTab)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the preset store for capture and browse. Apply through construction execution only. Verify cancel changes nothing and apply happens once. Keep the store and execute queue read-only from the UI except for submitting intent.
- **Verified 12-17:** Build tray (`src/gui/hud/blueprint_presets.rs`) captures the latest staged building into `SessionBlueprintPresets`, browses captured and imported presets, and adds one as an unapproved queue entry through `ConstructionQueueIntent` only. Regression `blueprint_preset_cancel_and_single_apply_through_queue_owner`: cancel leaves queue and store unchanged; apply adds exactly one entry. Wrapped focused suite 298 passed, 1 ignored; `cargo check --all-targets` clean of new warnings. Visual playcheck round `20261217_214358_debug`: 0 panics, 0 errors, 0 warnings, 42 pass; one fail `perf.debug.p95_ms` 33.3 ms vs 32 ms budget (avg 15.5 ms), outside this card's code path (earlier seed-77 debug runs today were 66–93 ms). Captures are session-only (not saved).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib blueprint_preset
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```
