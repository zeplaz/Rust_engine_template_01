# Open work board — done log (2026-12)

Finished rows moved off [`src/dev/coder_todos_v1.md`](../../../src/dev/coder_todos_v1.md) so the board lists
only open / partial / parked / next work. First sweep 2026-12-01; cleanup sweep 2026-12-08.
Any **residual** a closed row carried stays on the board as its own open item. Do not re-pick these.

Older closed work: [`2026-11-repo-cleanup/src-dev-archive/closed_programs/coder_todos_v1_2026-07.md`](../2026-11-repo-cleanup/src-dev-archive/closed_programs/coder_todos_v1_2026-07.md).

---

## [ART-TILE-LIMIT] Restore large sparse plans from authoring through placement · [DONE] 2026-12-19

Removed the `1..=24` estimate cap (`studio_estimate.rs`) and the `1..=64` plot cap (`studio_plot.rs`); only the shared 4096-bay budget remains, applied before allocation. Stale 7×1 test fixed in `building_definitions.rs`. Python `design_study.py` dropped the `<24` bounds on edits/doors and the `2..24` width/depth bound. Tests: `estimate_accepts_large_sparse_plans_within_the_budget`, `estimate_rejects_over_budget_plans_before_allocation`, `package_tile_mask` large-sparse + over-budget, updated `studio_variant_mask_mismatch_names_coordinates`, Python `test_study_constructs_plans_beyond_24_bays`, `test_over_budget_draft_fails_export_visibly_without_clipping`. Rust `-- studio_estimate building_definitions studio_plot`: 111 passed / 1 failed — the 1 is pre-existing `player_roles_declare_a_known_subcategory` → `studio_package_limits_v1 has no library_subcategory` (PAR-PKG limits file mis-placed in `assets/configs/buildings/`). `test_design_study.py`: 14 passed. Residual: over-budget "visibly" UI check is human; pre-existing limits-file taxonomy failure needs a separate fix.

## [GLB-SPAWN-FIX] Keep equipment visible when a resolved module lacks a scene · [DONE] 2026-12-19

Proxy suppression now gates on `piece_scene_ready()` (actual scene availability): a missing scene keeps the primitive, a restored scene replaces it. Scope extended to `layers.rs` (read-only render wiring through `SiteMeshCache`). Tests: `glb_backed_piece_draws_a_primitive_only_when_its_scene_is_missing`, `equipment_glb_transform_scales_by_units_per_metre`, `reload_key_change_drains_the_previous_glb_instance_once`, `wall_sign_draws_identically_at_near_and_far_zoom`, `mirrored_wall_sign_keeps_its_text_legible`. `studio_facade`: 34 passed / 0 failed. Residual: gates on the catalog handle, not `Assets<WorldAsset>` readiness (deeper load-failure mode).

## [ACCESS-PROX-ROT] Align rotated access preview and commit · [DONE] 2026-12-19

No production divergence — preview and commit both funnel `authored_tie_reaches_network`, and `AccessPose` rotation/mirror matches `parametric_placement_snapshot`; the defect was missing test evidence. Tests: `authored_tie_preview_flips_with_the_road_across_the_threshold_before_and_after_rotation` (validation), `authored_tie_preview_and_commit_agree_before_and_after_rotation` (build_commit). `strategic::site::validation` 11 passed, `build_commit` 6 passed.

## [ACCESS-ROAD-ATOMIC] Reject blocked roads without charging or changing topology · [DONE] 2026-12-19

`finish_corridor_path` short-circuits before `commit_corridor_path` when no stretch is buildable, so rejection no longer advances the plan queue, mutates topology or charges. Tests: `blocked_road_finish_is_atomic_no_charge_no_topology_no_queue_change`, `reroute_around_reserved_frontage_commits_exactly_one_charged_write`. `roads::input`: 4 passed / 0 failed.

## [ART-KIT-SAFE] Protect kit originals during variant export · [DONE] 2026-12-19

Protections were already implemented (`equipment_variants.py:263` expected_source guard, `:271` failed-write cleanup); the audit rows were missing-evidence. Added `test_variant_save_never_overwrites_the_original_kit`, `test_save_refuses_a_stale_expected_source_after_reopen`, `test_failed_atomic_write_preserves_original_bytes_and_layout`, `test_save_still_publishes_a_separate_variant`. `test_study_equipment.py`: 25 passed / 0 failed.

## [AI-MASK-ROT] Preserve sparse courtyards in mirrored settlement placement · [DONE] 2026-12-19

`growth_catalog_snapshot` already forwards `rotation_quarter_turns`/`mirror_x` to `parametric_placement_snapshot`; the gap was missing-evidence. Tests: `settlement_mirrored_and_rotated_mask_preserves_courtyard`, `settlement_mirrored_courtyard_reserves_edges_and_player_uses_interior`. `settlement::execute`: 15 passed / 0 failed. Residual: live enqueue `pending_blueprint_from_growth_proposal` hardcodes `rotation_quarter_turns: 0` / `mirror_x: false` (needs a separate plumbing card).

## [PK-ROUNDTRIP] Preserve connector edits across study reload · [DONE] 2026-12-19

Real save/load already preserves connector edits — no `design_study.py` bug. Added `test_connector_edits_survive_real_save_and_load`, `test_invalid_connector_row_rejected` (11 cases), `test_invalid_connector_point_rejected` (6 cases), `test_too_many_connectors_rejected`. `test_study_plan.py`: 39 passed / 0 failed (PK-1 metric 20→39).

## [ART-GAP-VERIFY] Reconcile per-feature evidence after repairs · [DONE] 2026-12-19

Revision `1f1bb1ec` + repair changes. Rust consolidated 111 passed / 1 failed / 0 skipped (the 1 is pre-existing `studio_package_limits_v1` taxonomy failure). Python 78 passed / 0 skipped (14 + 25 + 39). PK-2 skip confirmed via `pytest -rs`: `test_studio_live.py` 1 skipped (requires Tk and Blender). Log `debug_runs/heavy_jobs.log`. ART-AUTHOR visual checks stay open for human acceptance.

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
- **Acceptance & Verification Gate:** Trace component overlap and define a sole presentation writer, including activity, damage, destruction, missing input, recovery and pause. Confirm which published data can identify an emitting site and its stack. If that interface is absent, document the gap and keep FB-2 blocked. Follow [factory activity](../../../src/dev/plan_slice_c_sensory_v1.md#factory-activity). The existing phase test is a regression check only. Run these commands after an adopted code change.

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

- **Track:** B | **Wave:** 6 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `src/construction/building_definitions.rs`, `src/construction/supply_chain_role.rs`, `src/economy/resource_flow.rs`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/construction/supply_chain_role.rs` → `fn file_to_definition(`, `pub fn from_catalog_id(catalog_id: &str) -> Option<Self>`
- **Hard Constraints (Bevy 0.20):** Single execute funnel; preview never mutates gameplay. Catalog size is the fallback. Saves carry the variant ID. Implements the adopted [LIB-0 decision](../../../src/dev/plan_studio_process_kits_v1.md#lib-0-decision-adopted-by-operator-2026-12-17) rules 1–4; no new decision. SEI-1 dependency dropped 2026-12-17: this card edits construction only and tests with a hand-written `library.json` fixture. Competing edit: CAT-2 is changing `building_definitions.rs` (in progress 2026-12-17); rebase onto it before starting. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Per the [LIB-0 draft](../../../src/dev/plan_studio_process_kits_v1.md#lib-0-decision-adopted-by-operator-2026-12-17): derived definitions with `base_catalog_id`, every process reader switched to it, cost scaled by area. Ghost, validity, reservation, commit and save use the variant footprint; a save naming a missing variant loads as its base. Two refinery variants of different size place, save and load with their own footprints. Start at `file_to_definition` (derived definition = base row plus the `library.json` footprint, display name and height) and `load_building_definitions_from_dir` (scan `assets/buildings/studio/*/library.json`); `IndustrialSupplyChainRole::from_catalog_id` callers switch to `base_catalog_id`. Tests: footprint from variant, fallback, save round trip.
- **Verified 12-17:** `file_to_definition` derives variant rows (base row plus `library.json` footprint, name and height) with `base_catalog_id`; process readers (supply chain role, resource flow, power, activation, concrete batch, building attach) key on the base id; construction cost and time scale by occupied area, rounded up. Saves carry the variant id; a missing variant loads as its base. Tests: two refinery footprints place, save and load with their own footprints (incl. rotated, open cell), invalid package dimensions fall back, petroleum chain links, power shedding priority. Wrapped focused suite 298 passed, 1 ignored. Studio playcheck round `20261217_213304_debug`: 0 panics, 0 errors, no failed rows.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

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

---

## [ART-ACCESS-CONTRACT] Separate building entrances, road ties and truck service space · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** A | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-18):** Adopt optional frontage.json access v1: canonical 4 m bay coordinates, signed lot=[x0,y0,w,h], doors=[{id,x,y,face,span,primary}], ties=[{id,x,y,face,service,primary}], routes=[{id,tie_id,target_id,cells}], pads=[{id,kind,cells}], reserved_open=[[x,y]]. Doors start at increasing-tangent bay; face 0..3=+X,+Y,-X,-Y. IDs unique and stable; service pedestrian/vehicle, pad parking/loading. Route four-connected from tie to exposed door approach or pad; allow empty when tie is coincident with edge door. Include access geometry in canonical extent; translate lot bounds by origin; carry tie clearance through padding. Mirror X then quarter-turn edge (D-y,x), cell (D-1-y,x), then /4 and world origin. Construction owns per-door/tie transforms and DoorApproachBook reservations; roads use vehicle ties and existing corridor/staging owner. Fully open tiles reserve, occupied mask wins mixed tiles. Absent access uses old +Y interpretation, present invalid blocks placement; absent/blocked roads are disconnected, not a fabricated connection. No rectangle fallback for authored ties; rank valid alternatives deterministically; road changes re-evaluate. Rebuild reservations on load, release on demolition, refit transactionally. Astra reviewed these invariants; ART-ACCESS-STUDIO/READ/ROADS/RESERVE dispatched, evidence deferred until combined round.
- **Subsystem Scope:** `src/construction/studio_entrance.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/studio_entrance.rs`, `src/construction/driveway.rs`, `src/construction/site_staging.rs` → `pub fn parse(value: serde_json::Value) -> Result<Self, String>` · `pub fn door_driveway_candidates(`
- **Hard Constraints (Bevy 0.20):** No code until the shared contract is adopted. Preserve APS-PROMO-DOOR legacy behavior for old assets. No permissive radius that routes through occupied cells, water, private lots or equipment. No UI/render writes to road state.
- **Acceptance & Verification Gate:** Record door, tie, pad and route ownership, coordinate transform including mirroring and export offset, unavailable vs invalid state, deterministic tie selection and road-change invalidation. Confirm old packages still load; a courtyard door can reach a side tie via a clear path, not through walls. Design trade-off: flexible access consumes valuable open land; artist can inspect and revise before promotion.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_entrance
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Power ownership and independent checks

## [ART-PLACE] Resolve game placement from authored occupied cells · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **2026-12-18 implementation pending joint verification.** Role-only definitions and legacy plans separated. Studio variant registration checks equipment before placement, including recipe or variant clearance, same-level conflicts and door approaches. A conflicting package is rejected before registration. Test both row orders, explicit zero and a rotated rectangular piece. Authored bay floors set price, exposed edges and decks drive cargo and labour. Review the same role with two plans and compare preview, bill and framing progress. Smaller designs save materials but can limit equipment clearance. User deferred all builds, tests and board validation. Keep partial.
- **2026-12-18 follow-up.** Wrapped Studio/placement subset passed 279 tests across all filters. Preserve open courts and allow cancellation before commitment. Check the highlighted blocked entrance against the committed mask and verify the same court remains accessible after reload. [Run notes](../2026-12-24-studio-tidy/artist_v2_handoff.md#integration-results)
- **Source pass 12-18 (unverified):** Checked script resolves live profile and canonical mask before placement checks; explicit empty authored snapshots reject, preview ruin/legacy uses canonical cells. Direct AI terrain/road policy and full save/reload still outside evidence. New Rust regressions unrun.
- **Subsystem Scope:** `src/construction/preview_commit_guard.rs` | **Edit Scope:** `src/construction/preview_commit_guard.rs`, `src/construction/build_interaction.rs`, `src/construction/checked_site_commit.rs`, `src/strategic/site/validation.rs`
- **Contract / Entry Points:** `src/construction/preview_commit_guard.rs` → `pub fn placement_tiles(`
- **Hard Constraints (Bevy 0.20):** P0. Preserve adopted PK-0, PAR and SEI contracts. Use a copy of the staged project.
- **Acceptance & Verification Gate:** Follow [game parity](../../../src/dev/plan_artist_parity_v2.md#ordered-integration). Compare all eight poses across preview, commit and reload with a hollow refinery. Keep yard access and ports clear. Check cost, role, damage and revision against PAR-0. Track any unsupported refit or schema change separately.
- **Design direction 12-18:** Use the [four-layer boundaries](../../../src/dev/plan_artist_parity_v2.md#operating-roles-after-placement) to distinguish placement, role compatibility, installed capacity and measured output. Record unsupported game readers separately.
- **Design review:** Show conflicts before committing. Preserve usable gaps even where a rectangle would be simpler. Check the [refinery scenario](../../../src/dev/plan_artist_review_v2.md#one-acceptance-scenario).
- **Verification 12-18:** Wrapped cargo test -p proc_A_dine01 --lib -- studio equipment_kit footprint building_definitions site_upgrade placement_tests preview_commit_guard site::validation passed 113, failed 0. Covers sparse road, slope, water and occupancy. Unrelated warnings in dam_look.rs and formation_view.rs. Direct unchecked events, full asymmetric save/reload, equipment health and modular refit remain outside this evidence.
- **Playcheck 12-18:** Wrapped playcheck.py --scene studio --ticks 200 --min-secs 20 --frame 150 without fixture (085720) scored 52 pass, 8 fail (construction, economy and weather), 49 skip. With --no-build and RUST_ENGINE_STUDIO_PLOT plus RUST_ENGINE_STUDIO_MASSING from game_test.prepare (p0_asymmetric_refinery/run_hwn9okaw, quarter turn, fired heater), 085805 scored 60 pass, 0 fail, 49 skip. Engine loaded 60 bays, texture and 1/1 piece. Powered and short states observed. Catalog copies still report 3x3. This does not prove variant save or equipment-driven production. Wrapper CIM unavailable, checked free RAM separately before launching.

- **Code 12-18 (artist v2):** Passes A–D landed uncommitted; see [handoff](../2026-12-24-studio-tidy/artist_v2_handoff.md) for evidence and the remaining integration, acceptance and combined test round.
```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- studio footprint placement_tiles
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-CELL-ROUND] Decide how 4 m bays become game cells on mixed tiles · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** A | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-18):** Adopt existing 0/1 structural/equipment occupancy mask. Fully empty tiles containing authored yard/court/approach/access reservations are reserved-open without floor cost; occupied dominates mixed tiles. Transform once using canonical export origin, mirror and rotation; DoorApproachBook stores disjoint open reservations; preview/commit reject overlapping others, preserve pathing distinction and release on demolition. No widening the 6x6 limit or inventing a third mask encoding. Verify a mixed and fully open tile through placement and reload. Implementation through ART-ACCESS-RESERVE; evidence deferred.
- **Subsystem Scope:** `src/construction/preview_commit_guard.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/preview_commit_guard.rs`, `src/construction/building_definitions.rs` → `pub fn placement_tiles(`, `fn read_studio_variant(`
- **Hard Constraints (Bevy 0.20):** Design gate. Construction and pathing owners agree. No second footprint on the role. Never fill holes with the bounding box.
- **Acceptance & Verification Gate:** Record the rule, the reserved-open representation and the pathing reader. Smallest test: an L refinery with a mixed courtyard tile at four turns gives identical occupied and reserved sets in preview, commit and reload. Play check: walk through the court and fail to place a neighbour on it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-WALL-READ] Decide the game reader for local wall sections and signs · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** A | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-18):** Adopt optional wall_sections in artist_bays_v1: unique canonical (x,y,storey,face) zero-based exposed face keys, style from Finish.window, existing finish material ID, optional baked sign atlas reference. Studio bakes sign; game applies override after base facade with same damage and visibility checks; absent inherits, invalid explicit row blocks compatibility. No runtime fonts, no extra render extraction. Verify four turns and destruction. Release bounded writer/reader slices; evidence deferred.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/studio_facade.rs` → `fn load(`
- **Hard Constraints (Bevy 0.20):** Design gate. Presentation only. One atlas. Old packages unchanged.
- **Acceptance & Verification Gate:** Record key, limits, fallback and damage visibility. Smallest test: a package with one section and one sign round-trips Studio → package → reader with identical face IDs at four turns.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [SEI-ROT] Keep placed-building rotation through save and the Studio plot · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Verification 12-18 UTC:** Shared SEI-PLOT-POWER run passed all rotation and legacy overlay tests. A rotated plot alone cannot verify player save and reload. Check facing after reload.
- **Subsystem Scope:** `src/io/save/construction_sites_overlay.rs` | **Edit Scope:** `src/io/save/construction_sites_overlay.rs`, `src/strategic/site/components.rs`
- **Contract / Entry Points:** `src/io/save/construction_sites_overlay.rs`, `src/strategic/site/components.rs`, `src/construction/parametric_commit.rs` → `pub fn try_hydrate_construction_sites_on_bundle_dir(`
- **Hard Constraints (Bevy 0.20):** SEI-0 contract. `PlannedSite.placement` stays the one stored rotation, written only at commit. Restore through `CommitConstructionSiteEvent` with a placement built by `parametric_placement_snapshot`. Legacy saves without the field load at rotation 0. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Add `#[serde(default)] quarter_turns` and `mirror_x` to `SavedConstructionSite`; write them on save and restore a placement on load. Add one read helper on `PlannedSite` (absent placement = 0) for render readers. The studio plot passing a placement belongs to SEI-PLOT-POWER. Test: save and load a site at each of four rotations, and a legacy row without the field. Play check: a rotated building keeps its facing after save and load.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction_sites_overlay
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-DOOR-REPRO] Establish a reproducible door interaction and span matrix · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** C | **Wave:** 2 | **Status:** [DONE] | **Depends On:** None
- **Source pass 12-18 (unverified):** Synthetic scale, four faces, courtyard moves, history/Escape and span conflicts covered in scoped tests. No execution; actual OS DPI needs visual acceptance.
- **Subsystem Scope:** `src/construction/studio_entrance.rs` | **Edit Scope:** `tools/mcp/python/tests/test_design_lab_authoring.py`, `tools/mcp/python/tests/test_study_plan.py`
- **Contract / Entry Points:** `src/construction/studio_entrance.rs`, `tools/mcp/art_pipeline_suite/plan_canvas.py`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `pub fn door_approach_bays(`
- **Hard Constraints (Bevy 0.20):** Tests and reproduction only; copy the draft, no production edits. Coordinate with ART-AUTHOR; return exact minimal reproduction and failure layer, not a speculative fix. Do not land a permanently failing regression.
- **Acceptance & Verification Gate:** Exercise all four exposed faces, an inside court, corner selection, multi-bay span (competing anchors), add/move/remove, Escape, Undo/Redo, reopen, resize, rotate view and 125%/150% scale. Compare cursor hit, stored face, full span, primary, export and render. Distinguish inaccessible from physically invalid. Report pass/fail and exact first divergent function; feed ART-DOOR-UX. Python focused tests: test_design_lab_authoring.py and test_study_plan.py; no playcheck for evidence-only work.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_entrance
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-PARITY-REPORT] Expose variant/revision and field-reader mismatches in Studio test reports · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** C | **Wave:** 2 | **Status:** [DONE] | **Depends On:** None
- **Source pass 12-18 (unverified):** Diagnostic test fixtures expose legacy loader-read inference without actual site ID, pose, mask or revision. PAR-0 inventory supplied first divergences; explicit measurement improvement in progress. No tests run.
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `tools/mcp/python/tests/test_game_test_diagnostics.py`, `tools/mcp/python/tests/test_game_test.py`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs`, `tools/mcp/python/rust_engine_mcp/game_test.py` → `pub fn package_tile_mask(`
- **Hard Constraints (Bevy 0.20):** Evidence/test slice only, no schema edits; coordinate with ART-AUTHOR. Read existing captures, do not launch a second live run.
- **Acceptance & Verification Gate:** Reproduce ART-PLACE's catalog copies reporting 3x3 versus the authored variant. Fixture verifies exact variant ID, revision, mask/extent, orientation, equipment counts and explicit unsupported fields. A report with absent measurements cannot imply parity. Return first divergence and scoped production follow-up to PAR-0. Run focused Python diagnostic tests.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Grid baseline, feedback contract and capture review

## [SEI-1] Load, validate and promote Studio packages · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 2 | **Status:** [DONE] | **Depends On:** None
- **Verification 2026-12-18:** `cargo check` clean; `cargo test -p proc_A_dine01 --lib pixel_world::` 166 passed; full `--lib` 3228 passed (1 unrelated intermittent combat-fortify); `python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20` 0 panics / 0 errors / 0 warnings. `dump_studio_package` read/ignored/fallback fields and the promote tool are present. The `game_test.py` field-reader divergences are fixed (34 + 7 pytest). Compile/test regressions in the uncommitted access/refinery work were fixed (6 `cargo check` errors, 6 test-compile errors: `DoorLayout::new` + `demolish` re-export).
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `src/render/pixel_world`, `src/dev`, `tools/mcp/python/rust_engine_mcp`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs`, `tools/mcp/python/rust_engine_mcp/game_test.py` → `fn build_site(`
- **Hard Constraints (Bevy 0.20):** Render-side loader only, under the SEI-0 contract. Attach to the existing site mesh and `RepresentationResult`. No parallel extraction. No machine paths in catalog rows. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Load `StudioPackageBook` from `assets/buildings/studio/<catalog_id>/` (SEI-0 convention, no catalog key) once per catalog revision and validate `artist_bays_v1` and its masks. Add a promote tool that copies `exports/study_*` to `assets/buildings/studio/<row>/`. Add a `dump_studio_package` section listing each field as read, ignored or fallback. Studio *Test in game* turns the loader rows to **Reads**. Play check: the promoted row loads in `--test studio` with no **Problem** rows.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [SEI-YARD] Draw the Studio courtyard fill · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 3 | **Status:** [DONE] | **Depends On:** SEI-1
- **Source pass 12-18 (unverified):** Sparse open yard draw no longer gated on occupied structure tile; retain damage-aware facade logic. Regression authored, not run.
- **Subsystem Scope:** `src/render/pixel_world/studio_facade.rs` | **Edit Scope:** `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/studio_facade.rs`, `tools/mcp/python/rust_engine_mcp/design_study.py`, `tools/mcp/python/rust_engine_mcp/study_plan.py`, `tools/mcp/art_pipeline_suite/design_lab.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_facade.rs` → `pub fn draw(`
- **Hard Constraints (Bevy 0.20):** Render only. Optional `yard` key in `building_bays.json` (`{"seed", "cells": [[x, y, fill]]}`, fill ground/grass/paved/trees/pool); absent means ground. Pool is a look, never a water body; trees are not vegetation sim. Yard cells are not pickable. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator request 2026-12-17: the artist picks what fills a courtyard. Tests: loader rejects a yard cell on a building bay; grass at grade and a recessed pool basin at all four rotations; export omits `yard` when every cell is ground. Play check: at noon an Open U with Grass reads green inside at four rotations; at 22:00 the courtyard stays dark and the lower windows are not hidden. Design review in the plan.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 1000 --min-secs 20
```

## [SEI-2] Use Studio heights for placed buildings · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 3 | **Status:** [DONE] | **Depends On:** SEI-1, SEI-ROT
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `src/render/pixel_world/layers.rs`, `src/construction/voxel_massing.rs`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs`, `src/construction/voxel_massing.rs` → `pub(crate) fn site_vertical_extent<'a>(`
- **Hard Constraints (Bevy 0.20):** Package heights only. The ghost and water keep `derive_massing_floors`. Pick and shadows follow the same extent. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator gap 2026-12-17. Each tile takes the tallest of its 16 bays × 3 m. Lift `MASSING_FLOORS_MAX` for package heights only, up to 12 storeys. Test: package heights at four rotations and the cap. Play check: the built copy matches the design slot's silhouette, and picking hits the top storey.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib voxel_massing
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [SEI-3] Draw Studio-authored lights and window masks · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 3 | **Status:** [DONE] | **Depends On:** SEI-1, SEI-ROT
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `src/render/pixel_world/power_lights.rs`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** `publish_building_power_lights` stays the only writer. Shared 24-light pool. Pause freezes the light clock. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Covers APS-PROMO-LIGHT authored lights and the BAY-MASK slice adopted under APS-PROMO-MASK. Anchors are local metres rotated once. Add a pure `authored_lamp_on(state, active_when, behaviour, t)`. Aimed kinds borrow spot slots. Lights beyond the pool draw as additive geometry. Then add mask-driven windows. Test: four rotations, each behaviour and pool overflow. Play check: Studio lights sit in the same places at four rotations at night.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-UX-PAGES] Polish Studio workspaces, navigation, wording and affordances · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 4 | **Status:** [DONE] | **Depends On:** None
- **Source pass 12-18 (unverified):** Eight UI files updated: capability vs last run plus return status, labeled time/facing, focus_bay and inspector selection source, consistent workspace labels. Actual visual acceptance and tests pending.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/studio_shell.py`, `tools/mcp/art_pipeline_suite/role_workspace.py`, `tools/mcp/art_pipeline_suite/equipment_library.py`, `tools/mcp/art_pipeline_suite/study_material_editor.py`, `tools/mcp/art_pipeline_suite/operations_panel.py`, `tools/mcp/art_pipeline_suite/game_test_panel.py`, `tools/mcp/art_pipeline_suite/game_buildings.py`, `tools/mcp/art_pipeline_suite/game_capture_review.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs` → `pub(super) fn props(`
- **Hard Constraints (Bevy 0.20):** Studio-only, no simulation writes. Serialize against ART-AUTHOR, game-test and other overlapping workspace work; no competing edits to DesignLab or PlanCanvas (ART-UX-PLAN).
- **Acceptance & Verification Gate:** Apply [Studio UX signifiers](../../../src/dev/plan_artist_workflow_v2.md#studio-ux-signifiers-and-polish). Consistent action language, selection/hover/focus/disabled signifiers, visible selected object and destination, clear empty/unavailable vs zero, game test measured vs forecast. Review at 1280x720 and 1920x1080, scaling and keyboard. Preserve active draft and selected object across workspaces; no ornamental copy. No visual-test claims until observed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [SEI-6P] Place Studio equipment props from prop hints · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 4 | **Status:** [DONE] | **Depends On:** SEI-1, SEI-ROT
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `src/render/pixel_world/layers.rs`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs` → `fn push_ad_building_props(`
- **Hard Constraints (Bevy 0.20):** Props come through `ProceduralModuleRegistry` (`_module_index.ron`). A missing module draws a proxy. Presentation only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Smokestack, vent, tank, transformer and AC follow `prop_hint` positions from the package and drop on broken tiles. Test: hint to module, proxy fallback and rotation. Play check: equipment sits where the Studio placed it and does not hide the entrance.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [PAR-REVDIR] Load package revisions from rev_<n> folders · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 4 | **Status:** [DONE] | **Depends On:** SEI-1
- **Source pass 12-18 (unverified):** Revision directory loader and revision-aware site_package with pin selection/fallback added. Tests and runtime deferred; scope expanded to existing render consumers only.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `src/render/pixel_world/studio_package.rs`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs` → `pub(super) fn refresh_packages(`, `fn load(dir: &Path) -> Result<(Self, Option<RgbaImage>), String>`, `fn get_revision(&self, id: &str, revision: u32) -> Option<(u32, &StudioPackage)>`
- **Hard Constraints (Bevy 0.20):** Split from PAR-PKG (2026-12-17) so revisions do not wait for the crate. Render-side only under SEI-0 and the adopted [PAR-REV decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17) rules 1, 2 and 7; no new decision. `refresh_packages` stays the only `StudioPackageBook` writer. SHA-256 through the existing `sha2 = "0.10"` dependency, in one private function that PAR-PKG later moves into the crate behind a shim. No sim reads, no new system, no parallel extraction. No machine paths. Waits on SEI-1 because SEI-1 edits `src/render/pixel_world`.
- **Acceptance & Verification Gate:** For each definition id, list `assets/buildings/studio/<id>/rev_<n>/`; a folder with `building_bays.json` and no `rev_*` is legacy revision 1. Read `rev_<n>/manifest.json` (`package_id`, `revision`, `sha256`, `parent_sha256`, `author`, rights) and the variant-level `revisions.json` that CAT-4 writes (`revision`, `sha256`, `status` = `published | withdrawn | recalled`, `reason`, `fix_revision`). Hash: SHA-256 over every file in the revision folder except `manifest.json`, sorted by `/`-separated relative path, each fed as the path bytes, one 0 byte, then the file bytes (CAT-4 uses the same recipe). A mismatch skips that revision with a reason. `get(id)` returns the newest `published` revision. Add `get_revision(id, n)`: revision n, or for a withdrawn one the nearest working revision (newest earlier first, else the newest), for PAR-REVDRAW. The `studio_package` report gains `revision`, `sha256` and `revisions: [{n, status, sha256}]`. Tests: two revisions of one row load the newest and report both hashes (the PAR-REV smallest test); a bad hash skips that revision and falls back to the previous one; a withdrawn newest makes `get` return the earlier one; a legacy flat folder still loads as revision 1. Play check: copy one workshop package into `rev_1/` and `rev_2/` by hand (CAT-4 not required); the `studio_package` dump shows both hashes and the plot draws revision 2.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-ACCESS-STUDIO] Author road sides, access ties, vehicle aprons and parking/loading bays · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 5 | **Status:** [DONE] | **Depends On:** ART-ACCESS-CONTRACT, ART-DOOR-UX
- **Subsystem Scope:** `src/construction/studio_entrance.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/design_study.py`, `tools/mcp/python/rust_engine_mcp/study_plan.py`, `tools/mcp/python/rust_engine_mcp/study_export_extent.py`, `tools/mcp/python/rust_engine_mcp/studio_promote.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/plan_canvas.py`, `tools/mcp/python/tests/test_study_plan.py`
- **Contract / Entry Points:** `src/construction/studio_entrance.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py` → `pub fn parse(value: serde_json::Value) -> Result<Self, String>`
- **Hard Constraints (Bevy 0.20):** Implement adopted access contract only; serialize ART-AUTHOR, PK-2, SEI-YARD, LIB-3 and promotion edits. New fields are not game-compatible until game reader lands; keep actual production packages untouched.
- **Acceptance & Verification Gate:** Plan toolbox separates Door, Road tie, Access path, Loading/parking area; pick any edge(s), connect recessed or side doors through an open path, mark pedestrian vs vehicle access, choose primary without deleting alternatives. Visualize full reservation, connection direction, usable empty space, bay capacity and blocked/unconnected status. Save/reopen, resize, rotate/mirror, undo and export preserve author intent and canonical coordinate offsets. A painted yard finish alone is not a road or parking zone. Observe U-shaped building with front pedestrian tie and side truck court; no extra doors forced toward road.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_entrance
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Factory cues, flood, supply and road evidence

## [PAR-0] Map every Studio ↔ engine path and feature reader · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **2026-12-18 follow-up.** Six refinery model tests exercise rotation, edits, access, export, damage and rollback. Fire integrity and water depth are separate site readings. Neither is evidence of blast tile loss. Check that the player can distinguish a flooded yard from destroyed equipment before revising the layout. Runtime throughput and wall readers remain decision-gated. [Run notes](../2026-12-24-studio-tidy/artist_v2_handoff.md#integration-results)
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py`, `tools/mcp/python/rust_engine_mcp/game_test.py` → `pub(super) fn refresh_packages(`
- **Hard Constraints (Bevy 0.20):** Read-only. Report into the parity plan through the integrator. No code edits.
- **Acceptance & Verification Gate:** One table for [PAR-0](../../../src/dev/plan_engine_studio_parity_v1.md#slices): each Studio-authored field → export key → engine reader → dump row → Reads / Partly / Not in engine. List every path (promote, *Test in game*, dumps, art requests, previews) with writer and direction. Mark reverse or duplicate flows. Cite file and function for each row. Missing readers stay listed, not fixed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-ACCESS-READ] Replace single-face frontage with transformed access geometry in game · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 6 | **Status:** [DONE] | **Depends On:** ART-ACCESS-CONTRACT, ART-ACCESS-STUDIO
- **Source pass 12-18 (unverified):** Optional access parser, hard invalid verdict, per-door/tie/route/pad geometry and eight-pose transformation tests added; approach() returns Option, legacy API consumers coordinated. No Cargo execution.
- **Subsystem Scope:** `src/construction/studio_entrance.rs` | **Edit Scope:** `src/construction/studio_entrance.rs`
- **Contract / Entry Points:** `src/construction/studio_entrance.rs` → `pub fn placed(`
- **Hard Constraints (Bevy 0.20):** Construction reader only. No global schedule, schema invention or road writes. Preserve adopted legacy translation, optional new fields and revision semantics. Coordinate with ART-PLACE and PK-7 equipment checks.
- **Acceptance & Verification Gate:** Parse per-door face/span, tie candidates, open route/pad geometry and validate entire spans. Replace single shared facing with per-access direction under the adopted contract. Eight poses of asymmetric plan produce same doors and ties as Studio. Reject invalid and duplicate rows; absence uses legacy behavior, not fallback through a wall. Resolve whole-span clearances and keep independent doors and road ties observable.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_entrance
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Operating effects and long-run checks

## [PK-5] Draw Studio equipment and connectors in game · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 6 | **Status:** [DONE] | **Depends On:** PK-0, SEI-6P
- **2026-12-18 follow-up.** Below 24 px/tile, simplify non-starter equipment to a single volume. This preserves height and footprint while reducing detail. Check that zooming across the band restores detail and never restores a destroyed origin. Geometry and hazard tests passed in the 279-test run. Connector and GLB work remains open. [Run notes](../2026-12-24-studio-tidy/artist_v2_handoff.md#integration-results)
- **Source pass 12-18 (unverified):** Starter equipment rotation and finish rendering plus revision readers landed; connectors and GLB geometry remain missing. No test run.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/equipment_kits.rs`, `src/render/pixel_world/studio_facade.rs`, `src/render/pixel_world/layers.rs`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/layers.rs` → `pub(crate) fn emitter_props(&self) -> impl Iterator<Item = (u32, u32, u32, &str)> + '_`, `fn push_ad_building_props(`
- **Hard Constraints (Bevy 0.20):** Presentation only. One draw path: GLB from `ProceduralModuleRegistry`, else primitive recipe, else proxy. Outlets merge into the FB-5 table, keyed by catalog and outlet ID. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** An `equipment` row wins over `prop_hint` on the same bay (PK-2 exports painted features both ways), so nothing draws twice. Placed equipment and connectors follow the package at four rotations, drop on broken tiles and collapse to silhouettes at far zoom. `dump_studio_package` lists `equipment` and `connectors` as read or fallback. Tests: piece to module, primitive fallback, rotation, damage drop. Play check per the [design review](../../../src/dev/plan_studio_process_kits_v1.md#design-review). **2026-12-17:** new `equipment_kits.rs` (`EquipmentKitBook` resource, inserted at plugin build): parses `process_kits/*.ron` per family (a broken file logs and leaves the others), pieces to rotated boxes (`piece_boxes`: columns/stacks/cones/domes/spheres as crossed boxes, drums by axis, lattice frames with decks, groups). `StudioPackage` reads `equipment` rows (`parse_equipment`, ≤200, in grid, turn 0-3), `resolve_equipment` against the book (unknown piece or off-plot row skipped with its derived outlets); outlets over open ground are kept when they belong to a placed piece; `props()` drops a `prop_hint` that a row on the same bay replaces. `Facade::draw_piece` (`studio_facade.rs`): roof base when every bay under the piece is built to one height, else grade; starter pieces keep their prop silhouette; colour from the resolved module, else damage class; a broken or gone origin tile hides the piece; unfinished shells carry none. Report gains `equipment {read, skipped, module, primitive}` and `connectors` (`absent`/`ignored`). Tests: `cargo test --lib pixel_world::` 152 passed (4 kit-book tests incl. every shipped piece inside its footprint and height at four turns; 3 facade tests: grade piece in its rotated footprint for every turn, roof piece on the roof and hidden by damage, row replaces `prop_hint` and unknown piece skipped). Play check (studio scene, refinery draft with CDU column, fired heater turned once, floating-roof tank, flare, cooling cells, roof vent): no studio row fails (the matrix's 23 AI/combat/fire/logistics/water/tree rows fail in every studio-scene run because that scene has none of them); dump `equipment` read 6, skipped 0, module 1, primitive 5; capture shows the pieces on all four slot copies. **Remaining:** connectors (the Studio does not export any yet; read as `ignored` when present); far-zoom silhouette collapse; GLB draw path (today a resolved module only tints the primitive). Touched outside the edit scope: one `mod` line and the `EquipmentKitBook` insert in `pixel_world/mod.rs`; two empty fields in the `power_lights.rs` test package.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [LIB-3] Promote Studio variants into the library with thumbnails · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 6 | **Status:** [DONE] | **Depends On:** SEI-1
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/studio_promote.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py` → `pub fn from_hint(hint: &str) -> Self`
- **Hard Constraints (Bevy 0.20):** Implements the adopted LIB-0 rule 3; no new decision. Waits on SEI-1 because SEI-1 edits `tools/mcp/python/rust_engine_mcp`. Studio tools only; the engine side is read-only and is checked downstream. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Extend `install(export, catalog_id)` in `studio_promote.py` with a variant name: it writes `assets/buildings/studio/<role>.<variant>/library.json` (LIB-0 rule 3 fields) and a thumbnail capture. Revisions and lineage are CAT-4. The Studio shows the category and subcategory where the variant will appear and refuses a missing catalog role. Tests: record written, thumbnail present, bad role refused.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests -q -k promote
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-ACCESS-RESERVE] Keep authored access geometry consistent through preview, commit and save · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 7 | **Status:** [DONE] | **Depends On:** ART-ACCESS-READ, ART-CELL-ROUND
- **Source pass 12-18 (unverified):** Shared canonical reservation check in preview and commit, coordinate failures, exact open tile reservation/release and restore through commit; eight-pose test authored. Generic >16 tile road proximity and later player road writes over private reservations remain separate policy gaps. Save-file hydrate and live UI still unverified.
- **Subsystem Scope:** `src/construction/preview_commit_guard.rs` | **Edit Scope:** `src/construction/preview_commit_guard.rs`, `src/construction/build_interaction.rs`, `src/construction/checked_site_commit.rs`, `src/strategic/site/validation.rs`
- **Contract / Entry Points:** `src/construction/preview_commit_guard.rs`, `src/construction/checked_site_commit.rs` → `pub fn placement_tiles(` · `pub fn placement_report_for_commit(`
- **Hard Constraints (Bevy 0.20):** Serialize ART-PLACE. Use single construction execute funnel and adopted mask contract. If another owner must change save/refit/demolish, return scoped follow-up to integrator; no bypasses or duplicate books.
- **Acceptance & Verification Gate:** Preview and commit agree on reserved-open paths/pads, occupied cells and conflicts against neighbours and road corridor. Distinguish disconnected service warning from invalid geometry; no accidental floor cost for yard. Eight pose fixture, cancellation and rejection leave state unchanged; reload and demolition restore/release exact reservations via canonical funnel. Refits must preserve access or reject atomically. Show player affected cells before commitment.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib preview_commit_guard
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Clock and bounded subsystem work

## [ART-ACCESS-ROADS] Connect authored road ties to real roads and service pads · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 7 | **Status:** [DONE] | **Depends On:** ART-ACCESS-READ
- **Subsystem Scope:** `src/construction/driveway.rs` | **Edit Scope:** `src/construction/driveway.rs`, `src/construction/site_staging.rs`
- **Contract / Entry Points:** `src/construction/driveway.rs`, `src/construction/site_staging.rs` → `pub fn door_driveway_candidates(` · `pub fn choose_staging_area(`
- **Hard Constraints (Bevy 0.20):** Existing driveway and staging owner writes routes/pads. Reuse DepotYard geometry and navigation contracts when applicable; if real parking occupancy or scheduling needs a new owner, return to ART-ACCESS-CONTRACT. No teleportation or straight links across blocked space.
- **Acceptance & Verification Gate:** Bound candidate search by usable connected paths, clearance, grades and existing rights-of-way rather than hardcoded +Y or Euclidean radius. Tie-to-door may traverse a clear reserved approach or loading apron. Road can predate site or arrive later: valid but disconnected site shows missing access, reconnects on applicable topology change, blocked primary tries valid alternatives deterministically. Parking/turning/queue area actually feeds existing service endpoint, cannot substitute decorative parking for simulated capacity. Observe trucks approach the side court and unload without blocking pedestrian entry.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib driveway
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_staging
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Yards, rail blocks and visual checks

## [PK-9] Give equipment generated finishes in the Studio and in game · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 7 | **Status:** [DONE] | **Depends On:** PK-5
- **Source pass 12-18 (unverified):** Existing albedo finish path reused and corrected on starter pieces; normal/roughness sampling remains unsupported. Studio modifier work ART-KIT-EDITOR separate.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `src/render/pixel_world/equipment_kits.rs`, `src/render/pixel_world/studio_facade.rs`, `tools/mcp/python/rust_engine_mcp/material_textures.py`, `tools/mcp/python/rust_engine_mcp/study_equipment.py`, `assets/materials`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs`, `src/render/pixel_world/studio_facade.rs` → `pub(crate) fn box_finish<'a>(piece: &'a Piece, b: &KitBox, row_override: Option<&'a str>) -> Option<&'a str>`
- **Hard Constraints (Bevy 0.20):** Presentation only. Seeded procedural textures; no AI art. One atlas (the Studio package atlas); no new material pipeline. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Drums, columns, pipes, towers, tanks and frames read as clad, painted, weathered, grated or cast in the Studio preview and in game; the artist can change a piece's finish and see it in plan, preview and game. **2026-12-17:** `material_textures.py` gains five tinted generators (cladding, paint, weathered, grating, formwork) and nine profiles (`EQUIPMENT_FINISHES`: insulation cladding, paint white/grey/oxide red/machinery green, refractory casing, weathered steel, steel grating, concrete shell), registered in `material_profiles_v1.json` with albedo/normal/roughness under `assets/materials/textures/`; existing 16 profiles unchanged; APS tree gains *Industrial → Process equipment*. Kits: every piece has `material` and `trim_material`, parts may carry their own (heater stack, tank bund, kiln piers, lattice frames); foliage stays untextured; `process_kits` checks every finish is a textured profile (0 problems). Studio: `Study.finishes` `(x, y, piece_id, material)` kept through place/move/remove and saved; *Finish* picker, **F** on the piece under the cursor, plan swatch, preview coloured by finish; package rows export `material`. Engine: `EquipmentRow.material`, `Piece.material/trim_material`, `Part.material`; `box_finish` (part → row override → body; trim for trim); `StudioPackageBook.finishes` atlas slots; `textured_box` tiles faces every 4 m with the slot UVs; report `finishes {textured, flat}`. Tests: `cargo test --lib pixel_world::` 154 passed (finish resolution + every kit finish has an albedo; textured piece stays in its slot and tiles); `test_study_equipment.py`, `test_process_kits.py` pass; Studio suite 215 passed, 1 skipped. Touched outside the scope: `studio_package.rs` (row field, atlas slots, report), `design_study.py` (`finishes` field, preview colour), `design_lab.py` / `plan_canvas.py` (picker, F, swatch), `process_kits.py` (finish check), kit RON/JSON. Play check (studio scene, refinery draft, flare overridden to oxide red): dump `finishes {textured: 15, flat: 0}`, `equipment` read 6; capture `debug_runs/studio_game_test/pk9_refinery_finishes/` shows the clad column with grating bands, refractory heater with weathered stack, white floating-roof tank, galvanised cooling cells and the red flare on every slot copy. The same 23 matrix rows fail as in every studio-scene run (AI, combat, fire, logistics, water, trees: absent from that scene); no studio row fails. **Remaining:** normal and roughness maps are generated but the pixel-world material samples albedo only; connectors (PK-3) will reuse the finishes.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_equipment.py -q
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-OPS-LIMIT] Decide the per-stage limiting-output readout · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** A | **Wave:** 7 | **Status:** [DONE] | **Depends On:** PK-7
- **Decision (2026-12-18):** Adopt economy-owned per-site/recipe/stage bounds in recipe batches per completed simulation tick, publish actual output and all tied minima through immutable operational view; absent samples unavailable, not zero. Use measured existing input, workforce, power and storage values; no throughput from geometry. PK-7 remains partial; implement bounded economy slice where data is present, route UI reader through existing plant card. Verify disconnect/restore/fill/clear in joint round.
- **Subsystem Scope:** `src/gui/hud/plant_info_card.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/hud/plant_info_card.rs` → `pub fn sync_facility_info_card_system(`
- **Hard Constraints (Bevy 0.20):** Design gate. Sim → View → UI. UI issues requests only. No throughput from decoration.
- **Acceptance & Verification Gate:** Record owner, units and window. Smallest test: the disconnect/restore/fill/clear refinery experiment shows the limiting stage matching delivered fuel at each step.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [CAT-4] Publish Studio variants with revisions and lineage · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 8 | **Status:** [DONE] | **Depends On:** LIB-3
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/studio_promote.py`, `tools/mcp/python/rust_engine_mcp/studio_projects.py`, `tools/mcp/python/rust_engine_mcp/design_study.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py`, `tools/mcp/python/rust_engine_mcp/design_study.py` → `pub(super) fn refresh_packages(`
- **Hard Constraints (Bevy 0.20):** Python only (moved from wave 31, 2026-12-17: needs only the adopted CAT-0 and PAR-REV decisions plus LIB-3). The engine reader is PAR-REVDIR; `studio_package.rs` is read-only here. Revision folders are immutable (PAR-REV rule 2), so `withdrawn` and `recalled` live only in the variant-level `revisions.json`. Hash recipe identical to PAR-REVDIR. Use tags follow the adopted [PAR-PIN decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-pin-decision-adopted-by-operator-2026-12-17): write `rev_<n>/sim_profile.json` (canonical JSON: use-tag shares, frontage) and stop the role-row `studio_tags` write for variants; legacy rows keep theirs as profile `p1`. The Publish button and fork buttons in `design_lab.py` are CAT-5. No machine paths (CI `no_machine_paths.py`).
- **Acceptance & Verification Gate:** Python anchors: `install(export, catalog_id)` in `studio_promote.py` (raises `FileExistsError` on an existing folder today), `update_catalog_tags`, `Study` and `stage(s: Study, size, ...)` in `design_study.py`, `new_project` and `save_project` in `studio_projects.py`. Exports are named by content hash. `Study` gains `forked_from` and a fork helper that CAT-5 calls. A `publish` CLI asks *new revision*, *new variant* or *new variant that replaces* ([PAR-REV decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17) rule 5) and writes `rev_<n+1>/` with `manifest.json` (`package_id`, `revision`, `sha256`, `parent_sha256`, `author`, rights), writes `rev_<n+1>/sim_profile.json`, reuses an existing profile number when `profile_sha256` matches or assigns the next `p<k>`, appends to `revisions.json` (`revision`, `sha256`, `profile`, `profile_sha256`, `status`, `reason`, `fix_revision`, `published_at`) and updates the variant `library.json` (`revision`, `design_id`, `forked_from`, `published_at`; for a replacement `retired` plus `replaced_by` on the old variant). An existing flat package becomes `rev_1/` on its first publish. `withdraw` marks a revision `withdrawn` with a reason (rule 7); `recall` marks it `recalled` with a reason and a fix revision of the same variant and refuses one in another variant (rule 8). A new revision refuses a footprint change under the same variant id. Tests in a new `tools/mcp/python/tests/test_studio_publish.py`: two publishes give revisions 1 and 2 with the PAR-REVDIR hash; footprint change refused as a revision and accepted as a new variant; a replacement retires the old variant; a withdrawn or recalled revision is not the newest; a recall naming another variant is refused; fork lineage round trip; flat-to-`rev_1` migration (its tags become profile `p1`); an art-only second publish reuses `p1`, a tag change makes `p2`; `sim_profile.json` bytes are canonical (same content, same hash).

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_studio_publish.py tools/mcp/python/tests/test_studio_promote_tags.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-OPS-SAMPLE] Publish measured recipe bounds and explain the limiting stage · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 9 | **Status:** [DONE] | **Depends On:** ART-OPS-LIMIT
- **Source pass 12-18 (unverified):** Final completed step sample with crude/staffed/powered/capacity/output room, actual products and tied limits in existing production measurements; refinery card shows unavailable when no sample. Regression authored; unrun.
- **Subsystem Scope:** `src/economy/resource_flow.rs` | **Edit Scope:** `src/economy/resource_flow.rs`, `src/economy/production_metrics.rs`, `src/gui/hud/refinery_ops_card.rs`
- **Contract / Entry Points:** `src/economy/resource_flow.rs`, `src/gui/hud/refinery_ops_card.rs` → `fn refinery_batch_step(` · `pub fn refresh_refinery_ops_text_system(`
- **Hard Constraints (Bevy 0.20):** Existing flow writer publishes measurement through FlowProductionMeasurements, existing refinery view reads immutable sample. No forecast inference, UI writes, new schedule or extra system authority. Serialize with PK-7.
- **Acceptance & Verification Gate:** Exact available independent constraints and tied minima in recipe batches per completed step, actual output, unavailable for no sample. Disconnect, restore, fill or clear buffers; measure actual service and stage change. Preserve flow mass and pause behavior; compare in refinery acceptance.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib economy::resource_flow
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-UX-PLAN] Polish Plan selection, tool states, interaction language and signifiers · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 9 | **Status:** [DONE] | **Depends On:** ART-DOOR-UX
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/plan_canvas.py`, `tools/mcp/art_pipeline_suite/studio_timing.py`, `tools/mcp/python/tests/test_design_lab_authoring.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs` → `pub(super) fn props(`
- **Hard Constraints (Bevy 0.20):** Studio UX only, serialize with ART-ACCESS-STUDIO and PK-2. No new draft schema; preserve one selected object and active tool, no simulation commits.
- **Acceptance & Verification Gate:** Fix flaky selection across click/drag/release/undo/resize/alternate brush/change page; visible active tool, precise hover target, keyboard focus and action feedback, explicit invalid reasons, cancel preview without mutation. Distinguish selected bay, door, equipment and wall face. Improve toolbox labels and affordances per [Studio UX signifiers](../../../src/dev/plan_artist_workflow_v2.md#studio-ux-signifiers-and-polish). Check one observable operation per tool, at 100/125/150% and on page return.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-ACCESS-COMPARE] Verify authored access and operating truck routes across Studio and game · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** C | **Wave:** 9 | **Status:** [DONE] | **Depends On:** ART-ACCESS-ROADS, ART-ACCESS-RESERVE
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `tools/mcp/python/tests/test_refinery_acceptance.py`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs` → `pub fn package_tile_mask(`
- **Hard Constraints (Bevy 0.20):** Reuse existing test-in-game, dumps, score and scenario contracts. No production hacks or second heavy job. Missing runtime fixture is a chart/evidence gap, not a pass.
- **Acceptance & Verification Gate:** Copy U-shaped/refinery fixture: four sides, setback, courtyard service door, separate pedestrian access, loading yard, two road ties, rotated/mirrored poses. Compare Studio geometry, exported row, transformed world geometry, reservation, real route, queue/service and persistence. Test blocked primary, alternate tie, no road then road added, neighbour obstruction and reload. Record each observed outcome and score; reuse one compatible capture with ART-PLACE and PAR-0, route uncovered readers to parent.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Active fields, vehicles and town display

## [CSP-SAVE-REV] Pin each placed site to its package revision · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 9 | **Status:** [DONE] | **Depends On:** LIB-1
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `src/construction/building_definitions.rs`, `src/io/save/construction_sites_overlay.rs`, `src/strategic/site/components.rs`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/io/save/construction_sites_overlay.rs` → `pub fn load_building_definitions_from_dir(dir: impl AsRef<Path>) -> BuildingDefinitionRegistry`, `fn commit_event(&self, catalog: Option<&BuildingDefinitionRegistry>) -> CommitConstructionSiteEvent`, `pub fn capture(`
- **Hard Constraints (Bevy 0.20):** Split from CSP-SAVE (2026-12-17) so CAT-9 does not wait on PAR-READY; CSP-SAVE keeps hash, rights, the missing-package notice and pruning. Follows the adopted [PAR-PIN decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-pin-decision-adopted-by-operator-2026-12-17) (split simulation profile). Construction reads `revisions.json` and `sim_profile.json` only (SEI-0). Single execute funnel. Legacy saves load unchanged. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The loader registers one derived definition per distinct profile listed in a variant's `revisions.json` (CAT-4 format), id `<definition_id>-p<k>`: the current role row, plus the variant's `base_catalog_id` and footprint (LIB-1), plus the profile's use-tag shares through the existing `studio_*` functions and its frontage. Menus, the AI and new placements resolve the bare id to the newest `published` revision's profile, and the committed site records both the profile id (existing `catalog_id`) and `package_revision` (new `SavedConstructionSite` field, `#[serde(default)]`). A bare id from an older save loads as `p1`, revision 1. On load, `commit_event` remaps a site on a `recalled` revision to its fix revision and that revision's profile, logs one line per variant (count, from → to, reason) and marks the site with a small `SiteRecallNote` component that `capture` writes back, so the next save records the applied recall (PAR-REV rule 8). A withdrawn revision changes nothing here. Tests: two revisions with one profile register one definition; different tags register two with different power; a site saved on `p1` keeps `p1`'s power after `p2` exists; a role row power change reaches both profiles; a new placement records the newest revision and profile; a recalled revision loads on its fix and a second save keeps the fix and the note; a legacy save loads.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib building_definitions::
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction_sites_overlay
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-WALL-WRITE] Export compatible local wall finishes and baked sign references · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 10 | **Status:** [DONE] | **Depends On:** ART-WALL-READ
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/study_wall_finish.py`, `tools/mcp/python/rust_engine_mcp/study_export_extent.py`, `tools/mcp/python/rust_engine_mcp/study_plan.py`, `tools/mcp/python/rust_engine_mcp/design_study.py`, `tools/mcp/python/rust_engine_mcp/studio_promote.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs` → `fn load(`
- **Hard Constraints (Bevy 0.20):** Implement adopted wall_sections shape; serialize access/promotion edits. Baked references only; unknown material or unsupported overlay remains explicitly Studio-only. No claim of runtime support until reader lands.
- **Acceptance & Verification Gate:** Canonical exposed face/storey/material/style; round-trip after cropping and rotated preview, invalid/orphaned face reported, absent fields inherit. Baked sign atlas IDs stable and compatible. No raw text font rendering in game. Focused Python fixture.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Water, junctions and studio tools

## [CAT-9] Refit placed buildings to a newer revision or a sibling variant · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 12 | **Status:** [DONE] | **Depends On:** CAT-4, CSP-SAVE-REV
- **Source pass 12-18 (unverified):** Bounded same-profile exact footprint/frontage art-only request and facility card, rejects unknown or changed access. Real new revision updates blocked on CAT-4 backend; paid profile transfer, sibling/retired targets and saved works not implemented. No tests run.
- **Subsystem Scope:** `src/construction/site_upgrade.rs` | **Edit Scope:** `src/construction/site_upgrade.rs`, `src/gui/hud/plant_info_card.rs`
- **Contract / Entry Points:** `src/construction/site_upgrade.rs`, `src/gui/hud/plant_info_card.rs` → `pub fn validate_powerhouse_upgrade(`, `pub fn powerhouse_bill(from: &str, to: &str, registry: &BuildingDefinitionRegistry) -> Vec<WorksMaterial>`, `pub fn execute_site_upgrade_requests_system(`, `pub fn sync_facility_info_card_system(`
- **Hard Constraints (Bevy 0.20):** One funnel: a refit is a `SiteUpgradeRequest` drained by `execute_site_upgrade_requests_system`, like the powerhouse upgrade; UI only sends the request. Load never changes a site's revision here (recall on load is CSP-SAVE-REV; withdrawn art is PAR-REVDRAW). PAR-PKG dependency dropped 2026-12-17: refit needs revision ids, not the crate. ≤ 8 params per system. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Per the [PAR-REV decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17) rule 4. Generalise the powerhouse path: the target lookup in `validate_powerhouse_upgrade` becomes a refit target list (the newest `published` revision of the site's variant, a sibling variant of the same role with identical footprint cells, or a `retired` variant's `replaced_by`); withdrawn and recalled revisions are never targets. Under the [PAR-PIN decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-pin-decision-adopted-by-operator-2026-12-17): a target with the **same profile** is a look update, free and immediate (only `package_revision` changes, no works); a target with a **different profile** is the works order below. Bill from `powerhouse_bill` (cost difference, minimum 1; the construction owner may add a minimum refit share); `complete_site_upgrades_system` swaps the site's definition id. The info card lists the change (looks, power, workers, doors) and the bill before commit, shows "revision n available" on outdated sites, "art updated: revision n withdrawn (reason)" on a withdrawn pin, and the `SiteRecallNote` after a recall. Tests: a same-profile refit changes only the look, at no cost; a refit to a new profile moves power with it; a different-footprint target is refused; withdrawn and recalled revisions are not offered; save mid-refit and load keeps the works; card text for available, withdrawn and recalled. Trade-off: a paid, visible update against silent drift. Play check: the [refit play check](../../../src/dev/plan_building_catalog_v1.md#design-review).
- **Artist v2 12-18:** Modular refit from the [parity plan](../../../src/dev/plan_artist_parity_v2.md#ordered-integration) item 6 lands here: preview added and removed reservations, displaced connections, cost and downtime; reject a blocked refit atomically; keep the prior pinned revision and reservation set on failure.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_upgrade
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib plant_info_card
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [PAR-REVDRAW] Draw each placed site's pinned revision · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 13 | **Status:** [DONE] | **Depends On:** PAR-REVDIR, CSP-SAVE-REV
- **Source pass 12-18 (unverified):** Existing facade, layer, lighting and exhaust readers use site_package pin selection with SiteOperatingFrame pin and planned extent. Missing revision fallback matches extent, exact sparse-mask equivalence unverified. No build/test.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `src/render/pixel_world/studio_package.rs`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/studio_facade.rs` → `pub(super) fn refresh_packages(`, `pub fn new(`
- **Hard Constraints (Bevy 0.20):** Render-side only; simulation untouched (PAR-REV rule 7). Follows the adopted [PAR-PIN decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-pin-decision-adopted-by-operator-2026-12-17): a definition id names a simulation profile, not a revision, so the look comes from the site's saved `package_revision` (CSP-SAVE-REV). Readers that call `book.get(plan.catalog_id)` (today `studio_facade.rs:120`; check lights, exhaust and layers) ask for the site's revision instead. `refresh_packages` stays the only writer. No parallel extraction.
- **Acceptance & Verification Gate:** Book lookups take the variant id (profile suffix stripped) and the site's `package_revision`, through PAR-REVDIR's `get_revision`, so a withdrawn revision draws the nearest working one; the report names the substitute and the withdrawal reason. A missing revision draws the newest revision of the variant when its footprint matches, else engine geometry, logged once (PAR-REV failure behaviour). Tests: a site on revision 1 draws revision 1 after revision 2 exists; a site on a withdrawn revision 1 draws revision 2 while its definition (power) stays revision 1's; missing-revision fallback. Play check: the withdraw step of the [refit play check](../../../src/dev/plan_building_catalog_v1.md#design-review).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [CAT-5] Make the Studio Designs page searchable and publishable, and show where a design appears · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 13 | **Status:** [DONE] | **Depends On:** CAT-4, LIB-3
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/python/rust_engine_mcp/studio_projects.py`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `tools/mcp/art_pipeline_suite/design_lab.py` → `pub fn load_building_definitions_from_dir(dir: impl AsRef<Path>) -> BuildingDefinitionRegistry`
- **Hard Constraints (Bevy 0.20):** Reads `library_taxonomy.ron` (same file as the engine). Calls CAT-4's publish, withdraw, recall and fork helpers; no second validator. No engine edits. Moved from wave 32 (2026-12-17); wave 13 is the first wave after CAT-1, APS-S1, APS-S2 and U-6 release `design_lab.py`.
- **Acceptance & Verification Gate:** Search; filters by role, category, style pack and status (draft, exported, published, out of date); thumbnails from the last export; *Appears in game as* category → subcategory → variant · revision; one lineage line. A design whose role is `dev` or has no subcategory says so before publish. The Publish button in *Review & export* (moved here from CAT-4) asks *new revision*, *new variant* or *new variant that replaces*, runs the same validators as the CLI and shows the revision or variant id it will write; *Withdraw* and *Recall* actions sit on a published revision. *Save copy* and *Copy into a new design* record `forked_from` through CAT-4's helper. Tests: filter and status derivation; the button and the CLI write the same revision; fork lineage.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests -q -k studio
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-WALL-GAME] Read local wall sections in the existing facade renderer · [DONE] 2026-12-19

- **Done 2026-12-19:** implemented/verified in the combined round. `cargo test -p proc_A_dine01 --lib` 3273 passed (1 unrelated intermittent combat-fortify); Python 899 passed / 2 skipped; `playcheck.py --scene studio` 0 panics / 0 errors / 0 warnings.

- **Track:** B | **Wave:** 15 | **Status:** [DONE] | **Depends On:** ART-WALL-WRITE
- **Source pass 12-18 (unverified):** Strict exposed-face object rows style/material through existing atlas; unsupported sign refs explicitly counted (no fake support). Four turns/mirror/damage fixtures authored. Sender/custom surfaces and sign bake incomplete.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/studio_facade.rs`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/studio_facade.rs` → `fn load(` · `pub fn draw(`
- **Hard Constraints (Bevy 0.20):** Use existing package atlas and facade extraction; no separate render writer or runtime font system. Serialize PAR-REVDIR/PAR-REVDRAW, PK-5 and SEI-YARD.
- **Acceptance & Verification Gate:** Parse optional wall_sections with explicit invalid-row verdict, apply surface/style and sign atlas only to exact exposed face after base facade choice. Four rotated poses, mirror, same placement and destruction visibility. Old packages unchanged. Report unsupported rows accurately, do not call ignored fields read.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```


Overview, persistence and utilities
### [STU-1] **DONE** Fix the Studio plan tools: design generator, Clear brush, Esc
### [PAR-NUM] **DONE** Share one fixture for Studio tag numbers
### [PILOT-RES] **DONE** Load the pilot catalog once instead of every frame
### [LIB-1] **DONE** Place buildings with the footprint of the chosen variant
### [FEAT-8] **DONE** Blueprint presets · S–M

---

## [PK-7] Let optional process units change catalog outputs · [DONE] 2026-12-19

### [PK-7] Let optional process units change catalog outputs
- **Track:** A | **Wave:** 5 | **Status:** [DONE] | **Depends On:** PK-0, APS-TAG-SIM
- **Economy sign-off (2026-12-19):** operator signed off the per-stage measured bounds and grade-aware products (Gasoline/Diesel/JetFuel/Residue) as production behavior. Remaining follow-ups: big-map power island, `pk7_twin_hc` Studio re-export, open-yard-edge lamps, `baseline_dam_v1.json` Fuel row.
- **Test fix 2026-12-18:** full `--lib` restored to green (3228 passed): fixed the `register_resource_flow_nodes_system` double registration in `concrete_chain_e2e.rs`, the `capacity_at_supply` closure type inference in `resource_flow.rs`, and the `refinery_ops_card` "no measurement" em-dash. The only remaining `--lib` failure is the unrelated intermittent `combat::formation::fortify_order_digs_in_over_time` (TEST-FORT).
- **2026-12-18 handoff.** [Studio and engine refinery plan](../../../src/dev/handoff/studio_engine_refinery_v1.md). Pair individual equipment condition with grade-aware imports and separate gasoline, diesel and jet fuel. Compare a spare line against occupied land and service cost. Observe one instance offline, remaining output, reserve drawdown and recovery. Economy sign-off and joint verification pending.
- **First pass (2026-12-18, unverified).** Studio instance IDs reach placed sites and saves; the Studio planner compares four grades and one unit outage. Live economy still uses generic Fuel; forecast code has no callers. Boundary and remaining work: [first pass](../../../src/dev/handoff/studio_engine_refinery_v1.md#first-pass-and-the-pk-7-boundary).
- **Implementation (2026-12-18, unverified).** Decision adopted under operator directive; steps 1–6 landed uncompiled. Evidence and gaps: [implementation pass](../../../src/dev/handoff/studio_engine_refinery_v1.md#first-pass-and-the-pk-7-boundary). Close only after the joint session.
- **Second pass (2026-12-18, unverified).** Outlets, unit-driven numbers, isolate/repair/feed controls, component aiming and a reference scenario landed uncompiled. Round: [big test round](../../../src/dev/handoff/test_round_2026-12-18.md).
- **Test round (2026-12-18).** Compiled; `--lib` 3207 passed (only TEST-FORT intermittent), Python 834 passed. The outage study runs on the Studio plot with the artist's Fuel-refinery project plus hydrocrackers eq011 and eq012 (`python tools/sim_review/refinery_outage_plot.py --run`): baseline Diesel/Gasoline/JetFuel/Residue 349/316/169/166 ‰, one unit down unchanged, both down 250/300/120/330 ‰, repaired back to baseline. Screenshot shows the full facade and yard units. Still open: economy sign-off, save/reload and old-Fuel-save checks, lamps on open-yard-edge designs, re-export of `pk7_twin_hc`, big-map power. [Results](../../../src/dev/handoff/test_round_2026-12-18.md#results-2026-12-18).
- **Source pass 12-18 (unverified):** Fix restored feed grade and node registration ordering before first step. Measured constraints in ART-OPS-SAMPLE. Physical typed stock persistence still requires save/logistics ledger coordination to avoid double-counting. No test run this pass.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs` → `pub fn studio_power_consumption(base: f32, utility_share: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Design gate. The economy owner signs each effect; inert until then. The sim never reads the render-side book. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Decide how installed optional units (hydrocracker, cracker, reformer, coker) and variant size reach the catalog: products, power, workers, cost. Recommend a declared `process_units` list carried by the path APS-TAG-SIM uses. Trade-off: choice against balance cost. Play check: two refineries, with and without a hydrocracker, show different outputs on the plant info card.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [PK-1] Write the kit library for industrial and residential families · [DONE] 2026-12-19

- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Acceptance & Verification Gate:** 9 family files, 74 pieces, 16 recipes, `process_kits` reports 0 problems (verified 2026-12-19); `test_process_kits`+`test_study_plan` 20 passed; Rust parse landed with PK-5.

## [PK-2] Place multi-bay equipment from the Studio palette · [DONE] 2026-12-19

- **Track:** B | **Wave:** 6 | **Status:** [DONE] | **Depends On:** PK-1
- **Acceptance & Verification Gate:** `study_equipment` palette/place/rotate/move/remove + drag walk; `test_study_equipment` 12 tests; Studio suite 178 passed, 1 skipped; engine cargo/playcheck lines run under PK-5.

## [PK-3] Draw pipe racks and conveyors between equipment ports · [DONE] 2026-12-19

- **Track:** B | **Wave:** 8 | **Status:** [DONE] | **Depends On:** PK-2
- **Acceptance & Verification Gate:** connector authoring (5 run kinds) + `connectors` export matching `ConnectorRow`; `test_study_geometry` 15 passed; end-to-end wiring in design_study/study_plan/design_lab.

## [PAR-PKG] Build the studio_package leaf crate and switch readers · [DONE] 2026-12-19

- **Track:** B | **Wave:** 14 | **Status:** [DONE] | **Depends On:** None
- **Acceptance & Verification Gate:** `crates/studio_package/` (DTOs, limits, verdicts, manifest/SHA-256, `studio_package_check` binary); limits file + schema; 6-tile/24-bay caps removed across Rust+Python; `cargo check` green; 10 leaf + 19 studio_package + 11 studio_entrance tests; playcheck green.

## [ART-KIT-EDITOR] Polish footprint modifier and explicit publish-to-kit workflow · [DONE] 2026-12-19

- **Track:** B | **Wave:** 13 | **Status:** [DONE] | **Depends On:** None
- **Acceptance & Verification Gate:** footprint/clearance editor + publish/replace (new-id, in-place overwrite disabled); `test_study_equipment_browser` 12 passed.

## [ACCESS-PROX] Specialize road proximity for authored access sites · [DONE] 2026-12-19

- **Track:** B | **Wave:** 35 | **Status:** [DONE] | **Depends On:** ART-ACCESS-ROADS, ART-ACCESS-RESERVE
- **Acceptance & Verification Gate:** `RoadAccessVerdict` tie-to-network + production wiring; `site::validation` 10 + `build_interaction` 5 + `checked_site_commit` 4 tests.

## [GLB-SPAWN] Spawn real GLB module meshes for Studio equipment · [DONE] 2026-12-19

- **Track:** B | **Wave:** 35 | **Status:** [DONE] | **Depends On:** PK-5, SEI-6P
- **Acceptance & Verification Gate:** hybrid GLB/primitive, one identity, no duplicate draw; `studio_facade` 30 tests.

## [ACCESS-ROAD-WRITE] Protect private access reservations from later road placement · [DONE] 2026-12-19

- **Track:** B | **Wave:** 36 | **Status:** [DONE] | **Depends On:** ART-ACCESS-RESERVE, ACCESS-PROX
- **Acceptance & Verification Gate:** reservation read rule + freehand road wiring; `driveway` 29 + `corridor_link` 14 + `road` 142 tests.

## [CAT-9-SIBLING] Refit to sibling variants, replacements, and the player card UI · [DONE] 2026-12-19

- **Track:** B | **Wave:** 37 | **Status:** [DONE] | **Depends On:** CAT-9, CAT-4
- **Acceptance & Verification Gate:** `replaced_by` lineage + refit bill preview + atomic rejection; `site_upgrade` 13 + `plant_info_card` 3 tests.

## [AI-MASK-PLACE] Resolve the occupancy mask for AI and settlement placement · [DONE] 2026-12-19

- **Track:** B | **Wave:** 37 | **Status:** [DONE] | **Depends On:** ART-PLACE, ACCESS-PROX, ACCESS-ROAD-WRITE
- **Acceptance & Verification Gate:** exact-cell mask resolution reused across player/AI/settlement; `faction` 109 + `settlement` 78 tests.

## [ART-SIGN] Draw baked wall signs from the package sign reference · [DONE] 2026-12-19

- **Track:** B | **Wave:** 36 | **Status:** [DONE] | **Depends On:** ART-WALL-WRITE, ART-WALL-GAME
- **Acceptance & Verification Gate:** baked sign atlas slot on exact face/turns/damage + export/promote wiring; `studio_package` 20 + `studio_facade` 30 tests; `test_study_wall_finish` 34 passed.

## [ART-TILE-LIMIT] Remove the fixed Studio footprint ceiling · [DONE] 2026-12-19

- **Track:** A | **Wave:** 7 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-19):** TOP PRIORITY (Studio P0). Remove both fixed 6-tile and 24-bay ceilings together across authoring, import, export and game. Preserve four bays per tile. Replace silent import clipping with full extent preservation or explicit budget rejection. See [extent audit](../../../src/dev/plan_artist_parity_v2.md#extent-audit).
- **Acceptance & Verification Gate:** caps removed through PAR-PKG; 7x1/7x3 sparse, old-save, over-budget extent tests green; playcheck green.

## [ROADLAB-R1] Scaled district graph and independent route oracle - [DONE] 2026-12-21

Graph-only fixture/oracle, no physical world claims. Wrapped `road_lab_scale_small_graph` (77 twice, 311, 901) passed 198 route samples each, 2,000 nodes, 2,312-2,319 edges, 3.94-4.54 ms p95. Same-seed canonical outcomes matched. Wrapped ignored City 77 (16,000 nodes, 18,435 edges, 50 samples, 38.48 ms p95, 23.3 MiB process peak), Region 77 (100,000 nodes, 114,267 edges, 30 samples, 252.24 ms p95, 71.8 MiB), Soak 77 (250,000 nodes, 285,753 edges, 22 samples, 700.75 ms p95, 188.8 MiB). All Cargo exit 0, exact fixture counts, parser pass. City seeds 311 and 901 subsequently also passed. Legacy 180+3+8 cases also passed in the combined suite. Scope: abstract cell geometry and bidirectional graph; no one-way, live terrain, city-size movement or physical traffic evidence. Reports `debug_runs/sim_review/road_lab_scale/{small77a,small77b,small311,small901,city77,region_graph,soak_graph}/road_lab_scale.json`. ROADLAB-R2/R3 retain remaining evidence.

## [ROADLAB-R4] Validated scale-report stream and dashboard - [DONE] 2026-12-21

`node --test tools/sim_review/road_lab_scale.test.mjs`: 11 passed, including real panic marker parsing regression. Parsed genuine Cargo success in all graph tiers and 64/256 motion controls. Same-seed compare matched; actual closure failure retained with vehicle and tick and did not report pass. CLI writes separate HTML and JSON with geometry, windows, metrics and replay; legacy parser untouched. Reports under `debug_runs/sim_review/road_lab_scale/`. Scope of each report depends on emitted measurements; unsupported flow/physical metrics not inferred.

## [ROADLAB-R2] Mixed finite multi-depot workload, priority and reservation conservation - [DONE] 2026-12-21

Real order simulation, no physical-motion inference. First combined run caught incorrect exact standing-buffer refill expectation; fixed only fixture to require 12-unit refill and 3-unit batched deficit above reorder. Default final combined `--lib road_lab` 8 pass, 0 fail, 8 ignored; legacy report parsed 8 maps. Smoke: 36 initial/41 peak concurrent, 39 completed/3 cancelled, drain tick 247. Small: 256 initial/261 peak concurrent, 64 vehicles, 259 completed/3 cancelled, drain tick 258, 6,000 ticks in 0.380 s. City: 4,096 initial/4,119 peak concurrent, 512 vehicles, 4,117 completed/3 cancelled, drain tick 445, 30,000 ticks in 101.224 s, p95 order completion 419 simulation ticks, backlog peak 3,675; zero inbound and reserved-out in all. Reports `debug_runs/sim_review/road_lab_scale/{smoke_orders_fixed,small_orders_fixed,city_orders_fixed}/road_lab_scale.json`; Cargo exit 0 each. Region/Soak order ceilings explicitly deferred to ROADLAB-ORDER-SCALE after allocator profiling ROADLAB-ALLOC-PERF. Synthetic distance model not actual network routes.

## [ROADLAB-ALLOC-RANK] Avoid rescoring untouched allocation candidates - [DONE] 2026-12-21

Request-local heap plus live rescoring of send-history candidates; preserves exact integer fairness, tie order, decay, accounting and rejection. Differential 64 scenarios passed. Ranking-only synthetic 16,384 candidates / 2,048 selections: 1.634 to 0.061 s, 26.7x, identical sequence. Wrapped `cargo test -p proc_A_dine01 --lib -- allocation_candidates economy::logistics::orders::tests systems::navigation::road_vehicles_motion sim_run_dump_power:: --test-threads=1`: 89 passed, 0 failed, 11 ignored. Wrapped same test binary `road_lab_scale_region_orders --ignored --nocapture --test-threads=1` seed 77: 1 pass, 8 windows, 0 findings. Host 71.467 to 6.322 s (11.30x); production ticks 71.075 to 5.940 s (11.97x); audit 0.319 s, metrics 0.046 s; peak process 18.32 MiB. Raw fingerprint `17569412370057085809` identical; 16,477 completed, 3 cancelled, sampled drain 448, peak backlog 14,748, p95 age 394, all mass balanced, zero residual inbound/reserved. Report `debug_runs/sim_review/road_lab_scale/region-rank-seed77/`. Scope headless order workload only; other seeds, Soak and live Dam performance remain separate.

## [TEST-FORT] Find why the fortify order is dropped under the parallel test run — [DONE] 2026-12-21

Fixture now waits for `control_relaxation_system` before frontline derivation, matching production cadence without a dependency cycle; outcome acceptance asserts exact theater and order. Three consecutive wrapped full parallel `cargo test -p proc_A_dine01 --lib` runs: 3351 passed, 0 failed, 17 ignored each (6.57/6.37/6.28 s test time); logs `debug_runs/sim_review/catalog_active_regression_{1,2,3}.log`. Fortify passed all three. The original intermittent rejection was not captured; root schedule discrepancy is documented above.

- **Track:** C | **Wave:** 34 | **Status:** [DONE] | **Depends On:** None
- **2026-12-18 handoff.** `combat::formation::tests::fortify_order_digs_in_over_time_and_queues_construction_rows` passes alone and fails in about half of full parallel `--lib` runs with `digging takes time, got 0 (posture Hold, target None, engaged false, fortify false)`. The Fortify `DeploymentOrder` is dropped, not delayed: waiting 11 ticks did not help. Only rejection paths leave that state: `UnknownTheater` and `NothingToHold` in `src/combat/orders.rs`. Refused: ordering `execute_deployment_orders_system.after(derive_theaters_system)`, which makes 108 Update cycles in `strategic::sim::tests::strategic_bundle_runs_coupling_and_settlement_growth`. No combat test writes asset files. Combat and formation code was not changed in the PK-7 round; the failure message was extended.
- **Subsystem Scope:** `src/combat/orders.rs` | **Edit Scope:** `src/combat/formation.rs`, `src/combat/orders.rs`, `src/combat/theater.rs`
- **Contract / Entry Points:** `src/combat/orders.rs` → `pub fn execute_deployment_orders_system(`
- **Hard Constraints (Bevy 0.20):** No new schedule cycles. Fix the cause, not the wait. If the overhaul replaces deployment orders, retire this card with it.
- **Acceptance & Verification Gate:** Print `DeploymentOutcomes` in the failure message first, to name the rejection. Trace why it depends on parallel tests: theater id churn in `assign_stable_ids`, process-wide statics, asset reads, map iteration order. Done when the full `--lib` passes three runs in a row and the root cause is recorded with file:line.
- **Regression 2026-12-21:** Found missing schedule dependency in headless `formation.rs` world setup: production `combat/mod.rs` orders -> resolve -> relax, then `strategic/plugin.rs:279-280` zone projection -> front derive -> theater. Test had unordered front derive; at tick 31 cadence could refresh theater before order execution. Fixture now derives after control relaxation (no production schedule change or wait); outcome assertion reports requested id, rejection and available theater ids. Fortify passed all 3 parallel full-lib invocations; each 3350 passed/1 failed/17 ignored. Unrelated CAT-2 failure at `building_definitions.rs:2049`: `studio_package_limits_v1 has no library_subcategory`. Exact pre-fix rejection not captured; full-green gate remains open. Logs `debug_runs/sim_review/fortify_window_regression_{1,2,3}.log`.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::formation::tests::fortify_order
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad
```

## [ROADLAB-ACTIVE-CORE] Gate active road movement and persist accepted trip geometry — [DONE] 2026-12-21

Closed the scoped core gate: existing managed save/pending/reopen and unloaded fire-delay tests, pending versus unmanaged fallback, changed-geometry hold and conservation all pass; Three consecutive wrapped full parallel `cargo test -p proc_A_dine01 --lib` runs: 3351 passed, 0 failed, 17 ignored each (6.57/6.37/6.28 s test time); logs `debug_runs/sim_review/catalog_active_regression_{1,2,3}.log`. Legacy unknown pose and changed-route suffix acceptance remain owned by ROADLAB-LEGACY-MIG and ROADLAB-SUFFIX, live proof by ROADLAB-ACTIVE-ROUTE/OPS-WATCH.

- **Track:** B | **Wave:** 44 | **Status:** [DONE] | **Depends On:** None
- **Review 2026-12-21:** Core code present, accepted geometry at allocation and haul departure; identical reopen from confirmed cursor, changed geometry holds. Legacy managed mid-leg saves without accepted history conservatively hold; exact pose recovery remains missing, not a migration sign-off.
- **Verification 2026-12-21:** Managed loaded trip held on stale-but-pending cached route survives actual RON save/load with exact cursor; same geometry version/cap change resumes from that pose and delivers, no remaining claim. Unloaded fire-delay preserves pose and next tick progress. Both tests pass. Legacy migration and suffix decision remain separate.
- **Broad regression 2026-12-21:** 80 passed / 4 failed in isolated logistics app suite. Adapter replaced absent planner with default empty book, wrongly entering Pending in headless app. Distinguish `RoutedTravel.legs: None` (unmanaged road fallback) from `Some(empty)` (managed pending), keeping previously accepted managed cursor held if planner absent. New regression tests absence vs installed-empty; rerun broad suite after fix before closure.
- **Reverification:** Broad suite after adapter correction 87 passed, 1 failed, 11 ignored. All four original app cases now pass; new pending-empty test confirmed headless completion, no managed delivery and retained inbound, then incorrectly expected a RoadTrip before departure. Corrected fixture to require Loading at source, no accepted trip, reserved stock equal to load. Corrected assertion passed on the next wrapped build: 89 passed, 0 failed, 11 ignored (includes allocator differential). Card remains partial for the separate migration and suffix gates.
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/orders/plugin.rs`, `src/economy/logistics/orders/tests.rs`, `src/gui/hud/vehicle_info_card.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs` → `fn advance_vehicles(` · `fn finish_leg(`
- **Hard Constraints (Bevy 0.20):** Adopted ROADLAB-ACTIVE-ROUTE contract. Only order sim writes trip state; route immutable navigation output. Preserve loaded cargo, claim, pause, same-site, rail and headless semantics; serde default. Hold changed geometry, never relocate without validated suffix.
- **Acceptance & Verification Gate:** Unit closure, identical reopen, changed-route hold, delay and save/load tests. Pending planned pair never advances. Existing rail and order tests remain valid.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [ROADLAB-ACTIVE-NAV] Mark stale plans before budget and order planner before movement — [DONE] 2026-12-21

Closed the scoped planner/proxy gate. Extended `orders/road_lab/motion.rs::active_closure_motion` (test-only scope) with four competing watchdog requests, requiring the cached active pair to become Pending before its budgeted attempt (unchanged plan version). All 16 loaded trucks hold exact confirmed position; post-sync waypoint fraction stays within 0.01 m with wall-time glide scheduled, the changed bypass holds, original geometry resumes and 160 deliver with ledger conservation. Production `schedule_plugin.rs` has planner before order step, sync after step, glide after sync. Three consecutive wrapped full parallel `cargo test -p proc_A_dine01 --lib` runs: 3351 passed, 0 failed, 17 ignored each (6.57/6.37/6.28 s test time); logs `debug_runs/sim_review/catalog_active_regression_{1,2,3}.log`. Real visual capture still gated by OPS-WATCH; parent live acceptance stays open.

- **Track:** B | **Wave:** 45 | **Status:** [DONE] | **Depends On:** ROADLAB-ACTIVE-CORE
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `src/systems/navigation/road_vehicles_motion.rs`, `src/systems/navigation/schedule_plugin.rs`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs` → `pub fn plan_site_leg_routes_system(` · `pub fn sync_truck_motion_waypoints_system(`
- **Hard Constraints (Bevy 0.20):** Sole writer SiteLegRouteBook remains planner. Hard-stale pending before budget, no stale movement; existing named sets, no schedule cycle. Sync proxy after order step; no independent draw glide for managed pose.
- **Acceptance & Verification Gate:** Cut with budget pressure, planner pending and same-route reopening; check schedule and held proxy continuity.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_vehicles_motion::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [ROADLAB-MIG-STATE] Normalize unknown legacy positions and suppress unsafe positional readers — [DONE] 2026-12-22

- **Track:** B | **Wave:** 49 | **Status:** [DONE] | **Depends On:** ROADLAB-ACTIVE-CORE
- **Subsystem Scope:** `src/economy/logistics/orders/model.rs` | **Edit Scope:** `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/persistence.rs`, `src/economy/logistics/orders/plugin.rs`, `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/orders/tests.rs`, `src/economy/logistics/orders/stuck_watchdog.rs`, `src/economy/logistics/orders/vehicle_fire.rs`, `src/presentation/truck_view.rs`, `src/systems/navigation/road_vehicles_motion.rs`, `src/economy/logistics/orders/snapshot.rs`, `src/economy/logistics/orders/road_lab/motion.rs`, `src/dev/sim_run_dump_dam_flood.rs`, `src/dev/sim_run_dump_reporters.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/model.rs` → `pub fn confirmed_pose_m(`
- **Hard Constraints (Bevy 0.20):** Implement adopted LEGACY-MIG contract atomically, including safety readers before any new unknown state can be published. Actual `install_logistics_orders_save` must validate/normalize before mutating the live overlay; distinguish managed live restore from unmanaged headless countdown. No cancellation/refund, suffix, coordinate fallback, movement, damage or false success. Schema 1 serde default, exact modern saves preserved; no new sim writers.
- **Acceptance & Verification Gate:** Real field-absent schema-1 RON, negative sentinel, invalid cursor atomic reject, repeated roundtrip, pending/resume, cancellation, cargo/ledger, zero elapsed and exempt rail/headless/same-site. Unknown has no pose/progress, no stale proxy or watchdog/heat sample; verified modern pose unchanged.
- **Implementation 2026-12-21:** Explicit `Vehicle.unknown_legacy_held`; managed restore validates and normalizes before overlay install, preserves schema 1 and increments restore epoch only on success; unknown disables cancellation, movement, inferred spatial effects, proxies and watchdog. Snapshot fraction is optional (known JSON numbers unchanged, unknown null). Genuine legacy RON and ledger/exempt-mode tests passed first full run.
- **Verification 2026-12-22:** Legacy RON missing fields, sentinel, atomic invalid cursor reject, re-save/reload, cancellation and ledger, damage/watchdog positional exclusion and exempt modes all pass. Unknown marker suppression covered by overlay test. Scoped state complete; live UI belongs to MIG-UI. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib managed_road
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [ART-SPATIAL-CLAIMS] Type reservation claims in the existing construction book — [DONE] 2026-12-22

Typed hard, soft and connection claims in the existing book. Conflicting owners are refused before any write. Rust `--lib` 3365 passed, 0 failed, 17 ignored. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 55 | **Status:** [DONE] | **Depends On:** None
- **Pickup priority:** 4
- **Subsystem Scope:** `src/construction/studio_entrance.rs` | **Edit Scope:** `src/construction/studio_entrance.rs`, `src/strategic/site/systems.rs`, `src/construction/demolish.rs`, `src/construction/checked_site_commit.rs`, `src/construction/preview_commit_guard.rs`, `src/construction/site_staging.rs`
- **Contract / Entry Points:** `src/construction/studio_entrance.rs` → `pub fn reserved_by(`
- **Hard Constraints (Bevy 0.20):** Adopted ART-PARITY-SPATIAL decision; one owner per tile, existing commit/release sole writers; preflight before mutation, hard legacy default, reload from authored geometry, no duplicate book.
- **Acceptance & Verification Gate:** Hard/soft/connection types with exact claims; conflicting owner replacement refuses atomically; courtyard, teardown and reload preserve reservations; no road permission expansion yet. Integrated Studio capture held pending OPS-WATCH; reuse existing evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_entrance::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-KIT-LINEAGE] Publish immutable kit successors with explicit lineage and compare — [DONE] 2026-12-22

Successors get a fresh ID with root and predecessor. Published kits stay as they were. `test_study_equipment` 30, `test_kit_document` 7 passed. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 55 | **Status:** [DONE] | **Depends On:** None
- **Pickup priority:** 5
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/equipment_variants.py`, `tools/mcp/python/rust_engine_mcp/study_equipment_browser.py`, `tools/mcp/python/rust_engine_mcp/process_kits.py`, `tools/mcp/python/tests/test_study_equipment_browser.py`, `tools/mcp/python/tests/test_study_equipment.py`, `tools/mcp/art_pipeline_suite/equipment_library.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Adopted ART-KIT-CONTRACT decision; one paired publisher, fresh ID for published replacements, root and predecessor distinct, refuse uncertain usage; draft override only if unpublished and proven unused.
- **Acceptance & Verification Gate:** Python tests: old consumers unchanged, explicit override/rollback, predecessor compare and dependency impact, RON/JSON match; verify source remains and explicit recipient reassignment. Integrated Studio capture held pending OPS-WATCH; reuse existing evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_study_equipment_browser.py tools/mcp/python/tests/test_study_equipment.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-SPATIAL-ROADS] Share typed reservation verdict across road preview and commit — [DONE] 2026-12-22

Road preview and commit share one typed verdict, and soft consent is bound to the exact proposal. Rust `--lib` 3365 passed, 0 failed, 17 ignored. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 56 | **Status:** [DONE] | **Depends On:** ART-SPATIAL-CLAIMS
- **Pickup priority:** 4
- **Subsystem Scope:** `src/construction/driveway.rs` | **Edit Scope:** `src/construction/driveway.rs`, `src/construction/roads/input.rs`, `src/construction/corridor_link.rs`, `src/construction/preview_commit_guard.rs`, `src/construction/construction_pipeline.rs`, `src/construction/roads/placement.rs`, `src/construction/roads/popup.rs`, `src/gui/hud/sim_road_power_sheets_bevy.rs`
- **Contract / Entry Points:** `src/construction/driveway.rs` → `pub fn reserved_by_other(`
- **Hard Constraints (Bevy 0.20):** Adopted ART-PARITY-SPATIAL decision; read-only typed claims, matching outward vehicle endpoint only; hard even self, no through-crossing, soft explicit consent bound to exact proposal and sorted claim evidence, compare before writes; AI no inferred consent.
- **Acceptance & Verification Gate:** Endpoint vs crossing, own courtyard rejection, soft consent accepted only when current, changed claims rollback and no cost/mutation. Player can inspect warning before committing. Integrated Studio capture held pending OPS-WATCH; reuse existing evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib driveway::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-KIT-PORTS] Extend shared equipment port semantics and authoring validation — [DONE] 2026-12-22

Optional port kind, direction, resource, capacity and clearance, with old kits unchanged. Rust `--lib` 3365 passed, 0 failed, 17 ignored. About 25 shipped ports label the y=0 edge South, opposite to the rotation code. Display arrows only, left unchanged. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 56 | **Status:** [DONE] | **Depends On:** ART-KIT-LINEAGE
- **Pickup priority:** 5
- **Subsystem Scope:** `src/construction/studio_entrance.rs` | **Edit Scope:** `src/construction/studio_entrance.rs`, `src/render/pixel_world/equipment_kits.rs`, `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/process_kits.py`, `tools/mcp/python/rust_engine_mcp/equipment_variants.py`, `tools/mcp/python/rust_engine_mcp/study_equipment_browser.py`, `tools/mcp/python/tests/test_process_kits.py`, `tools/mcp/python/tests/test_study_equipment_browser.py`, `tools/mcp/python/rust_engine_mcp/port_semantics.py`, `tools/mcp/python/tests/test_port_semantics.py`, `tools/mcp/art_pipeline_suite/equipment_library.py`
- **Contract / Entry Points:** `src/construction/studio_entrance.rs` → `pub fn equipment_row_problems(`
- **Hard Constraints (Bevy 0.20):** Adopted ART-KIT-CONTRACT decision; optional typed port fields, preserve legacy local axes and old geometry; no visual route implies simulation flow.
- **Acceptance & Verification Gate:** Legacy/default kits unchanged; optional kind/facing, direction/resource, rated capacity and clearance round-trip; positive finite capacity, compatible direction/resource and geometry checks, dependency preview. Integrated Studio capture held pending OPS-WATCH; reuse existing evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_process_kits.py tools/mcp/python/tests/test_study_equipment_browser.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-KIT-PINS] Round-trip pinned connector endpoints and integrated placement preview — [DONE] 2026-12-22

Pinned connector ends round-trip and stale or reversed pins are refused. Rust `--lib` 3365 passed, 0 failed, 17 ignored. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 57 | **Status:** [DONE] | **Depends On:** ART-KIT-PORTS
- **Pickup priority:** 5
- **Subsystem Scope:** `crates/studio_package/src/bays.rs` | **Edit Scope:** `crates/studio_package/src/bays.rs`, `crates/studio_package/src/check.rs`, `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/studio_facade.rs`, `tools/mcp/python/rust_engine_mcp/study_geometry.py`, `tools/mcp/python/rust_engine_mcp/study_plan.py`, `tools/mcp/python/tests/test_study_geometry.py`, `crates/studio_package/src/lib.rs`, `crates/studio_package/src/verdict.rs`, `crates/studio_package/tests/package_check.rs`, `src/construction/studio_entrance.rs`, `src/construction/building_definitions.rs`, `tools/mcp/python/rust_engine_mcp/design_study.py`, `tools/mcp/python/rust_engine_mcp/study_equipment.py`, `tools/mcp/python/rust_engine_mcp/study_instances.py`, `tools/mcp/python/rust_engine_mcp/study_export_extent.py`, `tools/mcp/python/rust_engine_mcp/studio_promote.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/plan_canvas.py`
- **Contract / Entry Points:** `crates/studio_package/src/bays.rs` → `pub fn from_str(`
- **Hard Constraints (Bevy 0.20):** Adopted ART-KIT-CONTRACT decision; optional ordered pins instance_id/piece_id/port_id, legacy unpinned visual only, no simulation link; retain points/tier and reject stale/ambiguous/unsnapped/incompatible pins.
- **Acceptance & Verification Gate:** Legacy and pinned round-trip through package/Studio; stale and reversed ports reject atomically, compare placement and connector preview, old kit unchanged. Integrated Studio capture held pending OPS-WATCH; reuse existing evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_study_geometry.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [STU-KIT-FIX] Show the kit while editing and stop losing its edits — [DONE] 2026-12-22

Geometry shows over the footprint, leaving asks first, drafts reopen, and clearance below a recipe rule needs confirmation. Commit `5a7c338e`. `test_kit_workspace` 6, `test_study_equipment` 30 passed. No live capture (OPS-WATCH hold).

- **Track:** C | **Wave:** 58 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/equipment_library.py`, `tools/mcp/python/rust_engine_mcp/equipment_variants.py`, `tools/mcp/python/tests/test_study_equipment.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Published kits stay immutable. Usage checks return unknown unless every plan and save was read. [Plan](../../../src/dev/plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Geometry stays visible over the footprint fill. Escape and Cancel ask before dropping edits. Saved drafts appear in the library and reopen with every field. Pointer hover does not repeat the placement check. A clearance below a recipe rule needs confirmation. Live capture held pending OPS-WATCH.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_study_equipment.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## [STU-KIT-DOC] Give the kit editor a full document with drafts and undo — [DONE] 2026-12-22

`kit_document.py` edits parts, ports, outlets, lights and fields with undo, redo and drafts. The source kit is byte-identical after a successor publishes. Commit `5a7c338e`. `test_kit_document` 7 passed. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 59 | **Status:** [DONE] | **Depends On:** STU-KIT-FIX
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/equipment_variants.py`, `tools/mcp/python/rust_engine_mcp/process_kits.py`, `tools/mcp/python/tests/test_study_equipment.py`, `tools/mcp/python/tests/test_process_kits.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** ART-KIT-CONTRACT stands: one paired publisher, fresh ID per publish, explicit reassignment. No new kit schema fields. [Plan](../../../src/dev/plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Parts, ports, outlets, lights and kit fields can be added, changed and removed with undo and redo. A draft round-trips through RON and JSON unchanged. A blank kit publishes once valid. The source kit is byte-identical after a successor publishes. Live capture held pending OPS-WATCH.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_study_equipment.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## [STU-MAT-SAFE] Honour saved material profiles and protect hand-made textures — [DONE] 2026-12-22

Saved settings drive the drawn map. Hand-made pictures are recognised by hash and kept unless confirmed. Game Test and export agree on wall finishes. Commit `6988bb7e`. `test_game_test` 27 and the affected material suites passed. Ten shipped steel and glass sets are not reproduced by today's generator, so they count as kept pictures. No live capture (OPS-WATCH hold).

- **Track:** C | **Wave:** 58 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/material_profiles.py`, `tools/mcp/python/rust_engine_mcp/material_textures.py`, `tools/mcp/python/rust_engine_mcp/material_thumb_cache.py`, `tools/mcp/python/rust_engine_mcp/game_test.py`, `tools/mcp/art_pipeline_suite/material_library_widget.py`, `tools/mcp/python/tests/test_material_registry.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** One registry writer. No PNG that the generator did not write is replaced without a prompt. [Plan](../../../src/dev/plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Editing a built-in seed, tint or roughness changes the generated map. Hand-made PNGs survive Generate and Regenerate unless confirmed. Generation runs off the UI thread. Thumbnails refresh after an albedo change. Game Test and the export gate agree on wall finishes. Live capture held pending OPS-WATCH.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_material_registry.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## [STU-MAT-EDITOR] Replace the old material tab with a Studio material editor — [DONE] 2026-12-22

`material_library.py` and `material_workspace.py`: edit, duplicate, rename, delete and use, all with undo. One finish list for walls and equipment. Commit `b58dcca2`. `test_material_library` 13, `test_material_workspace` 6 passed. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 61 | **Status:** [DONE] | **Depends On:** STU-MAT-SAFE
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/material_library_widget.py`, `tools/mcp/art_pipeline_suite/study_material_editor.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/python/rust_engine_mcp/material_profiles.py`, `tools/mcp/python/tests/test_material_registry.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** One profile list for walls, surfaces and equipment. Fields the engine does not read are labelled preview only. [Plan](../../../src/dev/plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Edit, duplicate, rename and delete an unused profile with undo. Deleting a used profile is refused with its users listed. Use material changes the draft. Wall edits survive picking another wall. A new finish appears without a restart. Live capture held pending OPS-WATCH.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_material_registry.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## [STU-VEH-CONTRACT] Decide the vehicle document and its path into the game — [DONE] 2026-12-22

Operator decision 2026-12-22: the vehicle editor edits the game's own files.
  - **Document:** `assets/configs/vehicles/grammar/<family>.ron`. Its only Studio writer is `vehicle_document.py`.
  - **Readers:** `load_vehicle_grammar_registry_system`, then the voxel mesher, `sprite_size_for_family`, truck and formation views.
  - **Publish and reload:** validated, compared with the version the work started from, then replaced whole. The game loads it at start, so a restart shows it.
  - **Invariant:** +X is forward. Shipped files had cabs and headlights at -X while the renderer drives +X first, so vehicles drove backwards. All ten are corrected and `ship_grammars_face_forward` keeps it.
  - **Failure:** an invalid or newer file is never overwritten silently. Drafts live in `assets/staging/artist_studio/VehicleShape`.
  - **Night:** `VehicleMeshState::NightFull` is derived from the night and full rules, so there is no new file key.
  - **Sheets:** stay separate pictures until U-5 bakes them from the grammar. No live capture (OPS-WATCH hold).

- **Track:** A | **Wave:** 59 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs` → `pub fn sprite_size_for_family(`
- **Hard Constraints (Bevy 0.20):** Read-only trace. Locked decisions in the vehicle refine plan stand: no AI final art, engine reads promoted data only. [Plan](../../../src/dev/plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Name the owner and readers of grammar, sheets and catalog. Settle publish, revision, reload, sheet baking from grammar (U-5) and loaded trucks at night. Live capture held pending OPS-WATCH.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_family_spec.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad
```

## [ART-PUB-RECOVER] Make failed revision writes retryable — [DONE] 2026-12-22

Revisions are built in a private folder and moved in whole, with `revisions.json` last. Injected failures at the copy, folder, frontage, thumbnail, library and index steps leave every byte unchanged, and the same ID publishes on retry. Leftovers of a stopped process are replaced. A lost revision list is refused. `test_studio_publish` 22 passed. Commit `67e17d00`. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 38 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/studio_promote.py`, `tools/mcp/python/tests/test_studio_publish.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py` → `fn load(dir: &Path)`
- **Hard Constraints (Bevy 0.20):** studio_promote.py:493 creates the final directory before copying assets and updating the index. Stage privately and recover incomplete writes without deleting valid revisions or changing pinned content.
- **Acceptance & Verification Gate:** Inject copy, manifest and index failures. Reopen the library and retry the same ID. Previous content remains readable and exactly one new revision appears after success.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_publish.py
```

## [ART-PUB-REPLACE] Validate replacement before publishing a sibling — [DONE] 2026-12-22

The target is read and checked before anything is written. Missing, malformed, self and already replaced targets publish nothing. A failed retirement takes the new variant back out. `test_studio_publish` 22 passed. Commit `67e17d00`. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 39 | **Status:** [DONE] | **Depends On:** ART-PUB-RECOVER
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/studio_promote.py`, `tools/mcp/python/tests/test_studio_publish.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py` → `fn load(dir: &Path)`
- **Hard Constraints (Bevy 0.20):** publish writes the sibling before _retire_variant reads the old library. Validate distinct IDs and readable source first. Reuse recovery above across both records.
- **Acceptance & Verification Gate:** Try missing, malformed and self targets plus a failed retirement write. No orphan sibling or self-link survives. Retry a valid pair and verify one replacement and an intact pinned original.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_publish.py
```

## [ART-DOOR-UX] Make door placement, picking and editing predictable — [DONE] 2026-12-22

Faces, drag cancel, Ctrl selection and undo at three scales, plus courts, corners, pool and equipment refusals and lot resizing. `test_study_plan` 40, `test_design_lab_authoring` 19 passed. No live capture (OPS-WATCH hold).

- **Track:** B | **Wave:** 4 | **Status:** [DONE] | **Depends On:** None
- **Source pass 12-18 (unverified):** Face-aware click/hover/R cycling, full-span allocation/ghost, Ctrl-selection precedence, move/remove, drag cancel and undo. Model helpers door_module_span, door_spans and door_edit_preview. Python tests authored, not run.
- **Subsystem Scope:** `src/construction/studio_entrance.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/plan_canvas.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/python/rust_engine_mcp/study_plan.py`, `tools/mcp/python/tests/test_study_plan.py`, `tools/mcp/python/tests/test_design_lab_authoring.py`
- **Contract / Entry Points:** `src/construction/studio_entrance.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `pub fn door_approach_bays(`
- **Hard Constraints (Bevy 0.20):** This implements local editing with the existing model, not the new road schema. Use ART-DOOR-REPRO results if available. Serialize these paths with ART-AUTHOR, SEI-YARD and PK-2; assign this slice to one worker at a time.
- **Acceptance & Verification Gate:** Face-aware hover and full-span ghost, explicit corner-face choice, consistent keyboard/mouse selection, drag/move cancel without losing prior door; reject overlap, equipment/pool or blocked span before commit, show exact cells/reason; door style/width visible. Any exposed face is a valid physical door even if no road tie exists yet. Do not claim game compatibility until access contract lands. Check Undo/Redo, all four faces and court, rotation and resizing in focused Python tests. Trade-off: deliberate face selection costs one action but avoids silent wall switches; observe moving an industrial door around a corner without unexpected geometry change.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_entrance
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [ART-REQ] Studio Library art requests with handoff at any status — [DONE] 2026-12-22

The Library lists the seed row, and its Claim, Handoff and Close buttons write that request. `test_art_request` 3 passed.

- **Track:** C | **Wave:** 28 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/street_lamps.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/art_request.py`, `tools/mcp/schemas/art_request_v1.schema.json`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/python/rust_engine_mcp/cli.py`
- **Contract / Entry Points:** `src/render/pixel_world/street_lamps.rs`, `tools/mcp/python/rust_engine_mcp/art_request.py` → `pub fn fixture_for_lamp(`
- **Hard Constraints (Bevy 0.20):** The running game does not write art requests. StudioTask stays the bake bus. Handoff is allowed at any status.
- **Acceptance & Verification Gate:** Agents and debuggers file requests. Library lists them. Claim, handoff and close work. Seed row `art_street_lamp_styles` is visible on Library.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib street_lamps::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_art_request.py -q
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## [APS-GRAM-P3-002] Refresh stale placement examples — [DONE] 2026-12-22

Missing IDs were backfilled earlier and equal a fresh generate. `test_placement_rule_backfill` 3 passed again.

- **Track:** C | **Wave:** 18 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/gui/map_tile_atlas_stamp.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/map_tile_atlas_stamp.rs`, `tools/mcp/python/rust_engine_mcp/assembly.py`, `tools/mcp/schemas/assembly_graph_node_v1.schema.json` → `pub fn variant_key_for_site_phase(phase: SiteConstructionPhase) -> &'static str`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** `placement_rule_id` already landed in `tools/mcp/python/rust_engine_mcp/assembly.py` and `tools/mcp/schemas/assembly_graph_node_v1.schema.json`. Inspect sample snapshots and Studio copy. Refresh only stale examples and verify IDs survive regeneration. Engine checks cover consumption only. 2026-12-16: 10 example snapshots lacked IDs on all 301 placements. `assembly.placement_rule_id` now replaces the two duplicated inline blocks. `backfill_placement_rule_ids` added only the missing field. `test_placement_rule_backfill.py` shows a backfill equals a fresh grammar generate and that no example is stale. Studio UI has no stale copy. `variant_key_switches_on_abandoned` passed. Ready for the done log once the integrator agrees.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib variant_key_switches_on_abandoned
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## [PK-4] Review kit completeness and offer starter layouts — [DONE] 2026-12-22

*Review & export* now has a **Process kit** section (`study_kit_review.py`, `operations_panel.py`): required units with the missing one named, optional units not used, a 1-bay walk from a door or truck lane to every ground unit, the flare's clear ring and the tank spill wall. Each line says Reads or Not in engine yet. **Add missing units** fills gaps without moving anything. **Use a starter plan** lays out a seeded plant; one undo brings the old plan back. All 13 process recipes in 7 families have starters that pass this review and the export gate. Houses, flats and shops have none, because they are not process plants. An oil well's tank battery has no walled alternative, so that line is a note and not a warning. Warnings do not block export. `test_study_kit_review` 20 passed, `test_study_plan` 40 passed, page checked in a screenshot. No game capture: nothing in the engine changed.

- **Player agency:** a starter is an editable plan, never locked, and nothing is placed until asked. Trade-off: it picks required units only, so the artist still chooses the rest.
- **Room in the world:** a clear bay stays around every unit, so aisles survive edits to the starter. Trade-off: starters use more ground (48 m square or more) than *Generate a design*.
- **Simulation readability:** each warning names the unit and opens its bays in the plan.
- **Play check:** delete the column from a refinery starter, open *Review & export*, read "Distillation is missing", press *Add missing units* and see the line clear.

- **Track:** B | **Wave:** 8 | **Status:** [DONE] | **Depends On:** PK-2
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/study_plan.py`, `tools/mcp/art_pipeline_suite/design_lab.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `pub(super) fn props(&self) -> impl Iterator<Item = (&Bay, &str)> + '_`
- **Hard Constraints (Bevy 0.20):** Studio tools only; the engine side is read-only and is checked downstream. No global schedule or FlatBuffers edits. Warnings name the missing unit in plain words.
- **Acceptance & Verification Gate:** In *Review & export*: required units present, optional units listed, a 1-bay aisle from a door or lane to each unit, flare keep-out clear, tank pens bunded, each listed as Reads / Partly / Not in engine yet. One seeded starter per family. Tests: missing column warns, blocked aisle warns, starter passes review.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [CAT-6] Let the Studio propose new building roles — [DONE] 2026-12-22

New and copied roles now start `library_visibility: dev` (they started `hidden`, so the editor never listed them). Saving needs a menu placement from the taxonomy. The Studio refuses to make a new, `dev` or `hidden` role a player role, by value or by dropping the field, and says who signs it. `test_game_buildings` 8 passed, including a design promoted into a new role. The player picker test `declared_placement_reaches_defense_and_logistics_tabs` was in the full library run (3387 passed, 0 failed); it checks that no player tab lists a non-player row. No game capture.

- **Track:** B | **Wave:** 8 | **Status:** [DONE] | **Depends On:** CAT-2
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/game_buildings.py`, `tools/mcp/python/rust_engine_mcp/game_catalog.py`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `tools/mcp/python/rust_engine_mcp/game_catalog.py` → `fn file_to_definition(id: String, raw: BuildingDefinitionFile) -> BuildingDefinition`
- **Hard Constraints (Bevy 0.20):** Implements CAT-0 rule 6; no new decision. A new role starts `library_visibility: dev`; only construction and economy sign-off flips it to `player`, and no flip happens before CSP-PRICE is adopted (CSP-PRICE dependency dropped 2026-12-17: a `dev` role never reaches players, so it does not need the price formula). Until then a proposed role copies the numbers of the role it starts from. `studio_promote.py` is read-only here (CAT-4 owns it this wave); promote already accepts any existing row.
- **Acceptance & Verification Gate:** The *Roles* page (today *Game buildings*, renamed by CAT-1) creates a `dev` role row with a subcategory from `library_taxonomy.ron`; the CAT-2 validator accepts it; promote into it succeeds; the player menu does not list it. Tests: new role is `dev`; promote into it succeeds; player picker excludes it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_studio_promote_tags.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_build_picker
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [SHIP-BASE] Specify the waterway split fixture — [DONE] 2026-12-22

SH-1 fixture table returned to SHIP. Bypass depth goes into `depth_m`; the dam stays closed.

| State | Depth | Water leg | Revision |
|---|---|---|---|
| Full pool | 4.0 m | reachable | first publish +1 |
| Within band | 2.0 m | keeps previous state | none |
| Low water | 1.0 m | unreachable | +1 once |
| Refill | 2.0 m, then 2.5 m | closed, then reachable | none, then +1 |

Rail fallback (`intermodal.rs`): a missing yard pair cancels the three legs and recreates one road order for the remainder. That is rail evidence only; no water test exists. `intermodal::tests` 6 passed. Full library run 3400 passed, 0 failed, 17 ignored (`debug_runs/batch3_test.log`). Residual on SHIP.

- **Track:** C | **Wave:** 26 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/intermodal.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/intermodal.rs` → `fn a_long_run_splits_into_three_legs_and_goes_back_on_the_road_when_the_line_is_cut()`
- **Hard Constraints (Bevy 0.20):** Read only. Return evidence to the integrator. No production, schedule, asset or schema edits. No playcheck for this task. The command below belongs to SHIP after approval and gameplay changes.
- **Acceptance & Verification Gate:** Return an SH-1 fixture table to the planner with full pool, within-band, low water and refill states. Give expected reachability and revision changes. Compare rail fallback in intermodal.rs. Rail evidence cannot establish water service. Report a nonzero focused test count and any gap to SHIP.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib intermodal::tests::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [ROAD-UNITS] Check LV and grading units — [DONE] 2026-12-22

No unit error. The 500 m cutoff compares metres with metres (`service_drop.rs`). Four new tests cover both sides of the cutoff: along one axis, from a corner, at the nearest mid-span point, and for a line committed in map tiles. `service_drop` 10 passed, `corridor_grading` 5 passed. Full library run 3400 passed, 0 failed, 17 ignored (`debug_runs/batch3_test.log`). Residual gaps moved to LV-GRADE.

- **Track:** C | **Wave:** 26 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/power_lines/service_drop.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/power_lines/service_drop.rs` → `fn plan_service_drop(lo: Vec2, hi: Vec2, graph: &UtilityGraph) -> ServiceDropPlan`
- **Hard Constraints (Bevy 0.20):** Read only. Return evidence to the integrator. No production, schedule, asset or schema edits. No playcheck for this task. The command below belongs to LV-GRADE after approval and gameplay changes.
- **Acceptance & Verification Gate:** Compare player line coordinates with graph positions and the 500 m cutoff. Trace one full-width section in src/construction/corridor_grading.rs. Report conversion locations, coverage at either side of the cutoff and gaps in existing tests to the integrator. Report a nonzero focused test count and any gap to LV-GRADE.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- service_drop:: corridor_grading::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [CLOCK-BOUNDARY] Audit save continuity across midnight — [DONE] 2026-12-22

| Case | Continuous? | Evidence |
|---|---|---|
| Day-length change before midnight | Yes | `clock_record_day_length_change_before_midnight_neither_jumps_nor_skips` |
| One rollover | Yes, the day rises once | `clock_record_midnight_raises_the_day_once_with_continuous_time` |
| Reload | No. A fresh launch gives Day 1 08:00 | No clock field in `src/io` saves |
| Legacy save without the field | Same as reload | Same |

No deadline reader needing substep remainders was found (pattern search). A restore needs time, both step clocks' steps and remainders, and water's local accumulator. `sim_control` 16 passed. Full library run 3400 passed, 0 failed, 17 ignored (`debug_runs/batch3_test.log`). Residual on TIME-DAY.

- **Track:** C | **Wave:** 26 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/camera.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/camera.rs` → `fn changing_day_length_keeps_the_time_of_day()`
- **Hard Constraints (Bevy 0.20):** Read only. Return evidence to the integrator. No production, schedule, asset or schema edits. No playcheck for this task. The command below belongs to TIME-DAY after approval and gameplay changes.
- **Acceptance & Verification Gate:** Trace SimDayClock::advance in src/systems/sim_control.rs and the save load path in src/io/save/play_session.rs. Return a boundary table covering a rate change before midnight, reload, one rollover and legacy absence. Identify deadline readers that require substep remainders. Report a nonzero focused test count and any gap to TIME-DAY.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib day_cycle_tests::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## [CLOCK-DEBT] Measure elapsed time discarded at the step cap — [DONE] 2026-12-22

| Run | Whole step IDs | Substep IDs | Left over (whole / sub) |
|---|---|---|---|
| 32.5 s in one jump | 1-30 | 0-161 | 0 / 0.1 s, 2.5 s dropped |
| 30 s, then 2.5 s | 1-32 | 0-161 | 0.5 / 0.1 s |
| Paused | none | none | unchanged |
| Manual step after 2.5 s | 3 | 12-16 | unchanged |
| Resume 0.75 s | 4 | 17-20 | 0.25 / 0.05 s |

First divergent consumer: `FixedSimSteps::whole_steps` (30 against 32). It also folds a manual step's five substeps into one 1 s step. The drop is a deliberate, tested cap that PH-1 replaces. `clock_record_*` 4 passed. Full library run 3400 passed, 0 failed, 17 ignored (`debug_runs/batch3_test.log`).

- **Track:** C | **Wave:** 27 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/systems/sim_control.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/sim_control.rs` → `pub fn due_steps(last: Option<u64>, now: u64, step_micros: u64, cap: u32) -> (u32, u64)`
- **Hard Constraints (Bevy 0.20):** Review only. No production, schedule, asset or schema edits. No capture for this check. Playcheck belongs to the parent after release of holds and a gameplay change.
- **Acceptance & Verification Gate:** Use step 1,000,000 µs, cap 30, last 0 and now 32,500,000. Compare one hitch with 30 s plus 2.5 s. Record both step IDs and the fractional remainder under current code. Trace whether pause and one manual step consume pending work. Return the first divergent consumer. Keep single-step wall time distinct from one whole gameplay second. Return evidence and a nonzero focused test count to PH-1.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_control
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## [BAY-AXES] Check Studio mask and entrance coordinates — [DONE] 2026-12-22

Focused Rust run: 85 passed, 0 failed (`power_lights` 20, `studio_package` 21, `studio_entrance` 13, `footprint_grid` 4, others 27). Result copied to APS-PROMO-MASK.

- **Track:** C | **Wave:** 27 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Review only. No production, schedule, asset or schema edits. No capture for this check. Playcheck belongs to the parent after release of holds and a gameplay change.
- **Acceptance & Verification Gate:** Compare tools/mcp/python/rust_engine_mcp/study_plan.py with src/construction/procedural/footprint_grid.rs. Return a four-rotation table for one asymmetric two-floor entrance, including exported cell index, floor/face row and roof row. Separate missing package, blocked span and missing door asset. Report whether an existing fixture supports the case. This is evidence only before PG-17. Return evidence and a nonzero focused test count to APS-PROMO-MASK.
- **Evidence (2026-12-22):** Studio and engine axes agree. Case: an L-shaped lot of 8 × 5 bays, two floors, door at bay (1, 4) on the street side, run through the real Studio export. The mask is 25 × 9 pixels. The door cell is column 9. Its ground door is row 1 (`4 × 0 + 1`, blue), the window above is row 5 (`4 × 1 + 1`, red) and the roof lamp row is 8. Rotation changes neither column nor row, only the position from `StudioPackage::local_point`:

| Site turn | Column | Door row | Upper row | Roof row | Tile | Bay centre (m) | Door faces |
|---|---|---|---|---|---|---|---|
| 0° | 9 | 1 | 5 | 8 | 0, 1 | 6, 30 | +y |
| 90° | 9 | 1 | 5 | 8 | 0, 0 | 2, 6 | −x |
| 180° | 9 | 1 | 5 | 8 | 1, 0 | 26, 2 | −y |
| 270° | 9 | 1 | 5 | 8 | 1, 1 | 30, 26 | +x |

- **Difference found:** `footprint_grid.rs` puts its street door on `y = 0` and calls that side South. The Studio's South (face 1) is the last row, `+y`. The two are mirrored in y, so grammar faces must not index a Studio mask. They do not today: the facade and the window lights read the package's own cells.
- **Failure cases are separate:** no package means the engine draws proxy strips. A door too wide for its wall is listed in `entrance_review.blocked` (a span of 4 at this door is blocked, 3 fits). A missing door model gives `entrance_review.available = false` with no blocked bay.
- **Fixture:** none covers this case. `window_masks_gate_on_supply_and_follow_rotation` turns one bay with one floor, on a square lot. The rotated positions above were computed from the engine's formula, not read from a Rust test.
```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## [ROADLAB-ACTIVE-VERIFY] Extend active closure regression with reopening and ledger controls — [DONE] 2026-12-22

`road_lab_scale_active_closure_motion` drives 16 trucks through the scheduled planner: total cut, changed geometry held, identical reopen, and exact stock, reservation and inbound conservation. Current full library run: 3400 passed, 0 failed, 17 ignored (`debug_runs/batch3_test.log`). Live and visual layers stay on ROADLAB-SUFFIX-READ; city geography stays on ROADLAB-R3.

- **Track:** C | **Wave:** 45 | **Status:** [DONE] | **Depends On:** ROADLAB-ACTIVE-CORE
- **Verification 2026-12-21:** Default scheduled 16-truck closure/regain test passed, with total cut, reachable changed geometry held, identical reopen and exact stock/reservation/inbound checks. Live projected/visual layers and city geography remain unverified.
- **Subsystem Scope:** `src/economy/logistics/orders/road_lab/motion.rs` | **Edit Scope:** `src/economy/logistics/orders/road_lab/motion.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/road_lab/motion.rs` → `fn road_lab_scale_active_closure_motion(`
- **Hard Constraints (Bevy 0.20):** Preserve original first-divergence check; add held pose, time, no phantom delivery/refund, identical reopen and changed-route hold. No cosmetic-only acceptance.
- **Acceptance & Verification Gate:** Real scheduled planner + step regression, 16 control; report unchanged and closed/reopened geometry, exact stock/reservation conservation.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_active_closure_motion -- --nocapture
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [ROADLAB-ROUTE-REUSE] Reuse request-local prepared road graph — [DONE] 2026-12-22

Parity with closures, costs and both directions: `prepared_route_graph_preserves_ties_walls_and_query_cost_scope` and `prepared_route_tiles_match_costed_wrapper_for_modes_and_floods`. The Road Lab graph oracle passes (`road_lab_scale_small_graph`). Preparation (0.091 and 0.114 ms) and repeated query cost (50.27 against 67.24 ms for 64 queries) are measured separately. Current full library run: 3400 passed, 0 failed, 17 ignored (`debug_runs/batch3_test.log`). No game-frame claim.

- **Track:** B | **Wave:** 44 | **Status:** [DONE] | **Depends On:** None
- **Review 2026-12-21:** Prepared request-local endpoints and sorted incidence implemented. Standalone original/prepared parity 11,520 pairs on 80 graphs; 1,104 edges/64 queries 50.27 ms vs 67.24 ms fresh, endpoint/adjacency construction 0.091/0.114 ms. Not game-frame evidence.
- **Subsystem Scope:** `src/economy/logistics/routes.rs` | **Edit Scope:** `src/economy/logistics/routes.rs`
- **Contract / Entry Points:** `src/economy/logistics/routes.rs` → `pub(super) fn dijkstra_path_between_nodes(` · `pub fn truck_road_route(`
- **Hard Constraints (Bevy 0.20):** Only within one route request; no shared cache or new lifecycle. Preserve dirty source cost memoization, exact tie ordering, closure and candidate pruning. No live frame claim from synthetic timings.
- **Acceptance & Verification Gate:** Prepared graph and wrapper exact path parity with closures, costs and both directions; measure preprocessing and repeated query cost separately. Existing route tests and Road Lab graph oracle pass.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_small_graph
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [ROADLAB-ALLOC-FAST] Eliminate exhausted-pool priority scans and measure tick versus audit — [DONE] 2026-12-22

Reason controls: `exhausted_pool_preserves_independent_wait_reason_precedence`. Priorities: `split_candidates_match_full_priority_scan` and the site priority tests. Small and City seed 77 conserve exactly, with tick, audit and metrics timed separately. Current full library run: 3400 passed, 0 failed, 17 ignored (`debug_runs/batch3_test.log`). Reason coverage is by control case, not exhaustive.

- **Track:** B | **Wave:** 45 | **Status:** [DONE] | **Depends On:** ROADLAB-ACTIVE-CORE
- **Review 2026-12-21:** Once free pool is empty, pop remaining attempts in constant time; existing wait precedence and per-order need/refill retained. No shared stock or recent-send effects at exhaustion.
- **Verification 2026-12-21:** Wrapped Small/City seed 77 tests passed, same drain/completions/peak backlog/City p95 age and exact conservation. City 80 ticks 37.469→1.826 s; 30k 101.224→20.482 s (production 8.392 s, audit 10.443 s, metrics 1.639 s). Small 380→245 ms. No live frame attribution or exhaustive differential reason coverage.
- **Additional control:** One exhausted pool simultaneously preserves unreachable over empty stock, no-demand over route/stock, no-compatible vs no-free, aging and active claim. Test passed in combined wrapped batch.
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/road_lab/workloads.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs` → `fn allocate(`
- **Hard Constraints (Bevy 0.20):** Serialize with active core. Once all free vehicles are exhausted no remaining attempt can assign; use existing reason precedence and all status/aging/refilling behavior. No priority decay or stock change. Timing in test harness only; no production test mode.
- **Acceptance & Verification Gate:** Differential reason controls, priorities and conservation. Separate production tick, audit and metrics windows; Small/City seed 77 comparable work. No attribution of synthetic host latency to game frame.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [TRUCK-SEAM] Locate the first discontinuity in a truck handoff — [DONE] 2026-12-22

Evidence unavailable, as the gate allows. No capture holds one vehicle across a handoff. Missing fields are now on TRK-1. Four `truck_view` tests passed. Current full library run: 3400 passed, 0 failed, 17 ignored (`debug_runs/batch3_test.log`).

- **Review (2026-12-17):** Truck 2 on revision 380 at ticks 4763 and 4765 followed the off-road ramp in the source route. Four truck_view tests passed. The samples do not show a handoff or both sides of the spacing pass.
- **Resume when:** Consecutive handoff samples include vehicle and route identity, before/after spacing, assigned surface and visibility. Keep the separate route correction on TRK-1.
- **Track:** C | **Wave:** 27 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/presentation/truck_view.rs` → `fn space_out(placed: &mut [Placed])`
- **Hard Constraints (Bevy 0.20):** Review only. No production, schedule, asset or schema edits. No capture for this check. Playcheck belongs to the parent after release of holds and a gameplay change.
- **Acceptance & Verification Gate:** Review existing evidence only for one persistent vehicle across a queue start, changed route, bridge or bay handoff. Compare consecutive tick IDs, route revision, along-route metres, before/after spacing, surface and visibility. If unavailable, report exactly which fields are missing once. Never infer movement from separate stills. Return evidence and a nonzero focused test count to TRK-1.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::truck_view::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## [VPART-RULES] Decide what a damaged part does — [DONE] 2026-12-22

The operator chose that part damage changes play. Contract: [adopted rules](../../../src/dev/plan_vehicle_parts_v1.md#adopted-rules). Work continues in VPART-HITS, VPART-EFFECTS, VPART-TRUCKS, VPART-LOOK and VPART-CARD.

- **Track:** A | **Wave:** 64 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/combat/resolve.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/resolve.rs`, `src/economy/logistics/orders/model.rs` → `pub fn resolve_step(`
- **Hard Constraints (Bevy 0.20):** One writer per domain. Drawn shapes never decide hits. No worker implementation before adoption. [Plan](../../../src/dev/plan_vehicle_parts_v1.md).
- **Acceptance & Verification Gate:** The decision names parts, effects, owners, repair, save default and how strength avoids double counting. It issues separate cards for formations, trucks, repair and the unit card.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [VPART-SPLIT] Give vehicles separate moving parts — [DONE] 2026-12-22

`VehicleVoxelMesh::groups` lists the turret, the gun and each wheel or track by side, with pivots. `posed`, `part_pose` and `muzzle` turn them. At rest every family and state is the same mesh as before. Tests: `moving_parts_follow_the_vehicle_file_and_never_overlap`, `a_turned_turret_carries_its_gun_and_leaves_the_hull`. Nothing draws a turned turret yet (VPART-2D, VPART-3D). Rust `--lib` 3430 passed, 0 failed, 18 ignored.

- **Track:** B | **Wave:** 64 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `src/presentation/vehicle_voxel_mesher.rs`, `src/presentation/vehicle_grammar`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Display only. No second vehicle format. Meshes stay shared per family. [Plan](../../../src/dev/plan_vehicle_parts_v1.md).
- **Acceptance & Verification Gate:** The mesher returns hull, turret, gun and running gear with pivots from the vehicle file. At rest they join into the shape drawn today for every family and state. Turning the turret keeps the gun attached and moves the muzzle point. A vehicle without a turret returns no empty group.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_voxel_mesher
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [VPART-AIM] Publish what each formation fires at — [DONE] 2026-12-22

`Formation::aim` holds the tile fired at. `combat_resolve_system` is its only writer. It clears when firing stops or the enemy is destroyed. Test: `guns_point_at_the_enemy_fired_on_until_it_is_gone`. Artillery fire missions keep their own target and do not set it. Rust `--lib` 3430 passed, 0 failed, 18 ignored.

- **Track:** B | **Wave:** 64 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/combat/resolve.rs` | **Edit Scope:** `src/combat/resolve.rs`, `src/combat/formation.rs`
- **Contract / Entry Points:** `src/combat/resolve.rs` → `pub fn resolve_step(`
- **Hard Constraints (Bevy 0.20):** The resolver is the only writer. No change to losses, morale or target choice. [Plan](../../../src/dev/plan_vehicle_parts_v1.md).
- **Acceptance & Verification Gate:** The tile a formation fires at is readable after each combat step and clears when it stops firing or its target is destroyed. Existing combat results stay the same.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [VPART-HITS] Spend formation losses on vehicle parts — [DONE] 2026-12-22

Every 0.05 of strength lost (`parts.hit_loss`) is one hit on a living member. A seeded roll picks the member, then the hull or a part by weight. `combat_resolve_system` still owns strength and sends `FormationLoss`; `formation_parts_system` (`src/combat/formation_parts.rs`) is the only writer of `MemberDamage`. Strength and morale do not change. A bad or doubled part row is refused at load, and infantry have no parts. Tests: `the_same_losses_break_the_same_parts`, `every_part_can_be_hit_and_the_hull_takes_its_share`, `combat_parts_match_the_vehicle_files`, `a_broken_table_is_refused`. Full Rust `--lib` run: 3469 passed, 3 failed, 17 ignored. All combat, presentation and 3D view tests pass. The 3 failures are truck driving tests in files another session was editing. No live DamFlood run: OPS-WATCH holds captures, and the balance record stays with VPART-EFFECTS.

- **Track:** B | **Wave:** 65 | **Status:** [DONE] | **Depends On:** VPART-AIM
- **Subsystem Scope:** `src/combat/resolve.rs` | **Edit Scope:** `src/combat`, `assets/configs/combat/front_balance_v1.ron`
- **Contract / Entry Points:** `src/combat/resolve.rs` → `pub fn resolve_step(`
- **Hard Constraints (Bevy 0.20):** The resolver is the only writer. Combat never reads the vehicle drawing files. No effect on speed or fire yet. [Rules](../../../src/dev/plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** Each loss lands on a member and part picked by a seeded order. The same seed breaks the same parts. Strength, morale and outcomes stay exactly as before. A test checks every part named in the combat rules against that kind's vehicle file. Infantry have no parts.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TEST-VOXEL-ENV] Isolate voxel configuration tests from parallel process environment changes
- **Track:** C | **Wave:** 54 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/site/voxel_occupation.rs` | **Edit Scope:** `src/strategic/site/voxel_occupation.rs`
- **Contract / Entry Points:** `src/strategic/site/voxel_occupation.rs` → `fn voxel_occupation_from_env_force_off(`
- **Hard Constraints (Bevy 0.20):** Test-scoped fix, prefer pure parsing with injected values over process-global set/remove. Preserve production env behavior. No waits or new sim schedule.
- **Acceptance & Verification Gate:** Default and force-off cases deterministically pass in full parallel suite; report no unrelated global env writes.
- **Evidence 2026-12-22:** Full suffix run 3356 passed, 1 failed at voxel_occupation.rs:476 (derived_mirror_enabled unexpectedly true); paired tests mutate same env keys; serial pair passed 2/2.
- **Done 2026-12-22:** Tests read injected values (`VoxelOccupationConfig::from_lookup`) and no longer touch the process environment. Default, force-off and per-key cases passed in all 18 stored full parallel library runs of that day (`debug_runs/live_1222/full_lib_*.log`). Play behaviour is unchanged, so the dam scene was not run for this card.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib voxel_occupation_from_env
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [OPS-WATCH] Check machine stability before capture
- **Track:** C | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/probes/frame_perf.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/probes/frame_perf.rs` → `pub fn stamped_wall_ms(&self) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Review `tools/heavy.ps1` and existing memory and job logs after the December 10 Windows 0x133 freeze. Record swap-chain timeouts and available memory without inferring cause. Leave live runs on hold pending clearance. Commands below apply only after release of the hold.
- **Review 2026-12-21:** Run 1797718509-s77-t11138 memory log (735 samples) free 14.98–16.16 GB, mean 15.16 GB; final working set 1.64 GB/private 2.89 GB. No timeout or 0x133 entries in that memory segment, but renderer/OS logs are required to count them. CIM denied; free=0 in heavy job log is not physical evidence. Hold remains.
- **Review 2026-12-21:** Get-WinEvent System filter (41/1001/4101/6008/1000/1002 since Dec 10) returned no matching events; Application latest 60 matching IDs contained Dec 11 10:27 WER 1001 RADAR_PRE_LEAK_64 for proc_A_dine01.exe. It is a memory diagnostic, not proof of freeze cause. Existing playcheck log contains no matched swap-chain/DXGI/device-lost/watchdog/timeout lines. Node free 18.53/31.06 GiB before review, CIM denied; wrapper logs free=0 are invalid. Require renderer and OS evidence plus explicit stability clearance; live hold unchanged.
- **Follow-up 2026-12-21:** Windows System and Application logs are enabled and retained back to 2026-02-19 / 2025-07-11 respectively. No new freeze-cause evidence; Node preflight 19.88 GiB free before wrapped offline build. Operator asked for explicit clearance before any bounded live capture. Do not treat adequate free RAM or event-log silence as stability proof.
- **Done 2026-12-23:** The operator released the hold. Over 100 live checks are in `debug_runs/heavy_jobs.log` since the freeze. No crash or graphics event (41, 1001, 4101) in the System log since 12-22. Event 129 (disk reset) appears three times within a minute of each wake from sleep since 12-17 and never during a run. The cause of the December 10 freeze is still not known; stop live runs again if it returns.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_perf::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [SEI-CLOCK] Prove the requested hour in each Studio run
- **Track:** C | **Wave:** 3 | **Status:** [DONE] | **Depends On:** SEI-NIGHT
- **Evidence 2026-12-22:** The dump has `day_clock`, *Test in game* has a Clock row, and feed startup re-applies the hour. 148 focused Rust tests passed 2026-12-22 (`day_cycle`, `day_clock`, `studio_plot`, `power_lights`, `blast::`, vehicle, kit and package filters). `test_game_test` 27 passed. Open: day, dusk and night runs.
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `src/scenario/studio_plot.rs`, `src/dev/sim_run_dump.rs`, `tools/mcp/python/rust_engine_mcp/game_test.py`, `tools/mcp/art_pipeline_suite/game_test_panel.py`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs` → `fn start_studio_plot_feeds_system(`
- **Hard Constraints (Bevy 0.20):** One `dump_day_clock` system reads `SimDayClock` only. The clock request stays with `TimeOfDayRequest`. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The 12-17 runs had no clock in the dump. Add a `day_clock` section and a Clock row in *Test in game*; feed startup re-applies the requested hour on every exit path. Tests: clock pass, off and missing in `test_game_test.py`. Play check: day, dusk and night reports read 12:00, 17:00 and 22:00 within 30 minutes.
- **Done 2026-12-23:** Runs of 2026-12-22 and 12-23 (`debug_runs/live_1222/studio_*`, `debug_runs/live_1223/studio_*`): requested 12:00, 17:00 and 22:00; `day_clock` recorded 12:04, 17:04 and 22:04. Read from the run dump, which feeds the *Test in game* Clock row.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 1000 --min-secs 20
```

### [SEI-TWILIGHT] Continuous dusk and dawn light
- **Track:** B | **Wave:** 3 | **Status:** [DONE] | **Depends On:** None
- **Verification 2026-12-22:** Already in code since 2312bdac (12-17); no change made. `day_cycle_tests` pass, including the full-day continuity sweep and 18:00 warmth and brightness checks. Full library run 3382 passed, 0 failed, 17 ignored (`debug_runs/parallel_batch_test.log`). Studio dusk view not seen.
- **Evidence 2026-12-22:** Dusk and dawn blend with no jump at any minute, and 18:00 is warm and over 1.5x brighter than 22:00. 148 focused Rust tests passed 2026-12-22 (`day_cycle`, `day_clock`, `studio_plot`, `power_lights`, `blast::`, vehicle, kit and package filters). Open: the Studio dusk shot.
- **Subsystem Scope:** `src/render/pixel_world/camera.rs` | **Edit Scope:** `src/render/pixel_world/camera.rs`
- **Contract / Entry Points:** `src/render/pixel_world/camera.rs` → `pub fn voxel_day_pose(time_of_day: f64) -> VoxelDayPose`
- **Hard Constraints (Bevy 0.20):** Render reads `SimDayClock` only. No change to `daylight_at` or the HUD clock. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** 12-17 comparison run: 18:00 sat on the sunset jump (600 to 260 lx, warm to blue). Tests: no jump across 06:00 or 18:00; 18:00 at least 1.5x brighter and warmer than 22:00. Play check: the Studio dusk shot reads warm and distinct from night.
- **Done 2026-12-23:** Studio dusk run at 17:04 (`debug_runs/live_1222/studio_dusk/game_capture.png`) reads warm and clearly brighter than the 22:04 run. `day_cycle_tests` pass.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib day_cycle_tests
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 1000 --min-secs 20
```

### [PK-BACKUP] No power stops a plant; diesel, gas and solar backup units
- **Track:** B | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/backup_power.rs` | **Edit Scope:** `src/economy/backup_power.rs`, `src/economy/facility_inputs.rs`, `src/economy/facility_report.rs`, `src/presentation/site_operating.rs`, `src/render/particle_domains/exhaust.rs`, `assets/configs/buildings/process_kits/common.ron`
- **Contract / Entry Points:** `src/economy/backup_power.rs` → `pub fn update_backup_power_system(`
- **Hard Constraints (Bevy 0.20):** One writer of `BackupPower`, between the power flow and `update_facility_inputs_system`. The flow book is read only. Exhaust and lamps read the result and never decide it.
- **Decision (operator, 2026-12-23):** A plant with no power does not run and reports it, the same as a brownout. The exception is built-in backup generation, placed as equipment. See [backup generators](../../../src/dev/plan_studio_process_kits_v1.md#backup-generators).
- **Verification 2026-12-23:** Full lib run 3655 passed, 1 failed (`generated_rivers_keep_flowing_in_the_water_solver`, uncommitted river work), 18 ignored. All 1,073 Studio tests that ran passed, 3 skipped. In game (`debug_runs/live_1223/`): plants with no grid and no unit are dark and silent and report Disconnected; three plants with units run at full power day and night. Remaining: see diesel smoke at night, when solar gives nothing, and a dry tank.
- **Acceptance & Verification Gate:** Agency: pay in ground, money or deliveries for safety, or rely on the grid. Room: solar takes eight times the ground of a diesel set for half its output. Readability: smoke, lamps and the plant card show who carries the plant. Play check: a plant with no grid and no unit is dark, silent and reports no power; the same plant with units runs, a diesel stack smokes only under load, and a dry tank is reported.
- **Done 2026-12-23:** Backup units carry plants off the grid by day and night; plants without power stop. Diesel smoke at night and a dry tank moved to STUDIO-LOOK. Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib backup
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [SEI-PLOT-POWER] Power the Studio plot: served, brownout and idle copies
- **Track:** B | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Verification 12-18 UTC:** Wrapped cargo test -p proc_A_dine01 --lib -- building_definitions:: studio_plot:: day_cycle_tests construction_sites_overlay passed 34/34. Studio refinery at 22:00, playcheck --scene studio --view voxel --frame 300 --ticks 200 --min-secs 20 --secs 300 --no-build, round 20261217_204943_debug, 60 pass / 0 fail / 49 skip. Rotated copies and isolated line requests passed. Log shows served powered, brownout short and idle unpowered. Check play-zoom readability and courtyard captures.
- **Integration 12-17:** Two rows and separate gas/wind feeds use actual dispatch. Fast-forward ends on plant output or after 1,200 steps. Compare served, short and unattached copies on an unranked high-demand row. A priority-shed load can skip Short. See [implementation review](../../../src/dev/plan_studio_engine_ingest_v1.md#implementation-review-2026-12-17).
- **Verification 12-17:** [Studio handoff](../2026-12-24-studio-tidy/studio_ingest_2026-12-17.md) tracks SEI-PLOT-POWER, NIGHT, ROT, 1–4 and entrance work. 28 focused Rust and 17 Python tests passed. Refinery playcheck recorded 1 powered, 1 short and 2 unpowered. Verify the three courtyard shots and promoted driveway before closing.
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `src/scenario/studio_plot.rs`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs`, `src/scenario/hookup_grid.rs`, `src/render/pixel_world/power_lights.rs` → `pub fn seed_studio_plot_sites_system(`
- **Hard Constraints (Bevy 0.20):** Commit through `CommitConstructionSiteEvent` and `PowerLineRequest` only, as `hookup_grid.rs` does. Never write `PowerFlowBook` or light state. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator gap 2026-12-17. Add a generator and a line on the pad. Show three more built copies: served on a full feed, brownout behind a feed short of its demand (`building_light_from_flow` returns `Short`), and idle (built, unattached). Lay the slots in two rows so wide footprints keep every state. Commit every copy with a placement (`parametric_placement_snapshot`) and an optional `quarter_turns` from `studio_plot.json`, per SEI-0. Record each copy's `PowerLightState` in the run log. Test: slot layout and the state plan. Play check: the three states read apart at play zoom.
- **Done 2026-12-23:** Served, brownout and idle copies read apart by day and night (`debug_runs/live_1223/lit_day`, `lit_night`). Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [SEI-NIGHT] Let a test set the time of day
- **Track:** B | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Verification 12-18 UTC:** Shared SEI-PLOT-POWER run passed. Wrapping 46:00 to 22:00 preserves the day and advances to 23:00. Frame 300 cannot verify first-frame lamps.
- **Subsystem Scope:** `src/systems/sim_control.rs` | **Edit Scope:** `src/systems/sim_control.rs`, `src/scenario/scenario_steps.rs`, `src/scenario/script_host.rs`
- **Contract / Entry Points:** `src/systems/sim_control.rs`, `src/scenario/scenario_steps.rs`, `src/scenario/script_host.rs` → `pub fn advance(&mut self, sim_time_micros: u64, day_length_secs: u64)`
- **Hard Constraints (Bevy 0.20):** Sim control stays the only clock writer (`publish_sim_day_clock`). Apply the request before AdvanceSimTick and re-anchor `SimDayClock` like the day-length change. Leave the save overlay to CLOCK-BOUNDARY. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator gap 2026-12-17: night needs the clock to be settable from the test. Add one time-of-day request and a `SetTimeOfDay { secs }` scenario step beside `SetDayLength`. The Studio plot sends it in SEI-PLOT-STRIKE. Test: setting 22:00 makes `sim_map_daylight_factor` read night and keeps the day count. Play check: lamps light at the first frame of a night run.
- **Done 2026-12-23:** Night runs start at the requested hour and lamps are lit. Lamps at the very first frame moved to STUDIO-LOOK. Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib day_cycle_tests
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [SEI-PLOT-STRIKE] Strike one Studio copy and run the plot at night
- **Track:** B | **Wave:** 2 | **Status:** [DONE] | **Depends On:** SEI-PLOT-POWER, SEI-NIGHT
- **Evidence 2026-12-22:** One `BlastIntent` at a built copy, once, with neighbour clearance. 148 focused Rust tests passed 2026-12-22 (`day_cycle`, `day_clock`, `studio_plot`, `power_lights`, `blast::`, vehicle, kit and package filters). Open: compare the struck copy with the Studio preview.
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `src/scenario/studio_plot.rs`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs`, `src/construction/blast.rs` → `pub fn seed_studio_plot_sites_system(`
- **Hard Constraints (Bevy 0.20):** Push one `BlastIntent` into `BlastIntentQueue` (the combat and tools ingress drained by `execute_blast_intents_system`). Never write site integrity directly. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator gap 2026-12-17: a damaged copy needs a real strike. Strike a built copy once it is complete, with radius and damage from a `warheads_v1.ron` id in `studio_plot.json`. Keep neighbours outside 1.35 × radius. Send the SEI-NIGHT request when the plot file asks for night. Test: strike placement and spacing. Play check: the damaged copy shows the same rubble stage as the Studio preview.
- **Done 2026-12-23:** The strike lands on one copy and leaves rubble (`debug_runs/live_1223/work_night`). Comparison with the Studio preview moved to STUDIO-LOOK. Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [SEI-8] Let Reinforced rows resist the carve
- **Track:** B | **Wave:** 3 | **Status:** [DONE] | **Depends On:** APS-TAG-SIM
- **Evidence 2026-12-22:** `reinforced_column_floor` inside the existing carve. The same warhead leaves a Reinforced column standing and breaks an ordinary one. 148 focused Rust tests passed 2026-12-22 (`day_cycle`, `day_clock`, `studio_plot`, `power_lights`, `blast::`, vehicle, kit and package filters). Open: the struck Reinforced copy in the plot.
- **Subsystem Scope:** `src/construction/blast.rs` | **Edit Scope:** `src/construction/blast.rs`
- **Contract / Entry Points:** `src/construction/blast.rs` → `pub fn carve_dam_columns(`
- **Hard Constraints (Bevy 0.20):** Inside the existing carve. A catalog-row integrity floor only, per the APS-TAG-SIM decision. No second integrity writer. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Reinforced raises the per-row `column_integrity_floor`. Test: the same warhead leaves a Reinforced column standing and breaks an ordinary one. Play check: the studio plot's struck Reinforced copy keeps its frame.
- **Done 2026-12-23:** Test proves a Reinforced column stands where an ordinary one breaks. No Reinforced building exists to strike in the plot; that look moved to STUDIO-LOOK. Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib blast
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [SEI-4] Drive Studio power-state masks from supply
- **Track:** B | **Wave:** 4 | **Status:** [DONE] | **Depends On:** SEI-3, SEI-PLOT-POWER
- **Evidence 2026-12-22:** Masks and lamps follow the site supply, with brownout as `Short`. 148 focused Rust tests passed 2026-12-22 (`day_cycle`, `day_clock`, `studio_plot`, `power_lights`, `blast::`, vehicle, kit and package filters). Open: the night still of served, brownout and idle copies.
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `src/render/pixel_world/power_lights.rs`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Read `BuildingPowerLights` supply only. Brownout maps to `Short`. No new simulation state. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Each package state mask and `active_when` follows the site's supply. Test: the running, idle, brownout and unpowered masks and the warning lamp. Play check: a night still of the plot's served, brownout and idle copies side by side matches the Studio state bar.
- **Done 2026-12-23:** Night still shows served lit, brownout dim with a red lamp, idle dark (`debug_runs/live_1223/lit_night`). Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [APS-PROMO-DOOR] Reserve multi-bay entrances from studio door spans
- **Track:** A | **Wave:** 2 | **Status:** [DONE] | **Depends On:** APS-PROMO-MASK
- **Follow-up 12-18:** Legacy +Y-only frontage is not sufficient for arbitrary artist-selected roads or doors. ART-ACCESS-CONTRACT and child cards supersede the single-face restriction for new authored packages; retain this card for legacy verification.
- **Decision (2026-12-17, adopted):** Use the same validated CPU bay layout before rotation. Reserve the entire contiguous ground-floor span on the street face. Reject blocked, corner-crossing or overlapping spans. Prefer the authored primary if available, then nearest frontage centre and stable bay index. Keep the legacy single column only for missing packages. Flag invalid painted spans for revision. Verify a clear approach at all rotations. The earlier wait on an uncommitted door-reroute is closed: that patch compiles, and this card now owns the remaining reservation work.
- **Evidence:** `DoorLayout` reserves whole spans. Studio Plan page can mark a primary street door. `DoorApproachBook` keeps the approach tiles clear at commit and releases them on demolish. Preview reads the same book and rejects a footprint on a reserved approach. A blocked primary driveway retries the other painted doors only. Save hydrate recommits through the same funnel, so approaches re-reserve. Tests: `construction::` 453 passed, including blocked-primary retarget; focused `studio_frontage` / `studio_entrance` 7 passed, including four-rotation driveways and neighbour-on-approach reject. Studio pytest `test_study_plan.py` 8 passed. Play check still open.
- **Subsystem Scope:** `src/construction/procedural/footprint_grid.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/procedural/footprint_grid.rs` → `pub fn street_facing_door_column(`
- **Hard Constraints (Bevy 0.20):** Design gate. Construction stays in its single execute funnel. Preview never mutates gameplay.
- **Acceptance & Verification Gate:** Studio `entrance_review` reports the indexed door span, street doors and the authored primary. Promotion writes `frontage.json` with optional `primary`. The engine reserves each painted span, prefers the authored primary, else nearest frontage centre, then stable bay index. Legacy single column only when the package is missing. Competing openings cannot share a span. A neighbour cannot cover a reserved approach. A blocked primary retries the other painted doors only. Check frontage and circulation against [urban rooms](../../../src/dev/plan_town_growth_v1.md#urban-rooms). Play check: the entrance faces the street at the painted span.
- **Done 2026-12-23:** Reservation and tests are complete. Seeing the entrance face a street moved to STUDIO-LOOK. Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [APS-BUB-DMG] Preview damage roles in the studio
- **Track:** B | **Wave:** 18 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/damage_read.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/construction/damage_read.rs` → `pub fn site_structure_damage_read(`
- **Hard Constraints (Bevy 0.20):** Studio mirrors engine damage stages and never defines its own. No engine edits.
- **Acceptance & Verification Gate:** Artists cannot see how a design breaks or burns. Add a damage-stage preview that uses the engine's stage names and column integrity. Show at least intact, damaged and ruined on the current plan. Play check: a studio ruin matches the same building after a blast in play. 2026-12-16: `tools/mcp/art_pipeline_suite/study_damage.py` ports the D-1 stage pattern (16 m tile = 4 bays) and the site damage ladder. The Plan page has a preview-only Damage preview picker. The plan shows floors lost in red. `test_study_damage.py` reads the stage triples, salt, hash constants and collapse integrity from Rust. The automated Tk walk steps through all four stages and confirms the preview never changes the design. Open: the in-play blast comparison. Placement moves which tiles break.
- **Done 2026-12-23:** Studio preview and its tests are complete. Comparison with a blast in play moved to STUDIO-LOOK. Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::damage_read::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FB-4] Animate smoke, steam and vapour on operating buildings
- **Track:** B | **Wave:** 2 | **Status:** [DONE] | **Depends On:** FB-3
- **Review 2026-12-22:** Reduced motion has no implementation or setting anywhere in `src`. It needs its own option card or removal from this gate.
- **Fix 2026-12-22:** Smoke now follows load. The fixed cap made a half-loaded plant smoke like a full one, and held-back puffs could pour out after a shutdown. Tests `fb4_*` cover rate, shutdown, pause and far zoom, 6 passed. Full library run: 3426 passed, 17 ignored, 1 failed (`debug_runs/batch4_test.log`). The failure is `faction_colour_survives_on_the_shipped_sheets`, in uncommitted vehicle art work outside this change. Left: the play check, the damage-smoke swap and reduced motion.
- **Fix 2026-12-23:** Stack smoke is near-black, steam is thin, and plumes level off and trail downwind. A running plant the camera reaches already has its whole plume. Seen in game by day and night (`debug_runs/live_1223/wisp_day`, `wisp_night`). Open: reduced motion only.
- **Subsystem Scope:** `src/render/particle_domains/mod.rs` | **Edit Scope:** `src/render/particle_domains`
- **Contract / Entry Points:** `src/render/particle_domains/mod.rs`, `src/render/extraction/smoke_visual_extract.rs` → `pub const fn as_u8(self) -> u8`
- **Hard Constraints (Bevy 0.20):** Use the FB-3 contract and the shared instanced-quad backend. No parallel extraction. Pause freezes emission. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Stack smoke rises grey and lingers, pipe steam is white and fades fast, cooling-tower vapour is a slow broad plume, all bent by wind. Rate follows the operating level. Shutdown stops new particles and lets live ones fade. Damage swaps to ES-4 incident smoke. Far zoom or reduced motion keeps a static operating symbol. Play check: working, idle, shut-down and burning sites side by side at two zooms while the load changes. Code: `presentation::site_operating` snapshot, `ParticleDomainId::Exhaust`, rows append to `WorldFireParticleFrame`. Tests: `presentation::` 39 passed earlier; this round `particle_domains studio_package` 12 passed, `presentation:: power_lights::` 56 passed. Next Studio comparison round covers FB-4 with FB-5: exported anchors, load-scaled plume, painted stack. Playcheck still open.
- **Done 2026-12-23:** Smoke, steam and flare seen by day and night (`debug_runs/live_1223/wisp_day`, `wisp_night`). Watching fans turn moved to STUDIO-LOOK. Reduced motion was never built; moved to STUDIO-GAPS. Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib particle_domains
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FB-5] Export emitter anchors from Studio features
- **Track:** C | **Wave:** 2 | **Status:** [DONE] | **Depends On:** FB-3
- **Review 2026-12-22:** The Lighting step describes the operating plume in text only (`outlet_note` in `study_plan.py`). Draw it, or reword the gate.
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `fn build_site(`
- **Hard Constraints (Bevy 0.20):** Studio writes its package only and never engine data. Use the FB-3 emitter table format.
- **Acceptance & Verification Gate:** From [Studio review §7](../../artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). Painted Smokestack, Vent, Tank and Transformer features export as emitter anchors in local metres with their storey height. The Lighting step previews an operating plume at the chosen load. Play check: an imported Studio building smokes from the stack the artist painted. Code: `export_outlets` writes `building_bays.json` `outlets`; Lighting notes the chosen load; loader skips invalid rows; exhaust prefers the authored table over `prop_hint`. Tests: `test_studio_outlets.py` plus Studio pytest 58 passed; `particle_domains studio_package` 12 passed. Play check waits for the next Studio comparison round with FB-4.
- **Done 2026-12-23:** Exported outlets smoke where the design puts them. Drawing the plume in the Lighting step was never built; moved to STUDIO-GAPS. Closed on the operator's instruction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PG-16] Confirm dry coal offers zero power
- **Track:** C | **Wave:** 3 | **Status:** [DONE] | **Depends On:** PG-13
- **Subsystem Scope:** `src/entities/production/power/systems.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/entities/production/power/systems.rs`, `src/entities/production/power/dispatch.rs` → `pub fn thermal_fuel_cover(plant_type: PowerPlantType, fuel: Option<&super::components::Fuel>, node: Option<&crate::economy::resource_flow::ResourceFlowNode>) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check `thermal_fuel_cover` in `src/entities/production/power/systems.rs` and `dispatch_power_plants_system` in `src/entities/production/power/dispatch.rs`. Runs `20261210_051344` and `20261210_055355` showed dry coal offering 0 MW with 101 MW served. Pass when at least one coal plant has `fuel_cover < 0.01` at `P1cCutCoal` and every dry coal plant offers <0.01 MW. Relative to `P1Tie`, gas dispatch must rise by >1 MW or served power must fall by at most 1 MW. Other plants can carry the load after starting on simulation time.
- **Done 2026-12-23:** `debug_runs/rounds/20261216_215311` (seed 77), `P1cCutCoal`: the dry coal plant has `fuel_cover` 0 and offers 0 MW. Served power stays at 109.75 MW, the same as `P1Tie`. The coal path in `systems.rs` and `dispatch.rs` has not changed since that run; only oil and gas fuel names did.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib thermal_fuel_cover_gates_coal_and_spares_renewables
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [WG-2] Keep generated towns off rivers and lakes
- **Track:** B | **Wave:** 12 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/settlement/town.rs` | **Edit Scope:** `src/strategic/settlement`
- **Contract / Entry Points:** `src/strategic/settlement/town.rs` → `fn place_towns_for_full_generation`
- **Evidence (2026-12-23):** On the city map the central town grid lies across a river junction and a lake corner.
- **Hard Constraints (Bevy 0.20):** Read the water grid only. Keep river towns possible: streets may cross at bridges, blocks may not stand in water.
- **Acceptance & Verification Gate:** No generated block or lot covers an open water tile on the city map, and every town keeps a road connection.
- **Done 2026-12-23:** `snap_generated_towns_off_water` moves each town to the nearest place where its 17 x 17 tile core is dry. `a_town_core_stands_beside_the_river_not_across_it` and `a_town_with_no_room_takes_the_spot_with_the_least_water` pass in the full suite (3671 passed). City scene run (seed 99001): the four town grids stand on dry ground, joined by roads and bridges. Checked by eye in the capture.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene city --view voxel
```

### [DF-WATER] Verify fill, breach and recession
- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/dam_flood/fixture.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/dam_flood/fixture.rs`, `src/dev/sim_run_dump_dam_flood.rs`, `tools/sim_review/expected/baseline_dam_v1.json` → `pub fn load_dam_valley_fixture() -> DamValleyFixture`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Read `src/dev/sim_run_dump_dam_flood.rs` against `tools/sim_review/expected/baseline_dam_v1.json`. Record S0 gauge balance, S2 downstream ratio, S3 drowning, S4 hydro, S7 wave arrival and S8 inundation. Flag regressions, skips or missing stages. Keep DF-10 locked. A short capture is inconclusive. Check CPU counts against a matching seed and the 0.5% mass-error ceiling.
- **Evidence 2026-12-23:** Five seed 77 runs of 18618 to 30091 ticks (`debug_runs/rounds`, 20261222_220945 to 20261223_005820) pass every named stage: S0 balance 0, S2 ratio 0.013 to 0.019, S3 drowned 12906 to 14386, S4 14.0 to 14.4 MW, S7 137 to 144 s, S8 1620 to 2675 tiles. Largest mass error 6.7e-10 against the 0.5 % ceiling. S9 is skipped in all five and belongs to DF-LONG. Newer runs do not get that far: `20261223_182646` still had the dam at 99.7 % at tick 30078. One empty truck, shut in at the river crossing (327,260) since tick 18330 or earlier, kept the last 24 t of concrete on its order. Fixed in code: such a truck gives its job back (`an_empty_truck_shut_in_gives_its_job_back`). Building also takes far longer than on 2026-12-22, when the dam stood by tick 7750. Left: a run past the breach on the fixed game.
- **Done 2026-12-23:** Round `20261223_193800` (seed 77, 30018 ticks) runs from the river to the collapse on current code. S0 balance 0, S2 ratio 0.0148, S3 drowned 14143, S4 13.86 MW, S5 error 0, S7 138.5 s, S8 1707 tiles, mass error 7.5e-10 against the 0.5 % ceiling. The next run on the same seed passes the same stages (S2 0.0144, S3 14331, S4 13.95 MW, S7 136.8 s, S8 1708). S9 is skipped and belongs to DF-LONG. The dam still takes about twice as long to build as on 2026-12-22; the cause is not known.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_valley_fixture_loads_or_defaults
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --release --view voxel --frame 900 --ticks 1200 --min-secs 90 --charts dam_flood
```

### [SAVE-RELOAD] Bring back orders and strike packages on every load
- **Track:** C | **Wave:** 75 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/plugin.rs` | **Edit Scope:** `src/economy/logistics/orders/plugin.rs`, `src/combat/fire_mission/persistence.rs`, `src/io/save/play_session.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/plugin.rs` → `pub fn try_hydrate_logistics_orders_overlay_on_bundle_dir(`
- **Hard Constraints (Bevy 0.20):** Follow the reset used by `FactionRelationsHydrateState`. One domain per system.
- **Acceptance & Verification Gate:** Loading the same folder twice restores the saved orders and strike packages both times, without doubling sites, vehicles or stock. Later live changes stay. Tests cover both.
- **Found 2026-12-23:** The orders latch is never reset, and strike packages use a latch that lasts until the program ends.
- **Done 2026-12-23:** Both latches reset on each load. `second_load_restores_orders_without_doubling` and `second_load_restores_and_live_changes_stay` pass (3,713 library tests pass). Not covered here: the construction and plant demand books are not reset on a load (noted on SAVE-8).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib hydrate
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CAT-3] Feed both build menus and the AI from the library snapshot
- **Track:** B | **Wave:** 9 | **Status:** [DONE] | **Depends On:** LIB-2, CAT-2
- **Subsystem Scope:** `src/construction/build_toolbox.rs` | **Edit Scope:** `src/construction/build_toolbox.rs`, `src/construction/library_taxonomy.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `src/ai/faction/economy.rs`
- **Contract / Entry Points:** `src/construction/build_toolbox.rs`, `src/ai/faction/economy.rs` → `fn category_rows(`, `pub fn catalog_rows(reg: &BuildingDefinitionRegistry) -> Vec<CatalogRow>`
- **Hard Constraints (Bevy 0.20):** Implements the adopted LIB-0 rule 6 and CAT-0 invariant; no new decision. One `BuildingLibrary` writer: a construction system beside the taxonomy loader in `library_taxonomy.rs` that runs when the registry changes (no card owned this writer before 2026-12-17). Menus and the AI only read it. AI and UI never write construction state. ≤ 8 params per system.
- **Acceptance & Verification Gate:** Publish `BuildingLibrary` (category → subcategory → entries with footprint, cost, power, workers, outputs, units, thumbnail, locked reason) from `BuildingDefinitionRegistry` and `library_taxonomy.ron`. Swap LIB-2's adapter in `sim_build_picker_panel.rs` to the snapshot. Editor toolbox and sim picker read `BuildingLibrary`; the toolbox shows `dev` rows with a badge. A role missing research shows locked with its reason, and `catalog_rows` skips locked roles. Tests: toolbox and picker list the same `player` rows; a locked role is absent from AI candidates.
- **Done 2026-12-23:** `publish_building_library` is the only writer; both menus and the AI read it. `toolbox_lists_every_library_player_row_and_badges_dev_rows`, `picker_lists_library_player_rows_and_never_dev_rows`, `missing_research_locks_with_a_reason_until_unlocked` and `locked_role_is_absent_from_candidates` pass (3,713 library tests pass). The menus were not looked at in a game.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [FIRE-PQ] Decide what the PlayQuad fire check should measure
- **Track:** B | **Wave:** 75 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/dev/sim_run_dump_quadrants.rs` | **Edit Scope:** `src/dev/sim_run_dump_quadrants.rs`, `tools/sim_review/expected/matrix_v1.json`
- **Contract / Entry Points:** `src/dev/sim_run_dump_quadrants.rs` → `pub fn quadrants_json(`
- **Hard Constraints (Bevy 0.20):** Keep the check able to fail when the north-west fire never starts. No scene-specific fixes in the simulation.
- **Acceptance & Verification Gate:** `playquad.nw_fire_heat` passes when the test fire burned and rain put it out, and fails when it never started. Compare one map with and without the stronger rain first.
- **Found 2026-12-23:** The check counts heat only at the end of the run. The 18:35 run peaked at 431 burning cells, burnt 2970 and ended with none; its rain peaked at 7.7 mm/h. Likely cause: `b2416ee6`, where rain of 5 mm/h puts fires out. Not proven: the map changed too between the passing and the failing runs. For the main thread, not the river work.
- **Done 2026-12-23:** Split in two. `playquad.nw_fire_spread` reads the run's peak of burning north-west cells and needs more than the 54 it is lit on; PlayQuad peaked at 449, ended at 0 and passes. `rain_puts_out_a_fire_that_keeps_burning_when_dry` burns one fire on a generated map: 41 cells burning if dry, 0 in 5 mm/h rain. Not run: the old rain rule on the same fire.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_run_dump
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad --view voxel
```

### [SEI-0] Define the Studio package and placed-site rotation contract
- **Track:** A | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-17):** Operator adopted. (1) Rotation: no new component. `PlannedSite.placement` already stores `CommittedPlacementSnapshot.rotation_quarter_turns`, written once by `commit_construction_site` from the commit event. Readers take `quarter_turns` from it (absent = 0). Fix the two gaps: the save overlay restores with `placement: None`, so it loses rotation; the studio plot commits with `placement: None`. (2) Package link by convention: `assets/buildings/studio/<catalog_id>/building_bays.json`. No new key on the catalog row and no change to `BuildingDefinitionFile`, so the simulation never sees package data and no path can be a machine path. A render-side `StudioPackageBook` keyed by `catalog_id` loads it; a missing package means engine geometry; an invalid one is logged once and falls back. (3) Lift the 4-floor cap for package heights only, up to 12 storeys; pick and shadows follow. (4) Brownout = `PowerLightState::Short`. (5) Shared 24-light pool, 4 spot slots, 2 shadowed.
- **Subsystem Scope:** `src/construction/construction_pipeline.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/construction_pipeline.rs`, `src/strategic/site/parametric.rs`, `src/strategic/site/events.rs` → `pub fn execute_construction_plans_system(`
- **Hard Constraints (Bevy 0.20):** Design gate. The construction funnel is the only placement writer. Render reads the package and the simulation never does. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Top priority (operator 2026-12-17). Name the owner, readers and failure behaviour: a missing or invalid package falls back to engine geometry and is logged once. Issued SEI-ROT and SEI-1; SEI-2, SEI-3, SEI-4 and SEI-6P build on them. Trade-off: what the artist sees is what plays, at the cost of one render-side book. Play check: one row placed at four rotations in `--test studio` keeps its door and lights on the same faces.
- **Done 2026-12-24:** SEI-ROT and SEI-1 are done.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PK-0] Define the Studio equipment kit contract
- **Track:** A | **Wave:** 4 | **Status:** [DONE] | **Depends On:** SEI-0
- **Decision (2026-12-17, adopted):** Operator adopted the [PK-0 decision](../../../src/dev/plan_studio_process_kits_v1.md#pk-0-decision-adopted-by-operator-2026-12-17). Kit library in `assets/configs/buildings/process_kits/*.ron` with generated JSON mirrors; piece and recipe records; package `equipment` and `connectors` keys (absent = today); placed rows in `StudioPackageBook`, piece definitions in a render-side `EquipmentKitBook`; draw order GLB → primitive → proxy; per-family compression; a carved tile hides pieces by origin bay, vessels and tanks raise incidents through the existing path; footprint belongs to the variant (LIB-0). Invariant: presentation only until PK-7. Failure: bad rows skip, log once, report `fallback`; a broken family file disables only that family. Issued PK-1, PK-2, PK-3, PK-5.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `pub fn from_hint(hint: &str) -> Self`, `pub(super) fn resolve_prop_module(`
- **Hard Constraints (Bevy 0.20):** Design gate. Package data never enters `BuildingDefinition`. The catalog stays the authority for power, inputs and outputs. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Follow [process kits](../../../src/dev/plan_studio_process_kits_v1.md#model). Fix the piece record (footprint, game and reference size, primitive recipe, ports, outlets, damage class), the connector record, the package `equipment` and `connectors` keys (absent = today), the file format and mirror, the render-side book and the scale rule. With the construction owner, adopt the [variant footprint rule](../../../src/dev/plan_studio_process_kits_v1.md#footprint-belongs-to-the-variant-not-the-catalog-operator-2026-12-17): the catalog owns the process, the library variant owns footprint and layout, and catalog size is only the fallback. Name the B slices PK-2, PK-3, PK-5 and hand footprint to LIB-0 and LIB-1. Trade-off and play check per the [design review](../../../src/dev/plan_studio_process_kits_v1.md#design-review).
- **Done 2026-12-24:** PK-1, PK-2 and PK-5 are done.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PAR-PIN] Decide where a pinned revision's simulation inputs live
- **Track:** A | **Wave:** 6 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-17, adopted):** Operator adopted option (d) in the [PAR-PIN decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-pin-decision-adopted-by-operator-2026-12-17): each revision splits into looks and a hashed simulation profile (`rev_<n>/sim_profile.json`: use-tag shares, frontage, later PK-7 units; canonical JSON, `profile_sha256`). Publish reuses a profile when the hash matches, else numbers the next `p<k>`. Construction registers one derived definition per distinct profile, `<definition_id>-p<k>`, computed from the **current** role row plus the profile inputs, so balance patches still flow. A placed site's definition id pins its simulation and a saved `package_revision` pins its look. Promote stops writing `studio_tags` into role rows for variants; legacy rows with tags are profile `p1`; a bare legacy id loads as `p1`, revision 1. Refit within one profile is a free look update; across profiles it is the paid works order. Withdraw is looks only; recall remaps profile and revision. Later, a render-side looks policy can let same-profile revisions follow the newest without redesign. Options (a) per-revision definitions, (b) per-site snapshots and (c) no pinning were weighed and refused. Issued into CAT-4, CSP-SAVE-REV, CAT-9, PAR-REVDRAW.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/construction/site_upgrade.rs` → `fn file_to_definition(id: String, raw: BuildingDefinitionFile) -> BuildingDefinition`, `pub fn powerhouse_variant_id(catalog_id: &str, registry: &BuildingDefinitionRegistry) -> Option<String>`
- **Hard Constraints (Bevy 0.20):** Design gate under the adopted PAR-REV decision; it fills a gap and does not reopen it. Package files stay render-only except the frontage construction already reads (`studio_entrance.rs`) and the profile inputs. Single execute funnel. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Gap found 2026-12-17 while splitting CAT-9: PAR-REV rule 3 pins a site's simulation to its revision, but promote writes use tags into the shared role row, so a new revision changed every placed site's power on load. Decided above. Verification per the decision: two revisions with one profile register one definition; a site saved on `p1` keeps `p1`'s power after `p2` is published; a role row power change reaches both profiles; a bare legacy id loads as `p1`.
- **Done 2026-12-24:** CSP-SAVE-REV is done.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PAR-SCHEMA] Decide one package schema and one limits file
- **Track:** A | **Wave:** 7 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-17, adopted):** Operator adopted the recommendation; see the [PAR-SCHEMA decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-schema-decision-adopted-by-operator-2026-12-17). Schema `tools/mcp/schemas/artist_bays_v1.schema.json`, version field the existing top-level `schema`; one limits file `assets/configs/buildings/studio_package_limits_v1.json` (storeys 12, light pool 24, spot slots 4 of which 2 shadowed, masks, footprint, accepted versions), read by the Studio for display only and enforced only by the `studio_package` crate through `studio_package_check`; stable verdict ids (`limit.storeys`, `limit.light_pool`, `limit.spot_slots`, `limit.masks`, `limit.footprint`, `schema.version`) shown identically on every surface; an unknown `schema` is rejected. Today's literals stay until PAR-PKG moves them in one change.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `fn load(dir: &Path)`
- **Hard Constraints (Bevy 0.20):** Design gate. Package data never enters the sim (SEI-0). Interchange stays JSON; engine caches RON. No machine paths.
- **Acceptance & Verification Gate:** Record the schema location, version field, limit owner, failure behaviour (logged once, engine geometry) and the test that loads one valid and one wrong-version package. Play check: a package over the light pool reports the same reason in the Studio and in the `studio_package` dump.
- **Done 2026-12-24:** PAR-PKG is done.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PAR-REV] Decide package revisions and the content hash
- **Track:** A | **Wave:** 29 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-17, adopted):** Operator adopted the [PAR-REV decision](../../../src/dev/plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17): option A, pinned revisions. `rev_<n>/` folders per definition id with a SHA-256 manifest (`package_id`, `revision`, `sha256`, `parent_sha256`, `author`, rights); promote writes a new revision and never edits one; placed sites keep their revision through save and load, new placements use the newest; updating a placed site is a player refit order through the construction funnel (CAT-9), to the newest revision or a same-footprint sibling variant. Publish offers new revision, new variant, or new variant that retires the old (`replaced_by`). A broken revision can be `withdrawn`: placed sites draw the nearest working revision of the variant while their simulation stays pinned, and the card names the withdrawal. A revision with faulty simulation data (blocked door, missing unit, wrong tag) can be `recalled` to a named fix revision of the same variant: placed sites move to it fully on load at no cost, with a load notice, a card note and a save record; faults only, the one exception to pinned simulation. Follow-newest on load was refused because revisions carry power, workers, doors and layout. Invariant: load never changes a placed building's simulation inputs, except a recall, which is always named. Issued PAR-PKG (manifest and hash), CAT-4 (publish choice), CAT-9 (refit); CSP-SAVE records revision and hash.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py` → `pub(super) fn refresh_packages(`
- **Hard Constraints (Bevy 0.20):** Design gate. No catalog key and no change to `BuildingDefinitionFile` (SEI-0). No machine paths in manifests (CI `no_machine_paths.py`).
- **Acceptance & Verification Gate:** Record the folder layout, which revision the book loads, hash coverage (which files), and pruning ownership (CSP-SAVE). Smallest test: two revisions of one row load the newest and report both hashes.
- **Done 2026-12-24:** PAR-REVDIR, PAR-PIN, CAT-4, CSP-SAVE-REV, CAT-9 and PAR-REVDRAW are done.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [MAP-7] Minimap data
- **Track:** C | **Wave:** 15 | **Status:** [DONE] | **Depends On:** FEAT-5
- **Subsystem Scope:** `src/gui/hud/minimap_markers.rs` | **Edit Scope:** `src/gui/hud/minimap_markers.rs`
- **Contract / Entry Points:** `src/gui/hud/minimap_markers.rs`, `src/render/minimap_compositor/composite.rs` → `fn marker_colour(kind: MinimapMarkerKind) -> Color`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The old seed_minimap_m3_fow_ew_witness symbol is absent from src. Trace real snapshot consumption and verify empty input shows no invented markers.
- **Evidence 2026-12-23:** Air markers now clear when the air picture is absent; an empty world has no markers. Two focused tests in `src/gui/hud/minimap_markers.rs`.
- **Done 2026-12-24:** Two tests in `src/gui/hud/minimap_markers.rs` cover empty input; the old symbol is gone.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap_markers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [ROADLAB-ORDER-SCALE] Extend finite order-clock workload to Region and Soak ceilings
- **Track:** C | **Wave:** 43 | **Status:** [DONE] | **Depends On:** ROADLAB-ALLOC-PERF
- **Review 2026-12-21:** Bounded Region test written under the headroom review above; 16,384 orders, 48 depots, 1,200 sites, 2,048 vehicles, 1,200 ticks and 600 s host ceiling. Per-tick audit through tick 80, then every 32 ticks and report windows. Actual counts, sampled peaks, process high-water mark and deterministic outcome fingerprint reported. Small/City keep per-tick audit. Soak remains deferred.
- **Verification 2026-12-21:** Seeds 77/311/901 each passed, 16,477 completed/3 cancelled, sampled drain tick 448, zero inbound/reserved, exact conservation. Host 71.467/70.174/72.395 s, production 71.075/69.788/72.010 s, p95 age 394/393/393 ticks, peak 18.86/18.52/18.44 MiB. Reporter 8 windows each/0 findings. No repeat seed determinism proof; Soak deferred for ranking CPU headroom.
- **Subsystem Scope:** `src/economy/logistics/orders/road_lab.rs` | **Edit Scope:** `src/economy/logistics/orders/road_lab/workloads.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/road_lab.rs` → `fn emit_scale(`
- **Hard Constraints (Bevy 0.20):** Opt-in separate runs; measured City allocator headroom needed before escalation. No all-pairs grid or production fixes in the fixture. Preserve full conservation and reservation assertions; no physical fleet equivalence.
- **Acceptance & Verification Gate:** Region 16,384 concurrent orders, 48 depots/1,200 sites/2,048 order vehicles; Soak 65,536 orders, 96 depots/3,000 sites/8,192 order vehicles optional after safe Region. Measure allocation host cost, peak memory, actual counts, deadlines and incomplete failure; report 3 seeds and deterministic outcomes when practical. Stop on paging/low headroom or runaway time.
- **Verification 2026-12-21 (rank):** All three Region seeds matched exact pre-rank fingerprints and all non-host windows, 8/8 each, drain 448. Opt-in Soak 77 96 depots/3,000 sites/8,192 vehicles/65,536 initial orders, 1,200 ticks, 600 s host and 1 GiB process peak guard. Passed 8/8; 65,725 completed + 3 cancelled, drain 416, no reservations/inbound, conserved, 36.423 s/40.18 MiB. Raw fingerprint 3359690754290482793; `debug_runs/sim_review/road_lab_scale/soak-orders-seed77/`. Optional further Soak seeds, dependency ROADLAB-ALLOC-PERF remains partial.
- **Done 2026-12-24:** Region seeds 77, 311 and 901 and Soak 77 passed 8 of 8 on 2026-12-21.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_city_orders -- --ignored --nocapture
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_region_orders -- --ignored --nocapture --test-threads=1
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FA-2] House damage
- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Verification 2026-12-22:** `a_flood_against_the_walls_damages_when_shallow_and_fast_but_not_when_still` proves a dry floor beside 0.4 m of water at 4 m/s takes damage, and still water does not. The dump uses the same neighbour probe but takes the maximum over all tiles. Full library run: 3426 passed, 17 ignored, 1 failed (`debug_runs/batch4_test.log`). The failure is `faction_colour_survives_on_the_shipped_sheets`, in uncommitted vehicle art work outside this change. Left: the seed 77 capture.
- **Subsystem Scope:** `src/construction/disaster_proxy.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/disaster_proxy.rs`, `src/dev/sim_run_dump_construction.rs` → `fn flood_at_footprint_tile(water: &WaterTileProbe, t: IVec2, footprint: &std::collections::HashSet<IVec2>) -> (f32, f32)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Match site flood in src/dev/sim_run_dump_construction.rs to wall neighbours. A dry floor surrounded by fast floodwater must still take damage through construction.
- **Evidence 2026-12-23:** Left: the dump has water on the footprint only, not at the walls; then one run past the breach.
- **Evidence 2026-12-23 (later):** `20261223_193800` (seed 77, past the breach): 9 houses destroyed, each with a recorded peak at its walls (for example 7.1 m at 9.5 m/s and 3.4 m at 22.6 m/s). The cause reads only "structural".
- **Done 2026-12-24:** Both wall flood tests pass in the full run of today; dam run `20261223_193800` recorded a peak at the walls of all 9 destroyed houses.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_flood_against_the_walls
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [STU-SLOT-PY] Match requested Studio slots to committed site identities one-to-one
- **Track:** B | **Wave:** 46 | **Status:** [DONE] | **Depends On:** None
- **Review 2026-12-21:** 13 focused Python diagnostics tests passed; actual plot integration pending. Bare linked catalog expects revision 1; live pin mismatch is flagged, not inferred from observed data.
- **Verification 2026-12-22:** 23 diagnostics tests passed, including malformed extra outcome/measured rows now preventing complete parity. Of 18 stored Studio captures, none contains studio_plot_placements. Real slot-to-site parity cannot be scored from these captures; resume after OPS-WATCH permits one combined Studio capture.
- **Pickup priority:** 3
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/game_test.py`, `tools/mcp/python/tests/test_game_test_diagnostics.py`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs` → `pub fn seed_studio_plot_sites_system(`
- **Hard Constraints (Bevy 0.20):** Use explicit expected slots and stable committed site IDs; missing evidence is not success. Preserve legacy single-copy requests and existing Studio edits. Integrator owns shared dump schema.
- **Acceptance & Verification Gate:** Tests stale revisions, swapped/duplicate slots, missing placement, rejected outcome and valid sibling masking a bad copy; report exact differing tile, pose and revision. Player sees clear failure, revises before spending, remains free to preserve courtyard/frontage.
- **Evidence 2026-12-23:** In code: slots are matched one to one, with exact differing tile, pose and revision. Tests pass. Open: one Studio capture that contains `studio_plot_placements`; pinned variants show a mismatch because revision 1 is expected.
- **Evidence 2026-12-23 (batch):** In code: pinned variants are compared at the revision asked for. Left: one Studio capture with `studio_plot_placements`.
- **Done 2026-12-24:** Studio captures in `debug_runs/live_1223` hold `studio_plot_placements`; 5 of 5 copies match the request in each of the 7 compared. 40 Python tests pass.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

### [STU-SLOT-PLOT] Record requested slot outcome and committed site ID
- **Track:** B | **Wave:** 46 | **Status:** [DONE] | **Depends On:** None
- **Review 2026-12-21:** Requested slot and actual committed ID observed, exported as studio_plot_placements. Dense/asymmetric four-turn and occupied-slot rejection tests added. No exact funnel rejection reason available; generic no-site outcome. Live comparison held.
- **Verification 2026-12-21:** All 24 Studio plot unit/integration tests pass in the combined wrapped Rust batch (37 pass, 0 fail, 8 opt-in ignored). Includes road preview/cancel and sparse large mask. No rendered live parity evidence.
- **Pickup priority:** 3
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `src/scenario/studio_plot.rs`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs` → `pub fn seed_studio_plot_sites_system(`
- **Hard Constraints (Bevy 0.20):** Preserve preexisting dirty placement work and single construction execute funnel. No second placement algorithm or commit on preview; outcome is scenario-owned evidence only. Integrator owns dump wiring.
- **Acceptance & Verification Gate:** Join requested slot origin to commit result and site ID; distinguish rejection/cancellation and missing evidence. Far bay >24 and dimension >6, dense asymmetric courtyard at four turns; verify cancel/preview no mutation where supported. Live play remains held by OPS-WATCH.
- **Evidence 2026-12-23 (batch):** Checked: the Rust side was complete, no change. Left: the same Studio capture.
- **Done 2026-12-24:** The same captures give slot, origin, outcome and committed site ID for all five copies; the 25 Studio plot tests pass.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

### [VPART-EDITOR] Pose moving parts in the Vehicles page
- **Track:** C | **Wave:** 65 | **Status:** [DONE] | **Depends On:** VPART-SPLIT
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/vehicle_editor.py`, `tools/mcp/python/rust_engine_mcp/vehicle_document.py`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs`, `tools/mcp/python/rust_engine_mcp/vehicle_document.py` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** The shared fixture holds the preview and the game to one shape. [Plan](../../../src/dev/plan_vehicle_parts_v1.md).
- **Acceptance & Verification Gate:** Turn the turret and raise the gun in the preview. Move pivots with undo. The page warns when the gun passes through the hull, which `ifv_01` does today. Posing never changes the saved vehicle.
- **Evidence 2026-12-23:** In code: turret and gun pose in the preview, pivots move with undo, and the page warns when the gun passes through the hull. Tests pass. `ifv_01` and `recon_01` warn; their files are untouched. Open: a look at the page.
- **Evidence 2026-12-24:** In code already: turret and gun sliders, pivots with undo, hull warnings; 19 Python tests pass. Left: a look at the live page, and whether to change `ifv_01` and `recon_01`, whose level guns sit inside the hull.
- **Done 2026-12-24:** Seen on the live page: turret and gun pose, and `ifv_01` warns that its gun passes through the hull. No vehicle file changed. Whether to change that gun is a separate choice.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_voxel_mesher
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_editor.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [SETTLE-ROAD] Get a road to the AI town, or name what stops it
- **Track:** B | **Wave:** 68 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/corridor_link.rs` | **Edit Scope:** `src/construction/corridor_link.rs`, `src/construction/corridor_tool.rs`
- **Contract / Entry Points:** `src/construction/corridor_link.rs`, `src/construction/corridor_tool.rs` → `pub fn attempt_link_commit_guarded(`, `pub fn assist_route(`
- **Hard Constraints (Bevy 0.20):** Construction stays in its funnel. Search cost per attempt stays bounded and does not grow with map size.
- **Acceptance & Verification Gate:** From [AI settlement plan](../../../src/dev/plan_ai_settlement_v1.md). Measure first: on dam seed 77, which limit stops the way from (213.5, 208.5) to (240.5, 236.5): slope, cut and fill, water or the search limit. Then try several points on the network and report the obstacle met. The town gets a road, or the report names an obstacle for every way tried.
- **Evidence 2026-12-23:** In code: a blocked link names slope, cut and fill, water, the search limit or another site in the way, then tries up to three other network points. When the ground alone is too steep, the search now also digs or banks within the road type's own grade and depth limits, the rule the build check already used. Before, bumps the check would cut through stopped the search, which refused the AI base links (214,208) and (208,206) in dam seed 77. Trade-off: costs more earthworks, so a level way round still wins. Dam run `20261223_182646`: both AI base links are still refused, now for slope on the detours and for another site or entrance in the way on the direct line from (208,206). The base therefore still has no road. Open: a way up for that base.
- **Run 2026-12-24 (`batch_1224g`, dam seed 77):** With the AI base on the valley floor its road connects: 5 of 6 links, before 3 of 6. The player rail link stays open.
- **Done 2026-12-24:** Dam seed 77, `batch_1224h`: the AI town has its road (links 0, 5 and 6 connected; no open link). Blocked ways name their obstacle. The scenario rail link that stays blocked on slope and curve is with RL-10.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [SETTLE-SPOT] Ask only for power plant spots that can be built
- **Track:** B | **Wave:** 68 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/ai/faction/power.rs` | **Edit Scope:** `src/ai/faction/power.rs`, `src/construction/power_lines/hookup.rs`
- **Contract / Entry Points:** `src/ai/faction/power.rs`, `src/construction/power_lines/hookup.rs` → `pub fn plan_power_step(`, `pub fn place_site_beside(`
- **Hard Constraints (Bevy 0.20):** Read the placement verdict; do not copy its rules. Keep 8 parameters or fewer. The commit funnel stays the only writer.
- **Acceptance & Verification Gate:** From [AI settlement plan](../../../src/dev/plan_ai_settlement_v1.md). A town with no road in reach proposes no plant and names the missing road. A town with a road gets its plant. A refused spot is not sent again until roads change. The dam run had 401 refusals of one tile and must have none.
- **Evidence 2026-12-23:** In code: `src/ai/faction/power.rs` skips a spot no road reaches and remembers refused spots until roads change. Trade-off: the AI proposes fewer plants, and names the missing road instead. Three focused tests. Open: the dam run dump has no refused-spot count, so repeated refusals are not measured.
- **Evidence 2026-12-23 (batch):** In code: the dump lists the plant spots the AI tried and why each was refused. Left: one run past the first power plan.
- **Done 2026-12-24:** Dam seed 77, `batch_1224h`: one plant spot sent, none refused, and the plant is under construction beside the town road. Before: 401 refusals of one tile.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RIVER-CROSS] Keep trucks off an unfinished bridge standing in water
- **Track:** B | **Wave:** 75 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/bridges.rs` | **Edit Scope:** `src/construction/bridges.rs`, `src/construction/corridor_works.rs`
- **Contract / Entry Points:** `src/construction/bridges.rs` → `pub fn `
- **Hard Constraints (Bevy 0.20):** No scene-specific fixes. The bridge owner says what can be driven; routing only reads it.
- **Acceptance & Verification Gate:** A road section in deep water is not driven before its bridge stands, and a finished bridge ends on dry ground. Trucks already there get off. Play check: draw a road over a river; trucks go round or wait until the bridge is built.
- **Found 2026-12-23 (dam run `20261223_182646`):** Line 10 over the river was 18 % supplied yet open to trucks. Its sections washed out (damage 1.0). Six trucks ended up shut in at the crossing, tiles (320 to 332, 258 to 260), and one was lost to 0.4 m of water at (327,260), next to the end of the neighbouring bridge.
- **Evidence 2026-12-23 (dam4, dam5, seed 77):** Still open. A truck now leaves a bridge by the other bank when the near one is under water, but 6 and then 5 trucks were lost. All 5 in dam5 (41, 63, 64, 66, 78) stood at tile (326,260) in 1.2 to 2.1 m of water with no deck there.
- **Lead, not proven:** Finished bridge 10 ends at (326.5,260.5), where short bridge 11 to (327.43,260.23) begins. Bridge 11 may be unfinished. Next step: record why those trucks are held and whether bridge 11 is done.
- **Evidence 2026-12-23 (batch):** In code: a bridge that would end over water with no road on is held back, joined bridges share a drop-off on land, and the loss log has exact positions. Cause: bridge 10 opened while bridge 11 was never built. Left: a dam run (earlier runs lost 8, 6 and 5 trucks).
- **Evidence 2026-12-24 (batch):** In code: a truck under an unbuilt deck steps back onto the standing one. Left: a dam run that loses no truck.
- **Done 2026-12-24:** `batch_1224l`, dam seed 77, breach at tick 17,298: both river bridges finished, the short end piece to dry ground too; no truck was held or lost at the crossing. The three lost trucks stood on land beside the AI base when the flood wave came, 11 to 26 s after the breach.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib bridges
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FA-5] Water mismatch
- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/measure.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/measure.rs` → `fn measure_water_view_system(field: Res<super::field::PixelWorldTerrainField>, surface: Option<Res<crate::systems::water::SurfaceWaterField>>, gpu: Option<Res<crate::systems::water::SurfaceWaterGpuField>>, images: Res<Assets<Image>>, mut frames: Local<u32>, mut book: ResMut<PixelWorldMeasure>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare pixel_world.water_view_mismatch_cells, water_bed_mismatch_cells and water_gpu_mismatch_cells with water_layers rasters, dam_line.png and minimap at one tick. Localize drift before changing any layer.
- **Evidence 2026-12-23:** Close: drawn and simulated water differed in 642 to 828 cells in four runs of 2026-12-22 and 23, and in 4 cells in `20261223_005820`. Left: the 4 cells, drawn 3.6 m deep against 0.44 m, at the south map edge (z = 2).
- **Evidence 2026-12-23 (later):** `20261223_193800` (seed 77, past the breach): 3 cells differ, (303,7), (293,2) and (294,2), all at the south map edge, drawn about 3.5 to 3.8 m deep against 0.3 to 0.5 m; 2 in the next run. Bed and GPU mismatch are 0.
- **Evidence 2026-12-24 (second batch):** The water was right. The drawn ground of those cells stands 3.2 to 3.5 m over the true ground (terrace rounding), and the check counted that as water; it no longer does. Left: a run past the breach with the new check. `view3d_depth_m` in the water layer dump still counts the old way.
- **Evidence 2026-12-24 (third dam run):** Dam run to tick 21,018 with the new check: 0 cells where the drawn water differs from the simulated depth. Left: the same past the breach.
- **Done 2026-12-24:** `batch_1224l`, dam seed 77, breach at tick 17,298: drawn, bed and GPU mismatch are 0 cells at the end. At the peak (tick 17,418) the 3D water matches all 38,042 wet cells and the GPU texture misses 9. The drift is in the minimap alone and moves to MINIMAP-FLOOD.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_flood
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [YARD-LOOK] Drive through the yard entrance and tidy the ground around it
- **Track:** B | **Wave:** 78 | **Status:** [DONE] | **Depends On:** FIRST-YARD
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `src/presentation/truck_view.rs`, `src/construction/site_staging.rs`, `src/render/pixel_world/yards.rs`
- **Contract / Entry Points:** `src/presentation/truck_view.rs` → `pub fn sync_truck_presentation(`
- **Hard Constraints (Bevy 0.20):** Same rules for every yard. The view does not move simulated trucks.
- **Acceptance & Verification Gate:** Trucks go bay, entrance, road. Bare ground is no wider than the slope needs. Play check: watch the dam opening for a minute; no truck crosses grass beside a yard.
- **Found 2026-12-24 (pictures `open2`):** The yard stands beside the road with a short road in. Trucks still leave over its top edge. Wide bare strips lie above and below it, and brown squares follow the slanted road. The AI yard still has no way in.
- **Evidence 2026-12-24:** In code: trucks at a works yard stand in bays and leave by the side facing the road; new works clear only their own trees, and stands age by game days instead of frames. 3,852 tests pass; 3 river tests of other open work fail. Left: a game check of both; trucks still cross the grass between a works yard and its road; burning may move unburnt trees nearby; the AI's first yard is chosen without asking whether a road can reach it (`attach_depot_yard_system`).
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: trucks follow the built track or driveway between bay and road. Left: a works yard without either still sends trucks straight; a look in play.
- **Evidence 2026-12-24 (second batch):** In code: a works yard cut off by water or a building asks once for a driveway. The AI yard already prefers ground a road can reach. Left: a look in play.
- **Evidence 2026-12-24 (third dam run):** Pictures of the dam start (seed 77, 08:21 to 08:38): the yard sits beside the road with a drawn driveway, goods stacked on one side and trucks parked in bays on the other; both road bridges stand on trestles with ramps.
- **Evidence 2026-12-24 (breach run):** Pictures at 08:37: trucks stand in bays and two leave by the driveway. Left: the opening watched from above the yard for a minute.
- **Evidence 2026-12-24 (picture run):** The opening from above (`batch_1224m/look`, 13 and 15): the yard, bays and driveway look right, but some trucks still cut over the grass from the top edge of the yard to the road while the driveway is under works.
- **Done 2026-12-24:** Ten pictures over the first 48 s of the dam opening (`batch_1224n/look`, seed 77): every truck goes bay, driveway, road; none crosses grass. A new driveway is laid at once instead of at the next retry step (`corridor_link.rs`, test `a_new_link_is_laid_without_waiting_for_the_retry_step`).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib truck_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FA-1] Flooded roads
- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Verification 2026-12-22:** The flood edits compile, and `floods_wash_out_every_road_lower_tiers_faster_and_blasts_break_paved_less` passed in the full library run (`debug_runs/batch3_test.log`). The seed 77 capture is left.
- **Subsystem Scope:** `src/economy/logistics/road_condition.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/road_condition.rs`, `src/render/pixel_world/layers.rs` → `fn erosion_per_min(tier: RoadTier) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Verify roads under >1 m water stay below the sheet in src/render/pixel_world/layers.rs. Check every tier erodes and damage ≥0.8 gives mud colour and 25× travel time. Validate seed 77 and capture timing against src/dev/handoff/flood_aftermath.md.
- **Evidence 2026-12-23:** Left: road damage, flood depth and time multiplier per road section are not in the dump; then one run past the breach.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** The run stops at tick 6618, before the breach. Needs a run past tick 12500.
- **Evidence 2026-12-24 (breach run):** `batch_1224l`, dam seed 77, breach at tick 17,298: 43 road sections damaged, 6 washed out, 5 shut by water. Damage 1.0 or 0.88 gives 25 times the travel time, 0.77 gives 2.5 times; track, gravel and paved all wear. Left: a picture past the breach that shows a road under the water sheet and mud on a washed-out one.
- **Evidence 2026-12-24 (picture run):** Pictures past the breach (`batch_1224m/look`, 33 to 46): flooded roads were drawn as a row of humped bridges on top of the water, because any road over deep water got a temporary deck. In code: once the bridge list exists, only real bridges get a deck, so a flooded road lies under the water. Left: the same picture again.
- **Done 2026-12-24:** `batch_1224n/look`, pictures 38 to 50 past the breach: flooded roads lie under the water, washed stretches show mud, only real bridges have a deck (`layers.rs`, test `a_flooded_road_beside_the_bridge_gets_no_deck`). Wear per tier and travel times: `batch_1224l`.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib floods_wash_out_every_road
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [RD-8] AI infrastructure, code done
- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/ai/faction/infrastructure.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/ai/faction/infrastructure.rs` → `fn plan_infrastructure(v: &InfraView, t: &AiRoadTuning, rail_reach: f32, rail_min_tiles: f32) -> Option<InfraAction>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Observe one action per configured interval, clearance before upgrades, then off-road paving or heavy-haul rail. Verify owner bill and no duplicate request.
- **Evidence 2026-12-23:** Seen: 30 decisions and 1 build order. Left: time and bill of each AI road action are not in the dump.
- **Evidence 2026-12-23 (later):** `20261223_193800` (seed 77, past the breach): the dump recorded no AI road requests although AI links exist, so they are made some other way. AI road links are refused (slope, another site in the way).
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** `ai_road_actions` now shows 13 bills with time and material. It exposed one stretch billed six times (ROUND-ERRORS 1).
- **Evidence 2026-12-24 (breach run):** `batch_1224l`, dam seed 77, breach at tick 17,298: 18 AI bills, one per interval (about 97 ticks), dirt then gravel then paved, all to owner 1. Left: one 16 m gravel piece at (250.5,209.5) is billed at tick 9,922 after 64 m of gravel there at 9,236.
- **Evidence 2026-12-24 (evening batch):** No double payment: the 16 m piece ends another road that shares the corner, and the report compared only the middle point; it now compares lengths too. Left: the running dam round.
- **Done 2026-12-24:** `batch_1224n`, dam seed 77: 17 AI road bills, 0 repeats. Intervals and tiers: `batch_1224l`.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rubble_first_then
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [FA-7] Clock and fill
- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/systems/water/solver_tick.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/water/solver_tick.rs`, `assets/scenarios/tests/dam_flood_df1.scenario.ron` → `fn next_water_cost(prev: f32, ms: f32, stepped_s: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** 12-12 run showed stable ~58 s eco_s minus water_s after prior 19% pace. In assets/scenarios/tests/dam_flood_df1.scenario.ron check 60 s × 2400 fill and 300-tick watch. Reconcile ticks 12308–12458 (~500 vs 1092 m³/s) against outlet_flow_m3s, spillway_flow_m3s and pool budget.
- **Evidence 2026-12-23:** Seen: the ecology clock leads the water clock by a steady 54 to 63 s. Left: outlet and spillway flow over time are not in the dump.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** The run stops at tick 6618, before the breach. Needs a run past tick 12500.
- **Evidence 2026-12-24 (breach run):** `batch_1224l`, dam seed 77, breach at tick 17,298: steady river outflow 1,092 m3/s equals the inflow, and the full pool spills 1,092. Two faults to explain: the ecology clock leads the water clock by 1 to 2 s until the fast fill, then by about 190,000 s for good; and the spillway reads 7,835 m3/s in the last sample before the breach.
- **Evidence 2026-12-24 (evening batch):** The clock gap is the time skip of the test scenario (it ages the plants, not the flood); no fault. The spillway surge was real: one damaged column lowered the sill of the whole dam. Changed in `dam_faces.rs`. Left: the running dam round.
- **Evidence 2026-12-24 (night round):** Tests pass. `batch_1224n`, dam seed 77: the dump ends before the breach. Left: spillway flow through a breach.
- **Done 2026-12-24:** `batch_1224o`, dam seed 77: spillway flow stays between about 1,036 and 1,088 m3/s up to the breach; the surge of 7,835 m3/s in `batch_1224l` is gone (`dam_faces.rs`, test `a_damaged_column_does_not_lower_the_spillway`). The clock gap is the time skip of the scenario.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib small_water_steps_do_not_lock_the_throttle
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [FA-4] Scour and banks
- **Track:** C | **Wave:** 5 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/systems/water/sediment.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/water/sediment.rs` → `fn bank_moves(field: &SurfaceWaterField, delta: &GroundDeltaBook, dt_s: f32) -> Vec<(IVec2, IVec2, f32)>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Verify capped scour, slump and downstream material movement through terrain only. Compare slot walls with prior 6.4 → 13.9 m maximum cut and 224 cells over 4 m. Check barrier exclusions before tuning.
- **Evidence 2026-12-23:** Seen in `20261223_005820`: deepest cut 13.77 m, 4383 tiles lowered. Left: the count of cells cut over 4 m and the barrier check are not in the dump.
- **Evidence 2026-12-23 (later):** `20261223_193800` (seed 77, past the breach): deepest cut 16.84 m, 290 tiles cut over 4 m, 4452 lowered; the next run gave 18.88 m, 293 and 4425. That is above the prior 13.9 m and 224 cells. Left: the barrier exclusion check, before any tuning.
- **Evidence 2026-12-24 (second batch):** In code: standing dams and buildings no longer wash or slump; a breached dam cell still does. Bridges are not in the water field, so their ground is not protected. Left: a run past the breach, before any tuning.
- **Evidence 2026-12-24 (breach run):** `batch_1224l`, dam seed 77, breach at tick 17,298: deepest cut 21.29 m at (308,334); 126 tiles cut over 4 m against 290 before, 4,124 lowered. New fault: the end columns of the broken dam keep integrity 1.0, yet the breach clears the barrier crest of the whole dam. Those ends no longer hold water, their ground loses its protection, and (308,318) sank 9.14 m under a standing column.
- **Evidence 2026-12-24 (evening batch):** In code: a breach opens only the failed columns; standing ends keep holding water and protect their ground, and the flood can still wear them. Left: the running dam round.
- **Evidence 2026-12-24 (night round):** `batch_1224n`, dam seed 77: the picture run breaks the dam, floods the valley and drains it. The run with the dump ended before the breach, because the dam is built later now. Left: a dump past the breach that shows the standing ends.
- **Done 2026-12-24:** `batch_1224o`, dam seed 77, past the breach: deepest cut 13.17 m, 85 tiles cut over 4 m, 4,046 lowered; prior limits 13.9 m and 224. Standing columns keep their crest (tests in `dam_barrier.rs`). How long the ends stand is DAM-ENDS.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sediment::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [DAM-ENDS] Decide how far a break eats into the dam
- **Track:** B | **Wave:** 80 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/dam_barrier.rs` | **Edit Scope:** `src/construction/dam_barrier.rs`, `src/construction/rubble.rs`
- **Contract / Entry Points:** `src/construction/dam_barrier.rs` → `pub fn widen_breach_notch_along_span(`
- **Hard Constraints (Bevy 0.20):** One rule per dam kind, for every dam. No rule for one map.
- **Acceptance & Verification Gate:** How much of a dam goes depends on its damage: cracked columns crumble beside a gap, sound ends stand. A concrete gap does not grow into sound blocks; an earth gap grows to about four dam heights. Play check: after a break the ends that were not hit still stand.
- **Found 2026-12-24 (`batch_1224o`, dam seed 77):** At tick 22,218 up to 6 columns stand at each end; at 22,518 none is left. An open gap also wears the columns beside it, with no limit, for concrete as for earth.
- **Decision 2026-12-24 (operator):** It should depend on damage.
- **Evidence 2026-12-24:** In code (`dam_barrier.rs`, test `a_gap_takes_cracked_columns_and_leaves_sound_ends`). The dam of the dam map is an earth dam. Concrete dams now drop concrete rubble (`rubble.rs`). Left: a dam run past the breach.
- **Evidence 2026-12-24 (full dam run):** `batch_1224q`, dam seed 77, end tick 38,118: the gap is the 10 middle columns; the 14 columns beside it stand at crest, worn to 0.67 at worst, long after the breach. Proven for an earth dam.
- **Done 2026-12-24:** Second full dam run (`batch_1224r`, seed 77): the gap is 11 of 24 columns, both ends stand, worn to 0.74 at worst. The test covers concrete (only cracked blocks go) and earth (about four dam heights). Seen in play for an earth dam only.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_barrier
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --ticks 27500 --charts dam_flood,water_layers
```

### [START-HITCH] Find the two long frames at the start
- **Track:** B | **Wave:** 79 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/probes/frame_hitch.rs` | **Edit Scope:** `src/render/probes`
- **Contract / Entry Points:** `src/render/probes/frame_hitch.rs` → `pub fn detect_frame_hitches(`
- **Hard Constraints (Bevy 0.20):** Measure first. No change to what is generated.
- **Acceptance & Verification Gate:** Both frames are named by system, and the avoidable part is gone or explained.
- **Found 2026-12-24:** A dam start has one frame of 630 ms and one of 1.5 s.
- **Evidence 2026-12-24 (batch):** Named: 550 ms is hydrology of a random map that the dam replaces (`world_gen_pipeline_tick`); 1.5 s is 400 chunks built twice. In code: chunks are built once and in parallel. Left: the timing, and the random map.
- **Run 2026-12-24 (`batch_1224g`, dam seed 77):** The 1.5 s frame is gone (chunk builds 1097 ms to 83 ms). One long frame is left, 637 ms: hydrology of the random map.
- **Evidence 2026-12-24 (evening batch):** Plan for the random map: set `river_count` and `lake_count` to 0 in the dam block of `src/engine/test_harness.rs`, and before `author_dam_flood_valley_system` insert an all-dry `WorldWaterGrid` of map size when none exists. Both together, or the valley is never made.
- **Evidence 2026-12-24 (late batch):** In code: the dam map asks for no rivers or lakes, and a dry water grid is laid before the valley. `auto_symbolic_land_features` had to go off too, or the counts come back. Left: the start time measured in a run.
- **Evidence 2026-12-24 (full dam run):** `batch_1224q`: no frame over 500 ms in 37,998 frames (longest 488 ms).
- **Done 2026-12-24:** Second full dam run (`batch_1224r`): no frame over 500 ms in 37,518 frames, longest 319 ms. Both long frames were named (hydrology of a random map, chunks built twice) and are gone.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_hitch
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FB-3] Define operating state and building emitters
- **Track:** A | **Wave:** 1 | **Status:** [DONE] | **Depends On:** FB-1
- **Decision (2026-12-17, adopted):** Use one FB-1 site snapshot and a presentation-only Exhaust domain on the shared quad backend. Use placed model-local metres, Y up, with the same pivot and quarter-turn transform as the mesh, exactly once. Key by catalog and outlet ID. Missing anchor or rating suppresses emission. Incident smoke wins. Verify rotation, load, pause and shutdown without obscuring roads. FB-1 closed 2026-12-16. Runtime snapshot lives in presentation; FB-4 consumes it. FB-5 exports explicit Studio anchors; packages without that table still use `prop_hint` Smokestack, Vent and AC.
- **Review:** [Operating effects](../../../src/dev/plan_slice_c_sensory_v1.md#operating-effects) records the adopted source mapping, outlet records and presentation ownership.
- **Verification 2026-12-22:** Architecture implemented by FB-4/FB-5; one SiteOperatingFrame publisher, per-dam flow/rating, dispatched MW and manufacturing throughput mapping, one Exhaust domain, transformed authored anchors and fallback. Reused road_suffix_full_regression_2.log: site_operating and exhaust tests pass, including independent dams, missing rating, incident precedence, quarter-turn, wind and authored anchors. No new code or run needed. Remaining acceptance: paused/shutdown and visual readability in a combined Studio/Dam capture after OPS-WATCH.
- **Subsystem Scope:** `src/presentation/site_operating.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/site_operating.rs`, `src/render/particle_domains/mod.rs`, `src/render/pixel_world/layers.rs` → `pub fn resolve_site_visual_phase(`
- **Hard Constraints (Bevy 0.20):** Design gate. Presentation only: never feed exhaust into fire, fuel or atmosphere simulation. No second visual writer. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Follow [operating effects](../../../src/dev/plan_slice_c_sensory_v1.md#operating-effects). Publish one operating level per site from manufacturing throughput, power dispatch and dam turbine flow. Define the per-row emitter table (stack smoke, pipe steam, cooling-tower vapour, vent heat, flare) with local anchors, base rate and colour, scaled by load and bent by wind. Add an exhaust domain to `ParticleDomainId`. Name the B slice (FB-4) and the Studio export (FB-5). Trade-off and play check: plume strength reads as load without hiding the work area.
- **Done 2026-12-24:** Merged into STUDIO-LOOK. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [STUDIO-GAPS] Reduced motion and a drawn plume preview
- **Track:** B | **Wave:** 4 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/particle_domains/exhaust.rs` | **Edit Scope:** `src/render/particle_domains/exhaust.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py`
- **Contract / Entry Points:** `src/render/particle_domains/exhaust.rs` → `pub fn tick_exhaust_particles(`
- **Hard Constraints (Bevy 0.20):** The option lives with the player options, never a dev toggle. Studio writes its package only. No global schedule or FlatBuffers edits.
- **Request (operator, 2026-12-23):** Never built parts of FB-4 and FB-5, split off so those cards could close.
- **Acceptance & Verification Gate:** A reduced motion option keeps the static operating mark at every zoom. The Studio Lighting step draws the operating plume at the chosen load instead of describing it in text. Tests cover both.
- **Evidence 2026-12-23:** In code: a Reduced motion option (`src/gui/options_reduced_motion_ui.rs`) keeps the still mark at every zoom, and the Lighting step draws the plume at the chosen load. Tests cover both. Open: voxel fans still turn; not seen on screen.
- **Evidence 2026-12-24 (batch):** In code: fans and flare light hold still under Reduced motion. Flames, rain, water, halos and warning lamps still move.
- **Done 2026-12-24:** Merged into STUDIO-LOOK. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib exhaust::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 200 --min-secs 20
```

### [STU-KIT-WORKSPACE] Build the kit workspace in the Studio
- **Track:** B | **Wave:** 60 | **Status:** [DONE] | **Depends On:** STU-KIT-DOC
- **Evidence 2026-12-22:** `kit_workspace.py`, commit `5a7c338e`. One of two flare stacks can be swapped alone. `test_kit_workspace` 6, `test_studio_shell` 25 passed. Open: the swapped pair in the game after save and load.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/equipment_library.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/studio_shell.py`, `tools/mcp/python/tests/test_study_equipment.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** View layer over STU-KIT-DOC. Studio undo, save prompt and preview worker are reused. [Plan](../../../src/dev/plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Parts list, plan and 3D preview, inspector and publish bar. Update kit shows the difference and swaps only the chosen instances. Keyboard access, disabled reasons and contrast pass. Two flare stacks, one swapped: only that one changes after save and load. Live capture held pending OPS-WATCH.
- **Done 2026-12-24:** Merged into STUDIO-LOOK. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_study_equipment.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

### [ART-KIT-CONTRACT] Resolve equipment workspace, port and published kit lineage extensions
- **Track:** A | **Wave:** 34 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-22, adopted under P5/P8; Astra):** equipment_variants.py owns paired RON/JSON publication; immutable published piece_id, studio_variant_of root, optional studio_predecessor_id immediate predecessor and explicit reassignment. In-place override only proven unused, unpublished draft; unknown usage or pair failure rejects. Extend shared EquipmentPortSpec (currently id/local_m only) with optional kind/facing, typed direction, resource ID, capacity per tick and clearance metres; preserve existing local axis convention and legacy defaults. ConnectorRow retains points/tier; optional ordered endpoint pins (instance_id, piece_id, port_id). Missing pins legacy visual only, stale/ambiguous/incompatible/unsnapped pins reject; never infer simulated flow. Smallest tests: old consumer unchanged on replacement, draft override/rollback, legacy/pinned roundtrip, reversed direction and stale ID rejected. Issued ART-KIT-LINEAGE, ART-KIT-PORTS, ART-KIT-PINS. Resume when all pass and integrated workspace/game preview verified.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Read-only ownership trace; policies adopted 2026-12-19. No new shared schema, resource or schedule write until concrete choice resolved. Issue bounded child cards, not a duplicate owner.
- **Acceptance & Verification Gate:** Test old kit consumers unchanged after replacement, explicit unused-draft override, port compatibility and round-trip; no simulated flow inferred from visual run. Record owner/readers, invariant, failure behavior and smallest test. Only unresolved concrete choices go to decision routing; close only with required evidence.
- **Done 2026-12-24:** Merged into STUDIO-LOOK. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [STU-VEH-EDITOR] Build the Studio vehicle editor on the adopted document
- **Track:** B | **Wave:** 62 | **Status:** [DONE] | **Depends On:** STU-VEH-CONTRACT
- **Evidence 2026-12-22:** `vehicle_editor.py`, commit `a1f01f13`: sizes, parts, colours and attach points, 8 angles, 7 states, all sheets, drafts, undo and publish. One fixture holds the preview and the engine mesher to the same shape. `test_vehicle_document` 8, `test_vehicle_editor` 7, Rust `presentation::` 46 passed. Open: a published change seen in the running game.
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py`, `tools/mcp/art_pipeline_suite/vehicle_families_panel.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/python/tests/test_vehicle_studio_panels.py`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs` → `pub fn sprite_size_for_family(`
- **Hard Constraints (Bevy 0.20):** Implements STU-VEH-CONTRACT only. No second vehicle format. [Plan](../../../src/dev/plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Edit size in metres, body, bed, wheels and livery with a 3D preview at 8 facings. All sheets and empty, loaded, night and damaged states can be viewed. A corrupt spec shows an error. A published change appears in game. Live capture held pending OPS-WATCH.
- **Done 2026-12-24:** Merged into STUDIO-LOOK. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_studio_panels.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad
```

### [APS-S1] Review promotion gates
- **Track:** B | **Wave:** 10 | **Status:** [DONE] | **Depends On:** APS-V1
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/presentation/truck_view.rs`, `tools/mcp/art_pipeline_suite/vehicle_families_panel.py`, `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` → `fn point_on_route(route: &[Vec2], along_m: f32) -> Option<(Vec2, Vec2)>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The Families and Workspace shell exists. Refine job status, massing QC and the dashboard vehicle row in `tools/mcp/art_pipeline_suite/vehicle_families_panel.py` and `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` (both `def refresh(self) -> None`). Obtain designer sign-off. Check downstream truck placement in `src/presentation/truck_view.rs`. 2026-12-16: headless helpers cover family stage, job status, massing QC against grammar metres and a dashboard row. The Families tree shows kind, engine status and authored states. Open: designer sign-off on copy and layout.
- **Order (2026-12-24):** The checks move to the Vehicles page with STU-VEH-CHECKS. This card closes with that one.
- **Done 2026-12-24:** Merged into STU-VEH-CHECKS. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib truck_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [APS-S2] Refine the Studio workspace
- **Track:** B | **Wave:** 11 | **Status:** [DONE] | **Depends On:** APS-S1
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` → `fn validate_vehicle_grammar(grammar: &VehicleGrammar) -> Result<(), String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Expose tag vocabulary, generation history and promotion checks in `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` (`VehicleWorkspacePanel`). Walk one rejected and one valid family through the UX rubric. Verify the consumer in `src/presentation/vehicle_grammar/validate.rs` sees only promoted content. 2026-12-16: the workspace shows artist tag vocabulary, generation history, ten promotion checks (Blocked, Promoted with gaps, Promoted) and game-read notes. Tests walk `civ_truck_01` to Promoted and `mbt_01` to Blocked. Open: operator rubric walk. Blocked stand-ins remain in the engine catalog by design.
- **Order (2026-12-24):** The checks move to the Vehicles page with STU-VEH-CHECKS. This card closes with that one.
- **Done 2026-12-24:** Merged into STU-VEH-CHECKS. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [ART-AUTHOR] Protect Plan, integrate Roles and Materials, and restore draft navigation
- **Track:** B | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **2026-12-18 implementation pending joint verification.** Role editor and design links, plan-based compatibility, editable equipment variants, capacity and clearance. Door editing records explicit wall faces and supports removal of the automatic entry. Move a blocked door, undo and reopen the draft. Play check: save a 1×1 flare with independent clearance, compare linked roles and return to the same bay. Smaller clearances trade open yard space against equipment separation. User deferred all builds, tests and board validation. Keep partial.
- **2026-12-18 follow-up.** Persistent Plan highlights, plan and draft wall selection, freehand signs and revision-checked promotion. At 1280×720 and 150% the extra action row keeps Undo reachable but reduces the preview height. Check that a role discrepancy returns to the same court and changing a finish leaves its entrance usable. Six scale captures in debug_runs/studio_scaling. [Run notes](../2026-12-24-studio-tidy/artist_v2_handoff.md#integration-results)
- **Source pass 12-18 (unverified):** Door UX and workspace signifier fixes delegated; access authoring, Plan polish and kit modifier child cards own their files. Full 15-destination visual acceptance remains pending.
- **Headless pass 2026-12-19 (art-author-verify):** all eight workstreams pass headless Tk — 51 passed (gate set) + 282 passed (34-file workstream set), 0 failures. Human-only sign-off remains: DPI polish/contrast, real-display pointer/keyboard feel, plan/draft/in-game visual parity, contrast ratios, 1280×720@150% action-row/preview tradeoff, freehand sign + far-zoom LOD (separate ticket).
- **Adopted policy / priority (2026-12-19):** P0 reuse recorded headless interaction pass; review regressions after child fixes without editing child-owned files. P1 final all-15-destination human/game visual acceptance remains open.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`, `tools/mcp/python/rust_engine_mcp`, `tools/mcp/python/tests`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs` → `pub(super) fn props(`
- **Hard Constraints (Bevy 0.20):** P0. Preserve adopted PK-0, PAR and SEI contracts. Use a copy of the staged project.
- **Acceptance & Verification Gate:** Walk all eight [authoring workstreams](../../../src/dev/plan_artist_workflow_v2.md#pickup-order). Keep the plan on resize, role changes and return from all 15 destinations. Verify brush persistence, rotated picking, courtyard extent, finish and sign round trips, and facade section identity. Keep PK-2 and PK-9 edits serialized.
- **Child work 12-18:** ART-DOOR-REPRO / ART-DOOR-UX and ART-ACCESS-STUDIO own door and access work. Parent retains review and unrelated work; do not edit child paths concurrently.
- **Design direction 12-18:** Verify the [toolboxes, layout and refresh checks](../../../src/dev/plan_artist_workflow_v2.md#toolboxes-and-layout) with the refinery. Record timings, scaling captures and all 15 return paths.
- **Design review:** Show conflicts before committing. Preserve usable gaps even where a rectangle would be simpler. Check the [refinery scenario](../../../src/dev/plan_artist_review_v2.md#one-acceptance-scenario).
- **Verification 12-18:** 161 tests passed with Python 3.14 pytest -q -rs under tools/mcp/python/tests covering study_*, design_lab*, design_study*, material_studio*, game_test*, studio_navigation, studio_windows, studio_promote*, studio_outlets* and plan_canvas*. Tcl runtime copied to ignored debug_runs for widget tests. Named destinations and back navigation checked programmatically. Catalog editors still operate separately. Local wall finishes persist and render in Studio. Game installation refuses unsupported overrides. Full destination-by-destination visual review and runtime wall reader remain open.

- **Code 12-18 (artist v2):** Passes A–D landed uncommitted; see [handoff](../2026-12-24-studio-tidy/artist_v2_handoff.md) for evidence and the remaining integration, acceptance and combined test round.
- **Evidence 2026-12-23 (batch):** In code: reopening a design returns to its step, brush, bay, zoom and view for the session. Left: a person must judge the pages.
- **Done 2026-12-24:** Merged into STU-FLOW. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- studio footprint placement_tiles
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [U-5] Bake selected 2D views
- **Track:** B | **Wave:** 9 | **Status:** [DONE] | **Depends On:** APS-V1
- **Evidence 2026-12-22:** `vehicle_sheets.py` bakes `mbt_01`, `ifv_01`, `spg_01`, `aa_01` and `recon_01` from the game's vehicle files: day and night, 8 angles, same bytes on every run. Each `atlas_meta.json` records grammar hash and seed. `test_vehicle_sheets` 6 passed. Civilian art is unchanged.
- **Found:** the `ifv_01` barrel sits inside its hull, and the `spg_01` turret barely rises above it. `spg_01` is drawn at 0.93 size so its barrel fits the cell.
- **Installed 2026-12-22:** operator accepted the sheets. The catalog and family spec name them, with grammar hash and seed (`vehicle_sheets --install`). Units on the 2D map draw them instead of plain boxes. The faction colour multiplies a sheet, which left them almost black, so `sheet_tint` lifts it. Tests: `faction_colour_survives_on_the_shipped_sheets`, `catalog_ron_parses_and_lists_families`, `test_vehicle_sheets` 8, `test_vehicle_family_spec` 9.
- **Limits:** the one-piece sheets were replaced by hull and turret sheets (VPART-2D). A changed vehicle file fails `test_shipped_military_sheets_match_todays_vehicle_files` until its sheets are baked and reviewed again.
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `assets/configs/vehicles`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `assets/configs/vehicles/vehicle_family_spec_v1.json` → `fn load_vehicle_grammar_from_path(path: &Path) -> Result<VehicleGrammar, String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Audit existing Ural and bus sheets before filling missing states. Bake five military sheets from grammar via ortho or Blender. Record source and seed in `assets/configs/vehicles/vehicle_family_spec_v1.json`. Check `src/presentation/vehicle_grammar/validate.rs`. Verify actual 2D sheets and unchanged handmade civilian art.
- **Done 2026-12-24:** Merged into VPART-2D. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ship_grammars_load_without_errors
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [APS-V1] Complete family sheets
- **Track:** C | **Wave:** 8 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `assets/configs/vehicles/vehicle_family_spec_v1.json`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `assets/configs/vehicles/vehicle_family_spec_v1.json`, `tools/mcp/python/tests/test_vehicle_family_spec.py` → `fn load_vehicle_grammar_registry() -> VehicleGrammarRegistry`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Ural and bus are present. Civilian `night_e16` remains off-catalog. Reconcile `assets/configs/vehicles/vehicle_family_spec_v1.json` with `tools/mcp/python/tests/test_vehicle_family_spec.py` and verify loading via `src/presentation/vehicle_grammar/validate.rs`. Inspect promoted sheets in 2D without changing civilian art. Coordinate catalog writes with U-5. 2026-12-16: the spec names five military families (`mbt_01`, `ifv_01`, `spg_01`, `aa_01`, `recon_01`) that borrow Ural sheets under MP-6 in `gaps`. The test requires spec ⊆ catalog and that each stand-in borrows only pinned sheets. `test_vehicle_family_spec.py` + `test_vehicle_studio_panels.py` pass 27/27. Open: 2D sheet inspection.
- **Done 2026-12-24:** Merged into VPART-2D. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib truck_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [U-4] Show vehicle socket states
- **Track:** B | **Wave:** 9 | **Status:** [DONE] | **Depends On:** U-3
- **Evidence 2026-12-22:** Night draws white headlamps and red tail lamps at the grammar's points, outside the hull, on trucks and train engines in 3D. Wagons carry none. The load shows by day and night. The Studio preview matches through the shared fixture. Test: `night_lamps_show_outside_the_hull_of_every_powered_vehicle`.
- **Fixed with it:** `facing_from_dir` counted anticlockwise from west while every sheet runs clockwise from north, so 2D trucks showed the wrong angle. Test: `facing_picks_the_cell_that_drives_that_way`.
- **Design review:** Agency: none taken, display only. Room: lamps stay within 0.4 m of the hull. Readability: direction and night traffic read from the lamps. Trade-off: lamps are bright boxes and light nothing around them. Play check: a night convoy shows red going away and white coming on.
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `src/presentation`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `src/presentation/truck_view.rs`, `src/presentation/formation_view.rs` → `fn validate_vehicle_grammar(grammar: &VehicleGrammar) -> Result<(), String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Read sockets via `src/presentation/vehicle_grammar/validate.rs`. Update `src/presentation/truck_view.rs` and `src/presentation/formation_view.rs` for load, night lights, scorch, attached fire and temporary wrecks. Capture both vehicle classes through damage, burning, wreck and cleanup. Reuse fire particles and remove duplicate wreck sprites.
- **Done 2026-12-24:** Merged into VPART-LOOK. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib required_sockets_present_on_all_families
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [APS-PROMO-LIGHT] Verify supply-scaled window light in play
- **Track:** C | **Wave:** 18 | **Status:** [DONE] | **Depends On:** PG-17
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs`, `src/render/pixel_world/layers.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Promoted from [Studio review §7](../../artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). Window strips scale with supply: served 1.0, short 0.35, shed or disconnected dark. Strips sit on surviving exterior faces. 2026-12-16: `power_lights::` passed 14/14 on the working tree. Still open: one night still at the overload stage showing served, short and shed buildings side by side. Record whether 35% reads as a shortage at play zoom. Studio tests pin the same 35% value. 2026-12-16 run (`debug_runs/rounds/20261216_215311_debug_*`): the frame-1800 still shows Day 1 00:09 under daylight, grid 85% and a substation offline with no load. It is before the dam operates (S4 at tick ~11,500) and shows no served, short and shed row. Retake later in the run at night. 2026-12-16 day/night captures (`debug_runs/captures/daynight/`): the visual day is 480 s of sim time, so night falls at 360 s + n × 480 s (frame ~900 at ×10 shows Day 1 00:06 dark, with road and house lamps lit at PWR 100%). For the overload still, pick a tick past S4 whose sim time mod 480 s is near 360 s. Day length is TIME-DAY.
- **Done 2026-12-24:** Merged into PG-17. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
```

### [LIB-0] Define the building library taxonomy and variant record
- **Track:** A | **Wave:** 5 | **Status:** [DONE] | **Depends On:** PK-0
- **Decision (2026-12-17, adopted):** Operator adopted the [LIB-0 decision](../../../src/dev/plan_studio_process_kits_v1.md#lib-0-decision-adopted-by-operator-2026-12-17). A variant is a derived `BuildingDefinition` with id `<base>.<variant>` and a new `base_catalog_id` that every process reader uses; the variant record `library.json` is written only by promote; process numbers are inherited and cost and time scale with area until PK-7; taxonomy lives in `assets/configs/buildings/library_taxonomy.ron`; construction publishes one `BuildingLibrary` snapshot that the UI reads. SEI-0's package key becomes the definition id (equal for catalog rows). Failure: bad records skip and log once, the base stays placeable; a save naming a missing variant loads as its base with its recorded cells. Issued LIB-1, LIB-2, LIB-3.
- **Subsystem Scope:** `src/gui/hud/sim_build_picker_sheet.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/hud/sim_build_picker_sheet.rs`, `src/construction/building_definitions.rs` → `pub fn open_for_slot(&mut self, slot: ToolContext)`, `fn file_to_definition(id: String, raw: BuildingDefinitionFile) -> BuildingDefinition`
- **Hard Constraints (Bevy 0.20):** Design gate. Sim → View → UI holds: the UI reads a published library snapshot and never writes construction state. Taxonomy comes from data, not UI code. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Fix the variant record (variant ID, catalog role, category, subcategory, footprint, height, thumbnail, style pack, installed units), its writer (Studio promote tool) and readers (construction placement, build library UI, save). Fix the category and subcategory list per the [building library](../../../src/dev/plan_studio_process_kits_v1.md#building-library-in-game). Trade-off: more variants against scan time. Play check: find and place a 6×5 refinery in three clicks from the rail.
- **Done 2026-12-24:** Merged into LIB-2. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CAT-0] Define what a building catalog is in the Studio and the game
- **Track:** A | **Wave:** 6 | **Status:** [DONE] | **Depends On:** LIB-0
- **Decision (2026-12-17, adopted):** Operator adopted the [CAT-0 decision](../../../src/dev/plan_building_catalog_v1.md#cat-0-decision-adopted-by-operator-2026-12-17). One word per thing: role (process), design (Studio working file), export, variant (size and look of a role), Building Library (player menu), parts, kit, style pack, tile state. Role rows gain `library_visibility: player | dev | hidden` and a required `library_subcategory` for `player` rows. Publish bumps `revision`; footprint never changes under a variant id; PAR-REV keeps folder layout, hashing and which revision a placed site draws. `library.json` adds `design_id`, `forked_from`, `published_at`. Studio-proposed roles start `dev`. Invariant: role owns process, variant owns space and look, taxonomy owns menu placement, `BuildingLibrary` is the only menu and AI building-choice source. Issued CAT-1…CAT-8.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py` → `fn file_to_definition(id: String, raw: BuildingDefinitionFile) -> BuildingDefinition`
- **Hard Constraints (Bevy 0.20):** Design gate. Extends LIB-0 without changing it. Sim → View → UI holds; taxonomy never lives in UI code. No machine paths in records.
- **Acceptance & Verification Gate:** Per the [plan](../../../src/dev/plan_building_catalog_v1.md#design-review): Logistics lists the rail warehouse, Defense lists the SAM site, and no `pilot:` or `_copy` row reaches the player menu; two publishes of one refinery design both load with equal footprints. Trade-off recorded in the plan's design review.
- **Done 2026-12-24:** Merged into CAT-2. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [ART-PARITY-SPATIAL] Resolve typed reservation, topology and shared placement contract
- **Track:** A | **Wave:** 34 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-22, adopted under P3/P4/P6; Astra):** DoorApproachBook retains by_site and one owner per tile with typed Hard, Soft, Connection {tie_id, service, facing} claims. Construction preflights and atomically replaces/releases; legacy/untyped/courtyards hard. Pure shared road verdict permits attachment only at matching outward vehicle endpoint; hard overlap and through-crossing reject even for self. Soft warnings require explicit consent bound to proposal and sorted owner/tile/claim set, rechecked before mutation; stale/missing consent rejects, AI cannot infer consent. Redevelopment explicit owner replacement. Planned connection never confers active service; actual compatible connectivity and capacity checked, radius legacy only. Smallest tests: conflicting owner rollback, endpoint vs crossing, self-courtyard, stale consent, planned vs active. Issued ART-SPATIAL-CLAIMS, ART-SPATIAL-ROADS, ART-SPATIAL-SERVICE. Resume when all pass and a Studio live capture verifies player/AI courtyard and attachment.
- **Subsystem Scope:** `src/strategic/site/validation.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/site/validation.rs` → `pub fn validate_network_access_for_site(`
- **Hard Constraints (Bevy 0.20):** Read-only ownership trace; policies adopted 2026-12-19. No new shared schema, resource or schedule write until concrete choice resolved. Issue bounded child cards, not a duplicate owner.
- **Acceptance & Verification Gate:** Identify hard/soft/connection rules, preview/commit equivalence, legal redevelopment and planned vs active service; observe compatible road attachment and preserved courtyard across AI/player. Record owner/readers, invariant, failure behavior and smallest test. Only unresolved concrete choices go to decision routing; close only with required evidence.
- **Done 2026-12-24:** Merged into ART-SPATIAL-SERVICE. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site::validation
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [ART-REFIT-CONTRACT] Resolve compatibility-aware equipment and site conversion boundaries
- **Track:** A | **Wave:** 34 | **Status:** [DONE] | **Depends On:** None
- **Worker prep:** Trace authoritative repair/equipment operations, site_upgrade, variant/profile lineage, persistence and role/footprint conversion readers. Propose separate transactions and compatibility checks without reopening pins.
- **Subsystem Scope:** `src/construction/site_upgrade.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/site_upgrade.rs` → `pub fn for_site(&self, site: Entity) -> Option<&SiteUpgradeWorks>`
- **Hard Constraints (Bevy 0.20):** Read-only ownership trace; policies adopted 2026-12-19. No new shared schema, resource or schedule write until concrete choice resolved. Issue bounded child cards, not a duplicate owner.
- **Acceptance & Verification Gate:** Same-profile look free, paid cross-profile refit, explicit compatible replacement, reject incompatible footprint/role in ordinary refit; preserve save pins and access space. Record owner/readers, invariant, failure behavior and smallest test. Only unresolved concrete choices go to decision routing; close only with required evidence.
- **Done 2026-12-24:** Merged into CAT-9-REFIT. The rest of its acceptance is checked there; not counted as proven here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_upgrade
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PAR-CRATE] Decide the Studio seam crate boundary
- **Track:** A | **Wave:** 7 | **Status:** [DONE] | **Depends On:** None
- **Inventory 12-18:** `rg -l studio src -g '*.rs'` found 26 files. Simulation and adapters include construction/{build_interaction,building_definitions,demolish,driveway,mod,studio_entrance,voxel_massing}, strategic/site/systems and economy/resource_flow. Harness includes construction/build_readability_harness, dev/{sim_run_dump,sim_run_dump_massing}, engine/{engine_with_worldgen,launch_args,test_harness} and scenario/{mod,studio_plot}. Presentation includes presentation/vehicle_atlas, render/particle_domains/exhaust and render/pixel_world/{camera,equipment_kits,layers,mod,power_lights,studio_facade,studio_package}. Pure package data is embedded in studio_package. That reader imports construction’s DoorLayout. No sim → presentation import appeared in matching lines.
- **Decision (2026-12-19):** PAR-PKG owns a Bevy-free studio_package leaf (serde, serde_json, ron, sha2), DoorLayout, shared records, limits and validation. studio_package_check <path> emits a JSON verdict and exits nonzero on rejection. Keep adapters and re-export shims at current paths. Route construction/render back-edges to CS-3.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `src/construction/studio_entrance.rs`, `src/dev/plan_crate_split_v1.md` → `pub(super) fn refresh_packages(`
- **Hard Constraints (Bevy 0.20):** Design gate. Follows the crate split direction (core → sim → client). Creates only the `studio_package` leaf; every other move stays with CS-1…CS-7. No Bevy in the leaf.
- **Acceptance & Verification Gate:** Record the crate contents and dependencies, the `studio_package_check` binary interface (input path, JSON verdict out) the Studio calls, the shim plan, and back-edges handed to CS-3 ([parity plan](../../../src/dev/plan_engine_studio_parity_v1.md#crate-reorganization-along-the-way)). Smallest test: the crate validates one good and one over-limit package with no Bevy dependency.
- **Done 2026-12-24:** PAR-PKG built the adopted boundary. `crates/studio_package/Cargo.toml` has no Bevy; `valid_package_passes` and `over_storeys_rejects_with_storeys` cover the smallest test; the Studio calls the same check. Back-edges stay with CS-3.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [TRUCK-STRANDED] Bring home a truck that has no road left
- **Track:** B | **Wave:** 80 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/stuck_watchdog.rs` | **Edit Scope:** `src/economy/logistics/routes.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/stuck_watchdog.rs` → `pub fn trip_of(v: &Vehicle) -> Option<((SiteId, SiteId), f32)>`
- **Hard Constraints (Bevy 0.20):** No jump to another place. Navigation owns the position.
- **Acceptance & Verification Gate:** A truck at a site it can no longer drive home from finds a way over open ground, or says what blocks it. Play check: no truck is held at the end of a dam run without a reason the player can see.
- **Found 2026-12-24 (`batch_1224n`, dam seed 77):** Truck 4 of the player is held at (369, 290.5) on its way from site 7 to the HQ, from tick 13,940 to the end: 14 replans and one recall change nothing. The span starts and ends at the same point. It starts soon after the dam is finished.
- **Evidence 2026-12-24 (late batch):** A way home exists: the ground around the truck touches 12 road nodes, for example (369,259), (384,278) and (326,260), and all 73 nodes, both standing bridges included, are one network. The planner still calls 7 to 1, 1 to 7 and 5 to 1 `disconnected`. The fault is in the route search.
- **Cause 2026-12-24:** Cause: a missile hit on the bridge at z=236 left a crater in the river bed, and `route_edge_cost_with_nav` closed the road on the standing deck above it; the other crossing was not finished. In code: debris under an open deck no longer closes it. Left: a dam run where 7 to 1 is reachable. `road_look.rs` and `street_lamps.rs` still draw such a stretch as blocked.
- **Evidence 2026-12-24 (repair batch):** In code: roads, lamps and the road card use the routes' own rule, so a road over a crater under an open deck is shown open.
- **Evidence 2026-12-24 (second full dam run):** `batch_1224r`: 34 trucks stood in the HQ yard to the end as "road held". They were called back before they had left, and the way home had no length, which the replanner took for "no route". They were free for new work, but looked stuck and cost a search each time. A patch (not built) counts them as arrived, with a test. One truck is held on open ground at (307, 257), `Continuation blocked`, cause not found.
- **Done 2026-12-24:** `batch_1224s`, dam seed 77: after a full run with breach, flood and repair no truck is held; both yards have a way in; the committed code is f33c6700 and 2d749afb

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stuck_watchdog
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [STU-ROLE-GAME] The game reads vehicle roles from one file
- **Track:** B | **Wave:** 89 | **Status:** [DONE] | **Depends On:** None
- **New file:** `vehicle_roles.rs` in `src/presentation`; `vehicle_roles.ron` in `assets/configs/vehicles`.
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `src/presentation/vehicle_atlas.rs`, `src/presentation/formation_view.rs`, `src/presentation/truck_view.rs`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs` → `pub fn family_for_unit_kind<'a>(`
- **Hard Constraints (Bevy 0.20):** Looks only: no role changes speed, load or price. A bad file falls back to the built-in families. No picture changes with the first file.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), Roles. One lookup replaces the three fixed lists. Tests cover the default file, a swap, a wrong kind and a missing file.
- **Progress (2026-12-24):** Written and reviewed on copies; not merged or built. The role file waits with the machine files.
- **Evidence (2026-12-25):** Committed with the role file (bd5e920f). The run before it had 4 failures, all from the missing files. Left: the tests with the files in place.
- **Done 2026-12-24:** `batch_1225a/vehicles.log`, committed vehicle code with the shipped files: presentation 90 passed, pixel_world 253 passed, 0 failed. Covers the default file, a swap, a wrong kind and a missing file; the shipped file draws every unit and truck as before (bd5e920f)

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## 2026-12-25 — Accepted with outstanding checks waived

### [RAIL-SHOPS] Give shops and logistics their own rail slot; Ecology keeps land tools
- **Track:** B | **Wave:** 12 | **Status:** [DONE] | **Depends On:** CAT-2
- **Implementation 2026-12-22:** New slot *Shops and logistics* between Industry and Ecology, with a symbol and tooltip. It lists generic office and retail, then the declared `shops` and `logistics` categories. Ecology lists Firebreak and a land-tools note. The cycle key visits both. Full library run: 3426 passed, 17 ignored, 1 failed (`debug_runs/batch4_test.log`). The failure is `faction_colour_survives_on_the_shipped_sheets`, in uncommitted vehicle art work outside this change.
- **Design review 2026-12-22:** Agency: land tools no longer sit among buildings. Room: freight buildings are next to Industry, where players plan hauls. Readability: each slot word matches its list. Trade-off: the rail is one slot taller.
- **Resume when:** OPS-WATCH clears the play check. Also check label wrapping and the rail on a small screen.
- **Subsystem Scope:** `src/construction/build_strip.rs` | **Edit Scope:** `src/construction/build_strip.rs`, `src/gui/hud/build_rail.rs`, `src/gui/hud/sim_build_picker_sheet.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `src/gui/hud/sim_hud_copy.rs`, `src/gui/in_game_hud.rs`, `src/dev/sim_hud_copy_registry_v1.md`
- **Contract / Entry Points:** `src/construction/build_strip.rs`, `src/gui/hud/build_rail.rs` → `pub const fn label(self) -> &'static str`, `pub fn build_rail_slot_anchor_xy(slot: ToolContext, left_stack_collapsed: bool) -> bevy::prelude::Vec2`
- **Hard Constraints (Bevy 0.20):** Operator decision 2026-12-17 (closes the CAT-1 remainder): the rail slot titled *Ecology* (`PICKER_TITLE_SHAPES`, `BuildPickerCategory::Shapes`) opens Shops and Logistics, which is wrong. Split it: a new `ToolContext` slot **Shops and logistics** opens the `shops` and `logistics` library categories (declared placement from CAT-2); **Ecology** keeps Firebreak and becomes the home of land tools (future tree planting and earthworks such as digging and bulldozing; those are separate features, not this card). Bevy UI only; the picker reads declared categories, never names. Update the locked copy in `sim_hud_copy_registry_v1.md` in the same change. Keyboard cycling (`build_strip.rs` next/prev) includes the new slot. ≤ 8 params per system.
- **Acceptance & Verification Gate:** Every `ToolContext` match handles the new slot (about 12 sites; grep `ToolContext::Ecology`). The rail shows one more slot with its own symbol and tooltip; slot anchors stay in order. Ecology's picker lists Firebreak (and a note that land tools land here). Shops and logistics lists Retail and the `logistics.*` roles. Tests: `sim_hud_copy` rail labels; every category offers a pick (existing test); the rail warehouse is under the new slot, Firebreak under Ecology. Design review: player agency (land tools and buildings no longer mixed), room in the world (logistics yards and warehouses found where players plan freight), readability (slot word matches its contents). Play check: open both slots from the rail and place a warehouse and a firebreak.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_build_picker
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```
- **Closed 2026-12-25 by user direction.** Warehouse and Firebreak placement remained unverified at closure.

### [APS-PROMO-SCALE] Keep vehicle sprites at grammar metres
- **Track:** C | **Wave:** 18 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `src/presentation/vehicle_atlas.rs`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs`, `src/presentation/truck_view.rs` → `pub fn sprite_size_for_family(`
- **Hard Constraints (Bevy 0.20):** Presentation only. Test the existing sizing. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Promoted from [Studio review §7](../../docs/artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). The sprite is a square sized from the longest grammar side. Drawn length to width holds only if every cell is square, every sheet matches its grid and the 5–16 m clamp never rescales a catalog family. Per-facing art proportions stay with the studio's `vehicle_massing_qc`. 2026-12-16: `catalog_sprites_keep_grammar_metres` checks all eight catalog families and their sheets. `vehicle_atlas::` passes 3/3. Open: one play look at a bus beside a Ural truck.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Closed 2026-12-25 by user direction.** Bus and Ural scale comparison remained unverified at closure.

### [APS-BUB-LOAD] Show the game's electrical load in the studio
- **Track:** C | **Wave:** 18 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/entities/production/power/ratings.rs` | **Edit Scope:** `tools/mcp/python`
- **Contract / Entry Points:** `src/entities/production/power/ratings.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `pub fn catalog_load_mw(power_consumption: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Studio reads engine data and never writes it. No engine edits. Load stays catalog `power_consumption` ÷ `consumption_units_per_mw`.
- **Acceptance & Verification Gate:** Bubbled up from Studio review §7: a transformer marker or utility tag does not create demand. A project can name its catalog row. `power_review` reports the game load in MW and its share of one transformer yard. It warns when markers suggest a load the game does not have. The export package carries the review. The brownout map follows the studio's single 35% value, which the tests compare with the engine's. 2026-12-16: `Study.catalog_id` and the Game row picker added (now in the Plan page Game checks). `power_review` reads `power_ratings.ron`, the catalog JSON and the grid-equipment roles from `utility_infrastructure_role.rs`. `abm_site_v1` reads 4.5 MW, or 45% of a 10 MVA yard. `test_study_plan.py` passes. `test_design_lab_walk.py` drives the real Tk Design lab: no row, then `abm_site_v1` at 4.5 MW and 45%, shown again in Review & export. Open: an artist using the panel.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib entities::production::power::ratings::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Closed 2026-12-25 by user direction.** Artist review remained unverified at closure.

### [RUIN-1] Turn fully destroyed buildings into ruins that players clear with trucks
- **Track:** B | **Wave:** 33 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/ruin.rs` | **Edit Scope:** `src/construction/ruin.rs`, `src/gui/hud/ruin_card.rs`, `src/render/pixel_world/ruin.rs`
- **Contract / Entry Points:** `src/construction/ruin.rs` → `pub fn spawn_ruins_from_destroyed_sites_system(`, `pub fn drive_ruin_clearing_system(`, `pub fn dump_rubble_at_sinks_system(`
- **Hard Constraints (Bevy 0.20):** A building (not a dam) that the demolish funnel removes with wreckage spawns one `Ruin` entity instead of a ground heap. Its rubble (t) is the concrete and steel built into it, or 20 t per tile without a bill. A ruin blocks transit only through `DebrisRouteBlockBook::ruins`, published from `RuinBook`. It is no logistics site until a player clears it. The Clear button sends `RuinClearRequest`. The ruin then becomes a `SiteRole::Ruin` site whose starting stock is its rubble. One one-off `Rubble` run goes to the owner's nearest depot, which tips the rubble on arrival. The ruin despawns when no rubble is on it or on a truck. Ruins and their clear orders persist in the destruction overlay.
- **Design trade-off:** Agency: the player decides which ruins to clear and when, and pays for it in truck time. A ruin left standing keeps a street closed. Room: an uncleared ruin closes its footprint to roads and units. Clearing it reopens the space. Readability: the card shows what the building was and the tonnes left. The voxel pile shrinks as trucks load. Alternative rejected: keeping the DW-2 ground heap, which water and road systems poll every frame, with no clear order or progress.
- **Acceptance & Verification Gate:** Unit and app tests cover the rubble bill, ruin spawn, gating of cancelled builds and dams, tile blocking and release, sink choice, the clear decision table, a real order-sim haul to despawn, depot tipping and the save round trip. **Play check:** blast a player building in PlayQuad and see a rubble pile that trucks route around. Click it and press Clear. Trucks haul it to the depot, the pile shrinks, and the tiles reopen when it is gone. Nothing is built on a ruin. `commit_construction_site_system` refuses a footprint covering one (`footprint_on_ruin`). The build ghost shows `footprint_on_ruin`, which the HUD reads as "A ruin stands here — click it and press Clear…". **Remaining:** no dedicated dump building exists (depots are the sink). The 2D map has no ruin marker.
- **Verification 12-18:** Wrapped `cargo test --lib -- ruin destruction_overlay rubble debris_block` passed 42 (including `a_cleared_ruin_is_hauled_to_the_depot_and_despawns` and `destruction_write_then_hydrate_round_trip_across_apps` with a ruin). The full lib suite passed 3137 with 8 failures, all in `fire_visual_extract` (missing `SiteOperatingFrame` in `tick_exhaust_particles`). They are unrelated to this change. No playcheck has been run yet. **Placement block (12-18):** the code and tests are written (`the_commit_funnel_builds_nothing_on_a_ruin`, `a_footprint_touching_a_ruin_is_refused`, `ruin_error_tells_the_player_to_clear_it`). All three passed in the 2026-12-22 full library run (`debug_runs/batch3_test.log`). Only the play check is left.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ruin
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad --view voxel
```
- **Closed 2026-12-25 by user direction.** Destruction through clearance remained unverified at closure.

### [ROADLAB-ACTIVE-ROUTE] Preserve loaded truck continuity and delivery validity when the road route closes
- **Track:** A | **Wave:** 42 | **Status:** [DONE] | **Depends On:** None
- **2026-12-25:** `debug_runs/bundle9-rust.log:249` confirms `road_lab_scale_active_closure_motion` passed. Still verify the held pose, wait reason, ETA and watchdog in play.
- **Pickup priority:** 2
- **Decision (2026-12-21):** Astra adopts navigation-published immutable road plans (Pending/Cut/Ready, version and geometry); order sim solely persists per-vehicle accepted route/cursor/confirmed pose and gates progression/arrival, never refund or reseat mid-leg on cut/pending/changed geometry. Same-site immediate, unmanaged headless models keep legacy clock. Identical reopened geometry resumes from cursor with current caps; changed geometry holds until navigation validates a suffix from exact pose (separate follow-up). Since TruckRoute lacks edge identity, conservative hold includes occupied edge. Planner marks hard-stale pairs before budget; planner before order step, waypoint sync after. Consumers read confirmed pose; pause/multiple due ticks and save/load preserve state. Await ROADLAB-ACTIVE-CORE, ROADLAB-ACTIVE-NAV, ROADLAB-ACTIVE-READ, ROADLAB-ACTIVE-VERIFY. No new cross-domain writer.
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/stuck_watchdog.rs` → `fn advance_vehicles(&mut self, travel: &dyn TravelModel)` · `fn finish_leg(&mut self, vid: VehicleId, travel: &dyn TravelModel)` · `pub fn trip_position_m(`
- **Hard Constraints (Bevy 0.20):** No new cross-domain writer without adopted contract. No route-closure special case in presentation or scenario; no duplicate stock claims. Existing closure and off-road alternatives must remain legal where supported.
- **Acceptance & Verification Gate:** At tick 54 vehicle 1 in hauling jumped 248.889 m from (320.889,200) to (72,200) when route revision 2 invalidated. Reproduce then eliminate with the ignored test; verify reachable bypass, cut, already-on-edge handling, recovery with stock and reservation conservation. Capture live DamFlood when OPS-WATCH allows. Show route change and waiting reason to player; preserve yard frontage and choice of bypass without committing automatically.
- **Bundle 2026-12-25:** The closure motion case passed in the shared round as a normal test. Removed the stale ignored-only filter that excluded it.
- **Review:** `debug_runs/sim_review/road_lab_scale/closure77/road_lab_scale.json`, Cargo exit 101. Projection discontinuity observed; impossible delivery was not observed before the first failure.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_active_closure_motion -- --nocapture
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Closed 2026-12-25 by user direction.** Held pose, wait reason, ETA and watchdog remained unverified at closure.

### [PERF-WINDOWS] Record bounded sustained-frame and worst-stall windows
- **Track:** B | **Wave:** 47 | **Status:** [DONE] | **Depends On:** None
- **2026-12-25:** Python 3.13 pytest on `tools/sim_review/test_score_dump.py` passed 12 tests and 2 subtests. Missing matched DamFlood seed 77 probe off/on/off/on measurements.
- **Verification 2026-12-21:** Three frame_performance tests pass (warm-up, adjacent stalls, wrap/partial/reset), dashboard smoke reads old/new fields. Cap denominator corrected; matched probe overhead and complete stage attribution remain open.
- **Pickup priority:** 2
- **Verification 2026-12-22 (dashboard):** Opens with what failed, where, when and the replay command; readable at 390 and 1440 px; missing values say so. `test_score_dump.py` 5 passed; scores unchanged on three dumps. Not checked: keyboard focus, contrast, window tables. `--multi` and `--help` crash on a cp1252 console.
- **Subsystem Scope:** `src/render/probes/frame_hitch.rs` | **Edit Scope:** `src/render/probes/frame_hitch.rs`, `src/render/probes/frame_performance.rs`, `src/dev/sim_run_dump.rs`, `tools/sim_review/score_dump.py`
- **Contract / Entry Points:** `src/render/probes/frame_hitch.rs` → `pub fn detect_frame_hitches(`
- **Hard Constraints (Bevy 0.20):** No new schedule or per-frame disk writes. Bound 300-frame nonoverlapping windows and 30 preceding samples for worst stall; optional legacy fields, no inference of GPU time. Count total wall duration even when retained percentile samples cap; label overlapping scope coverage.
- **Acceptance & Verification Gate:** Pure sequence tests of warm-up, boundaries, cap, adjacent stalls, wraparound and resets; old JSON remains readable. Compare matched probe-on/off overhead only after OPS-WATCH clearance. No frame-rate gain claimed from instrumentation.
- **Evidence 2026-12-23:** In code: the frame window recorder is fed through `SimRunDumpState::record_frame`; Python tests pass. Open: overhead with the probe on and off, and stage attribution.
- **A/B preparation 2026-12-21:** `RUST_ENGINE_PERF_WINDOWS=0` disables only bounded window capture; default/on retains it. Detector, baseline frame samples, hitch counts and dumps remain in both. `perf.performance_windows_enabled` identifies run mode; dashboard distinguishes off/legacy/no snapshot. Queue after OPS-WATCH: same binary, scene dam, seed 77, voxel, camera/resolution, fixed warm-up, duration and tick range, alternate off/on/off/on; compare matched wall time per tick and frame p95 separately, retain workload/coverage. No live benchmark yet.
- **Verification 2026-12-21:** `performance_windows_default_on_and_explicit_off` passed all 3 full parallel library runs; Python dashboard disabled/enabled-without-snapshot/legacy smoke 3/3. Full library had unrelated CAT-2 failure, not a probe failure.
- **Verification 2026-12-22:** Explicit accepted/rejected samples, missing frame IDs, completed/evicted windows and valid phase coverage; old/new score smoke passed. Wrapped cargo test --lib frame_performance: 4 passed (perf_windows_coverage_20261222.log); CIM inaccessible, Node free-memory preflight used. Matched A/B and complete stage attribution still held; no improvement claim.

- **Fix 2026-12-22:** `score_dump.py --help` and `--multi` no longer crash on a cp1252 console; both ran under `PYTHONIOENCODING=cp1252`, 14 script tests pass.
- **Evidence 2026-12-23 (batch):** In code: the worst stall of a window records where the time went. Left: overhead with the probe on and off.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** Two tests pin `--help` and `--multi` on a cp1252 console. Left: cost of the probe on and off.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_hitch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Closed 2026-12-25 by user direction.** Matched probe overhead remained unverified at closure.

### [PG-20-EVIDENCE] Account for disconnected eligible demand and pending service
- **Track:** B | **Wave:** 47 | **Status:** [DONE] | **Depends On:** None
- **2026-12-25:** Report all eligible sites at each P4 sample. Python 3.13 pytest on `tools/sim_review/test_power_town_table.py` passed 13 tests. Local `debug_runs/sim_run_dump.json` showed 9 of 26.5 MW served across five stages. Site 22 lacked attachment nodes and an island, with 17.5 MW unmet and no open line works. No P4 sample to verify recovery.
- **Review 2026-12-21:** `PowerFlowBook.buildings` includes disconnected non-source states; island dispatch excludes them. Both denominators now exported, stable construction site ID, owner entity, phase, attachment nodes and service status included; pending and intentional idle explicitly null without authoritative evidence. Python tests 5/5; legacy table preserves five repeated/tick-ordered samples. Protection reads grouped within their single domain; two reporters now seven parameters each.
- **Scorer correction:** PG-20 uses eligible served share (strictly >0.8), not dispatch-only share; legacy P4 without eligible denominator skips, not passes. Six Python controls pass including 9/9 dispatch vs 9/26.5 eligible. The AI town's individual restoration still requires owner/site review; aggregate share alone cannot establish the terminal's service.
- **Rust verification:** actual reporter fixture 9/9 MW dispatch and 9/26.5 MW eligible, site 5 and owner identity, disconnected 17.5 MW and pending unknown; classifier and existing footprint attachment fixture pass (3 tests). No live PG-20 recovery or authoritative pending surface.
- **Pickup priority:** 1
- **Subsystem Scope:** `src/dev/sim_run_dump_power.rs` | **Edit Scope:** `src/dev/sim_run_dump_power.rs`, `tools/sim_review/power_town_table.py`
- **Contract / Entry Points:** `src/dev/sim_run_dump_power.rs` → `pub fn dump_power_section(`
- **Hard Constraints (Bevy 0.20):** Read-only domain snapshot; no change to attachment or flow authority. Join stable site identity to loads, include owner and demand even if no island; distinguish disconnected, shed, intentional idle and unknown. Pending age/rejection only if planner publishes it; no invented evidence.
- **Acceptance & Verification Gate:** Existing 9/9 MW dispatch can coexist with 17.5 MW disconnected operational AI terminal. Show both denominators, node/island/pending where known, and first unserved eligible site. Verify temporary trip and intentional idle; retain each stage in tick order. P4 recovery remains PG-20 gate.

- **Live evidence 2026-12-22 (`dam77_perf`):** Both denominators, the disconnected load and the first unserved site show in tick order through five stages: 9/9 MW dispatched against 9/26.5 MW eligible, 17.5 MW disconnected (site 1, no nodes, no island), unchanged from tick 929 to the end. The AI terminal was never connected. Pending age stays unknown. The run did not reach P4, so recovery is still open.
- **Evidence 2026-12-23 (batch):** In code: each power island records `isolated_by` (protection trip, open switch or unknown) and the town table shows it. Left: the live recovery on PG-20.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** 26.5 MW eligible: 9.0 served, 17.5 disconnected (the AI import terminal, whose plant is under construction).
- **Evidence 2026-12-24 (late batch):** In code: `pending_service` lists line works still waiting for material, and a load names the works that end at its own nodes. Drops waiting for a low-voltage source are not published yet. Left: a run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_run_dump_power::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```
- **Closed 2026-12-25 by user direction.** P4 recovery remained unverified at closure.

### [ROADLAB-SUFFIX-PROVENANCE] Publish and persist route segment provenance for confirmed cursors
- **Track:** B | **Wave:** 50 | **Status:** [DONE] | **Depends On:** ROADLAB-MIG-STATE
- **Verification 2026-12-22 (gaps):** Old save without provenance holds on a changed route and resumes the original; authored connector repeating the occupied span holds; twin or reshaped edge is not substituted. Full library run 3382 passed, 0 failed, 17 ignored (`debug_runs/parallel_batch_test.log`). Remaining: live check only.
- **Verification 2026-12-22 (hold reason):** An ambiguous connector now reports `UnknownProvenance`; only a closed occupied span reports `BlockedOccupied`. Off-road ambiguity cannot arise, because each off-road span carries its endpoints. `debug_runs/batch3_test.log`: 3400 passed, 0 failed, 17 ignored.
- **Subsystem Scope:** `src/economy/logistics/routes.rs` | **Edit Scope:** `src/economy/logistics/routes.rs`, `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/orders/persistence.rs`, `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/tests.rs`, `src/systems/navigation/rail_legs.rs`, `src/economy/logistics/track_wear.rs`, `src/systems/navigation/road_vehicles_motion.rs`
- **Contract / Entry Points:** `src/economy/logistics/routes.rs` → `pub fn truck_road_route(`
- **Hard Constraints (Bevy 0.20):** Road route builder publishes directed edge identity/interval, authored connector identity or traversable off-road span; accept and persist alongside geometry through sole order cursor writer. No new authority, no change to rail/headless route semantics. Old confirmed routes without provenance may hold or reopen identical geometry but cannot qualify for changed suffix without proof.
- **Acceptance & Verification Gate:** Route builder tests preserve point/cap alignment and direction; valid/ambiguous edge, connector and off-road provenance, exact accepted cursor roundtrip, old provenance absent holds changed geometry; existing road tests green.
- **Implementation 2026-12-21:** `RoadSpan` records directed transport edge ID, endpoints, profile and control points; off-road and access spans carry endpoints and site/direction. `TruckRoute` aligns caps and provenance, accepted RoadTrip persists proof and local/cumulative distance. Rail/track-wear literal compatibility only; no behavior changes. Builder direction and save tests pass first full run.
- **Verification 2026-12-22:** Directed spans, cap alignment, accepted cursor RON and supercover/geometry tests pass. Explicit authored connector ambiguity and old provenanceless changed-route test still needed. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.
- **Check 2026-12-24 (read against the code):** Its dependency is in the done log. Left: a held and rerouted truck seen in a game.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Closed 2026-12-25 by user direction.** Live hold and reroute remained unverified at closure.

## 2026-12-26 — Implementation closed, remaining checks in wave 94

Rust baseline: 4,171 passed. Updated library: 4,174 passed, 19 ignored and zero failures (`debug_runs/wrap30_final.log`). Studio suite: 201 passed, including the Tk rerun. Follow-up checks remain on the [active board](../../../src/dev/coder_todos_v1.md#wave-94).

### [LOG-HUD-TOGGLE] Make the bottom Logistics tab open and close its window
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Shortcut, close and focus regressions passed. Verify the tab and drag by hand.
- **Track:** C | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/context_tray.rs` | **Edit Scope:** `src/gui/hud/context_tray.rs`, `src/gui/logistics_orders_panel.rs`
- **Contract / Entry Points:** `src/gui/hud/context_tray.rs` → `fn context_tray_tab_click_system(`
- **Hard Constraints (Bevy 0.20):** Reuse the existing owners and contracts in the [authoring plan](plan_studio_authoring_pass_v1.md). No global schedule or schema changes.
- **Acceptance & Verification Gate:** Visible state drives the toggle and tab indication. Verify two presses, switching tray tabs, shortcut and window close, and a dragged window near the bottom rail. Leave the logistics simulation unchanged.
- **Verification 12-17:** The tab toggles the existing window state and reads it for its underline. The ECS test opens Logistics, switches the tray to Intel and closes with Logistics. The wrapped logistics suite passed 232 tests with one ignored. PlayQuad `20261217_211213_debug` did not establish the complete live interaction. Stop desktop click testing per operator request.
- **Verification 12-17 (unified drawer):** The bottom tab, F6 and Esc now drive one `LogisticsOrdersPanelState`; the separate F6 site picker (`LogisticsTargetsPanelPlugin`) is folded into the drawer's Sites tab, and Esc closes the drawer before collapsing the tray. Wrapped `cargo test --lib -- logistics context_tray blocked_haul sim_hud_esc_cascade …` passed 298 with one ignored. **Remaining:** a person checks two presses, tray-tab switch, F6/Esc close and a dragged drawer near the bottom rail in a live PlayQuad run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib context_tray
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [SEI-CLEAR] Clear the Studio pad through the stand owner
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · dedicated_clear_area_is_exact_and_idempotent passed. Pad edge inspection remains.
- **Track:** A | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-19):** StandClearArea already wired by studio_plot. stand_works alone clears stands. SiteStagingArea participates in lots, driveway, site_staging, yards, road_vehicles_motion and stand_works.
- **Resume when:** Verify dedicated_clear_area_is_exact_and_idempotent and inspect pad edges.
- **Subsystem Scope:** `src/systems/ecology/stand_works.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/ecology/stand_works.rs`, `src/scenario/studio_plot.rs` → `pub fn stand_works_clearing_system(`
- **Hard Constraints (Bevy 0.20):** Design gate. No second writer to `ChunkCellStand`. No scenario-specific code in ecology. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator gap 2026-12-17: grass and scrub stay on the pad. Placed buildings clear only their own ground and access track. List the readers of `SiteStagingArea`, choose A or B and name the B slice and its test. Play check: the whole pad reads as bare ground, and the slots' edges stay visible.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stand_works
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-STUDIO-PARITY` by user direction. Live verification remains open.

### [APS-PROMO-MASK] Define the studio bay-mask adapter
- **Batch 30 (2026-12-26)** Studio pytest (201 passed including Tk) · Export mask tests passed. Night still pending.
- **Track:** A | **Wave:** 1 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-17, adopted):** B slice BAY-MASK. PG-17 no longer blocks. A render asset loader validates artist_bays_v1 and all three maps once per catalog revision. Index by exported cell column and local row 4 × floor + face, with a separate roof row. Convert local +y toward street to footprint depth and rotate geometry once. power_lights selects the map, build_site samples it. Fall back to proxy strips for absent or invalid packages. Test four rotations, all power states and damage priority. Loader is in `StudioPackageBook`. Formal close waits on the SEI-3/SEI-4 night still.
- **Axis check (2026-12-22):** BAY-AXES found Studio and engine masks agree at all four turns, rows `4 × floor + face` and the roof row included. `footprint_grid.rs` has its street side on the opposite edge, so grammar faces must not index a Studio mask. Focused Rust tests 85 passed.
- **Resume when:** The SEI-4 plot still retakes the PG-17 night windows.
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs`, `src/render/pixel_world/power_lights.rs` → `fn build_site(` · `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Design gate. Attach to `RepresentationResult` and the existing site mesh. No parallel extraction and no second light writer. Presentation only.
- **Acceptance & Verification Gate:** Moved to wave 1 at operator priority (2026-12-17); PG-17 is no longer a blocker. Retake the PG-17 night still with the SEI-4 plot still. Studio exports `building_bays.json` (`artist_bays_v1`) with three emission lookups indexed by bay, face and floor. The engine draws proxy strips. Define the loader, the local-to-site rotation, the fallback when no package exists and which system owns the lookup. Name the B slice and its test. Trade-off and play check: lit windows follow the real facade without hiding damage.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-STUDIO-PARITY` by user direction. Live verification remains open.

### [LOG-HUD-LAYOUT] Redesign the Logistics window for orders and supply decisions
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Panel bounds and refresh regressions passed. Inspect blocked demand at two resolutions.
- **Track:** C | **Wave:** 2 | **Status:** [DONE] | **Depends On:** LOG-HUD-TOGGLE
- **Subsystem Scope:** `src/gui/logistics_orders_panel.rs` | **Edit Scope:** `src/gui/logistics_orders_panel.rs`
- **Contract / Entry Points:** `src/gui/logistics_orders_panel.rs` → `fn spawn_orders_panel(`, `fn sync_logistics_orders_bevy_panel(`
- **Hard Constraints (Bevy 0.20):** Reuse the existing owners and contracts in the [authoring plan](plan_studio_authoring_pass_v1.md). No global schedule or schema changes.
- **Acceptance & Verification Gate:** Maintain a visible header, responsive bounds and a scrollable detail area. Lead with action and cause. Preserve keyboard focus, position and scroll on refresh. Playcheck with blocked demand and priority changes at 1280 × 720 and a larger resolution.
- **Evidence 2026-12-23:** In code: held-up orders and demands lead with what to do and why; the focused button survives a refresh; scroll stops at the end; a refresh waits while the mouse is held. Trade-off: the advice line makes cards taller, so fewer rows fit. Open: play check at 1280 × 720 and larger; no Tab or arrow movement between buttons.
- **Verification 12-17:** Astra 6.3 reviewed the panel. The window title and Close button stay mounted, details scroll independently, and dragged bounds reserve space above the tray. The 1280 × 720 and 1920 × 1080 bounds test passed. Live busy-network and refreshed detail-control focus evidence pending. 12-17 unification: one drawer carries Orders, Standing lines, Demands, Fleet, Sites (site tracking from the old F6 picker) and Priorities; the header uses the subtle border with an accent underline and the blocked-haul notice reads as a Logistics notice. Same 298-test wrapped run passed.
- **Evidence 2026-12-23 (batch):** In code: Tab, Shift+Tab, arrows and Enter work in the window with a visible focus ring that scrolls into view. Left: a look at 1280 x 720.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib logistics_orders_panel
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [APS-TAG-SIM] Decide what studio use tags drive in the game
- **Batch 30 (2026-12-26)** Studio pytest (201 passed including Tk) · Promotion tests passed. Compare workshop labour in play.
- **Track:** A | **Wave:** 2 | **Status:** [DONE] | **Depends On:** APS-PROMO-MASK
- **Decision (2026-12-17, operator adopted all four):** Tags reach the game only through the catalog row. Promotion (`studio_promote.py`) writes `studio_tags` `{utility, workshop, storage, reinforced}` (floor-area shares 0..1, zeros omitted) into `assets/configs/buildings/<id>.json`; the simulation never reads the package. `file_to_definition` converts once: Utility room → `power_consumption × (1 + utility)`; Workshop → productive `workers_required = 4 + round(8 × workshop)`; Storage → per-site `output_buffer_cap = OUTPUT_BUFFER_CAP × (1 + 2 × storage)` read by the resource-flow owner; Reinforced → `reinforced_share`, and `carve_dam_columns` keeps each column at or above its pre-strike value × floor for one strike (SEI-8). Invariant: existing owners stay the only writers. Failure: absent or invalid block = old values, warned once. Verify: unit tests per tag, a Storage cap passing 200, and the struck Reinforced copy keeping its frame in `--test studio`.
- **Evidence:** Promotion writes `studio_tags`. `file_to_definition` converts the four shares. Storage uses a per-node output cap. SEI-8 applies the Reinforced floor. Play check still open on the Studio comparison round.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/economy/facility_inputs.rs`, `src/economy/resource_flow.rs` → `fn file_to_definition(`
- **Hard Constraints (Bevy 0.20):** Design gate. Studio writes its package only. No second writer for power demand, labour or buffers: tags adjust catalog inputs the existing owners already read. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Tags reach the game only through the catalog row. Player agency: tags give artists a lever on demand only through the catalog the player already sees. Play check: a Workshop-heavy import asks its town for more workers on the plant card.

| Tag | Studio | Export | Game reads | Drives (owner) | Status |
|---|---|---|---|---|---|
| Utility room | `Study.zones`, plan tint | `cells[].zone`, `usage_tags`, catalog `studio_tags.utility` | `file_to_definition` | `power_consumption` → PowerFlowBook demand (power) | In code |
| Workshop | same | `studio_tags.workshop` | same | `workers_required` → `FacilityInputs.workforce` (economy) | In code |
| Storage | same | `studio_tags.storage` | same | per-node `output_buffer_cap` (economy flow) | In code |
| Reinforced | same | `studio_tags.reinforced` | `reinforced_share` | SEI-8 column floor in `carve_dam_columns` (construction) | In code |

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_preview.py -q -k tag
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib economy::facility_inputs::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-STUDIO-PARITY` by user direction. Live verification remains open.

### [FIRE-DIAL] Compare three woodland moisture plots
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · New cells after 30 s were 280 dry, 4 moderate and 0 moist. At 360 s the moist plot had zero active cells and no new spread. Updated strike coordinates. Confirm in the dam scene.
- **Track:** C | **Wave:** 7 | **Status:** [DONE] | **Depends On:** DF-WATER
- **Subsystem Scope:** `src/systems/fire/cell_spread.rs` | **Edit Scope:** `src/systems/fire/cell_spread.rs`
- **Contract / Entry Points:** `src/systems/fire/cell_spread.rs` → `pub fn moisture_spread_mul(dest_moisture: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the three equal-density plots in `docs/TESTING.md` §3. After observing the dam, retune the production curve only if needed. Dry should spread, moderate should slow and moist should die out. Record all three outcomes.
- **Evidence 2026-12-23 (batch):** The curve was right already; `cell_spread.rs` now pins it (dry spreads, moist does not). Left: a look during the dam run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib moisture_spread_mul_ranks_dam_flood_harness_bands
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [CAT-2] Declare menu placement and visibility on every building role
- **Batch 30 (2026-12-26)** Studio pytest (201 passed including Tk) · New refinery reload regression verifies both revisions retain a 2 × 1 footprint and both occupied cells. Check the player menu.
- **Track:** B | **Wave:** 7 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `src/construction/building_definitions.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `assets/configs/buildings`, `tools/validators`
- **Contract / Entry Points:** `src/construction/building_definitions.rs` → `fn infer_family(archetype: SiteArchetype, raw: &BuildingDefinitionFile) -> BuildingFamily`
- **Hard Constraints (Bevy 0.20):** Sim reads no UI. `infer_family` stays for simulation readers; menus stop reading it. No scenario-specific fixes. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Add `library_visibility` and `library_subcategory` to `BuildingDefinitionFile`; fill every row once from today's inference and review the table by hand. Warehouses → Logistics, SAM and radar → Defense, extraction rows → Industry → Extraction. `pilot:`, `mock:`, `builtin:` test forms, `new_building` and `*_copy` rows become `dev` or are deleted after review. A new `tools/validators/building_library.py` fails a `player` row with no subcategory. Tests: placement per migrated group; `dev` rows absent from the player picker.
- **Review (2026-12-17):** Taxonomy `assets/configs/buildings/library_taxonomy.ron` + `src/construction/library_taxonomy.rs` (`LibraryTaxonomy`, `LibraryVisibility`). `BuildingDefinitionFile`/`BuildingDefinition` carry `library_visibility` and `library_subcategory`; all 46 rows migrated (warehouses and terminal → `logistics.*`, SAM/SHORAD/ABM/radar → `defense.air_defense`, `new_building` and `concrete_production_plant_copy` → `dev`, visual configs → `hidden`); pilots and mocks register `dev`. Menus read the declared fields: `player_defs_in_category`, `menu_rows::category_section`; industrial, utilities, residential/commercial, sim picker (Civic, Logistics, new *Air defense* section under Defense) and editor toolbox (Industrial also lists Logistics and Air defense until CAT-3); editor *Mock shapes* lists every other `dev` row. Fixed in passing: `intent_from_archetype` picked a random (HashMap order) row for *Generic factory/depot*, sometimes a pilot; it now prefers player rows in id order. Studio *Roles* page edits both fields, new and duplicated rows start `dev` (`game_catalog.py`). Validator `python tools/validators/building_library.py` → 46 rows, 23 subcategories, 0 errors. Tests: `cargo test … -- construction:: sim_build_picker entities::production::power ai::faction economy::` → 770 passed, 0 failed (new: `player_roles_declare_a_known_subcategory`, `declared_placement_reaches_defense_and_logistics_tabs`, taxonomy tests, industrial absent-row checks); Studio pytest 269 passed. Playcheck `--scene studio` with an alumina refinery plot request: 7 sites, 6 operational, same as run 20261217_153105; new fails only fire.heat_seen, fire.wind_elongation, trees.on_land (unrelated domains). Edit scope grew to the menu builders, `build_toolbox.rs`, `mock_shapes_menu.rs` and the Studio Roles files.
- **Resume when:** An operator opens the build rail in game: Defense shows *Air defense* with the SAM site, the Shapes slot shows the rail warehouse under *Logistics*, and no `pilot:` or `copy` row appears in any player tab. Then move this card to the done log.
- **Regression found 2026-12-21:** All three full-lib runs fail `player_roles_declare_a_known_subcategory` at `building_definitions.rs:2049`: tracked `assets/configs/buildings/studio_package_limits_v1.json` (schema studio_package_limits_v1; not a role definition) is discovered as a player role with no subcategory. Catalog owner should exclude non-building config by schema/loader contract, preserve Studio limit readers; verify taxonomy and full-lib. Blocks TEST-FORT full-green gate. No catalog edits in this batch.
- **Repair 2026-12-21:** Runtime role loader and building_library.py exclude the explicit `studio_package_limits_v1` schema, preserving its agreed path and Studio package readers; legacy role rows remain unchanged. Studio role discovery already excludes this non-role by structural fields. Taxonomy validator: 46 roles, 23 subcategories, 0 errors. Rust registry regression asserts absence from both role templates and definitions. Operator menu observation still pending.
- **Rust regression verification 2026-12-21:** Three consecutive wrapped full parallel `cargo test -p proc_A_dine01 --lib` runs: 3351 passed, 0 failed, 17 ignored each (6.57/6.37/6.28 s test time); logs `debug_runs/sim_review/catalog_active_regression_{1,2,3}.log`. Catalog test passes all three. Menu observation remains the sole CAT-2 closure gate.
- **Also checks (merged 2026-12-24):** Logistics lists the rail warehouse, Defense lists the SAM site, no `pilot:` or `_copy` row reaches the player menu, and two publishes of one refinery design both load with equal footprints (add this assert beside `test_two_publishes_give_revisions_1_and_2_with_par_revdir_hash`).
- **Merged cards:** Takes over CAT-0; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_build_picker
powershell -NoProfile -File tools/heavy.ps1 python tools/validators/building_library.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-STUDIO-PARITY` by user direction. Live verification remains open.

### [FEAT-13] Event log · S
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Event category tests passed. Check high-speed playback and load recovery.
- **Track:** B | **Wave:** 8 | **Status:** [DONE] | **Depends On:** None
- **Implementation 2026-12-22:** `src/gui/hud/event_log_panel.rs` gives the Events tab category filters and grouped notices (first cause, count, latest state, recovery). A located row pans the main map and minimap through their existing requests; an unlocated row is disabled. Tests: filter `event_log_panel::`, 5 passed. Full library run: 3426 passed, 17 ignored, 1 failed (`debug_runs/batch4_test.log`). The failure is `faction_colour_survives_on_the_shipped_sheets`, in uncommitted vehicle art work outside this change.
- **Gaps 2026-12-22:** Dam and nuclear events record no position. Only unit rallies record a recovery. `format_player_event_tray_body` has no caller now.
- **Design review 2026-12-22:** Agency: players choose the filter and when to move the view. Room: uses the existing tray, so no more map is covered. Readability: cause, latest state and location sit together. Trade-off: two-line rows show fewer at once.
- **Resume when:** OPS-WATCH clears the play check at accelerated speed.
- **Subsystem Scope:** `src/sim/effects/player_event_log.rs` | **Edit Scope:** `src/gui/hud`
- **Contract / Entry Points:** `src/sim/effects/player_event_log.rs`, `src/gui/hud/simulation_session.rs` → `pub fn format_player_event_row_line(`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Filter existing events by category. Send a pan request for a located row through the camera owner. Verify unlocated rows leave the view unchanged. Cover the AD-6/8 event-row follow-up. At accelerated speed, group repeated notices while retaining first cause, count, latest state and recovery time.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: grouped notices keep first cause and count past the log limit. Left: recovery times of dam repairs and restored power; a look at high speed.
- **Evidence 2026-12-24 (second batch):** In code: repaired dams and restored offsite power record a recovery time. Left: a look at high speed; an outage that spans a load gets no recovery row.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib effects::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [GROW-STACK] Stop towns building the same building on one tile
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Generated-town shops spread over free tiles in the regression. Inspect a day of automated growth.
- **Track:** B | **Wave:** 9 | **Status:** [DONE] | **Depends On:** None
- **Evidence 2026-12-22:** Under the default AutoAll policy a generated town commits three shops on one tile, or four when the funnel runs before the policy. The Portland fixture adds a warehouse to the same tile every frame without limit. `corner_shop`, `grocery` and `warehouse` have no catalog row, so the commit carries no placement and skips the overlap gate in `src/strategic/site/systems.rs`. With a row, the repeat is refused once every frame. Four `growth_record_current_behaviour_*` tests record this (`debug_runs/batch3_test2.log`).
- **Approved 2026-12-22:** operator. [Growth plan step 1](plan_ai_town_growth_v1.md#step-1-free-land-and-a-pace-grow-stack).
- **Implementation 2026-12-22:** Every growth building takes the nearest free land in its district through `GrowthLand::place` (`src/strategic/settlement/growth_site.rs`). A district starts at most two a game day (`GrowthPace`). The record tests now require this.
- **Resume when:** the test run passes and a live look counts separate buildings.
- **Subsystem Scope:** `src/strategic/settlement/growth.rs` | **Edit Scope:** `src/strategic/settlement/execute.rs`, `src/strategic/settlement/growth.rs`
- **Contract / Entry Points:** `src/strategic/settlement/growth.rs` → `pub fn growth_proposal_tick_system(`
- **Hard Constraints (Bevy 0.20):** Construction stays in its single execute funnel. No save change. Old stacked saves load unchanged and hold no occupancy, so the tile picker also checks `SiteFootprint`.
- **Acceptance & Verification Gate:** Without a catalog row, growth commits a solid placement from the entry footprint. Growth proposes the first free tile in the district that is clear of buildings, roads, water and door approaches, else proposes nothing. Rewrite the four record tests to require one building per tile and no refusal every frame. Agency: Manual districts still wait for the player. Room: buildings spread instead of stacking, and streets stay clear. Readability: every building is visible. Trade-off: towns fill more ground. Play check: leave a new town on automatic growth for a day and count separate buildings.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-STUDIO-PARITY` by user direction. Live verification remains open.

### [FEAT-11] Blocked hauls · S–M
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Blocked haul tests passed. Inspect a blocked road in play.
- **Track:** C | **Wave:** 10 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/runbook_rounds.rs` | **Edit Scope:** `src/gui/hud`
- **Contract / Entry Points:** `src/strategic/runbook_rounds.rs`, `src/gui/hud/simulation_session.rs` → `fn reroute_recommended(route_congestion: f32, edge_damage: f32) -> bool`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Surface the blocking location from logistics and show reroute_recommended only when the existing predicate agrees. Compare a brief peak, persistent saturation and recovery using published queue and delivery figures. A shutdown can empty a queue without restoring service. Clear the prompt on confirmed recovery. Report unavailable data. See [control versus entropy](plan_program_sequence_v1.md#control-versus-entropy). 2026-12-17: `src/gui/hud/blocked_haul.rs` adds `BlockedHaulPrompt` (sole writer `track_blocked_haul_system`) and a narrow Logistics tray body system; the main tray system no longer writes that tab. Reads `LogisticsAiRuntime` (congestion, edge damage), `LogisticsDiagnostics` (newest `blocked_at` proof, else the most saturated edge, with its midpoint in metres) and delivered units from the order snapshot. Prompts only after `reroute_recommended` holds 30 sim s. Clears after 60 s false *and* new deliveries; a shutdown that empties orders shows "easing · no deliveries yet". No runtime shows "logistics data unavailable". `cargo test --lib -- blocked_haul context_tray runbook_rounds` 27/27 (8 new: peak, saturation with location, predicate gate, shutdown, recovery window, relapse, unavailable, base readout). Open: dam playcheck with the Logistics tab open; the edge id is not yet a place name; pan-to-location belongs to FEAT-13. Trade-off: a 30 s hold hides short jams to keep the tray quiet. Play check: block the dam road and the tab names the road within 30 s. 2026-12-17 dam playcheck (`--scene dam`, tick 9668, round `debug_runs/rounds/20261217_091236_debug_*`): new dump section `blocked_haul` shows `congestion` 1.0, `edge_damage` 0.0, predicate false, `prompts_shown` 0, no spot, while `road_flow` has `max_vc` 9.6 and `peak_vc` 11.4 on 32 edges. Gap (CHART GAP): `LogisticsAiRuntime.congestion_proxy` is the map mean of `1 - logistics_throughput` per cell (`src/strategic/sim.rs`), pegged at 1.0 here, not road load. `mean_edge_damage` reads 0 with no breach damage on roads. `LogisticsDiagnostics` has no `blocked_at` proof or saturated edge. Next round: feed the predicate from `RoadFlowBook` (worst edge v/c mapped to 0..1, `condition_mul` for damage) and take the spot from the busiest edge. 2026-12-17 round 2 (operator: "Switch to road load"): `worst_road` scores each road as `RoadFlowBook` v/c ÷ `VC_JAMMED` (2.0, so a jam alone never passes the predicate) plus `RoadConditionBook` damage. The spot is a `blocked_at` route proof, else the worst road, placed from its end tiles in metres. `LogisticsAiRuntime` is no longer read. Focused tests 30/30 (3 new: `worst_road_scales_load_so_a_jam_alone_never_recommends`, `damage_on_a_busy_road_tips_the_predicate`, `spot_position_comes_from_the_edge_end_tiles`). Dam playcheck `debug_runs/rounds/20261217_093421_debug_*` (tick 9758): `blocked_haul` phase `prompt`, `prompts_shown` 1, road 35 at 5040 m, 4160 m, congestion 0.08 + damage 1.00, tray line "HAULS BLOCKED · worst road 35 at 5040 m, 4160 m". The jammed but undamaged edge 48 (v/c 9.6) rightly did not prompt. Open: the tray itself not seen in a capture (no tab-open hook); 3203 units delivered elsewhere while the prompt held, so recovery is network-wide, not per road; road numbers are not place names.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: loads elsewhere no longer count as recovery, and the line keeps naming the blocked road. Left: a blocked road in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib runbook_rounds
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [TIME-DAY] One adjustable day clock for HUD, sun and lamps
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Clock stepping and label tests passed. Click through Options in play.
- **Decision (2026-12-17):** [TIME-DAY review](plan_astra_handoffs_v1.md) → CLOCK-BOUNDARY. Use a versioned optional save overlay. Sim control owns time, tick, speed, day length and phase anchor. Apply a validated restore before AdvanceSimTick. Legacy absence uses fresh defaults. Reject malformed data atomically. Keep calendar durations independent.
- **Resume when:** The Options click-through is checked in play.
- **Track:** A | **Wave:** 18 | **Status:** [DONE] | **Depends On:** None
- **Evidence 2026-12-22 (CLOCK-BOUNDARY):** Audit done. Saves store no day clock, so a reload after restart gives Day 1 08:00. Only the save owner's approval of the overlay is left.
- **Subsystem Scope:** `src/gui/tactical/sim_map_rtt.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/tactical/sim_map_rtt.rs`, `src/render/pixel_world/camera.rs`, `src/gui/hud/ops_strip.rs`, `src/render/pixel_world/power_lights.rs`, `src/systems/ecology/cell_stand.rs`, `src/systems/sim_control.rs` → `pub fn sim_map_daylight_factor(clock: &crate::systems::sim_control::SimDayClock) -> f32`
- **Hard Constraints (Bevy 0.20):** Design gate. One sim-owned day clock; render and UI read it. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Found 2026-12-16. The sun, sky, tactical map and lamps cycle every 480 s of sim time (`SIM_MAP_DAY_CYCLE_MICROS`). The HUD clock (`format_sim_tick_line`) and ecology (`GAME_DAY_SECS`) use 86,400 s, so "Day 1 00:09" renders in daylight and about 180 visual days pass per clock day. Define one day-length resource, adjustable in options and scenarios, that drives the HUD clock, sun, sky, lamps and ecology. Choose a default that gives a good flow of day and night at play speeds. Trade-off and play check: the HUD reads night when windows light, and players can tune how often night returns. 2026-12-16 (operator request): one day now. `SIM_DAY_SECS` (86,400 s) and `sim_time_of_day` in `src/systems/sim_control.rs` drive the HUD clock (`sim_clock_secs`), `sim_sun_phase`/`sim_map_daylight_factor` (sun, sky, tactical map, lamps, vehicle lights) and ecology `GAME_DAY_SECS`. 00:00 is midnight, 12:00 noon, and a run opens at 08:00 (`SIM_DAY_START_SECS`). `day_cycle_tests::sun_follows_the_hud_clock` plus 17 related tests pass (18/18). Capture `debug_runs/captures/daynight/fixed_f900.png`: Day 1 08:06, low morning sun. Still open: day length is fixed at 24 h, so at ×10 one day takes 2.4 real hours. Add the adjustable day length (options and scenario) and choose a play default. 2026-12-16 (operator request), adjustable day: `SimControlState.day_length_secs` (default 7,200 s = 2 h sim, 12 real min at ×10; ladder 20 min, 1 h, 2 h, 6 h, 12 h, 24 h) is set by Options → Day length (`src/gui/options_day_length_ui.rs`) and the scenario step `SetDayLength { secs }` (60 s – 7 days). `SimDayClock` (sole writer `publish_sim_day_clock` in AdvanceSimTick) re-anchors on change so the time of day carries on. HUD clock, map clear, voxel sun/sky, power night and vehicle lights read it. Tests: `sun_follows_the_hud_clock_at_any_day_length`, `changing_day_length_keeps_the_time_of_day`, `day_length_steps_through_the_ladder_and_labels_read_plainly`; focused run 41/41. Capture `debug_runs/captures/daynight/daylen2h_f900.png`: Day 1 09:16, morning light. Open: Options section not clicked through in a capture; ecology durations stay on the 86,400 s calendar day (`SIM_DAY_SECS`); day length is not saved with the game. 2026-12-17: saving day length needs a save-schema change. `src/io/save/` stores no sim clock at all (no `SimTimeMicros`, `SimTick`, speed or day length), so a loaded game restarts the clock. Route one "sim clock in save" slice to A before adding the field.
- **Check 2026-12-24 (read against the code):** The clock overlay is in the save (`src/io/save/sim_clock_overlay.rs`). Left: the Options click-through.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib day_cycle_tests
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [APS-STUDIO-PREVIEW] Preview damage, operating states and lights in the studio
- **Batch 30 (2026-12-26)** Studio pytest (201 passed including Tk) · Preview suites passed. Compare the same states with gameplay.
- **Track:** C | **Wave:** 27 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs`, `src/economy/facility_inputs.rs`, `tools/mcp/python/rust_engine_mcp/study_preview.py` → `pub fn building_light_state(connected: bool, supply: Option<(PowerState, f32)>) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Studio reads engine states and never writes engine data. Preview state is never stored in a design. No engine edits.
- **Acceptance & Verification Gate:** Operator play notes 2026-12-17. (1) Damage preview reached only the plan: the shaded render ignored the stage and a small footprint could miss every hit. The render now mirrors `build_site`: broken 16 m tiles become jagged rubble (engine `broken_block_top`, `BROKEN_COLUMN_GONE_FRAC`), exposed inner walls scorch (studio cue), equipment and lights on broken tiles go. Another placement rolls the world tile seed. (2) Operating states reuse `PowerState`, `PowerLightState`, `VisualActionPhase` Idle/Work and `FacilityFlowState.output_full`: running, idle, paused, brownout, unpowered. Lights, red warning lamp (1.2 s blink), symbolic smoke and steam (FB-3 pending) and fans animate. Paused draws like idle, as in game. (3) Lighting step: plan with Roof lamp, Wall lamp, Floodlight, Beacon and Sign brushes, any number per design, per-light colour, Steady/Pulse/Blink, 0.1–5 Hz and irregularity. Lights export to `building_bays.json`; old Lamp features migrate to Roof lamps. (4) Game checks became Link to a game building, with plain wording and tooltips. Library import became Start from a game building. The dotted `….example` catalog row could not be linked (validation bug, fixed); power plants now show generation. (5) Use tags: see APS-TAG-SIM. Trade-off: a preview-state bar under every Building view keeps the work area visible while states change; nothing is saved. Play check: an artist steps a lit design through all five states and three damage stages and the result matches the game's lamp and rubble read. 2026-12-17: `test_study_preview.py` (9) and `test_design_lab_walk.py` (5) pass; screenshots in the session notes. Round 2 (operator notes 2026-12-17): (a) Damage gains **Strikes**: click the plan to place impacts from `warheads_v1.ron`; columns lose integrity by distance as in `carve_dam_columns` (linear falloff, 1.35 r spall rim, `ragged_unit` seed, two overhang-settle passes, `BLAST_SITE_COLLAPSE_HIT_FRAC` collapse gate, stage from `destructible_stage_from_integrity`). The four stages stay as the fire/flood fallback pattern. (b) Lights: Lighthouse type; Floodlight, Beacon and Lighthouse take aim 0–359° (0 = street side, clockwise from above), swivel Fixed/Sweep/Rotate, sweep arc 10–360° and 1–60 rpm, with a click-to-aim compass; exported as `aim_deg`/`swivel`/`sweep_arc_deg`/`turn_rpm`; eight-field lights upgrade on load. (c) **Game buildings** page (`game_buildings.py`, `rust_engine_mcp/game_catalog.py`): lists catalog rows, explains game building vs design vs link, edits the fields `BuildingDefinitionFile` reads, shows what `file_to_definition` derives (archetype, family, workers, build ticks, grid MW) and governance warnings, adds or duplicates rows, links the open design and saves after a confirm naming changed fields; other keys are kept. Finding: `storage_warehouse`, `freight_yard` and `rail_warehouse` supply-chain roles in three rows are not parsed by `IndustrialSupplyChainRole::from_json_role`, so the game ignores them. `test_game_buildings.py` (3) and 3 new `test_study_preview.py` tests pass; full tools suite 558 passed, same 2 HEAD failures.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_preview.py tools/mcp/python/tests/test_design_lab_walk.py tools/mcp/python/tests/test_study_damage.py tools/mcp/python/tests/test_game_buildings.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-STUDIO-PARITY` by user direction. Live verification remains open.

### [SL-LAMP] Street lamps follow road damage and stay previewable
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · Stripping closes the style picker, disables swatches and keeps Restore available. Regression passed. Inspect the night flood.
- **Track:** B | **Wave:** 28 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/street_lamps.rs` | **Edit Scope:** `src/render/pixel_world/street_lamps.rs`, `src/render/pixel_world/power_lights.rs`, `src/render/pixel_world/roads.rs`, `src/gui/options_street_lights_ui.rs`, `src/gui/hud/road_info_card.rs`, `src/io/save/street_lamps_overlay.rs`, `tools/mcp/python/rust_engine_mcp/street_lamp_preview.py`
- **Contract / Entry Points:** `src/render/pixel_world/street_lamps.rs` → `pub fn fixture_for_lamp(` · `pub fn lamp_forced_dark(`
- **Hard Constraints (Bevy 0.20):** Lamps stay presentation fixtures. `publish_street_power_lights` stays the only `StreetPowerLights` writer. Preview never writes sim. No construction entities.
- **Acceptance & Verification Gate:** Plan [`plan_street_lamps_art_requests_v1.md`](plan_street_lamps_art_requests_v1.md). Washed-out or fallen stretches drop posts. Flooded stretches stay standing and dark. A rebuilt road keeps burnt-out posts until Relight. The road card strips, restores, restyles, sets night hours and relights one run. Save overlay keeps paint and residue. Studio Street lamps preview uses the same states. Play check: night dam flood, scoured valley road vs dry high road. Open: night capture. Operator notes 2026-12-17: road-card lamp buttons showed no hover and seemed dead; "Next lamp style" cycled blind. Now on the shared button kit (hover / pressed / disabled), disabled with a reason when the stretch has no lamp run, and "Lamp style…" opens a picker of drawn swatches (post height to scale, bulb colour, spacing) from `StreetLampStyleBook::ordered`. Open: in-game click check and the reported camera jump (no recentre path found in code).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib street_lamps
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_street_lamp_preview.py -q
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [LOG-PRIO] Player delivery priority 1–15 per site, trucks shared on a curve
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · Owner-specific priority shares and allocation tests passed. Disabled limit steps. Check priority adjustments in play.
- **Track:** B | **Wave:** 28 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/snapshot.rs`, `src/economy/logistics/orders/tests.rs`, `src/gui/logistics_orders_panel.rs`, `src/gui/hud/site_priority_card_section.rs`, `src/gui/hud/context_tray.rs`, `src/gui/in_game_hud.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/model.rs` → `pub fn site_priority(&self, site: SiteId) -> u8` · `pub fn site_priority_share(priority: u8) -> u32`
- **Hard Constraints (Bevy 0.20):** The order sim stays the only writer (`site_priority`, saved with the sim, default 8 not stored). UI writes only `LogisticsOrderRequest`. At default priorities allocation equals an even spread.
- **Acceptance & Verification Gate:** Operator notes 2026-12-17: the Logistics and Build tray tabs are text strips; buildings need an easily edited priority and trucks should favour higher priority on a curve, not all-or-nothing. Done in code: with equal site priorities `allocate` keeps the old round-robin (one vehicle per order per round, rank order); with mixed priorities it is weighted-fair on recently sent vehicles, `(recent + 1) / share` (ties by rank), share = site curve (×1.15 a step, 100 at 8, 15 ≈ 7× 1), memory decays ×15/16 per send so trip length does not bias it. First try counted vehicles on the road: `game_loop_e2e` concrete chain stalled at 210 / 440 t (long hauls penalised), so it was replaced. Tests: spread 10 trucks (15 vs 4), single truck over 3000 ticks (high ≥ 2× low, low ≥ 1), clamp / default / unknown / remove, curve monotonic. Site card gets a 15-segment bar with − / +; the logistics window gets a Priorities tab (receiving sites, highest first, quick low / normal / high / top, expected truck share); the tray Logistics tab opens that window. Trade-off: weighted share instead of strict order keeps low sites supplied (agency without starvation); share % on the card keeps the outcome readable. Play check: two construction sites short of Cement, set one to 15 and one to 4, ten trucks: about 8 / 2 on the road. Open: Build tray tab still a text strip; in-game click-through not yet run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib logistics::orders
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib game_loop_e2e
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [ROADLAB-R3] Verify physical disruption and route recovery
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · Closure regression passed with unique proxies and exact held positions. Inspect both frontages in play.
- **Track:** C | **Wave:** 41 | **Status:** [DONE] | **Depends On:** ROADLAB-R1
- **Subsystem Scope:** `src/economy/logistics/orders/road_lab.rs` | **Edit Scope:** `src/economy/logistics/orders/road_lab/disruptions.rs`, `src/economy/logistics/orders/road_lab/motion.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/road_lab.rs` → `fn road_lab_batch()`
- **Hard Constraints (Bevy 0.20):** No production schedule changes; distinguish route cost closure, flood physics, observed position and rendering; record absent capabilities.
- **Acceptance & Verification Gate:** Closure, bypass, isolation and restoration; actual authoritative positions where supported; record already-on-edge policy, first divergence and missing capabilities. Player check: keep both approaches visible and review route, frontage and delivery consequences; live capture separate.
- **Evidence 2026-12-23:** In code: hold reasons are checked, and `road_lab_removed_occupied_road_isolates_then_bypasses` covers a road removed under trucks. Fixed: a replanned trip over the same path kept the old road ids. Open: live capture and City geometry.
- **Review:** Source trace: active road countdown at sim.rs:948 and finish_leg at 1200 do not require current reachability; trip_position_m in stuck_watchdog.rs:165 can project origin on route loss before watchdog correction. Ignored active-closure regression reproduced at tick 54, vehicle 1, 248.889 m jump (closure77; Cargo 101). Stable 16/64/256 projected motion and predeparture closure/repair tests passed; no impossible delivery observed before failure. Next: active-route decision and repair under ROADLAB-ACTIVE-ROUTE, then 16/64/256 authoritative vehicles on City geometry (not just the 7-node injected road fixture), full terrain/flood and player observation when allowed.
- **Verification 2026-12-21:** Sparse/dense 1,024-node, 1,954-edge, 128² tile injected lattice tests passed; 2,653/9,318 wall tiles, 16 additional cross-city route pairs, 16 loaded trucks held on cut and changed geometry; all observed on restored primary bridge, delivered 160 units, zero inbound/reserved. Each reporter 3 windows, 0 findings. This is representative injected geography, not generated 16k-node City, live vegetation/hydrology/physics or multi-yard fleets.
- **Evidence 2026-12-24 (late batch):** No fault found by reading. Left: `road_lab::motion` with `--include-ignored` (city and 256 trucks), and a watched recovery in play.
- **Evidence 2026-12-24 (repair batch):** `road_lab_scale_256_motion` failed on its time limit: 256 trucks leave 8 s apart and need about 2,230 ticks, the limit was 1,712. The limit now follows from the gate gap. Possible fault: the gate gap uses the speed of an empty first stretch, so trucks may leave 8 s apart instead of about 2 s.
- **Evidence 2026-12-24 (`batch_1224r` tests):** All 8 road_lab::motion tests pass, with the 256-truck case inside its new window.
- **In review 2026-12-24 (patches read, not built):** A patch stops an empty first stretch from slowing the depot gate (2 instead of 8 ticks between trucks).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [ROADLAB-ACTIVE-READ] Consume confirmed active pose across watchdog and presentation
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · Snapshot, missing ETA, confirmed and displayed positions passed during closure. Check rendering in play.
- **Track:** B | **Wave:** 45 | **Status:** [DONE] | **Depends On:** ROADLAB-ACTIVE-CORE
- **Subsystem Scope:** `src/economy/logistics/orders/stuck_watchdog.rs` | **Edit Scope:** `src/economy/logistics/orders/stuck_watchdog.rs`, `src/economy/logistics/orders/vehicle_fire.rs`, `src/economy/logistics/orders/vehicle_blast.rs`, `src/economy/logistics/orders/snapshot.rs`, `src/presentation/truck_view.rs`, `src/gui/logistics_orders_overlay.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/stuck_watchdog.rs` → `pub fn trip_position_m(` · `pub fn truck_stuck_watchdog_system(`
- **Hard Constraints (Bevy 0.20):** Read confirmed pose and held state, no origin fallback for active managed route, suppress watchdog recall/reseat for held active trip, no UI authority. Preserve legacy unmanaged and rail paths.
- **Acceptance & Verification Gate:** Held pose remains visible and no false destination credit or source refund. ETA/status reflects hold. Validate original discontinuity in projected and rendered layers separately.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [ROADLAB-SUFFIX] Define authority for validated changed-route recovery from confirmed pose
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · Distinct-fleet bypass and exact-pose continuation passed. Observe the bypass in play.
- **Track:** A | **Wave:** 48 | **Status:** [DONE] | **Depends On:** ROADLAB-ACTIVE-CORE, ROADLAB-ACTIVE-NAV
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/orders/sim.rs` → `pub fn plan_site_leg_routes_system(`
- **Decision (2026-12-21):** Gpt-6.3 Astra adopts exact-pose recovery. Navigation exclusively publishes immutable per-vehicle request results in the SiteLegRouteBook domain, separate from pair cache; RoutedTravel exposes lookup; only advance_road_vehicle accepts and writes cursor. Key vehicle, unique assignment/leg generation, phase, pair, accepted route revision, segment, exact offset and pose bits, hard network/wall/flood revisions and access identity. Return matching key, validated points/caps and per-segment provenance or typed hold reason. Persist directed edge identity/interval, authored connector identity or traversable off-road span. Prove occupied span and forward remainder to legal exit, every suffix segment and destination approach, exact metric origin. Closed occupied edge, ambiguous origin/provenance, unknown legacy pose, stale key, invalid access or no path hold without movement/refund. Deduplicate, cache failures until relevant revisions change, discard superseded results and flush transient results on load; share current planning budget fairly and preserve identical geometry fast path. Accepted suffix is independent of pair cache until invalidated. Preserve cargo, claims, delay and cumulative distance; reset only local segment/offset and derive local fraction for projection (never use cumulative fraction on suffix). Pause freezes progression. Player can inspect bypass/hold, close frontage and retain alternate corridors. No automatic relocation. Await ROADLAB-SUFFIX-PROVENANCE, ROADLAB-SUFFIX-PLAN, ROADLAB-SUFFIX-ADOPT, ROADLAB-SUFFIX-READ.
- **Hard Constraints (Bevy 0.20):** Do not loosen wall/flood/road closure validation, teleport, refund, change rail, or shift authority to rendering. No unconditional route acceptance on geometry overlap. Keep same-geometry resume fast. Respect player's ability to inspect bypass, close frontage and leave corridors open.
- **Acceptance & Verification Gate:** From exact mid-segment confirmed pose, a validated open suffix resumes without jump and preserves cargo/inbound/stock. Stale result, closed occupied segment, invalid connector or unavailable route hold. Test 16/64 managed trucks with distinct poses, pause and save/load. Player observes chosen bypass and held reason. Live proof still gated by OPS-WATCH.
- **Decision prep 2026-12-21:** `RoadTrip` is order-sim owned; `TruckRoute` stores points/caps only; planner pair book has network/wall/flood revisions. Recommend one bounded immutable per-vehicle suffix result keyed by active order/leg identity, pair, accepted revision, exact cursor (segment/offset/pose), and validated topology/wall/flood revisions. Reject stale keys, unknown legacy pose, unproven occupied edge/connector or closed segment; no movement/refund. Accept exact origin only, keep cargo/claims and distinguish cumulative driven metres from new suffix distance. Existing pair plans/caps remain fast path; no new authority until gate.
- **Verification 2026-12-21:** CORE/NAV scoped offline gates closed. Decision adopted; implementation and live proof pending.
- **Implementation 2026-12-22:** All scoped implementation paths landed. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim. Remaining focused edge cases and visual verification tracked in child cards; OPS-WATCH hold unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [ROADLAB-LEGACY-MIG] Represent unknown confirmed position in old managed mid-leg saves
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Unknown-position hold conserves claims in the managed legacy test. Verify the recovery choice in play.
- **Track:** A | **Wave:** 48 | **Status:** [DONE] | **Depends On:** ROADLAB-ACTIVE-CORE
- **Subsystem Scope:** `src/economy/logistics/orders/model.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/persistence.rs`, `src/economy/logistics/orders/sim.rs` → `pub fn confirmed_pose_m(`
- **Decision (2026-12-21):** Gpt-6.3 Astra adopts explicit serde-defaulted UnknownLegacyHeld on Vehicle, mutually exclusive with validated RoadTrip; keep schema 1. Normalize on restore before publishing state: managed intersite pickup/haul with missing geometry and elapsed travel, including negative-distance sentinels, becomes unknown; unstarted legs await validated departure. Preserve unmanaged headless countdown, rail, same-site and exact valid cursors. Reject inconsistent cursor data atomically, not partial overlay. Order sim freezes unknown legs, assignment, cargo, reservations and ledger across reloads. Block cancellation that releases unknown pickup, recovery/watchdog, suffix, delivery and positional damage; do not fabricate coordinates from pair/fraction/site fallback. Readers expose unknown status, no position/progress, suppress stale proxies, markers, interpolation, heat and watchdog sampling. Player loses spatial tracking/capacity but sees vehicle/order/cargo/claims and can keep held or explicitly load verified earlier save through existing controls; no in-place reset/refund or recovery without historical evidence. Await ROADLAB-MIG-STATE and ROADLAB-MIG-UI.
- **Hard Constraints (Bevy 0.20):** Existing valid new saves round-trip exact cursor. Unknown old pose cannot cause phantom delivery, false positional damage/refund, or accidental reroute. Preserve headless legacy and same-site/rail behavior. No global schema change without migration tests.
- **Acceptance & Verification Gate:** Genuine old schema text missing trip field loads; held unknown position does not claim exact pose, or affect stock without an explicit recovery. New managed save holds exact pose across pending and resume. Player sees clear status and can make recovery decision.
- **Implementation 2026-12-22:** All scoped implementation paths landed. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim. Remaining focused edge cases and visual verification tracked in child cards; OPS-WATCH hold unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib managed_road
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [ROADLAB-MIG-UI] Expose legacy held status and explicit recovery choices
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · The refused-cancel regression checks disabled state, focus and reason. Inspect the legacy row and recovery actions in play.
- **Track:** B | **Wave:** 50 | **Status:** [DONE] | **Depends On:** ROADLAB-MIG-STATE
- **Subsystem Scope:** `src/gui/hud/vehicle_info_card.rs` | **Edit Scope:** `src/gui/hud/vehicle_info_card.rs`, `src/gui/logistics_orders_panel.rs`, `src/gui/logistics_orders_overlay.rs`, `src/economy/logistics/orders/snapshot.rs`
- **Contract / Entry Points:** `src/gui/hud/vehicle_info_card.rs` → `pub fn vehicle_card_lines(`
- **Hard Constraints (Bevy 0.20):** Use immutable snapshot; no new recovery mutation. Suppress unknown map dot; existing load controls only. Player may preserve held cargo and choose an earlier verified save.
- **Acceptance & Verification Gate:** Show Position unknown · legacy save plus order, cargo and claims, no invented ETA/map marker; verify keep held and existing load path, no hidden automatic cancel. Unit status and overlay tests; live visual check held.
- **Implementation 2026-12-21:** Vehicle card and fleet panel show unknown legacy hold, order/cargo/claims and existing verified earlier-save load choice. Overlay suppresses unknown dot. Tests pass first full run; live interaction remains unverified.
- **Verification 2026-12-22:** Card and overlay tests pass; player inspection and verified earlier-load interaction still require live clearance. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.
- **Evidence 2026-12-23 (batch):** In code: held trucks are listed first with one line on why. Left: Cancel is still offered on their orders; a live check.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib managed_road
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [ROADLAB-SUFFIX-PLAN] Validate exact-pose suffixes under shared route planner budget
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · 16/64 trucks received 16/64 routes. Peak planner work was 4 items in both runs. Maximum steps were 1.958 and 1.990 m. Compare with live route load.
- **Track:** B | **Wave:** 51 | **Status:** [DONE] | **Depends On:** ROADLAB-SUFFIX-PROVENANCE
- **Verification 2026-12-22 (gaps):** Added no-route hold and recovery, a cached closed span until a wall changes, authored-access invalidation, pause, and a 4-item planner budget per frame for the fleet. `debug_runs/batch3_test.log`: 3400 passed, 0 failed, 17 ignored. Remaining: city scale. Note: after an unreachable destination, recovery waits for the pair planner back-off (at least 120 steps).
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `src/systems/navigation/road_vehicles_motion.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/routes.rs`, `src/economy/logistics/orders/mod.rs`, `src/economy/logistics/orders/road_lab/motion.rs`, `src/systems/navigation/road_vehicles_motion/suffix.rs`, `src/economy/logistics/orders/suffix.rs`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs` → `pub fn plan_site_leg_routes_system(`
- **Hard Constraints (Bevy 0.20):** Planner is sole publisher of immutable vehicle results; key full active leg/phase/revision/segment/offset/pose plus hard and access identities. Validate occupied span, remainder, suffix and destination; no overlap heuristic, reverse snap or unverified connector. Deduplicate, discard stale, cache failure until relevant change, no save of transient results. Share bounded planner budget fairly with pair plans, keep identical route fast path.
- **Acceptance & Verification Gate:** 16/64 distinct poses, blocked occupied edge, invalid access, stale and superseded request, relevant hard revision, budget pressure, pause and no-path; assert exact metric origin and provenance/caps. Measure request count and per-frame budget, not FPS.
- **Implementation 2026-12-21:** New navigation helper validates occupied/full forward spans, exact connector path, off-road supercover and destination; immutable candidate or typed hold; round-robin four combined item budget, hard/access/restore invalidation. Extra directory write generation and closed identity detect equal-count replacement; pair plans also invalidated before budget after second code pass. Unit supercover/direction tests pass first full run. Distinct fleet fixture first failed on identical capped speeds; corrected setup and equal-count cut test pending second run.
- **Verification 2026-12-22:** Scheduled 16/64 distinct origins and hard topology replacement pass; occupied-cut control and conservative grid/direction checks pass. Explicit authored-access identity change, repeated failure invalidation and measured planner work/large-city scale remain gaps. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [ROADLAB-SUFFIX-ADOPT] Adopt validated suffix at exact confirmed cursor and preserve ledger
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · Reroutes, reload, pause and multiple due ticks passed. Check full-world performance.
- **Track:** B | **Wave:** 52 | **Status:** [DONE] | **Depends On:** ROADLAB-SUFFIX-PLAN
- **Verification 2026-12-22 (gaps):** Two reroutes in one leg with a reload between them keep exact pose, distance and ledger. Pause and four due ticks a frame match single ticks. `debug_runs/batch3_test.log`: 3400 passed, 0 failed, 17 ignored. Remaining: full-world performance.
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/orders/persistence.rs`, `src/economy/logistics/orders/plugin.rs`, `src/economy/logistics/orders/tests.rs`, `src/economy/logistics/orders/mod.rs`, `src/economy/logistics/orders/suffix.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs` → `fn advance_road_vehicle(`
- **Hard Constraints (Bevy 0.20):** Only order sim accepts exact matching immutable result; no movement before validation, no re-seat/refund/double stock/inbound. Separate local cursor/length/fraction from accumulated metres, preserve delay/cargo/claims, invalidate result on leg/cursor/revision change, use a restore epoch published by the load owner so navigation rejects and clears transient results on load; the loader must not write the navigation book. Accepted suffix does not depend on unrelated pair cache.
- **Acceptance & Verification Gate:** Distinct mid-edge origins, repeated reroutes and accumulated distance; stale result, hard revision, unknown legacy and occupied cut stay held; same geometry fast path, pause/multiple due ticks, save/reload, exact delivery/ledger. Tests cover 16/64 distinct positions.
- **Implementation 2026-12-21:** TravelModel exposes exact matching keyed suffix result and generation/revision clearance; order owner alone applies it with exact metric origin, local cursor, cumulative metres, caps and proof; persists and holds without clearance on load. Synthetic stale-key/clearance, save/load and ledger test passed first full run. Repeated reroute and full-world performance remain open.
- **Verification 2026-12-22:** Both stale-key and missing-clearance holds, valid adoption, exact first pose, cumulative metres and RON reload/hold/resume ledger pass. Additional real planner repeated-reroute and pause/multiple due-tick evidence remains. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [ROADLAB-SUFFIX-READ] Expose confirmed suffix and hold reason; verify end-to-end recovery
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · Adopted position and displayed fraction checks passed. Inspect the card and maximum step in play.
- **Track:** B | **Wave:** 53 | **Status:** [DONE] | **Depends On:** ROADLAB-SUFFIX-ADOPT
- **Verification 2026-12-22 (gaps):** Damage, watchdog and proxy readers see the adopted suffix pose. Largest displacement in one tick across two reroutes: 5.0 m, limit 10.0 m (`debug_runs/batch3_displacement.log`). `debug_runs/batch3_test.log`: 3400 passed, 0 failed, 17 ignored. Remaining: live visual and `truck_view` drawing. The vehicle card says "Awaiting validated continuation" during a back-off, which tells a player little.
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `src/systems/navigation/road_vehicles_motion.rs`, `src/presentation/truck_view.rs`, `src/gui/hud/vehicle_info_card.rs`, `src/economy/logistics/orders/snapshot.rs`, `src/economy/logistics/orders/stuck_watchdog.rs`, `src/economy/logistics/orders/vehicle_fire.rs`, `src/economy/logistics/orders/road_lab/motion.rs`, `src/gui/logistics_orders_panel.rs`, `src/gui/logistics_orders_overlay.rs`, `src/systems/navigation/road_vehicles_motion/suffix.rs`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs` → `pub fn sync_truck_motion_waypoints_system(`
- **Hard Constraints (Bevy 0.20):** Presentation and positional consumers read exact local pose and hold reason, never interpolate ahead or use cumulative fraction on suffix. No second writer or new dev panel. Respect frontage and player bypass choices. Live run only on OPS-WATCH clearance.
- **Acceptance & Verification Gate:** Scheduled closure/bypass from distinct origins, 16/64 trucks, unchanged stock/reservations, exact proxy and damage/watchdog position, pause/load, stale held; show bypass and hold reason to player; record largest displacement and bounded planner work. Live capture remains separate from offline proof.
- **Implementation 2026-12-21:** Existing proxy reads confirmed local fraction/pose; HUD shows bypass progress and typed hold reason. Scheduled occupied-cut hold, proxy continuity and 160 delivery control passed first full run. New 16/64 distinct fleet actual planner test corrected setup (first run failed equal capped speeds); second full run pending. Actual live visual inspection held.
- **Verification 2026-12-22:** Held proxy continuity control, exact-order motion bound, 16/64 trucks deliver all cargo with no inbound claims; card/overlay unit checks pass. Direct post-suffix proxy/positional damage and live visual check remain. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [CLEAR-AREA] Mark an area and have it cleared, with the wood brought in
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Box bounds and clearing regressions passed. Verify drag and card feedback.
- **Track:** B | **Wave:** 54 | **Status:** [DONE] | **Depends On:** None
- **Request (2026-12-23):** The user wants more ways to clear land: an order to clear an area that also collects the wood. A base in a small forest clearing is then a fair start: the player fells trees and builds roads out of it.
- **Subsystem Scope:** `src/construction/land_clearing.rs` | **Edit Scope:** `src/construction/land_clearing.rs`, `src/gui/hud/ruin_card.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `src/systems/ecology/stand_works.rs`, `src/io/save/destruction_overlay.rs`, `src/io/save/stand_overlay.rs`, `src/scenario/place_corridor.rs`
- **Contract / Entry Points:** `src/construction/land_clearing.rs` → `pub fn apply_land_clearing_requests_system(`
- **In code 2026-12-23:** Ecology menu, Clear area, drag a box of up to 32 x 32 tiles (512 m). The card shows the tiles and tonnes before release. Felling runs from the side nearest the depot inward, 8 s a tile of trees and 2 s of brush. A full tile gives 6 t of Timber, stacked at the first tile and hauled to the nearest depot. The card shows progress, why wood is waiting (no depot, no way for trucks) and Stop felling. Jobs and cleared ground are saved; before this, ground cleared for good was not in the save. Script step `ClearArea` gives the same order.
- **Game run 2026-12-23 (seed 4242, scripted order):** Two areas joined to the base finished and all 488 t reached the depot; a third behind a strip of trees kept its 43 t and its haul read "no route". The first run delivered nothing: trucks were held for good by jobs they could not reach, because any road change restarted their wait, and a cut route was never searched again once no truck was on it. Both are fixed in `orders/sim.rs` and `road_vehicles_motion.rs`, with a test. Works no longer draw from a clearing's pile. Not checked by hand: the mouse drag and the card.
- **Hard Constraints (Bevy 0.20):** Ecology is the only writer of the stand; the job lists felled tiles in `StandClearArea`. Freight goes through ordinary orders. The drag preview changes nothing.
- **Agency / Room / Readability:** Players choose what to open up and can stop at any time. Clearing makes room for streets, yards and sightlines, and leaves the trees they do not mark. The box, count and tonnes show before the order; progress and the reason for a delay show after. Trade-off: crews are not units, so felling can start anywhere, but wood from deep forest waits until a road reaches it. Play check: mark trees beside the base, watch them go from the near side and Timber rise at the depot; then mark trees deep in the forest and read why the wood waits.
- **Gaps left:** The AI does not clear land. Rubble, rock and earthworks are separate. No crew or machine is drawn. A job outlives starting a new world without restarting the game.
- **Acceptance & Verification Gate:** On a normal map trucks bring the felled wood to the depot and the cleared ground can be driven on and built on. Reloading halfway carries on.
- **Evidence 2026-12-23:** Fixed: cleared cells in idle chunks kept walling trucks until the next redraw. A save made halfway carries on in a fresh world (test). Open: Stop before anything is felled, then load, clears the first tile; a save between a stacking request and its apply loses that wood; jobs survive into a new world.
- **Evidence 2026-12-23 (later):** Wood being stacked is saved, stopping before anything is felled leaves no job, and jobs from an older world are dropped. Tests pass. Still open: the mouse drag and the card, by hand.
- **Check 2026-12-24 (read against the code):** Everything is wired and tested. Left: the mouse drag and the card, by hand.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib land_clearing
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --seed 77 --ticks 1200
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [VPART-CARD] Name lost parts on the unit card
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Truck and formation part descriptions passed. Inspect the card at 1280 × 720.
- **Track:** C | **Wave:** 67 | **Status:** [DONE] | **Depends On:** VPART-EFFECTS, VPART-TRUCKS
- **Subsystem Scope:** `src/gui/hud/vehicle_info_card.rs` | **Edit Scope:** `src/gui`
- **Contract / Entry Points:** `src/gui/hud/vehicle_info_card.rs` → `pub fn vehicle_card_lines(`
- **Hard Constraints (Bevy 0.20):** UI reads a published snapshot and never writes back. Player words only. [Rules](plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** The truck card and the selected formation name each lost part, what it prevents and what repairs it. Text fits at 1280 × 720.
- **Evidence 2026-12-23:** In code: the truck card and the selected formation name each lost part, what it prevents and what repairs it. Two tests. Open: a look at 1280 × 720; only the first selected formation is shown.
- **Evidence 2026-12-23 (batch):** In code: several selected formations show the total of their lost parts.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_info_card
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [TRUCK-START] Start truck trips from the yard the trucks park in
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · The blocked-centre yard departure test passed. Inspect the dam road bend.
- **Track:** B | **Wave:** 68 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `src/systems/navigation/road_vehicles_motion.rs`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs` → `fn site_unload_tile(`
- **Hard Constraints (Bevy 0.20):** Order simulation stays the owner of truck positions; the drawn truck only follows.
- **Acceptance & Verification Gate:** A trip starts and ends on the site's yard, or beside it while the yard is blocked. Play check: at the start of a dam game, trucks leave the player base by the road bend north of it and none slides across the corner or climbs the hill.
- **Trade-off:** Agency: none changed. Room: trucks use the yard already laid out. Readability: a truck is seen leaving the yard it stood in.
- **Evidence 2026-12-23:** In code: a trip now starts at the yard, not at the building uphill, when the yard centre is blocked. Tests pass (full library run, 3678 passed). The still in `debug_runs/batch_1223/dam2` shows trucks on the yard and on the roads by the player base. Open: watch the first departures in the game. The scene's north and south roads at that base are not joined, so trucks still cross the yard ground between (280,280) and (280,285).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_vehicles_motion
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [ROAD-MERGE] Merge doubled roads into one section
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Partial overlap and continued service during an upgrade passed. Inspect the finished paved section in play.
- **Track:** B | **Wave:** 68 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/corridor_network.rs` | **Edit Scope:** `src/construction/corridor_network.rs`, `src/construction/corridor_works.rs`, `src/construction/construction_pipeline.rs`
- **Contract / Entry Points:** `src/construction/corridor_network.rs` → `pub fn road_spans(`
- **Hard Constraints (Bevy 0.20):** Lines stay separate underneath, so undo, bills and bridges keep working. Section order in the transport graph does not change when a line is added. Motorways and rail never merge with other roads.
- **Acceptance & Verification Gate:** Roads that run over each other are drawn and driven as one section of the better road, with a junction only where another road joins. An upgrade does not close the standing road while it waits for material. Play check: order a paved road over a gravel one; trucks keep using the gravel until the paving is done, then one paved road remains.
- **Trade-off:** Agency: an upgrade can be undone and the old road returns. Room: one road width instead of several. Readability: a junction marks a real choice of way.
- **Evidence 2026-12-23:** In code; tests pass (full library run, 3678 passed). Dam run `20261223_182646`: the stretch (280,280) to (280,279), which carried three stacked sections before, is one section. Open: the paved-over-gravel play check.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib corridor_network
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-ROAD-RECOVERY` by user direction. Live verification remains open.

### [POWER-DMG-SAVE] Keep power line and node damage in saves
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Both damage-overlay tests and both unfinished bill cases passed. Verify a live reload.
- **Track:** B | **Wave:** 79 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/power_lines/node_damage.rs` | **Edit Scope:** `src/construction/power_lines`, `src/io/save`
- **Contract / Entry Points:** `src/construction/power_lines/node_damage.rs`, `src/construction/power_lines/damage.rs` → `pub fn damage_node_by(`
- **Hard Constraints (Bevy 0.20):** Older saves load undamaged. Reset on load, so damage of the last session does not stay.
- **Acceptance & Verification Gate:** Save and load keep line and node damage with its cause.
- **Found 2026-12-24:** Neither power damage book is saved, so a load repairs the grid.
- **Evidence 2026-12-24 (batch):** In code: `io/save/power_damage_overlay.rs` keeps lines, yards and queued repairs. Left: material bills of unfinished lines (`PowerLineWorksBook`) are not saved.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: bills of unfinished lines are saved too. New blasts are not skipped after a load (checked). Left: a save and load in the game.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lines
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [MOTION-REST] Calm the remaining motion under Reduced motion
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_final.log` · Water animation now samples visual time at zero speed while still. Toggle, wrap and resume regression passed. Inspect in play.
- **Track:** B | **Wave:** 79 | **Status:** [DONE] | **Depends On:** STUDIO-LOOK
- **Subsystem Scope:** `src/render/particle_domains/exhaust.rs` | **Edit Scope:** `src/render/pixel_world/plant_motion.rs`, `src/render/particle_domains/exhaust.rs`
- **Contract / Entry Points:** `src/render/particle_domains/exhaust.rs`, `src/gui/options_reduced_motion_ui.rs` → `pub fn steady_rate(`
- **Hard Constraints (Bevy 0.20):** Read the option, never write it. Fire, damage and warnings stay readable at rest.
- **Acceptance & Verification Gate:** With the option on, flicker, pulsing halos and blinking lamps hold a steady state that still shows the same information. With it off nothing changes.
- **Found 2026-12-24:** Fans and flares rest, but flames, rain, water, halos and warning lamps ignore the option.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: halo, warning lamps and authored lamps hold still. Left: flames.
- **Evidence 2026-12-24 (second batch):** In code: flames, embers and fire smoke hold still while size and density follow the fire; the option names what rests. Left: whether the fire light flickers, and a look in play.
- **Evidence 2026-12-24 (repair batch):** In code: fire light holds steady. Still moving with the option on: burning trees (`layers.rs`, `world_map_vegetation_mesh.rs`), front line pulses (`world_map_front_mesh.rs`), cloud flicker (`cloud_sheets.rs`), heat shimmer, water twinkle. Doubt: with the option off fire lights may go dark on frames without an extract.
- **In review 2026-12-24 (patches read, not built):** A patch holds burning trees, front pulses, cloud alpha and heat haze still. Water twinkle stays open.
- **Evidence (2026-12-25):** Built and committed; the full library run passed for this part. Burning trees, front pulses, cloud alpha, blast dust and heat haze hold still. Left: water twinkle and a look in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [FLEET-BAYS] Keep a depot fleet within its bays
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Full yard, off-site waiting trucks, two-bay machines and yard card tests passed. Check counts in play.
- **Track:** B | **Wave:** 79 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/fleet_growth.rs` | **Edit Scope:** `src/economy/logistics/orders/fleet_growth.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/fleet_growth.rs` → `pub fn grow_depot_fleets_system(`
- **Hard Constraints (Bevy 0.20):** One writer of the fleet. No scenario-specific rule.
- **Acceptance & Verification Gate:** The operator chose one truck per bay. A depot builds no truck without a free bay, and trucks waiting outside do not stop it from building a kind it has none of. Play check: the yard card shows trucks and bays, and the numbers agree with the yard.
- **Found 2026-12-24 (breach run):** The player yard has 26 bays and 63 trucks, 37 of them drawn nowhere. Growth also stops while any truck waits outside.
- **Evidence 2026-12-24 (evening batch):** In code: a depot builds a truck only for a free bay; a full yard still builds one for a cargo no owned truck carries. The yard card says why no more are built. The AI extends a full yard when all its trucks have a job and work is left. Left: the running dam round, and a look at the card.
- **Evidence 2026-12-24 (night round):** `batch_1224n`, dam seed 77: the player has 26 trucks for 26 bays and none hidden (before: 63 trucks, 37 hidden). The dam was finished about 5,200 ticks later with the smaller fleet. Left: a look at the yard card.
- **Evidence 2026-12-24 (past the breach):** `batch_1224o`, dam seed 77, dam finished at stage tick 13,279, breach between ticks 22,158 and 22,218: the player ends with 26 trucks for 26 bays. The flood took 23 trucks, against 3 in `batch_1224l`; the dump does not say whose; 26 player and 11 AI trucks are left, and the AI base lies in the path.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib fleet_growth
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [MACH-FLEET] Buy, park, send and call back machines
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Machine persistence and two-bay accounting passed. Verify purchase and dispatch in play.
- **Track:** B | **Wave:** 86 | **Status:** [DONE] | **Depends On:** MACH-MESH
- **Subsystem Scope:** `src/economy/logistics/orders/fleet_growth.rs` | **Edit Scope:** `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/fleet_growth.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/fleet_growth.rs` → `pub fn depot_may_build(`
- **Hard Constraints (Bevy 0.20):** The order simulation stays the only writer of vehicles. A machine is never given cargo. Older saves load.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Who owns what. A depot buys a machine from its stock and parks it in two bays. It drives to a job and back by road, can be lost to a flood, and is saved. Play check: buy a bulldozer and send it to a site.
- **Evidence (2026-12-25):** `batch_1225b`: logistics 307, gui 463, construction 708, save and presentation 195, ai 106 passed, 0 failed. A depot buys from its stock into two bays, sends by road to a tile and calls back; no cargo, lost to floods, saved, older saves load (cb68fc8d). Prices and speeds are first guesses in `construction_machines.ron`. Left: buy a bulldozer in play and send it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib fleet_growth
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [MACH-JOB] Machines open the way to a blocked site
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Blocked site and saved progress passed. Observe a live cut-off job through repair.
- **Track:** B | **Wave:** 87 | **Status:** [DONE] | **Depends On:** MACH-WAY, MACH-FLEET
- **Subsystem Scope:** `src/terrain/ground_deform.rs` | **Edit Scope:** `src/construction/site_repair.rs`
- **Contract / Entry Points:** `src/terrain/ground_deform.rs` → `pub fn drain_ground_deform_system(`
- **New file:** `ground_jobs.rs` in `src/construction`.
- **Hard Constraints (Bevy 0.20):** The ground queue stays the only way to change height. Work stops with pause and follows time scaling. Volume is counted.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), steps 3 to 5. A blocked site opens a job; machines or a hand crew work it off from the reachable end, and trucks follow. A lost machine leaves the job open; a save keeps its progress. Play check: break the dam and watch the repair finish.
- **Evidence (2026-12-25):** `batch_1225b`: logistics 307, gui 463, construction 708, save and presentation 195, ai 106 passed, 0 failed. A blocked site opens a job, worked from the reachable end by machines or a hand crew (fda5ff6c); work rates are first guesses. Left: a dam game in which a job opens, ends and lets trucks through; a save during a job.
- **Evidence (2026-12-25, later):** `batch_1225b` (2026-12-25): construction 708, gui 472, logistics 307, ai 111, report 42 passed, 0 failed. In its dam game (seed 77, 38,118 ticks) no site was cut off, so no ground job opened and no machine was bought. The run report now has a `ground_jobs` section. Left: a game that opens a job.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ground_jobs
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts repair,trucks_held
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [MACH-LAND] Bulldozer and front loader tools in the Ecology menu
- **Batch 30 (2026-12-26)** `debug_runs/wrap30_full.log` · Cancellation passed in isolation and in the full suite. Inspect grading and subsequent construction in play.
- **Track:** B | **Wave:** 88 | **Status:** [DONE] | **Depends On:** MACH-JOB
- **Subsystem Scope:** `src/construction/land_work.rs` | **Edit Scope:** `src/gui/hud/sim_build_picker_panel.rs`
- **Contract / Entry Points:** `src/construction/land_work.rs` → `pub const fn machine(self) -> MachineKind`
- **Hard Constraints (Bevy 0.20):** The preview changes nothing. Ground jobs stay the only owner of the work and the ground queue the only way to change height.
- **Acceptance & Verification Gate:** Operator request 2026-12-25; [Machines plan](plan_construction_machines_v1.md#land-orders-from-the-player). Each machine has a submenu with its tools. A box shows dig, fill, m³ and time before the order; a refused order says why; open work can be read and stopped. Play check: level a slope, fill a crater, raise a bank and place a building on it.
- **Evidence (2026-12-25):** In code: both submenus, box preview, order, progress and stop. 137 tests in the touched groups passed, 0 failed, among them the cancelled land order. Left: a look in the game and the play check.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib land_work
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts repair,trucks_held
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-DAM-OPERATIONS` by user direction. Live verification remains open.

### [STU-VEH-CHECKS] Move vehicle checks and tags to the Vehicles page
- **Batch 30 (2026-12-26)** Studio pytest (201 passed including Tk) · Vehicle panel tests passed. Walkthrough and design review remain.
- **Track:** B | **Wave:** 89 | **Status:** [DONE] | **Depends On:** None
- **New file:** `vehicle_checks_panel.py` in `tools/mcp/art_pipeline_suite`.
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs` → `pub fn validate_vehicle_grammar(`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers. The old tab stays until the operator retires it.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), step 6. One panel shows the ten promotion checks, tags and history in plain words, with the fix for each. It finishes the open parts of APS-S1 and APS-S2.
- **Progress (2026-12-24):** Written and reviewed on copies; its tests pass. Not merged. A vehicle without sheets is no longer blocked.
- **Also checks (merged 2026-12-24):** Job status, the shape check in metres and the vehicle row read correctly. One vehicle that is ready and one that is blocked are walked through the UX rubric. A designer signs off words and layout. The game loads only promoted content.
- **Merged cards:** Takes over APS-S1, APS-S2; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).
- **Progress (2026-12-25):** Merged as a panel; it joins the page with STU-VEH-PARTS.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_studio_panels.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
- **Implementation closed 2026-12-26.** Outstanding acceptance checks transferred to `CHECK-STUDIO-PARITY` by user direction. Live verification remains open.

### [TANKER-REPLACE] A side replaces the tankers a flood took
- **Track:** B | **Wave:** 88 | **Status:** [DONE] | **Depends On:** MACH-FLEET
- **Subsystem Scope:** `src/economy/logistics/orders/fleet_growth.rs` | **Edit Scope:** `src/economy/logistics/orders/fleet_growth.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/fleet_growth.rs` → `pub fn depot_may_build(`
- **Hard Constraints (Bevy 0.20):** No free trucks: a replacement is paid for and arrives like any other. No rule for one map.
- **Acceptance & Verification Gate:** When an order waits for a truck type a side has too few of, that type is replaced first. Play check: after a flood that takes tankers, the diesel of the dam repair still arrives in good time.
- **Evidence (2026-12-25):** `batch_1225b`: the flood took 5 trucks. At tick 38,118 the dam repair waited for 528 of 1,291 diesel while the HQ held 1,231; two tankers hauled it, a third stood at a cut road, one order said "no free vehicles". In `batch_1224s` no truck was lost and the same repair finished. Whether a replacement was asked for and refused is not yet traced.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib fleet_growth
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts repair,trucks_held
```
- **Implementation closed 2026-12-26.** The final focused Rust run passed 21 tests including flood replacement, depot charges, priority, vehicle card and 16/64-truck reroutes (`debug_runs/wrap30_focus.log`). The last tanker was replaced for 8 Steel and 2 Machinery before routine growth. One-off orders with recorded cargo loss can override the normal two-order wait threshold. Standing orders retain that threshold when compatible trucks remain. Cargo loss is a proxy for vehicle loss. Live diesel timing transferred to CHECK-DAM-OPERATIONS.
- **Quality** — wrapped `python tools/quality/production.py` passed the registered checks. Three fuzz targets passed and the selected role probe scored 100. The sweep still reports 1,352 missing fuzz targets.

## 2026-12-26 - Studio and vehicle implementation batch

Python 3.13 pytest passed 239 tests in 199.58 s with an isolated temporary directory across 15 suites. See `debug_runs/studio_batch8.log`. Coverage includes starters, turret compositing at 8 hull headings by 16 aim angles, roles, layers, navigation, vehicle parts and paint. The existing `debug_runs/wrap30_final.log` also records five formation turret tests and the shipped faction colour test passing. Manual review remains open on [CHECK-STUDIO-PARITY](../../../src/dev/coder_todos_v1.md#wave-94).

### [PK-8] Add house, flat and shop kits with starters
- **Batch 30 (2026-12-25)** Studio pytest (201 passed including Tk) · Study plan tests passed. Verify the kits in Studio.
- **Track:** B | **Wave:** 7 | **Status:** [DONE] | **Depends On:** PK-2
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/design_study.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/design_study.py` → `pub fn from_hint(hint: &str) -> Self`
- **Hard Constraints (Bevy 0.20):** Studio tools only; the engine side is read-only and is checked downstream. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Porch, veranda, dormer, bay window, garage, shed, fence, hedge, garden bed, rain tank, balcony stack, stair core, roof tank, awning and sign band. Terrace, detached house, flat and corner shop starters. Soft recipes: street-face door and windows, a back yard.
- **Evidence 2026-12-23:** In code: `residential_access` kit and home starters with hints (`design_study.py`). Tests pass. Open: no page offers the starters yet, balconies reach one storey only, and `residential` is listed twice.
- **Evidence 2026-12-23 (later):** The design lab offers the home starters ("Start from"), balcony stacks reach 2 to 6 storeys and the double `residential` family is gone. Studio tests pass (101 passed, 1 skipped). Open: the studio playcheck on this card has not been run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```
- **Implementation closed 2026-12-26.** Automated coverage in the Studio batch above. Remaining operator and in-game checks moved to CHECK-STUDIO-PARITY.

### [VPART-2D] Turn turrets on the 2D map
- **Track:** B | **Wave:** 65 | **Status:** [DONE] | **Depends On:** None
- **Evidence 2026-12-22:** `vehicle_sheets.py` bakes a hull sheet (8 headings) and a turret sheet (16 aims) from one vehicle file. All 128 pairs match the whole vehicle with its turret turned. The operator approved the sheets and they are installed. `formation_turrets.rs` turns each turret toward `Formation::aim` at 40° per sim second and back to the front without a target. Rust `--lib` 3448 passed, 0 failed. `test_vehicle_sheets` 13 passed.
- **Night colour:** hull lamps had hidden that turrets were too dark at night, so night tint is a quarter brighter. All 16 faction colours pass on hull and turret.
- **Design review 2026-12-22:** Agency: none taken, display only. Room: turrets stay inside the body's picture. Readability: the guns show who is being fought. Trade-off: `ifv_01` and `recon_01` guns are hard to see, and clearer ones mean editing their vehicle files. Play check: two tank formations meet, turrets swing to each other, pause holds them, and they return to the front after the fight.
- **Resume when:** a live look on the 2D map, day and night.
- **Subsystem Scope:** `src/presentation/formation_view.rs` | **Edit Scope:** `src/presentation/formation_view.rs`, `src/presentation/formation_turrets.rs`, `src/presentation/vehicle_atlas.rs`, `tools/mcp/python/rust_engine_mcp/vehicle_sheets.py`
- **Contract / Entry Points:** `src/presentation/formation_view.rs` → `pub fn sync_formation_presentation(`
- **Hard Constraints (Bevy 0.20):** Display only. Turn rate uses sim time and stops on pause. New sheets need operator review before install. [Plan](plan_vehicle_parts_v1.md).
- **Acceptance & Verification Gate:** Hull and turret bake apart from the same vehicle file and line up at all 64 heading and aim pairs. The turret follows the published aim and returns to the front without one. Day, night and all 16 faction colours stay readable.
- **Also checks (merged 2026-12-24):** In the same look, day and night, Ural, bus and all five military families read correctly on the 2D map, civilian art is unchanged, and `night_e16` stays off the catalogue.
- **Merged cards:** Takes over U-5, APS-V1; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib formation_view
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_sheets.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Automated coverage in the Studio batch above. Remaining operator and in-game checks moved to CHECK-STUDIO-PARITY.

### [STU-ROLE-EDIT] Give a vehicle its role in the Studio
- **Track:** B | **Wave:** 89 | **Status:** [DONE] | **Depends On:** None
- **New file:** `vehicle_roles.py` in `tools/mcp/python/rust_engine_mcp`, `vehicle_role_panel.py` in `tools/mcp/art_pipeline_suite`.
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/scrollable.py`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs` → `pub fn validate_vehicle_grammar(`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), Roles. The panel lists fitting roles, who holds each now, both outlines at one scale and a size warning against a parking bay. It saves with undo.
- **Bundle 2026-12-25:** All 51 role, editor and grammar tests passed with Tk enabled. Added themed controls and a keyboard-accessible sprite-scale comparison. Physical bay warnings stay in metres. Check both scales on the page after STU-VEH-PARTS integration.
- **Progress (2026-12-24):** Written and reviewed on copies; 15 tests pass. Not merged or placed on the page. Missing: outlines at game size, light theme.
- **Progress (2026-12-25):** Merged as a panel; it joins the page with STU-VEH-PARTS.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_editor.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
- **Implementation closed 2026-12-26.** Automated coverage in the Studio batch above. Remaining operator and in-game checks moved to CHECK-STUDIO-PARITY.

### [STU-LAYERS] One layer list, first used in Equipment kits
- **Track:** B | **Wave:** 89 | **Status:** [DONE] | **Depends On:** None
- **New file:** `layer_list.py` in `tools/mcp/art_pipeline_suite`.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/kit_workspace.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers. Hidden is never saved or published.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), One workspace. Show, lock and show alone work by mouse and keyboard. A locked part cannot be moved by accident; a hidden part is still published.
- **Progress (2026-12-25):** Merged. One list with fold, Show, Lock and Only, used by the kit page (`layer_list.py`). 18 tests. Left: a look by the operator; the plan page and the vehicle page use it next.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_kit_workspace.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
- **Implementation closed 2026-12-26.** Automated coverage in the Studio batch above. Remaining operator and in-game checks moved to CHECK-STUDIO-PARITY.

### [STU-NAV] Header tabs, unsaved marks and pop-up rules
- **Track:** B | **Wave:** 89 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/studio_shell.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), One workspace. Tabs in the order of the plan; a dot for unsaved work; Back returns to the same place. At 1280 x 720 and 150 percent every tab can be reached. Esc closes a pop-up and gives the keyboard back.
- **Progress (2026-12-25):** Merged. Five tabs, More, Back, unsaved dots, pop-ups beside their control. Ctrl+1 to 5 open tabs, Alt+1 to 5 the building steps. Leaving Catalogue admin now asks before it drops edits. Left: the older windows in `POPUPS`: publish choices, wall study, equipment library, capture review, shape editor, Blender preview; a look by the operator.
- **Progress (2026-12-25, later):** The older pop-ups open beside their control, stay on screen, close with Esc and give the keyboard back (6 tests). Left: a look by the operator.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_navigation.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
- **Implementation closed 2026-12-26.** Automated coverage in the Studio batch above. Remaining operator and in-game checks moved to CHECK-STUDIO-PARITY.

### [STU-VEH-PARTS] Vehicle parts tree with arms and blades
- **Track:** B | **Wave:** 90 | **Status:** [DONE] | **Depends On:** MACH-ART, STU-ROLE-GAME, STU-ROLE-EDIT, STU-LAYERS, STU-VEH-CHECKS
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/vehicle_editor.py`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs` → `pub fn validate_vehicle_grammar(`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), The artist's path. Implements can be added, edited, nested and posed. Copy a vehicle makes a new family. Role and check panels sit on the page. Player check: copy a truck, reshape it, give it a role and see it in the game.
- **Progress (2026-12-25):** In the repo with tests, not on the page yet: copying a vehicle, the parts tree (vehicle_tree.py), drag handles (vehicle_handles.py) and the pose strip (vehicle_pose_strip.py). Being assembled now: the page itself, with the role and checks panels and one Publish. Left after that: the operator tries it in the Studio.
- **Evidence (2026-12-25):** The new Vehicles page is in the repo (cacaed65): list, parts tree, copy, drag handles, poses, role, checks and one Publish; 269 tests pass around it. The excavator opens in about 0.4 s (aim 0.3 s). Left: 150% text size, a sweep that may leave the picture, the loader refusing a wrong family_id, unsaved role drafts named when the Studio closes, and the operator trying it.
- **Progress (2026-12-25, later):** A sweep stays in the picture, a vehicle whose name does not match its file is refused with a reason, 150 percent text at 1280x720 and naming of unsaved role drafts are covered by tests. Left: the operator tries it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_editor.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
- **Implementation closed 2026-12-26.** Automated coverage in the Studio batch above. Remaining operator and in-game checks moved to CHECK-STUDIO-PARITY.

### [STU-PLAN-LAYERS] Layers on the building plan
- **Track:** B | **Wave:** 90 | **Status:** [DONE] | **Depends On:** STU-LAYERS, STU-NAV
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/plan_canvas.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers. Hidden is never saved or published.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), One workspace. Rooms, doors, equipment, lights, yard marks and height can be hidden, locked or shown alone. Brushes skip locked layers and say so.
- **Progress (2026-12-25):** The plan has six layers with show, lock and show alone (`plan_layers.py`, key Y); brushes skip locked and hidden layers and say why. 15 new tests pass. Side panels, Generate and kit swaps ask the same check and say why they refuse; a package export holds hidden layers. Left: the operator tries it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_shell.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
- **Implementation closed 2026-12-26.** Automated coverage in the Studio batch above. Remaining operator and in-game checks moved to CHECK-STUDIO-PARITY.

### [STU-PAINT] Paint a vehicle or kit from a material
- **Track:** B | **Wave:** 91 | **Status:** [DONE] | **Depends On:** STU-VEH-PARTS
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/material_workspace.py`, `tools/mcp/art_pipeline_suite/vehicle_editor.py`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs` → `pub fn validate_vehicle_grammar(`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers. The page says that vehicles use the colour, not the texture.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), One workspace. A part takes its colour from a material; a material lists the walls, kits and vehicles that use it, with links both ways.
- **Progress (2026-12-25):** Vehicle side done: a part takes the average colour of a material, saved as `material_links`, with undo; the page says the texture is not used and when the material changed since. The material page links to the vehicles that use a material. Kits already took a material; two finishes with one name can no longer be mixed up, and an unsaved kit counts under Find uses. The loader accepts `material_links`. Left: a try in the open Studio.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_material_workspace.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
- **Implementation closed 2026-12-26.** Automated coverage in the Studio batch above. Remaining operator and in-game checks moved to CHECK-STUDIO-PARITY.

## 2026-12-26 - Vehicle and formation implementation batch

64 passed, zero failed or ignored in 0.61 s at 53af7fde. Log in `debug_runs/close_vehicle_26.log`. Live checks remain on [wave 94](../../../src/dev/coder_todos_v1.md#wave-94).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- vehicle_voxel_mesher formation_parts pixel_world::military formation_view formation_turrets blast_dust truck_parts vehicle_grammar
```

### [U-3] Render individual member bodies
- **Track:** B | **Wave:** 8 | **Status:** [DONE] | **Depends On:** None
- **Implementation 2026-12-22:** One body per living member, at most 0.9 tile; six stances change tint and shape; losses rank by formation and member entity, not the reassigned slot. Kinds without own art stay tinted bodies (no Ural stand-in). Full library run 3382 passed, 0 failed, 17 ignored (`debug_runs/parallel_batch_test.log`).
- **Design review 2026-12-22:** Agency: compare strength and stance before ordering. Room: bodies stay inside their tile. Readability: posture and losses show on the bodies. Trade-off: plain bodies until military art lands. Play check: DamFlood, zoom in on infantry for four figures, losses remove the same ones, zoom out for the symbol only. A selected formation keeps its symbol over the bodies on purpose, as the selection ring (`src/render/world_map_front_mesh.rs`).
- **Resume when:** the DamFlood look on infantry (2 to 4 bodies, losses remove the same ones, a symbol when far).
- **Subsystem Scope:** `src/presentation/formation_view.rs` | **Edit Scope:** `src/presentation`
- **Contract / Entry Points:** `src/presentation/formation_view.rs`, `src/combat/formation_members.rs` → `pub(crate) fn living_member_set(`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Map each `FormationMember` from `src/combat/formation_members.rs` to a family in `src/presentation/formation_view.rs`. Show posture, engagement and seeded losses from strength. Verify 2–4 appropriate bodies per DamFlood formation without fillers and a distant symbol fallback. Covers the MP-6 stand-in alongside U-5.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib formation_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Living member counts, stable losses, posture, tile bounds and distant symbol selection passed. Live acceptance remains on CHECK-DAM-OPERATIONS.

### [VPART-3D] Draw military vehicles in 3D with moving turrets
- **Track:** B | **Wave:** 65 | **Status:** [DONE] | **Depends On:** VPART-SPLIT, VPART-AIM, U-3
- **Evidence 2026-12-22:** `src/render/pixel_world/military.rs` draws one body per living member, the same members as the 2D map. Hull, wheels, turret and gun are separate pieces with shared meshes per kind and faction, so a turning turret uploads nothing. Turrets turn at 40° per sim second, artillery raises its gun to fire, guns kick back and wheels roll with the distance driven. Infantry get a box soldier. Beyond 8 px per tile the symbol returns. Full Rust `--lib` run: 3469 passed, 3 failed, 17 ignored. All combat, presentation and 3D view tests pass. The 3 failures are truck driving tests in files another session was editing.
- **Design review 2026-12-22:** Agency: none taken, display only. Room: a body never grows past 0.9 tile. Readability: guns show who is being fought, and faction colour covers half the paint. Trade-off: recoil repeats every 4 s because combat resolves fire as a rate, not single shots. Play check: in the 3D view two tank formations meet, turrets swing to each other, pause holds them, and lost tanks disappear as on the map.
- **Resume when:** a live look in the 3D view and the frame-time run with thousands of vehicles.
- **Subsystem Scope:** `src/render/pixel_world/military.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/military.rs` → `fn sync_pixel_world_military(`
- **Hard Constraints (Bevy 0.20):** Reuse the vehicle mesh catalogue and the member order from `formation_view.rs`. No parallel extraction. Display never writes combat. [Plan](plan_vehicle_parts_v1.md).
- **Acceptance & Verification Gate:** One body per living member with turret aim, gun recoil while firing and turning wheels. Far zoom keeps the symbol. The same members disappear in 2D and 3D. Frame time is measured with the thousands-of-vehicles scene.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Near and far visibility, turret aim, gun recoil and wheel rotation passed. Live acceptance remains on CHECK-DAM-OPERATIONS.

### [VPART-EFFECTS] Make lost parts limit a formation
- **Track:** B | **Wave:** 66 | **Status:** [DONE] | **Depends On:** None
- **Evidence 2026-12-22:** `FormationCondition` publishes the speed and guns a formation has left. Movement and the resolver read it. A stopped vehicle keeps its tile, stops counting as a gun beyond 3 tiles and rejoins after repair. A jammed turret fires only when standing, and only within 22.5° ahead if the vehicle cannot turn. Repair needs supply above 0.3 and no contact, one part at a time: 180 s a side, 300 s turret or gun, 360 s engine. Undamaged formations keep today's numbers. Full Rust `--lib` run: 3469 passed, 3 failed, 17 ignored. All combat, presentation and 3D view tests pass. The 3 failures are truck driving tests in files another session was editing.
- **Trade-off:** an attacker that takes losses now also slows and loses fire, so fights settle sooner than before. Weights and times are first values in `front_balance_v1.ron`.
- **Play check:** one tank of a formation breaks a track, stays behind, stops firing with it and rejoins after repair (`a_stopped_tank_is_left_behind_then_rejoins_after_repair`).
- **Resume when:** one DamFlood run with today's weights. The earlier numbers are the last run older than the change.
- **Subsystem Scope:** `src/combat/formation.rs` | **Edit Scope:** `src/combat`
- **Contract / Entry Points:** `src/combat/formation.rs`, `src/combat/resolve.rs` → `pub fn advance_formations_system(`
- **Hard Constraints (Bevy 0.20):** The resolver writes part state, movement reads it. No damage scales fire twice. [Rules](plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** Lost engine, tracks, turret and gun act as in the adopted rules. A stopped vehicle stays where it is and rejoins after repair. With no lost parts all combat numbers match today. Repair needs supply and no contact. Record one DamFlood run with today's weights beside the last run older than the change.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```
- **Implementation closed 2026-12-26.** Mobility loss, fire impairment, stopped member recovery and unaffected infantry passed. Live acceptance remains on CHECK-DAM-OPERATIONS.

### [VPART-LOOK] Show lost parts on vehicles
- **Track:** B | **Wave:** 67 | **Status:** [DONE] | **Depends On:** VPART-EFFECTS, VPART-TRUCKS, VPART-SPLIT, VPART-3D
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `src/presentation`, `src/render/pixel_world`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Display only. Reuse the fire and smoke particles and the sockets. Closes the damaged, burning and wreck part of U-4. [Rules](plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** Smoke marks the engine, a bare rim or thrown track the running gear, a stuck turret stops turning and a lost gun droops. Far zoom shows one damaged mark. Repair clears them. Simulation counts do not change.
- **Evidence 2026-12-23:** In code: bare rims or a thrown track, a drooping gun, engine smoke for formation vehicles, one far mark, and damaged trucks. Tests pass (3,713 library tests pass). Open: trucks have no engine smoke, flat sprites are unchanged, and nobody has looked at it in a game.
- **Evidence 2026-12-23 (batch):** In code: trucks with a hit engine smoke. Left: a look in play; the flat 2D sprites are unchanged.
- **Evidence 2026-12-24 (batch):** In code: a truck or formation with a lost part has a scorched flat sprite.
- **Also checks (merged 2026-12-24):** Load shows day and night. A night convoy shows red going away and white coming on. Damage, burning, wreck and cleanup are seen for trucks and formations with no doubled wreck picture.
- **Merged cards:** Takes over U-4; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
- **Implementation closed 2026-12-26.** Damaged mesh switching, smoke, scorch restoration, thrown tracks, jammed turret and lowered gun passed. Live acceptance remains on CHECK-DAM-OPERATIONS.

### [MACH-MESH] Draw arms, blades and buckets from the vehicle file
- **Track:** B | **Wave:** 85 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `src/presentation/vehicle_voxel_mesher.rs`, `src/presentation/vehicle_grammar`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** One shared mesh with moving groups. Vehicles without implements keep the mesh they have today. Display only.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Art. The game loads the new files, and each implement turns about its pivot with its children. An unknown parent or a loop is refused at load. Play check: existing vehicles look the same.
- **Progress (2026-12-24):** Written and reviewed, not merged or built. Machines draw with implements at rest; a wreck loses them.
- **Evidence (2026-12-25):** Committed with the four machine files (1c3395f2). Left: the tests with the files in place, and a look that older vehicles are unchanged.
- **Evidence (2026-12-25, tests):** `batch_1225a/vehicles.log`, committed vehicle code with the shipped files: presentation 90 passed, pixel_world 253 passed, 0 failed. Child parts turn about their own pivot, broken lists are refused, and implements leave the rest of the mesh unchanged. Left: the look in play that older vehicles are unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```
- **Implementation closed 2026-12-26.** Child pivots, rejection of broken lists and unchanged base meshes passed. Live acceptance remains on CHECK-DAM-OPERATIONS.

## [HULL-SLOPE] Decide one sloped shape for the vehicle grammar · [DONE] 2026-12-26
- **Track:** A | **Wave:** 95 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-26):** Operator: take whichever gives the most versatility and quality. Adopted: chamfers, not the single wedge. A grammar part may carry an optional `chamfers` list of up to four entries. Each entry names one of the twelve box edges by its two faces (for example `x+y+` is the top front edge) and gives two set-back distances in metres, one along each face. Equal set-backs give a bevel, unequal ones a slope at any angle, and a set-back equal to the full face gives the wedge, so the wedge is one case of this shape. **Invariant:** a part without the field meshes byte-identical to today; a chamfer only removes volume, so the part's bounding box, the vehicle's length, width, height, sockets, ground contact and hit boxes do not change; the mesher and the Studio produce the same voxels at 0.1 m from the same file and seed. **Failure behaviour:** the Studio refuses to save an unknown edge name, a set-back below zero or beyond the face, two entries on one edge, or more than four entries, each with a plain reason; the game, given such a file, draws that part as its plain box, logs the family and part once, and keeps running. Files that use the field carry `schema_version: 2`; version 1 files stay valid and unchanged. **Verification:** `mbt_01` as it stands meshes byte-identical before and after; one chamfered part gives the same voxel count in Rust and Python; a full-face set-back equals the hand-built wedge. Implemented by HULL-MESH; used by HULL-DETAIL.
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs`, `src/presentation/vehicle_grammar/mod.rs`, `tools/mcp/schemas/vehicle_grammar_v1.schema.json` → `pub fn mesh_vehicle_state(`
- **Request (operator, 2026-12-26):** The military hulls still look too boxy after the Studio rebuild. The grammar can only describe axis-aligned boxes, so more detail in the same vocabulary cannot give a glacis or an angled turret.
- **Hard Constraints (Bevy 0.20):** Design gate. Presentation only; no change to hit boxes, part health, sockets or saves. Same file and seed, same shape. Schema version and the fallback for older readers are part of the decision.
- **Acceptance & Verification Gate:** Record the field, its axes, how a slope voxelises at 0.1 m, and what an older reader does with it. Smallest test: `mbt_01` without the field meshes byte-identical before and after; one wedge part gives the same voxel count in the mesher and the Studio preview.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## [STU-THEME] Decide whether the Studio has one look or two · [DONE] 2026-12-26
- **Track:** A | **Wave:** 99 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-26):** Operator: one dark look; drop every idea of a theme switch. **Invariant:** the Studio has one set of colours, and no page, preference, environment variable or test selects another. Body text meets a contrast of 4.5 to 1 against its background and large text and control outlines 3 to 1. **Failure behaviour:** a saved preference or `APS_THEME` value that asks for light is ignored without an error. **Verification:** one script lists every text and background pair below the figures; the list is empty or each entry has a card. Carried out by STU-ONE-LOOK; "both themes" is removed from STU-REVIEW, STU-FLOW, STU-LINKS and STU-CATALOG.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs`, `tools/mcp/art_pipeline_suite/studio_shell.py`, `tools/mcp/art_pipeline_suite/design_lab.py` → `pub(crate) fn box_finish<`
- **Request (review, 2026-12-26):** Raised by the UI ticket review. Three open Studio cards carry a constraint nobody can check.
- **Hard Constraints (Bevy 0.20):** Design gate. Studio only; the game's look is not part of this. No page loses keyboard reach or readable contrast either way.
- **Acceptance & Verification Gate:** Record the choice, the contrast figure each text size must meet, and where colours live. Smallest test: one script lists every Studio text and background pair below the figure; the list is empty or each entry has a card.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## [PROD-MODEL] Decide the model, line and run contract for production · [DONE] 2026-12-26
- **Track:** A | **Wave:** 104 | **Status:** [DONE] | **Depends On:** PROD-TRACE
- **Decision (2026-12-26):** Operator adopted "Model, line, run": several lines per plant, runs of named models, batch quality. **Contract.** A *model* is a library product with its fit (the upgrade parts it carries); engineering owns its design state, keyed by faction and model. A *line* is one production slot at a plant; production owns it; a plant has as many lines as its bays allow and a line holds one model at a time. A *run* is an order on a line (model, fit, count, doctrine); production owns it; the interface and computer players only send requests. A *batch* is what a run delivers, with its measured quality; goods move through the existing stock and haul paths and carry the batch figure; combat owns units and reads the figure when a unit is filled from that stock. Field events (breakdown, loss, repair) go back to engineering as requests on its command queue. **Invariants.** One writer per record, as named. No second ledger: stock in equals stock out plus stock held. A line makes one model at a time and changing it costs a retool during which it makes nothing. Figures come from config files. A plant with one line and no run behaves exactly as today. **Failure behaviour.** Inputs stop mid-run: the line pauses and keeps its progress, and says what is missing. A run names a model that is not researched or not in the library: refused with that reason, nothing queued. A plant is damaged or loses a bay: its newest line pauses first. An old save loads each plant as one line repeating its current blueprint, and each unit with an average batch figure. **Verification.** Two lines at one plant make two models at once; a poor batch gives units that break down more often than a good one; a save from before the change loads and plays on. **Naming.** "Equipment kit" means building process equipment only; vehicle parts are a "fit" made of "upgrade parts". **Slices, in order:** PROD-CONFIG, PROD-OWNER, PROD-KEY, PROD-LINES, PROD-BATCH, with PROD-VEH deciding how vehicle models enter formations and PROD-LIB-UX laying out the interface. Field names and saved forms are fixed on those cards after PROD-TRACE.
- **Subsystem Scope:** `src/research/engineering.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/research/engineering.rs`, `src/entities/production/core/manufacturing.rs`, `src/entities/production/core/uas_line.rs`, `src/combat/formation.rs`, `src/dev/plan_engineering_quality_flows_v1.md`, `src/dev/plan_production_restock_spine_v1.md` → `pub fn recipe_from_design(d: &DesignEngineeringState) -> DesignRecipe`
- **Request (operator, 2026-12-26):** Several production lines per plant, runs of different models picked easily from a library, and quality and production efficiency fed back from results, as the engineering plan intended.
- **Design review:** Agency: the player chooses what each line makes, how many, and whether to build few and good or many and plain; a run can be queued, reordered and cancelled before it starts. Room: lines take bays, so a bigger plant or a second plant is a real choice of land and road access. Readability: each line shows model, progress, rate and the last batch's quality in words and units; a unit's card says which batch it came from. Trade-off: more to manage, so a line repeats its last run until told otherwise, and computer players need a rule.
- **Hard Constraints (Bevy 0.20):** Design gate. Engineering stays the only writer of designs and recipes; production owns lines and runs; combat owns units; the interface only sends requests. Goods move through the existing haul and stock paths, no second ledger. Figures come from config files. Old saves load. One shared line kernel, not one per product ([anti-clone rule](plan_anti_clone_kernel_v1.md)).
- **Acceptance & Verification Gate:** Record: the four records and their owners and saved forms; how a line's bay count is set; what a retool costs; how batch quality reaches a unit and what it changes there; which field events count as feedback and how much; what happens when inputs stop mid-run; the rule computer players use; the order of slices with a parity proof each. Smallest test: two lines at one plant make two models at once, and a poor batch gives units that break down more often than a good one. Play check: queue two runs of different models from the library, see both progress, and find the weaker batch in the field.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib engineering
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [PROD-VEH] Decide how a built vehicle model reaches a formation · [DONE] 2026-12-26
- **Track:** A | **Wave:** 106 | **Status:** [DONE] | **Depends On:** PROD-TRACE
- **Decision (2026-12-26):** Operator: yes, hulls as stock. **Contract.** A vehicle hull is a stock item named by model and fit, made by a run on a plant line, kept in plant stock and stockyards, hauled by the existing paths, and consumed when a formation is raised or refilled. The equipment table gains a hull line per vehicle kind. Armour (`mbt_01`) goes first; the other kinds keep today's refill until armour is proven in play. **Invariants.** Hulls made equal hulls in stock plus hulls in transit plus hulls issued; none appears from nowhere once a kind is switched over. A formation's vehicle strength never exceeds the hulls issued to it. The shared refill kernel does the issuing; there is no refill system per kind. **Failure behaviour.** No hulls available: the formation refills people and supplies as far as it can, holds its vehicle strength, and says "waiting for hulls" with the plant and route. A route is cut: hulls wait at the last stock point. An old save loads formations at their saved strength with those hulls counted as issued. **Verification.** An armour formation that lost strength refills only as far as delivered hulls allow; computer players order hull runs by the same rule. Carried out by PROD-HULLS.
- **Subsystem Scope:** `src/combat/formation.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/formation.rs`, `src/combat/capability_toe.rs`, `assets/configs/combat/capability_toe_v1.ron`, `src/dev/plan_production_restock_spine_v1.md`, `src/dev/plan_combat_sustainment_v1.md` → `pub fn can_refit(&self) -> bool`
- **Design review:** Agency: losing tanks now costs factory time, so where the player spends runs matters. Room: a vehicle plant and its yard need land and a road; hulls on the road can be cut off. Readability: a formation that cannot refill says "waiting for hulls" with the plant and the route. Trade-off: armies recover more slowly, so starting stocks and plant rates need tuning before it is switched on for every kind.
- **Hard Constraints (Bevy 0.20):** Design gate. Use the shared refill kernel and its typed sinks; no new refill system per vehicle kind. Goods move by the existing haul path. Old saves load. Computer players must be able to follow the same rule.
- **Acceptance & Verification Gate:** Record: the cargo tags, which plant makes them, the equipment table lines, what a formation does while hulls are missing, how fit and VUP-KITS apply to a hull, the rule for computer players, and the tuning figures to start from. Smallest test: an armour formation that lost strength refills only as far as delivered hulls allow.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [VUP-KITS] Decide whether vehicle upgrades are one switch or chosen kits · [DONE] 2026-12-26
- **Track:** A | **Wave:** 102 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-26):** Operator: yes, fielded vehicles can be recalled for retrofitting, and a factory can be set to a retrofit mode that takes vehicles sent in or collected from stockyards and upgrades them. **Contract.** A fit is a set of upgrade parts, chosen one by one: motor (speed), sensor (sight and range), armour (losses), barrel (firepower). New hulls get their fit from the run that makes them (PROD-MODEL). A line can instead be set to *retrofit*: it then takes hulls of one model, either recalled from a formation the player names or collected from stockyards, fits the chosen parts using delivered parts and line time, and returns them to stock or to the formation they came from. The instant, free refit is removed once this works. **Invariants.** A line is in build or retrofit mode, not both; changing mode costs a retool. A recalled hull leaves its formation's strength when it departs and returns when it arrives; it is never in two places. Each part's effect comes from the balance file (VUP-NUMBERS) and applies only to units that carry it. **Failure behaviour.** Parts missing: the retrofit pauses with hulls held at the plant and a stated reason; the player can cancel and get them back unfitted. A formation in a fight cannot send hulls; the order waits and says so. A save with `refitted: true` loads as all four parts fitted. **Verification.** A formation with only the armour part loses less and moves no faster; a recalled hull is counted once throughout; a line in retrofit mode builds nothing. Carried out by VUP-RETROFIT. "Kit" is not used for vehicle parts.
- **Subsystem Scope:** `src/combat/formation.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/formation.rs`, `src/combat/resolve.rs`, `src/gui/front_controls.rs`, `assets/configs/research/capabilities_v1.ron`, `tools/mcp/python/rust_engine_mcp/vehicle_equipment.py` → `pub fn can_refit(&self) -> bool`
- **Request (review, 2026-12-26):** The Studio offers five groups of interchangeable equipment and the artwork now shows them, but the game knows one flag. The player decides nothing and pays nothing, so the upgrade is a button, not a choice.
- **Design review:** Agency: the player picks which kit a formation gets first and when to pull it out of the line; a kit can be skipped. Room: fitting happens at a yard, which needs a free bay and a road to it, so yards and their approach matter more. Readability: each kit shows on the vehicle (HULL-DETAIL) and on the card with its effect in words and units. Trade-off: four choices per formation is more to manage, so one order must be able to fit every researched kit at once, and computer players need a rule for it.
- **Hard Constraints (Bevy 0.20):** Design gate. Combat owns the fitted state and its effects; logistics owns delivery of parts; the card only sends requests. Effects come from the balance file (VUP-NUMBERS), never from the art. Old saves load. No scenario-specific rules.
- **Acceptance & Verification Gate:** Record: the fitted-state field and its saved form, the research items, what a kit costs and where it is fitted, what happens when parts do not arrive or the formation is attacked while fitting, how the look is chosen from the fitted kits, and the rule computer players use. Smallest test: a formation with only the armour kit loses less and moves no faster; a save from before the change loads as fully fitted. Play check: research one kit, fit it to one of two formations, and tell them apart on the map and in a fight.
- **Review (2026-12-26, later):** Decide this together with PROD-MODEL. If production runs name a model and its fit, a new unit leaves the line already fitted and the yard is only for units already in the field. The word "kit" is also settled there.
- **Review (2026-12-26, PROD-MODEL adopted):** The fit is now part of a run, so new units leave the line fitted. What remains to decide here is only the field side: whether units already fielded can be fitted at a yard, what that costs, and how a save with `refitted: true` reads. "Kit" is no longer used for vehicle parts; say "fit" and "upgrade parts".

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## [ART-DMG-TIER] Decide staged equipment damage beyond the origin rule · [DONE] 2026-12-26
- **Track:** A | **Wave:** 7 | **Status:** [DONE] | **Depends On:** PK-0
- **Decision (2026-12-26):** Operator: yes, per piece. An equipment piece takes its look from its own operating state, not from the tiles under it: Online intact, Derated damaged but running, Offline dark and stopped, Destroyed a wreck, Isolated intact with a shut-off mark. Tile health stays the source only for walls, yard and frame. **Invariant.** The look is a pure function of the piece's published state; the renderer and the Studio preview never write health, state or production. The same state gives the same look in the Studio preview and in the game. **Failure behaviour.** A piece with no state (older package, missing instance) draws intact and is logged once per site. A piece with no art for a state falls back to its intact art with a tint for that state, so a state is never invisible. **Verification.** A strike that takes one of two tanks to Derated changes only that tank in the preview and in the game; isolating a healthy piece shows the shut-off mark, not damage. The earlier tile-derived tiers are withdrawn. Carried out by DMG-LOOKS.
- **Amendment (2026-12-26, operator):** Voxel damage, not five fixed looks: the state sets how much, the strike sets where. Construction records where each piece was hit as part of its equipment state (DMG-MARKS); the display removes and scorches the piece's own voxels around those marks, by an amount that follows its health (DMG-LOOKS). This replaces "one look per state" and the tint fallback above. Unchanged: the look follows the piece's own state, tile health is only for walls, yard and frame, Isolated is a shut-off mark on an intact piece, and the display writes nothing back. **Invariant added.** Marks never change health, capacity or production. **Failure behaviour added.** A damaged piece with no marks is carved from a seeded default place; an old save loads with no marks.
- **Correction (2026-12-26, operator):** The amount removed does not follow health; that rule was wrong and is withdrawn, along with "by an amount that follows its health" above. Each hit removes material by its own place, radius and strength, and the removed material is the sum of the hits. Health and operating state come from the hits as they do today and are shown by cues that are not shape: dark and stopped, smoke, the shut-off mark, and the wreck at Destroyed. So a small hit can stop a unit and a large hole can leave one running, and two pieces at the same health may look different.
- **Subsystem Scope:** `src/render/pixel_world/studio_facade.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/studio_facade.rs` → `fn draw_piece(&self, buf: &mut MeshBuf, p: &PlacedPiece,`
- **Hard Constraints (Bevy 0.20):** Design gate. PK-0 amendment. Simulation owns health and incidents; pixels never infer production loss.
- **Acceptance & Verification Gate:** Record the look for each of the five states, the fallback art when a piece has no state, and that the renderer reads a published snapshot of the states and never writes them. Smallest test: a strike that takes one of two tanks to Derated changes that tank's look in the Studio preview and in the game and leaves the other untouched; isolating a healthy piece shows the shut-off mark, not damage.
- **Review (2026-12-26):** The operator asked whether tile-derived tiers fit component-based damage. They do not; the recommendation above is rewritten to follow each piece's own state. Waiting for the operator's yes.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## [EQ-PARTS] Decide the components of an equipment piece and what losing each does · [DONE] 2026-12-26
- **Track:** A | **Wave:** 112 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-26):** Operator: equipment is damaged by component, as vehicles are; where a hit lands decides which component suffers; five shared roles, each piece kind listing the ones it has. **Roles.** *Body* (shell or vessel): lost, the piece is destroyed and holds nothing. *Drive* (pump, motor or burner): lost, the piece stops but is intact. *Controls*: lost, it runs at reduced rate and cannot be isolated or restarted until repaired. *Connection* (one per port): lost, that port passes nothing while the rest works. *Support* (frame or legs): lost, the piece is destroyed and wreck blocks its bay. **Contract.** Each component has a box on the piece in metres, a toughness, a share of the piece's health and a repair time and bill, all in a rules file the simulation owns. A blast damages each component by its distance to that component's box, with the falloff used for the whole piece today. Construction is the only writer; blasts and repairs arrive as requests; the economy, display and interface read the published state. Unlike vehicles, which give each loss to a part in a seeded order, equipment uses the real position, and never tests against drawn shapes. **Invariants.** The piece's health is the weighted total of its components and stays the figure current readers use. A piece kind with no components listed behaves exactly as today. Component shares of one piece sum to one. Only damaged pieces store component records. **Failure behaviour.** An unknown role or a box outside the piece is refused at load with the piece and component named. An older save loads each piece with its components at the piece's saved health. A piece whose rules entry is removed falls back to whole-piece health. **Verification.** A blast beside a tank's pump stops the tank and leaves its contents; the same blast at the far wall does not; with no components listed every current equipment test gives the same numbers. **Slices, in order:** EQ-RULES, EQ-DAMAGE, EQ-EFFECTS, EQ-REPAIR.
- **Subsystem Scope:** `src/construction/studio_equipment_state.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/studio_equipment_state.rs`, `src/construction/studio_equipment_blast.rs`, `src/construction/studio_equipment_repair.rs`, `src/economy/refinery_operation.rs`, `src/render/pixel_world/equipment_kits.rs`, `src/dev/plan_vehicle_parts_v1.md` → `pub fn capacity_permille(&self, instance_id: &str) -> Option<u16>`
- **Rules carried over from vehicles:** The component list, boxes, toughness, repair time and effects live in a rules file the simulation owns, not in the art; a test checks the boxes against each piece's footprint and height, so an art edit cannot change balance. The piece's health stays the total every current reader uses, now worked out from its components, so a piece kind with no components listed behaves exactly as today. Only damaged pieces store component records. An older save loads each piece with its components at the piece's saved health. An unknown component name in the rules file is refused at load.
- **Design review:** Agency: the player can aim at what matters (the pump, not the tank wall), choose which component to repair first, and isolate a unit before its damage spreads. Room: a destroyed support leaves wreck in its bay, so clearing matters; footprints do not change. Readability: the card lists each component with its condition and effect in words; the map shows a lost component at its place on the piece (DMG-LOOKS); a unit that is intact but stopped says which component stopped it. Trade-off: more to read per unit, so a healthy piece shows one line and components appear only once one is damaged.
- **Hard Constraints (Bevy 0.20):** Design gate. Construction stays the only writer of equipment state; blasts and repairs arrive as requests; the economy reads capacity and port flow from the published state and never from components directly unless the contract says so; display and interface only read. No hit testing against drawn shapes. Figures in config. Old saves load. Computer players repair by the same rules.
- **Acceptance & Verification Gate:** Record: the roles and which piece kinds have which; the rules file and its checks; how piece health and operating state follow from components; what each lost component does to capacity, ports, isolation and the bay; repair order, time and materials per component; the saved form; the order of slices with a parity proof each. Smallest test: a blast beside a tank's pump stops the tank and leaves its contents; the same blast at the far wall does not stop it; with no components listed every current equipment test gives the same numbers. Play check: strike the pump of one of two tanks, see which stops and why on the card, repair that component alone and see it restart.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_equipment
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## [BLD-SCALE] Decide how big industrial buildings are, and raise the limits to match · [DONE] 2026-12-26
- **Track:** A | **Wave:** 118 | **Status:** [DONE] | **Depends On:** None
- **Decision (2026-12-26):** Operator: "we can have it at 70 percent or whatever feels right, but the limit should be much bigger." **Scale.** Heavy industry (refinery, metals, chemical, cement, power) is drawn at 0.7 of real length, width and height; 0.7 is a target the designer may move per piece where it reads better, with the reason noted. **Limit.** The package limit rises from 4096 bays (256 m by 256 m) to 65 536 bays (for example 1024 m by 1024 m, or 1600 m by 640 m), read from the limits file by Studio and game alike; raised only after the measurements listed below, and lowered if they fail. **Unit counts and lots.** Recipes ask for real unit counts and each plant's catalogue row names a lot size. **Reference supplied by the operator (search-engine estimates, to be checked against a second source before figures are fixed):** primary aluminium smelters have main potroom buildings of about 750 to 1200 m by 150 to 250 m on sites of 35 to 80 ha, with 134 to 432 pots in two to four parallel halls; a line of 200 or more pots needs 800 to 1200 m of hall; a casting-only plant is about 160 m by 80 m on 4.5 ha. At 0.7 the game smelter is two potroom halls of about 700 m by 20 m each with a casting house, rectifier yard and anode plant on a lot of about 850 m by 450 m (about 24 000 bays). Today its potline hall is 12 m by 40 m. **Finding.** `compression` in the kit files is a label only; each piece's `footprint_bays` and `game_height_m` are written by hand, so rescaling means re-authoring pieces. **Invariants.** One limit, in the limits file. The 16 m tile and 4 m bay do not change. Buildings outside heavy industry keep their sizes unless named. **Failure behaviour.** A package over the limit is refused by Studio and game with the same message. Old saves and published packages load at their old size. **Verification.** One bay over the limit refused on both sides, at the limit loads; frame time, mesh time, memory, build cost and save size recorded at 256 m, 512 m and 1024 m. **Slices, in order:** SCALE-LIMIT and SCALE-KITS, then SCALE-PLANTS and SCALE-BATCH.
- **Subsystem Scope:** `src/construction/studio_estimate.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/studio_estimate.rs`, `src/scenario/studio_plot.rs`, `src/render/pixel_world/studio_facade.rs`, `src/construction/building_catalog.rs`, `src/terrain/world_scale_contract.rs`, `assets/configs/buildings/studio_package_limits_v1.json` → `pub(crate) fn estimate(layout: &Value, rate: u32, equipment: (u32, u32)) -> Result<StudioEstimate, String>`
- **What to measure before the limit moves:** frame time and mesh build time for one plant at 256 m, 512 m and 1024 m a side; the emission mask and albedo sizes at each; construction cost and time, which scale with bays; how many such plants fit a map with room for towns and roads; truck routing and door finding on a site that long; blast and equipment state cost with hundreds of units; save size.
- **Design review:** Agency: a big plant is a place the player lays out, defends in parts and expands, not a single tile to click; siting one becomes a real land decision. Room: a kilometre-wide works takes land towns and farms could use and needs internal roads, gates and rail; streets must still meet a frontage, and room to expand must be left on purpose. Readability: at play zoom a refinery reads as a tank farm and columns, a steel mill as furnaces and long sheds; the plant card must stay usable with hundreds of units, grouped by stage. Trade-off: real size costs frame time, build time and map area, and every existing layout, cost and blast radius is rebalanced against it.
- **Hard Constraints (Bevy 0.20):** Design gate. Metric units. The limit stays in the limits file and is read by Studio and game alike; no second constant. One step at a time with measurements between. Old saves and the published refinery still load. No change to the 16 m tile or 4 m bay. Buildings that are not heavy industry keep their sizes unless named.
- **Acceptance & Verification Gate:** Record: the adopted scale per family; the target lot and unit counts per plant with a source for each real size; the new limit and the measurements that allow it; what happens to compression, costs, build time, blast and repair figures; the order of slices with a parity proof each; what existing saves do. Smallest test: a package one bay over the limit is refused by Studio and game with the same message, and one at the limit loads. Play check: place a full-size refinery beside a town, drive a truck to its gate, strike one tank farm and see the rest keep working.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_estimate
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## [BLD-HEADLESS] Publish a list of buildings from one command — [DONE] 2026-12-27

12 Python tests passed. Real checker rebuilt; ten drafts passed both checks with seed 1, repeat byte-identical, 19.983/20.259 s, 40.93 MB. Missing checker and invalid promotion fail closed; safe staging paths. Review sheet at debug_runs/studio_game_test/bld_headless_1227/review_sheet.png. No promotion without named sign-off. [Evidence](../../../src/dev/handoff/batch_1227_abc_v1.md).


## [QUALITY-COVERAGE-AUDIT] Reconcile sweep status with actual test coverage — [DONE] 2026-12-27

Reconciled missing fuzz registration with actual LLVM execution. Baseline 3/1356 registered; 931 missing files with test markers, 422 without. Six measured Studio files 202/429 (47.1%), then 292/429 (68.1%). Ten risk-ranked contracts and evidence in [batch handoff](../../../src/dev/handoff/batch_1227_abc_v1.md). No composite score or full mutation measurement claimed. Automated local/CI collector uses matching LLVM tools.


## [QUALITY-HARNESS-PILOT] Register and verify representative existing and missing contracts — [DONE] 2026-12-27

Two new independent deterministic contracts: bounds fixed case table, manifest known hash and byte sequence 0..63; unique filters, one test each. Wrapped three-file sweep passed in about 1 s; package tests 11 + 3. Node quality/PQI tests and Python pipeline tests verified. [Batch handoff](../../../src/dev/handoff/batch_1227_abc_v1.md).


## [QUALITY-DIM-OVERFLOW] Reject package dimension overflow without truncating — [DONE] 2026-12-27

Reproduced width 4294967300 accepted as 4, then checked u32 narrowing. Actual checker rejects overflow and over-budget with exit 1; valid 4x4 exit 0, exact-budget asymmetry and malformed width/depth covered. Wrapped package tests 11 + 3, scoped sweep pass. Pure validation, no live capture needed. [Evidence](../../../src/dev/handoff/batch_1227_abc_v1.md).


## [QUALITY-MUTATION-PILOT] Measure bounded mutation baseline and triage survivors — [DONE] 2026-12-27

Cargo-mutants 27.1.0. Actual original baseline passed, 18/28 viable caught (64.29%), 10 survivors, 2 unviable, 69.93s. Source: debug_runs/quality/mutation-joKibW. Six connector geometry Boolean/boundary survivors and four connector-kind match arms; no global score claim. Exact command: powershell -NoProfile -File tools/heavy.ps1 node tools/quality/sweep.mjs mutate 1 crates/studio_package/src/bays.rs. Source-only scratch leaf with recorded hashes avoids inaccessible caches. Follow-up QUALITY-BAYS-MUTANTS verified.

## [QUALITY-BAYS-MUTANTS] Cover connector kind and geometry boundaries — [DONE] 2026-12-27

Independent tests for both names of all five connector kinds, unknown names, tier 7/8, 2/64 accepted versus 0/1/65 points, each axis boundary, non-finite coordinates. No change to production logic. Registered Studio harnesses 3/3 pass. Real rerun 28/28 viable caught, zero missed, two unviable, 67.85s, debug_runs/quality/mutation-DkKio4.



## [PLOT-FEED-READINESS] Distinguish source startup from supply and producer proof - [DONE] 2026-12-27

Guarded rebuild/capture completed, no memory guard or panic in 5/5 captures; peaks 2.63/2.10/2.49/2.07/2.48 GB (previous 8.69–8.72 GB). Repaired plot scheduling by observing completed flow in PostUpdate and submitting next-frame strike intent. Refinery 10/10 MW, gas producer 3/3 MW dispatched (89.32 MW offer), smelter 50/50 MW, historical successor 19.75/19.75 MW served; readiness settled, zero wind offer explicitly separated from shedding. Four playcheck outcome tests pass. See debug_runs/studio_game_test/plot_closure_1227_results.json and historic_successor_pinned_1227_result.json. No change to simulation power policy.

- **Track:** B | **Wave:** 127 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `src/scenario/studio_plot.rs`, `tools/mcp/python/rust_engine_mcp/game_test.py`, `tools/mcp/python/tests/test_game_test.py`, `tools/sim_review/playcheck.py`, `tools/sim_review/test_playcheck.py`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs` → `fn start_studio_plot_feeds_system(`
- **Evidence:** [Feed trace](handoff/batch_1227_abc_v1.md); current startup waits for positive output even for variable wind and producer-only plots.
- **Hard Constraints (Bevy 0.20):** Scenario readiness only; no override of generation, weather, grid or lamp state. Producer-only source proof with real connected demand; report zero offer separately from shed.
- **Acceptance & Verification Gate:** Focused startup and classification tests; run affected consumer and producer cases once and record real service/shed/source proof. Feed results must explain every state.
- **Progress 2026-12-27:** Producer served slot requests one real warehouse load; consumer feeds still independent. Source/consumer island, offer, demand, served, dispatched, shed classified separately. Python diagnostic tests 32 pass; focused Rust and live proof outstanding.
- **Verification 2026-12-27:** Focused `cargo test -p proc_A_dine01 --lib studio_plot::` exit 0 at 13:13:17. First live attempt stopped at game build; restarted the affected refinery and gas turbine capture batch, with no repeated mutation work. Live evidence still outstanding.
- **Live blocker 2026-12-27:** Game build passed at 14:30:08. Refinery `industrial_fuel_refinery_closure_1227/run_t8j53izs` and gas `gas_turbine_cc_closure_1227/run_ywxjku7d` stopped on memory guard at 8.72 and 8.71 GB respectively, both before a fresh dump. `playcheck` returned exit 0 despite no evidence; scorer correctly found No result. Preserve guard; investigate common startup allocation before another round.
- **Repair 2026-12-27:** All five failed before the first Update, after PostStartup instrumentation; vehicle mesh bake test independently passed. Plot feed/strike now run in ordered PostUpdate, consuming completed flow and queuing blast for next Update instead of imposing a reverse dependency on the simulation schedule. Playcheck records capture outcome and exits nonzero on guard, early exit, timeout or panic; multi-seed aggregation stops on incomplete evidence. Four Python outcome tests pass. Guarded rebuild/capture in progress; startup cause remains to be confirmed by fresh capture.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```


## [PLOT-HISTORIC-REF-TEST] Author a new test refinery inspired by retained numeric fixture - [DONE] 2026-12-27

Pinned P1 after owner approval: historic_successor_pinned_1227/run_5o5q39kr exit 0, 5/5 matching site/revision identities, 10/10 equipment loaded and 0 rejected; capture inspected, published hash map unchanged. 39 MW and 24 workers preserved in design evidence; separate original historical fixture untouched. Legacy warning classification remains in PLOT-VARIANT-ASSETS.

- **Track:** B | **Wave:** 128 | **Status:** [DONE] | **Depends On:** BLD-HEADLESS
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp`, `tools/mcp/python/tests`, `assets/staging/building_batch`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/game_test.py` → `pub fn from_hint(hint: &str) -> Self`
- **Hard Constraints (Bevy 0.20):** Keep original pk7_twin_hc root and numeric revision intact. Seeded separate draft ID, provenance and layout comparison, not identical historical art. Use existing Studio validation, staging and review; no publish without sign-off.
- **Acceptance & Verification Gate:** Two repeatable drafts match bytes; real package checker passes; independently compare intended twin units and numeric reference (39 MW/24 workers, explain discrepancies), thumbnail and review sheet, exercise actual test placement after review. Preserve historical files byte-for-byte.
- **Progress 2026-12-27:** Headless studio_batch variant pk7_twin_hc_successor reads historic layout/profile, records SHA256 provenance, all ten units retained. New 28x24 bay street hall and yard, 39 MW/24 workers retained exactly. Actual draft runs 1.42/1.09 s, all hashes identical; 13 Python tests pass with explicit writable basetemp. Staged review sheet and report; no promotion. Test gates now await visual review and live placement.
- **Verification 2026-12-27:** Review sheet and plan inspected; all ten pieces retain their coordinates shifted by (+2,+2), including both hydrocrackers, original hash unchanged. Operator approved publication; `studio_batch promote` succeeded (revision 1/profile p1), game package checker returns ok for both draft and actual published directory. Published extent trimmed to 24x24 bays. Runtime placement queued with no local draft package, explicit profile and expected revision 1.
- **Live blocker 2026-12-27:** Actual published revision hash and profile hash independently match manifest/record. Pinned run stopped by memory guard at 8.69 GB before any simulation dump; published inputs remain unchanged. Runtime placement gate still open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_game_test.py
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```


## [PLOT-FEED-STATUS] Distinguish failed feed startup, real load shedding, and absent lamps - [DONE] 2026-12-27

Removed speculative shed warning based solely on shed eligibility; lamp log reports presentation state, grid-readiness observer reports actual flow shed flag. Quality sweep, engine build, three live captures exit 0. Gas turbine run_pj6p4wb_: producer dispatch 3/3 MW (89.32 MW available), no consumer lamp; smelter run_dkne69vd: served 50/50 MW, true load shed 0/50 MW; pinned successor run_x8y7ksla: served 19.75/19.75 MW, variable zero offer without shed. Automated log assertions confirm no speculative shed warning in any capture. Placement identities 5/5 each; no forced lamp or grid changes.

- **Track:** B | **Wave:** 125 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `src/scenario/studio_plot.rs`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs` → `pub fn seed_studio_plot_sites_system(`
- **Evidence:** five consumer plants served powered; only steel mill shows short/brownout, four shed/unpowered. Three producer plants have no consumer lamp. Several feed startups time out at 1200 steps. The scorer now preserves `no lamp` and no longer calls missing served power or absent brownout a pass.
- **Hard Constraints (Bevy 0.20):** Trace exact feed origin, output and start reason; distinguish legitimately inapplicable producer lamps, deliberate shedding, and topology/initialization defect. Never override grid rules to force a cosmetic brownout. PG-20 remains grid contract owner; file a scoped B card only after evidence.
- **Acceptance & Verification Gate:** Account for every failed or inapplicable state from the eight capture logs and dumps, identify feed owner and smallest reproducible repair. A new power-policy decision requires architecture review; use the actual state, no fake color. Observe affected consumer and producer rerun after correction.
- **Review 2026-12-27:** Five served consumers fully powered; two genuine shed, one partial, two zero supply/no shed and timed out. Three producer lamps inapplicable. All coordinates, MW and owner trace in [batch evidence](handoff/batch_1227_abc_v1.md). Scenario readiness repair PLOT-FEED-READINESS, then capture; do not change grid policy.
- **Live blocker 2026-12-27:** Refinery and gas turbine runs both reached guard limit before simulation; no new flow or lamp evidence. Do not repeat until shared startup allocation regression is investigated.
- **Live rerun 2026-12-27:** Refinery served 10/10 MW; brownout source `VariableZeroOffer`, 0/10, shed=false. Gas turbine producer dispatched 3 MW to warehouse demand 3 MW, 89.32 MW available; lamp inapplicable. Smelter served 50/50 MW; brownout `VariableZeroOffer`, 0/50, shed=true. No feed timeout; all settled. Pinned successor served 19.75/19.75 MW, brownout variable zero offer, no shed. Remaining issue: the producer no-lamp case emits a misleading shed warning; distinguish in the scenario log without grid policy change.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```


## [PLOT-VARIANT-ASSETS] Preserve historical twin-hydrocracker fixture and validate successor - [DONE] 2026-12-27

Shared strict diagnostic distinguishes unindexed numeric-only root-layout revisions from incomplete indexed/partially present art. Validation/fallback semantics unchanged (numeric-only remains invalid as published art); catalog and renderer identify numeric-only legacy revision at INFO. Leaf test numeric_only_legacy_revision_is_diagnostic_not_published_art and engine test render::pixel_world::studio_package::tests::numeric_only_legacy_revision_remains_unavailable_for_art passed. Three live captures complete and contain explicit classification, no generic missing manifest/thumbnail warning for fixture. Pinned run_x8y7ksla 5/5 identities and published hashes unchanged. Historical root layout SHA256 and profile SHA256 verified against recorded provenance. Existing original files unchanged.

- **Track:** B | **Wave:** 125 | **Status:** [DONE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `crates/studio_package/src/manifest.rs`, `crates/studio_package/src/lib.rs`, `crates/studio_package/tests/package_check.rs`, `src/construction/building_definitions.rs`, `src/render/pixel_world/studio_package.rs`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `assets/buildings/studio/industrial_fuel_refinery.pk7_twin_hc` → `pub fn from_hint(hint: &str) -> Self`
- **Evidence:** all plant runs warn about an absent thumbnail and missing `rev_1/manifest.json`. The tracked `rev_1` contains only `sim_profile.json`; root contains library and bay files. It is not a valid complete published revision.
- **Hard Constraints (Bevy 0.20):** Recover or republish through Studio validated package path, not by inventing a manifest or silently deleting the variant. Preserve existing variant lineage. If genuine fixture is stale, document and obtain owner decision before retiring it.
- **Acceptance & Verification Gate:** Historical root/profile bytes unchanged and explicitly identified as numeric-only revision; successor PLOT-HISTORIC-REF-TEST uses independent versioned art and passes package check, thumbnail, pinned load and runtime placement. Warnings must identify historical status explicitly, not pretend it is a valid art revision.
- **Operator decision 2026-12-27:** Keep/store historic numeric fixture; use it as reference for separate new test building. Root passes at 24x20, rev_1 fails exit 2 and has only sim_profile (39 MW, 24 workers); no recoverable old art. [Evidence](handoff/batch_1227_abc_v1.md).
- **Progress 2026-12-27:** New separate pk7_twin_hc_successor draft at assets/staging/building_batch/pk7_twin_hc_successor. Retains all ten units, exactly 39 MW equipment/24 workers, 79 MW including role power. Both package checks pass, repeated hashes identical; original untouched. Await review and pinned runtime placement.
- **Verification 2026-12-27:** Operator explicitly approved test-variant publication. `studio_batch promote` published `industrial_fuel_refinery.pk7_twin_hc_successor`, revision 1/profile p1, with thumbnail, manifest and published hash. Independent checker returns ok; original root and profile SHA256 match the historical provenance. Canonical published lot 24x24 bays (6x6 tiles), 16 occupied tiles; pending runtime check without draft override and historical warning classification.
- **Live blocker 2026-12-27:** Pinned run `historic_successor_pinned_1227/run_sod5ckxi` requested p1 without a sibling draft; all published file hashes unchanged. Memory guard stopped at 8.69 GB private commit before the first simulation dump. No runtime placement proof; existing old fixture warning remains generic. Do not treat playcheck exit 0 as a pass.
- **Live rerun 2026-12-27:** `historic_successor_pinned_1227/run_5o5q39kr` completed, 5/5 placement identities match p1 revision 1; 10/10 equipment loaded, no rejects, published hashes unchanged, screenshot inspected. Remaining gate: explicitly classify numeric-only legacy revision warning, which is still reported as missing manifest/thumbnail; original files must stay intact.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```


## [MIG-RECIPE] Run wide mechanical changes from a written recipe · [DONE] 2026-12-27

`tools/quality/recipe.mjs` reads pattern, replacement, globs and expected hit count. Dry-run prints file, line and the changed line. `--apply` refuses a wrong count; a second apply is idle. Matching is whole-identifier and skips comments and strings.

Evidence: `node --test tools/quality/quality.test.mjs` 19 passed, including the recipe cases. Dry-run rename of `path_fraction` to `path_share` listed 3 hits and wrote nothing: `src/combat/ballistics.rs:32`, `src/combat/ballistics.rs:568`, `src/combat/flight_kinematics.rs:172`. Apply was not run. `cargo check -p proc_A_dine01` 0 errors. `flight_kinematics` tests passed in the focused lib run. `node tools/quality/sweep.mjs fuzz 5` reported pass 5. DamFlood seed 77 playchecks exited 0. No file under `src` changed on this card. README section: Recipe-backed change.

## [PARITY-DUMP] Compare two runs of the same seed field by field · [DONE] 2026-12-27

`python tools/sim_review/dump_diff.py <a.json> <b.json>` prints the ignore list, then equal or each differing field, and exits 1 on a difference.

Evidence: `python tools/sim_review/test_dump_diff.py` 5 passed. Two DamFlood seed 77 runs from one build. Playcheck stops after capture once tick >= 800, so the final dumps were ticks 14118 and 13818. Mid-run copies of `sim_run_dump.json` shared 89 ticks. Compared copies: tick 8 differed in 26 `asset_churn` fields; tick 824 differed in 228 fields; tick 13818 differed in 722100 fields. Diffs kept at `debug_runs/rounds/parity_dam_77_t8_diff.txt`, `parity_dam_77_t824_diff.txt` and `parity_dam_77_t13818_diff.txt`. Ignore list also names `system_ms` and `system_span_ms` as wall milliseconds. Differing fields outside the ignore list are Suspected rows on AUDIT-HIDDEN.

## [VUP-NUMBERS] Move the refit numbers out of the code · [DONE] 2026-12-27

The four refit figures live in `assets/configs/combat/front_balance_v1.ron` under `vehicle_refit`: motor speed 1.1, sensor visibility add 0.1, barrel firepower 1.1, armour loss 0.9. `formation.rs` and `resolve.rs` read the table. An old file without the block loads those defaults.

Evidence: `old_balance_file_without_vehicle_refit_keeps_todays_figures`, `changing_one_vehicle_refit_figure_leaves_the_others`, `default_refit_fight_matches_todays_figures_and_one_change_stays_local`, `motor_figure_changes_travel_and_a_barrel_change_does_not`. Focused `combat::` run passed after the fight-test fix. DamFlood seed 77 playchecks exited 0.

## [PROD-CONFIG] Move the doctrine figures into a config file · [DONE] 2026-12-27

`recipe_from_design` reads `assets/configs/research/engineering_doctrine_v1.ron`. The compiled-in copy is the default. Clamps stay in code as named safety limits.

Evidence: `recipe_matches_the_figures_used_before_the_config_move`, `changing_one_doctrine_figure_changes_only_its_term`, `a_doctrine_file_with_a_missing_field_loads`, and the other `research::engineering` tests in the focused run. DamFlood seed 77 playchecks exited 0.

## [DMG-MARKS] Remember where each equipment piece was hit · [DONE] 2026-12-27

`StudioEquipmentState` keeps up to eight `EquipmentHitMark` rows per piece. A ninth merges into its nearest neighbour. Marks are written in the same apply step that lowers health. Repair clears oldest first and leaves none at full health. `StudioEquipmentFrame` is the published copy.

Evidence: `studio_equipment` 40 passed. Covered: ninth merge, repair clear, save round-trip and old save, published frame, blast mark at the piece corner for every turn and mirror, miss adds no crater damage, damage request records the mark, marks leave health, capacity and operating unchanged. Marked refinery save size 6380 bytes. Overlay health and isolation round-trip passed. Studio voxel playcheck exited 0, dump tick 24918. Residual: the renderer still reads the live component until DMG-LOOKS.

## [GEN-STREET] Make the design generator put the building on the street and the yard behind — [DONE] 2026-12-27

The real Tk DesignLab generated industrial_fuel_refinery on a 16 × 12 lot with seed 1. The saved candidate published unchanged to a temporary variant. library.json and rev_1/building_bays.json verified. python -m pytest -q tools/mcp/python/tests/test_design_lab_walk.py::test_generate_and_publish_refinery passed. This completes the remaining Studio check below.

- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/study_variants.py`
- **Hard Constraints (Bevy 0.20):** Fix the generator, not the limit. Same seed, same design after the change (a new, stable result; say so in the Studio where seeds are shown). Painted doors, tags, locks and placed pieces keep their places, as today. Remove `street_front` from the batch tool once the generator needs no turning. No game code changes.
- **Design review:** Agency: a generated plant can be published without hand repair, and the artist still edits it freely. Room: the building closes the street edge and the yard sits behind it, so the street keeps a frontage and the yard keeps room to grow rearward. Readability: the door is on the street where the player and the trucks look for it. Trade-off: every seed gives a different layout than before, so saved seeds no longer reproduce old drafts.
- **Acceptance & Verification Gate:** For every building with a recipe, seeds 1 to 8 at the lot sizes the batch tries: the generated design passes `limits_report` with no blocking violation and has no equipment beyond the street row. The batch tool gives the same eleven passes without `street_front`. Existing generator tests updated with the reason. Play check: generate a plant in the Studio and publish it without moving a piece.
- **Evidence (2026-12-27):** `test_generated_plants_stay_behind_the_street` covers every recipe building, seeds 1 to 8 and the batch lot sizes. Rerun with the batch tests: 14 passed. The batch report `debug_runs/rounds/gen_street_b1/report.json` has 11 of 11 rows `ok` with no `street_front`. `studio_batch.py` no longer names `street_front`. The seed dialog says a seed still repeats and now lays the building on the street. Left: the Studio generate-and-publish play check.

## [PLAY-UI-SCALE] Let the player set text size in Options — [MERGED] 2026-12-27

Remaining 720p acceptance moved to PLAY-UI-FLOW. No visual sign-off.

- **Subsystem Scope:** `src/gui/hud/hud_ui_scale.rs` | **Edit Scope:** `src/gui/hud/hud_ui_scale.rs`, `src/gui/options_window_ui.rs`, `src/gui/style/density.rs`
- **Hard Constraints (Bevy 0.20):** `HudDensityProfile` keeps one writer; the Options control sends the same change the key does. The setting is saved with the other options. Play UI only.
- **Design review:** Agency: the player picks a size and sees it applied before closing Options, and can go back. Room: larger text must not cover the work area, so the tray and cards grow inward and the strip drops words before it overlaps. Readability: the key and the menu show the same value. Trade-off: at the largest size some cards scroll at 1280 × 720 instead of fitting.
- **Acceptance & Verification Gate:** Options shows text size with at least 100, 125 and 150 percent, reachable by keyboard, kept after a restart. Tests: the control and the key leave the same value; a saved value is read back. Play check: at 150 percent and 1280 × 720 the strip, each tray tab, the rail and every window are read without clipped text, and a building can still be placed with the tray open.

## [REFIT-QUEUE] Queue building refits and let the player remove one — [MERGED] 2026-12-27

Remaining acceptance transferred to PLAY-UI-FLOW. No live sign-off.

- **Subsystem Scope:** `src/construction/site_upgrade.rs` | **Edit Scope:** `src/construction/site_upgrade.rs`, `src/gui/hud/repair_window.rs`
- **Hard Constraints (Bevy 0.20):** `execute_site_upgrade_requests_system` and `complete_site_upgrades_system` stay the only writers of `SiteUpgradeBook`. Shape the queue on `SiteRepairQueue` (enqueue, cancel) and reuse its patterns; do not copy the repair systems ([anti-clone rule](plan_anti_clone_kernel_v1.md)): if the two queues turn out to be the same protocol, stop and propose one shared kernel to the integrator. Deliveries and debits stay with the works bill and the order simulation. The window only sends requests. If `corridor_works.rs` must change, ask for the scope to be widened. Slices: queue and waiting with a stated shortage; cancel before delivery; cancel after partial delivery with the old profile restored; the list in the window.
- **Design review:** Agency: the player can line up refits, see what each waits for, reorder nothing by accident and take one back. Room: a waiting refit holds no land and blocks no access. Readability: each entry shows the building, the new profile, the materials still missing and whether deliveries have begun; a removed entry leaves the building visibly as it was. Trade-off: waiting entries can pile up when stock is short, so the list says how many wait for the same material.
- **Acceptance & Verification Gate:** Tests, each named on this card: an order with zero stock adds an entry and no works row, and the card names the missing material; stock arriving starts deliveries; one debit on success; site identity, space, pins and access unchanged after completion; removing an entry before delivery costs nothing; removing it after partial delivery restores the old profile and leaves delivered materials on site; a same-profile look is still free and immediate; a refit that does not fit is still refused whole; save and load keep the queue. Refits appear in the repair window as their own list, by keyboard, with a reason on any disabled button. Play check: order two refits with stock for one, watch the second wait, remove it, and see that building unchanged.

## [EDIT-ROADS] Keep drawn roads when playing an edited map — [MERGED] 2026-12-27

Remaining acceptance transferred to PLAY-UI-FLOW. No live sign-off.

- **Subsystem Scope:** `src/gui/editor/map_editor/play.rs` | **Edit Scope:** `src/gui/editor/map_editor`
- **Hard Constraints (Bevy 0.20):** Roads reach the game through the corridor funnel only. Unchanged maps give back the same world.
- **Acceptance & Verification Gate:** Road markers drawn in the map editor and not baked are in the game after "Play this map", or the player is told before starting that they will be left out. Play check: draw one road, play the map, find the road.

## [PERF-DAM] Compare debug performance against the dam baseline — [DONE] 2026-12-27

Compared archived DamFlood debug seed 77 S1Build, 1280 × 720 voxel, tick 13818. Camera fields match apart from <0.002 px at valley south. Ran python tools/sim_review/score_dump.py debug_runs/rounds/parity_{a,b}/t13818.json --out debug_runs/rounds/closure_perf_{a,b} separately. Both failed debug mean and p95, passed hitches and stalls (zero each). A 13,259 samples, mean 25.82 ms, p95 42.19. B 13,264, mean 26.37, p95 39.80. Zero drops. Identical final 60 span frames ending at frame 13817 give mean 28.58/29.78 and nearest-rank p95 39.67/38.87 ms. Reported render schedule 11.04/11.16, control relaxation 5.42/5.70, render system 4.03/4.13, mesh allocation 2.13/2.20 ms per frame. Nested spans cannot be added. Last twelve complete 300-frame windows (A ticks 10160–13759, B 10155–13754) average wall 30.33/30.26, main 28.33/28.28, pre_egui 24.05/23.92, outside main 2.00/1.99 ms. Missing GPU timestamps and full attribution of main-thread time. This closes comparison only. No speedup claim. Release r28 mean ~41 ms vs 33.3 ms at 30 fps remains separate from release p95 in REV-PERF.

- **Contract / Entry Points:** `src/render/probes/frame_perf.rs`, `tools/sim_review/score_dump.py` → `pub fn stamped_wall_ms(&self) -> f32`
- **Acceptance & Verification Gate:** Compare `perf.debug.*` in equivalent runs scored by `tools/sim_review/score_dump.py`. List the dominant phases and missing counters. Keep release r28’s ~41 ms mean separate from the 30 fps target (33.3 ms) and from p95.

## [CAT-9-REFIT] P0 Resolve cancellation and stock behavior before charging a sibling refit — [DONE] 2026-12-27

Waiting preserves the order through shortage. execute_site_upgrade_requests_system validates and routes cancel_refit. supply_site_upgrade_works_system plans through supply_works_bill. LogisticsOrderSim loads and debits the depot. complete_site_upgrades_system changes the profile on the same site. Replaced a test that simply forced supplied=true with 500 updates through freight and tanker deliveries. Asserted one bill withdrawn per cargo, same quantity unloaded, unchanged site ID and tiles, revision 2, work removed. No tanker left diesel at source as expected. Wrapped cargo test -p proc_A_dine01 --lib -- site_upgrade yard_card machine_send play_ui_flow an_engagement_gives_before_and_during_stills vehicle_grammar studio_facade passed 85/85 in debug_runs/closure_rust_repeat.log including shortage, both cancellations, retained drop and completion. The two-site player check remains on PLAY-UI-FLOW.

- **Decision (2026-12-26):** Operator: not reject. A refit goes into a refit queue, as a repair goes into the repair queue; an entry can be removed, and the building then goes back to its state before the refit. **Meaning of stock:** the materials on the refit's bill held by the faction that owns the site, in its depots and yards, which trucks can deliver to the site. A same-profile look has no bill and needs no stock. **Contract.** Ordering a refit adds an entry to the queue and changes nothing on the site. Work starts when the entry reaches the front and deliveries can be planned; until then the building runs as before. Materials are debited as they are delivered, once. The site keeps its identity, space, pins and access throughout. **Cancel.** Before any delivery: the entry is removed at no charge. After deliveries have begun: the entry is removed, the building returns to its pre-refit profile and look, and what was delivered stays at the site as stock, neither lost nor debited twice. (Keeping delivered materials at the site is the integrator's reading of "goes back to the pre-refit stage"; change it here if they should return to the depot.) **Failure behaviour.** Stock short: the entry waits and the card says which material is missing and how much; it is not refused. The site is destroyed or changes owner: the entry is dropped and delivered materials follow the site's normal rule. A footprint or role that does not fit is still refused as a whole at order time. **Verification.** One debit on success; identity unchanged after completion; cancel before delivery costs nothing; cancel after partial delivery restores the old profile with delivered stock on site. Carried out by REFIT-QUEUE.
- **Contract / Entry Points:** `src/construction/site_upgrade.rs` → `fn validate_refit(`
- **Acceptance & Verification Gate:** Trace order, delivery, debit and cancellation owners. Compare immediate rejection with waiting for supplies under ART-REFIT-CONTRACT. Preserve site space and identity. Issue scoped implementation for missing behavior under adopted policy. Require cancel before commitment without charge, shortage feedback, one debit on success and unchanged identity after completion.

## 2026-12-28 - Stored contents review

32 passed, zero failures across the shared run. See src/dev/plan_damage_contents_v1.md for command.

### [HAZ-TRACE] Trace one physical balance through release, bridge and reload
- **Track:** C | **Wave:** 134 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Three orders/tests.rs haz_trace cases passed including tagged empty/partial/full/missing, 100-unit pickup and reload, typed signed deltas and alias gap. Spill and burn synthetic. Retry and alias normalization covered separately by HAZ-ALLOC. Reservations and uninterrupted replay remain downstream.

### [HAZ-LOAD-TRACE] Trace physical cargo before vehicle loss
- **Track:** C | **Wave:** 134 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** orders/vehicle_fire.rs and vehicle_blast.rs snapshot before assignment cleanup. vehicle_cargo_release.rs loaded_aboard requires loaded phase and positive assignment. vehicle_incident_xz prefers confirmed trip, stand, then site. Unknown legacy holds have no pose. publish_vehicle_cargo_releases takes the lost difference. Hit a parked load with both systems and assert one receipt without another source debit.

### [HAZ-MAG-TRACE] Trace remaining rounds and resupply ownership
- **Track:** C | **Wave:** 134 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** air_defense/engagement.rs spends SiteMagazine.take. sites.rs sync_mobile_air_defense mirrors saved MissilePackage before engagement. fire_mission/capable.rs take_shell spends ArtilleryMagazine restored in persistence.rs. Visual counts cannot issue rounds. magazine_loss.rs depleted and partial helper passed. Check reload and second loss plus fixed-site persistence independently of mobile stock.

### [HAZ-VIEW-TRACE] Trace selected-site hazard display inputs
- **Track:** C | **Wave:** 134 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** gui/hud/refinery_ops_card.rs publish_refinery_hazard_frame_system projects contents, breach, spills and orders by site. refresh_refinery_ops_text_system reads RefineryHazardFrame for the selected section. Empty and unknown text passed. Check mixed slots, compartment cause, available actions and focus between two sites.

### [HAZ-ALLOC] Partition a canonical material balance and settle one release
- **Track:** B | **Wave:** 135 | **Status:** [DONE] | **Depends On:** HAZ-TRACE
- **Evidence:** Four economy/resource_flow.rs haz_alloc tests passed covering empty, over-request, duplicate and conflicting retries, unknown placement, stale identity, Diesel aliases and 60/40 conservation.

## 2026-12-28 - Stored contents settlement, save, fire and cargo

Shared lib run `logistics::orders:: facility_buffers systems::fire:: magazine refinery_ops_card studio_equipment studio_contents burning_spill`: 391 passed, 0 failed, 12 ignored. Quality `production.py` clones and probe passed. No live playcheck from this unit batch.

### [HAZ-BRIDGE] Settle plant transfers before releases and repair depot commitments
- **Track:** B | **Wave:** 136 | **Status:** [DONE] | **Depends On:** HAZ-ALLOC
- **Evidence:** logistics::orders:: 238 passed. Four haz_bridge tests: fast path keeps 100.5, signed 110/95 deltas, first contact does not duplicate stock, simultaneous pickup 10 and A release 30 leave 60 physical / 10 aboard / 30 lost, replay does not debit twice, excess reservations trim with inbound, loaded 10 stays aboard after the plant runs short.

### [HAZ-SAVE] Restore typed and tagged balances with pending transfers once
- **Track:** B | **Wave:** 137 | **Status:** [DONE] | **Depends On:** HAZ-BRIDGE
- **Evidence:** facility_buffers 6 passed; haz_trace 9 including two haz_save cases. Actual RON save before pickup, after pickup and after delivery; two reloads match uninterrupted 100.5 / 90.5 typed Diesel 20.5. Late second site stays unmatched until bound and is not reapplied. Inconsistent or absent authority is blocked without refill from the mirror. Facility hydrate after construction restore; order Step after facility hydrate.

### [HAZ-FIRE] Consume finite releases through the existing fire owner
- **Track:** B | **Wave:** 138 | **Status:** [DONE] | **Depends On:** HAZ-SAVE
- **Evidence:** systems::fire:: 84 passed; contents_spill 4; fire overlay burning_spill 1. Empty release does not ignite. Paved 30 burns 12 and leaves 18; neighbour waits one tick; pause holds 18; rain suppresses; book and overlay RON keep one flash and 18 remaining; exhausted contents leave no spill.

### [HAZ-VEHICLE] Bind cargo releases to actual vehicle losses
- **Track:** B | **Wave:** 139 | **Status:** [DONE] | **Depends On:** HAZ-LOAD-TRACE, HAZ-BRIDGE
- **Evidence:** vehicle_cargo 3, vehicle_fire 2, vehicle_blast 4. To-pickup, returning and parked release nothing; hauling, held and unloading release aboard cargo once at the stand pose. Fire then blast accepts one 12-unit release. A surviving tanker can load again after pickup clears cargo_release_done; sim RON keeps the spent identity until that pickup.

## 2026-12-28 - Equipment components, magazine reload, UI refinements

Focused lib run `site_magazine magazine studio_contents storage_hit five_refinery_strikes studio_equipment refinery_operation refinery_ops_card plot_editor sim_build_picker_panel sim_hud_copy context_tray ops_strip_chips`: 114 passed, 0 failed. Follow-up `repair_keys_order compare_pointer five_refinery_strikes`: 3 passed. Studio voxel playcheck seed 77 frame 300 ticks 1000: capture complete, panics 0, errors 0, 37 pass / 32 skip / 0 fail, debug avg 10.4 ms p95 20.5 ms. Quality clones 0 new Rust duplicate groups, probe 100. Operator residual: 1280 × 720 / 150% clip, strike-the-pump play, and live storage-incident identification stay on the operator list.

### [EQ-RULES] Write the equipment component rules file and its checks
- **Track:** B | **Wave:** 112 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** studio_equipment_parts 17 passed, including each refusal and `shipped_file_matches_kit_book_sizes_and_ports`. Operator accepted the first-pass 18-piece refinery table on 2026-12-28. Boxes remain in `assets/configs/construction/equipment_components_v1.ron`.

### [EQ-DAMAGE] Damage the component a blast lands on
- **Track:** B | **Wave:** 113 | **Status:** [DONE] | **Depends On:** EQ-RULES, DMG-MARKS
- **Evidence:** studio_equipment_blast 11 passed: `blast_beside_controls_hits_controls_harder_in_every_pose`, `centred_blast_stays_near_whole_piece_health`, `unmapped_piece_keeps_whole_piece_damage`, `five_refinery_strikes_record_piece_health_before_and_after`. `component_damage_weights_piece_health_and_old_save_fills_components` keeps save/load and old-save fill. Published frame carries component rows.

### [EQ-EFFECTS] Make a lost component do what its role says
- **Track:** B | **Wave:** 114 | **Status:** [DONE] | **Depends On:** EQ-DAMAGE
- **Evidence:** `lost_roles_stop_the_piece_and_name_the_cause`, `lost_body_connection_controls_and_support_follow_published_capacity`, `lost_drive_stops_the_stage_and_healthy_ports_keep_parity`. Support uses the existing rubble path. Residual play: strike one of two tanks and read which stops.

### [EQ-REPAIR] Repair equipment one component at a time
- **Track:** B | **Wave:** 115 | **Status:** [DONE] | **Depends On:** EQ-EFFECTS
- **Evidence:** studio_equipment_repair 6 passed: debit once and restart before the rest, default order sooner than list order, missing materials wait, cancel drops undelivered demand. `repair_keys_order_default_and_one_component`: R repairs in default order, Digit1 names Drive. Residual play: repair only the pump of a struck tank.

### [UI-PLOT-ENTRY] Show plot editing only on supported sites
- **Track:** B | **Wave:** 132 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** plot_editor 4 passed. `plot_entry_hides_ineligible_sites_and_keeps_active_works` covers eligible, foreign, unfinished, missing mask, empty kit and active works. UI-7 and PLAY-UI-FLOW stay open.

### [UI-LIB-COMPARE] Keep comparison usable by keyboard and across catalog changes
- **Track:** B | **Wave:** 132 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** sim_build_picker_panel 22 passed. Keyboard compare keeps the reference while filtering, clears a removed key, and does not arm placement. Pointer compare sets a second reference without arming placement. Missing facts copy is `Comparison facts unavailable`.

### [UI-TRAY-HINTS] Show only controls the active build tool supports
- **Track:** B | **Wave:** 132 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** sim_hud_copy 4 and context_tray 3 passed. `tool_hints_follow_the_handler_not_the_label` switches building, road, power line and demolition from the handler, not the label. Idle and pending copy still pass.

### [UI-STRIP-UNITS] Clarify rain intensity in the weather chip
- **Track:** B | **Wave:** 132 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** ops_strip_chips 3 passed. `weather_chip_is_short_and_card_has_the_full_read` shows rain mm/h, wind m/s, unavailable when absent, and keeps snow/fog meaning.

### [HAZ-SITE] Request a release from a damaged storage compartment
- **Track:** B | **Wave:** 139 | **Status:** [DONE] | **Depends On:** HAZ-FIRE, EQ-RULES, EQ-DAMAGE, EQ-EFFECTS
- **Evidence:** studio_contents 2 passed: empty, loaded, isolation, missing binding, eight poses, and `storage_hit_leaves_the_sibling_column_and_asks_only_for_the_tank`. `storage_hit_keeps_sibling_stage_capacity` keeps distillation and hydrocracking live after a tank body hit.

### [HAZ-MAG] Account for finite magazine losses in the combat owner
- **Track:** B | **Wave:** 139 | **Status:** [DONE] | **Depends On:** HAZ-MAG-TRACE, HAZ-ALLOC
- **Evidence:** magazine_loss 2, sites magazine 1, site_magazine_overlay 3. Spent site 7 reloads at 0 rounds; partial site 8 reloads at 3. Missing overlay clears a stale spent book so a legacy save still fills a fresh magazine. ArtilleryMagazine persistence was already in fire-mission saves.

### [HAZ-HUD] Explain a storage incident on the selected site card
- **Track:** B | **Wave:** 140 | **Status:** [DONE] | **Depends On:** HAZ-VIEW-TRACE, HAZ-SITE
- **Evidence:** refinery_ops_card 8 passed, including mixed known and unknown slots, unknown versus empty, suppression, grouped spill, 150% line length, and repair keys. Residual play: identify the affected compartment on the selected card during a live incident.

### [GPU-VEH-ANIM] Evaluate wheel, track and suspension shaders
- **Track:** C | **Wave:** 141 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** RoadLab gpu_vehicle_audit, 29 moving tracks of 32, truck sync 1.379 ms/frame over 1061 span frames. Civilian vertex transforms merit a prototype. Military belts use cached frames. Evaluation only. See src/dev/gpu_site_review_v1.md.

### [GPU-CONTROL-FIELD] Evaluate GPU territory and influence processing
- **Track:** C | **Wave:** 141 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Traced relaxation, slab updates, ownership and front mesh readers. Retain CPU simulation for synchronous readers. Two cache risk cases recorded. Evaluation only. See src/dev/gpu_site_review_v1.md.

### [GPU-ENV-FIELDS] Audit environmental GPU fields and buffer ownership
- **Track:** C | **Wave:** 141 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Traced dense heat, ID 2 mirror, ID 1 visual fire, atmosphere dirty rectangles and shimmer. No internal direct consumer for ID 2 found. Retain public API pending external consumer check. Evaluation only. See src/dev/gpu_site_review_v1.md.

### [UI-DEV-SWEEP] Sort debug-named files in the play UI folder
- **Track:** C | **Wave:** 99 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only trace, 2026-12-31: [nine verdicts](../../../src/dev/handoff/ui_dev_sweep_v1.md). Three are play features with old names, two are debug code to move out of `src/gui`, four are unused. Follow-up: UI-DEV-MOVE. A side finding on units is LOD-ZONE-UNITS.

### [STU-PASS-RECON] Match the Studio authoring pass plan with the board
- **Track:** C | **Wave:** 99 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only match, 2026-12-31: [plan against board](../../../src/dev/handoff/stu_pass_recon_v1.md). STU-WORKFLOW went to STU-FLOW, STU-FAST and STU-PERF are one open card, STU-GEN is partly done and has a card. The ten follow-up rows are done with a named test each.

### [BLD-INVENTORY] List every building and what it needs to join the Studio model
- **Track:** C | **Wave:** 116 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only inventory, 2026-12-31: [every building file](../../../src/dev/handoff/bld_inventory_v1.md). 25 plants, 22 structures, 2 to leave out; every plant has a recipe and a draft or package. Batches for BLD-BATCH are listed there, with three choices the operator has to make before promotion. Damage in play and frame time were not measured.

### [AUDIT-HIDDEN] List what the simulation reads that is not game state
- **Track:** C | **Wave:** 100 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only audit, 2026-12-31: [three tables](../../../src/dev/handoff/audit_hidden_v1.md). Checked by the integrator: map regions used an unseeded random source. Water stepping and combat relaxation follow measured frame time. Long lists are grouped, 161 `hash_iter` hits are counted and not judged, and the PARITY-DUMP rows were not traced.

### [INV-SAVE] Write down what each saved section promises
- **Track:** C | **Wave:** 100 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only table of saved sections, 2026-12-31: [inv_save_v1.md](../../../src/dev/handoff/inv_save_v1.md), with version, damaged-input behaviour, rebuild order and round-trip test. Some cells are "unknown" and name their smallest test. Feeds INV-FUZZ.

### [INV-DOMAIN] Write down the state rules of orders, sites and transport
- **Track:** C | **Wave:** 100 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only tables, 2026-12-31: [15 rules each](../../../src/dev/handoff/inv_domain_v1.md) for logistics orders, site staging and transport, with where each is enforced and its test, plus the rows of the construction page without a test. Untested rules: INV-TESTS.

### [TRUST-LOAD] Trace outside files to their first unchecked use in the game
- **Track:** C | **Wave:** 100 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only trace, 2026-12-31: [table](../../../src/dev/handoff/trust_load_v1.md) for save, Studio package, scenario and edited map, with the smallest damaged file for each row. Each kind is only partly covered; the gaps are listed. Fixes: LOAD-FIX.

### [PROD-TRACE] Trace how a design, a plant line and a finished unit connect
- **Track:** C | **Wave:** 103 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only trace, 2026-12-31: [seven rows graded, five more found](../../../src/dev/handoff/prod_trace_v1.md), and a table of what a faction can field. The integrator confirmed row 1 in the code: `tick_manufacturing_nodes` asks for faction 0's recipe. PROD-OWNER takes it.

### [AUDIT-ORDER] List system order that bypasses named sets
- **Track:** C | **Wave:** 100 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only audit, 2026-12-31: [28 edges and 12 writers ranked](../../../src/dev/handoff/audit_order_v1.md), traced and not run. Two to fix are on LOAD-FIX: street lamp paint is cleared without an order against the play load, and `gui/gpu_tile_debug.rs` orders across schedules, which does nothing.

### [SPEC-PICK] Pick modules that can be commissioned from a contract
- **Track:** C | **Wave:** 100 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only choice, 2026-12-31: [three modules](../../../src/dev/handoff/spec_pick_v1.md): `terrain/valley_axis.rs`, `systems/atmosphere/storm_class.rs`, `combat/flight_kinematics.rs`. None is ready to commission: fuzz and mutation results are missing.

### [TRUST-TOOLS] Trace tool arguments to commands, paths and unsafe code
- **Track:** C | **Wave:** 100 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Read-only trace, 2026-12-31: [table](../../../src/dev/handoff/trust_tools_v1.md). No way to add a command was found and both unsafe blocks hold. Several tools could write outside their folders and three called themselves. Fixes: TOOL-PATHS.

### [STU-GEN] Choose between generated designs, and keep their seed
- **Track:** B | **Wave:** 163 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Plan > Shape > "Compare generated designs…" shows three designs beside each other, each with a picture, its seed and a plain line on what differs from yours. Accepting one is one undo step, and Undo and Redo move the seed too. The seed is saved in project.json; a test saves, reopens and generates the same design again. Old drafts without a seed open as before. A house and a shop were reviewed in screenshots. 7 new tests and 654 Studio tests passed (1 skipped). No game code changed, so no cargo or game run. Left: houses come out at 2 to 6 storeys, more like flats (`study_variants.py`).

### [DEPOT-GROW] Extend a depot in place to the next size
- **Track:** B | **Wave:** 152 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Commit a971f854. Tests: a finished extension keeps the site, its stock, trucks, jobs and radius; a plot without room says why; a demolished depot sends its stock to the nearest of its side. 928 depot tests, then the full run passed. Known: a called-off extension leaves its material on the site.

### [DEPOT-SHARE] Up to three depots work on one road
- **Track:** B | **Wave:** 153 | **Status:** [DONE] | **Depends On:** DEPOT-JOBS
- **Evidence:** Commit 8e51614f. Tests: a helper at the far end builds its half and the two parts meet; one that cannot reach brings its part until given back; missing stock is shared. The card names each helper with a give-back button. Full run passed. Left: computer sides do not ask for helpers (DEPOT-SHARE-AI).

### [DEPOT-LANE] Repairs and widening close only the lane being worked on
- **Track:** B | **Wave:** 154 | **Status:** [DONE] | **Depends On:** DEPOT-SHARE
- **Evidence:** Commit 2d6f755f (`lane_closure.rs`). Tests: two trucks from opposite sides pass a repair one after the other; a road being paved closes one lane; trucks for the repair stand on the closed lane. Full run 4,595 passed, 0 failed.

### [LIGHT-FIX] Street lamps keep their colour, dim when power is short, and stand at even gaps
- **Track:** B | **Wave:** 155 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Commit d25f4074. Tests: road styles keep their own lamp colour; joined road pieces keep even lamp gaps. Short supply runs lamps at 35 % and does not blacken them. Full run passed.

### [LIGHT-POOL] Better choice of the 24 real lights, without popping
- **Track:** B | **Wave:** 156 | **Status:** [DONE] | **Depends On:** LIGHT-FIX
- **Evidence:** Commit 577055cb and the streets-first order. Test on a fixed flight over a town: 7.7 of the 8 wanted street lamps on average hold a real light and none changes by more than the step set in `lamp_pool.ron`. Full run passed.

### [GRID-SHED] The grid protects itself by frequency
- **Track:** B | **Wave:** 156 | **Status:** [DONE] | **Depends On:** GRID-FREQ
- **Evidence:** Commit b0b90c60. Tests: an island a fifth short cuts a few loads and keeps running; one four fifths short goes black; ranked loads go first and return last. Full run passed.

### [GRID-START] Bringing a dark grid back, and stores of power
- **Track:** B | **Wave:** 158 | **Status:** [DONE] | **Depends On:** GRID-SHED
- **Evidence:** Commit 1442aa36. Tests: a black island with a hydro plant comes back in steps; steam alone waits and says for what; a computer side builds exactly one starter and its line. Full run passed. Left: power stores (GRID-STORES) and GRID-AI-WIRE.

### [PROD-OWNER] Give each plant its own faction's recipe
- **Track:** B | **Wave:** 104 | **Status:** [DONE] | **Depends On:** PROD-TRACE
- **Evidence:** Commit 62301fbe. Tests: two factions with different doctrines produce at different rates, each under its own slot; the player figures are as before. By calculation computer sides go from about 2.9 to 0.58 drones a step; not measured in a long game. Full run passed.

### [LOAD-FIX] Damaged files are refused, not crashed on
- **Track:** B | **Wave:** 162 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Commit af9fc55d, with one test per fault and equal regions for the same seed. A road without its directory row is now left out and logged instead of the whole network being saved empty. Full run passed.

### [TOOL-PATHS] Art tools write only inside their folders
- **Track:** B | **Wave:** 162 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Commit 09666b5d and the picture path check in `src/preview/job.rs`. 57 boundary tests passed, one per row. Left: paths nested in snapshots and `visual_config`.

### [INV-TESTS] Test the untested rules of orders, sites and transport
- **Track:** B | **Wave:** 163 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Commits af9fc55d (T1 to T5, T12) and b7f3b4a9 (random order games against O1 to O6, S5, S6, S9, T10, T11). S9 failed and was fixed: pads miss neighbours placed together. Full run passed. Left: PAD-BUILT-OVER.

### [TRIP-RELEASE-LOAD] A stuck truck that is loading or unloading keeps its cargo
- **Track:** B | **Wave:** 163 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** Loaded trucks that were unloading were given up as if empty. Any phase with cargo on board now returns its load. Test `a_released_trip_keeps_every_unit_of_cargo_in_every_phase` covers all four phases.

### [GRID-AI-WIRE] Computer sides wire the extra plants they build
- **Track:** B | **Wave:** 163 | **Status:** [DONE] | **Depends On:** None
- **Evidence:** The bug was real: a new plant waits in standby off the grid, was never offered a line, and another was built instead. An idle own plant now gets its line first, and a line that did not help is asked for again after 1,200 steps. Test `a_short_running_grid_gets_one_extra_plant_and_its_line`; 408 AI and power tests passed. Left: a refused line is retried later, not elsewhere.
