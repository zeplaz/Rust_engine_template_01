# Open work board

**Updated:** 2026-12-08 · **Branch:** `master` · **Bevy 0.20**.

Only **OPEN** / **PARTIAL** / **BLOCKED** / **PARKED** work lives here.
Finished rows go to [`docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md`](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

- Sequence: [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)
- Review path: [`AGENTS.md`](../../AGENTS.md) (`sim_run_dump` → `tools/sim_review/`)

Status: **OPEN** not started · **PARTIAL** some shipped (left column says what’s left) · **BLOCKED** needs outside input · **PARKED** waiting on a decision.

---

## 0. Top priority — power grid to feature completion

Plan: [`plan_power_grid_v2.md`](plan_power_grid_v2.md) §2b (PG-11…PG-20).
Scenario: `assets/scenarios/tests/dam_valley_power_town.scenario.ron`.
Charts: `charts/power/power_town/` (`*_network.png` overview + `*_grids.png` detail + primary zoom).
**Close rule:** town playcheck numbers close a phase — not a lib test alone.

### Loop (every round)

```text
code → playtest (heavy.ps1 playcheck / dump) → update board
     → improve charts (bigger page / new page if crushed) → next round
```

### Open / partial phases

| Phase | Status | Still open |
|:---|:---|:---|
| **PG-11** test town | **PARTIAL** | Orphan plant island (~3600) keeps live≥2; overload stage → PG-18 |
| **PG-13** switching | **PARTIAL** | Same orphan-island proof; switch glyphs already on chart |
| **PG-14** owners | **PARTIAL** | Owner ring colour on map markers (dump has `owners[]` + `interconnect_mw`) |
| **PG-16** fuel gates MW | **PARTIAL** | `fuel_cover` gates MW + dump + dry dispatch; need cut-coal playcheck |
| **PG-17** lights / ops | **PARTIAL** | Lights + ops strip read flow served/shed; need night town eye |
| **PG-18** ratings + overload | **PARTIAL** | Code: xfmr **10 MVA** + attach uses RON yard ratings. Prior playcheck `tripped=0` (18 MVA / peak~11.5 MW). **Batch verify** |
| **PG-20** AI grid keeping | **PARTIAL** | Repair-first + reclose + short→plant; need served>0.8 after strike |

*(PG-12 + **PG-19 / R4** + **PG-15 / R5 DONE** 12-08 → done log.)*

### Next rounds (do in order)

| Round | Focus | Exit |
|:---|:---|:---|
| **R6** | PG-16 → PG-17 → PG-18 | **CODE READY** — hold playtests; one batch below |
| **R7** | PG-20 + final town playcheck + chart pack | **PARTIAL** — AI code in; fold into same batch if R6 green |

### Playtest batch (run once when ready)

One `playcheck --scene dam --scenario …/dam_valley_power_town.scenario.ron --charts power`:

| Check | Pass if |
|:---|:---|
| **PG-18** `P1bOverload` | `tripped > 0` or overloaded yard/link in stage snap; xfmr `rating_mw=10` |
| **PG-19** (regression) | `fire_strike.completed ≥ 2`; P2/P3 served drop; strip has `strike` |
| **PG-16** | plants show `fuel_cover`; dry-path still lib-only until cut-coal step exists |
| **PG-17** | night/ops still eye — optional same run dump `power_lights` if present |
| **PG-20** | after strikes, AI repair/reclose evidence or honest residual |

*(**R4 / PG-19** + **R5 / PG-15 DONE** 12-08 → done log.)*

---

## 1. Parallel next slices (no shared files)

| Lane | Next slice | Status | Owner files |
|:---|:---|:---|:---|
| **P0 — play UI** | **UI-7** eye pass (1280/1920/2560, day+night) | **OPEN** | `gui/hud`, `gui/style` |
| **A — scale** | **PH-1** finish (1x vs 10x dump compare; fire fold above speed=fps) | **PARTIAL** | fire / water / nav / atmosphere |
| **A — scale** | **PH-3** awake-only fire/sediment/off-road | **OPEN** | same |
| **B — render** | **DX-3** GPU trees (U-2 cull shared) **or** **DX-4** debris | **OPEN** | `render/pixel_world` |
| **D — units** | **U-3** military bodies per `FormationMember` **or** **U-5** targeted 2D bakes | **OPEN** | `presentation/`, combat |
| **E — air** | AD-9 3-seed capture; PixelWorld coverage paint | **PARTIAL** | `combat/air_defense/` |
| **F — drones** | **DR-3** production retooling by catalog id | **OPEN** | `combat/`, economy plants |
| **APS** | **S1/S2** promote gates + Studio vehicle refine (V2 engine bind already in `vehicle_atlas` / `truck_view`) | **PARTIAL** | APS Studio; `presentation/truck_view` |
| **Ops** | Dam `perf.debug.*` baseline compare; bridge/powerhouse eye | **OPEN** | playcheck |

**Do not start yet:** WS-1 (after PH-1) · U-6 Blender (after U-5).

---

## 2. Open / partial bugs & play residuals

| Item | Where | Status / what’s left |
|:---|:---|:---|
| Debug perf rows on `--scene dam` | playcheck | **OPEN** — release r28 ~41 ms avg still under 30 fps target; per-system dump kept under `debug_runs/rounds/` |
| Air stills: intercept before/during | `dev/diagnostics/air_event_capture.rs` | **PARTIAL** — missile + pre-impact good; re-run for intercept stills |
| DamFlood river fill / breach / drain verify | water solver + scene | **PARTIAL** — model fixes landed; confirm release run |
| DamFlood AD flood stays in channel | `dam_flood_ad*` | **OPEN** — judge reservoir vs floodplain before tuning |
| Power attach e2e tests still radius-era | `game_loop_e2e`, `activation::bridge`, `spatial_district` | **PARTIAL** — attach book shipped; port three tests to build a real graph |
| Power sample grid not playable in-world | `power_grid_sample_v1.ron` | **PARTIAL** — flow+strike tests green; need playable scene + repair |
| Eye-check paved bridge + powerhouse at dam toe; 3D power-line sag/fin in PixelWorld | `--test dam` | **OPEN** |
| Forest fire dial retune | `systems/fire/cell_spread.rs` | **OPEN** — after live dam eye |
| World-gen shore ramp eye-check | — | **OPEN** |
| Water lab: lake fill + moat cells | `scenario/water_lab/` | **PARTIAL** — confirm lake fill; moats beside procedural rivers; `compacted_m` not in saves |
| Plant LOD / selection halo eye-check | vegetation mesh; `selection_halo.rs` | **OPEN** — code landed 12-04; confirm in play |

---

## 3. Program queues — open slices only

Pickup: one slice per agent; mark **IN PROGRESS**, then **DONE** → move to done log.
Lanes must not share files. Filtered lib test + dam playcheck for sim changes.

### 3a. #40 Render extras — [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| DX-3 | GPU tree instances + shared frustum-cull kernel | **OPEN** |
| DX-4 | Kinematic collapse debris | **OPEN** |
| — | PVS/portals · mesh shaders · Hi-Z · per-unit damage volumes | **PARKED** |

### 3b. #41 Play UI — [`plan_play_ui_polish_v1.md`](plan_play_ui_polish_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| UI-7 | Eye pass stills 1280 / 1920 / 2560, day + night | **OPEN** |

### 3c. #42 Physics scale — [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| PH-1 | One clock finish: 1x vs 10x dump compare; fire fold above speed=fps | **PARTIAL** |
| PH-3 | Awake-only fire / sediment / off-road / rain | **OPEN** |
| PH-4 | Water CFL per awake island | **OPEN** |
| PH-6 | Attention tiers for water / fire | **OPEN** |
| PH-8 | Ledger hygiene | **OPEN** |

### 3d. #43 World scale — [`plan_world_scale_v2.md`](plan_world_scale_v2.md)

| Id | Slice | Status |
|:---|:---|:---|
| WS-1 | Chunk-authoritative terrain (retire `PerTileEntities`) | **OPEN** |
| WS-2 | Chunk residency + paged field storage | **OPEN** |
| WS-3 | Lazy deterministic world gen | **OPEN** |
| WS-4 | Overview layer | **OPEN** |
| WS-5 | Chunked delta saves | **OPEN** |
| WS-6 | Virtual-textured bake / paged GPU | **OPEN** |
| WS-7 | Hierarchical pathfinding | **OPEN** |
| WS-8 | World-sized atmosphere (max size) | **OPEN** |
| WS-9 | Max-size 6240² validation | **OPEN** |

### 3e. #44 3D units — [`plan_3d_units_v1.md`](plan_3d_units_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| U-3 | Military bodies per `FormationMember` | **OPEN** |
| U-4 | Socket states (cargo/lights/damage/wreck) | **OPEN** |
| U-5 | Targeted 2D bakes | **OPEN** |
| U-6 | Blender `module_vehicle` | **OPEN** |

### 3f. #45 Air defence — residuals

Core AD-0…AD-11 / AD-9 landed (plan). Still open:

| Item | Status |
|:---|:---|
| AD-9 3-seed good/bad scenario capture | **PARTIAL** |
| PixelWorld coverage paint / off-screen edge pills (AD-11 residual) | **PARTIAL** |
| Click-to-pan on air bodies; priority-asset picker (AD-6/8 residuals) | **PARTIAL** |

### 3g. #46 Drones — [`plan_drone_families_v1.md`](plan_drone_families_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| DR-3 | Production lines + retooling by catalog id | **OPEN** |
| DR-4 | Faction variants + catalogs | **OPEN** |
| DR-5 | EW (GNSS drift, link loss) | **OPEN** |
| DR-6 | Glide munitions + aircraft release | **OPEN** |
| DR-7 | Interceptor drones via AD kernel | **OPEN** |
| DR-8 | Bodies + FC picker | **OPEN** |
| DR-9 | AI arms race scoring | **OPEN** |

### 3h. Voxel damage residual — [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md)

| Id | Status |
|:---|:---|
| VD-1 eye pass (stills of every damage path) | **PARKED** (operator) |
| Full rubble D-7 repair | **OPEN** (deferred) |

---

## 4. Residuals of adopted programs

| Item | Plan | What’s left |
|:---|:---|:---|
| Save/Load (#8) | — | cold main-menu load with zero chunk entities |
| Town growth (#9) | `plan_organic_growth_exec_001_v1.md` | Pr/Pc/Pi district pressure overlay toggles |
| Junctions (#38) | [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) | J-3 (→ power), J-6 later |
| Military presentation (#39) | [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) | MP-6 ural stand-in → #44 U-3 / U-5 |
| Fake FoW/EW seed (#7) | — | replace `seed_minimap_m3_fow_ew_witness` with real data |
| Fire mission | [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) | F7/F8 live eye; tray craft + Peek polish |
| Power PG-6 | [`plan_power_grid_v2.md`](plan_power_grid_v2.md) | transformer fire DoT + district name in knockout preview |
| DamFlood | [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md) | S9 skip; `trucks_on_road=0` in long run |
| Warnings (#24) | [`plan_compile_warnings_v4.md`](plan_compile_warnings_v4.md) | Round 3 **CLOSED** (no 15+ arity; TMA 302→259). Residual ≤14 arity deferred to a possible v5 |

---

## 5. Other open programs

### 5.1 Roads / rail / chain

| Item | Status |
|:---|:---|
| Hands-on line tool check (operator) | **OPEN** |
| Congestion + grading in dam dump | **OPEN** |
| RD-8/9/10 in a real run (AI / storm / blasts) | **OPEN** (code done) |
| Rail v2 — [`plan_rail_v2.md`](plan_rail_v2.md) | **OPEN** — start RL-10 dump → RL-2 blocks |
| Shipping / barges / ports | **OPEN** — needs plan |
| 3D road mesh v2 (bends, markings, shoulders, pads) | **PARTIAL** |
| Auto LV service drop; full-width grading with side slopes | **OPEN** |
| Chain supply: stalled trucks near front; wire `front_roads.rs`; personnel source — [handoff/chain_supply.md](handoff/chain_supply.md) | **OPEN** |
| PC freeze watch (`tools/heavy.ps1` / `heavy_jobs.log`) | **WATCH** |

### 5.2 Artist Studio vehicles

| Phase | Status |
|:---|:---|
| V1 vehicle family | **PARTIAL** — ural/bus sheets → #44 U-5; civ `night_e16` off-catalog |
| S1–S2 refine | **PARTIAL** — promote gates + Studio vehicle tab polish (V2 engine bind → done log) |

### 5.3 Ref-books — [`plan_ref_books_defer_unlock_v1.md`](plan_ref_books_defer_unlock_v1.md)

| Row | Status |
|:---|:---|
| EXEC-05 | **PARTIAL** (locked) |
| RND-02 | eye playcheck residual |
| DEFER ×9 | **PARKED** |

### 5.4 Warehouse v2 burn frames — [`plan_procedural_building_tiles_production_v1.md`](plan_procedural_building_tiles_production_v1.md)

**BLOCKED** — needs Blender keyframes + lookup/stamp fixes (see plan). `node` still absent.

---

## 6. Features to build (still missing / unwired)

| # | Feature | Missing | Size |
|:---|:---|:---|:---|
| 5 | Fog of war / recon / EW | visible/explored field; tray flag renderer | M–L |
| 6 | Contamination / radiation consequences | health/growth readers, spread/decay, overlay | M–L |
| 8 | Blueprint presets in play UI | capture / browse / apply UI | S–M |
| 9 | Streetscape palette variety | load registry; apply `__pal_` | S–M |
| 11 | Show where a haul is blocked | UI; `reroute_recommended` | S–M |
| 13 | Event log filters + click-to-pan | category chips; row → pan | S |
| 14 | Tree species → fire + seed bug | species→fuel; seed bug in `vegetation_species.rs` | M |
| 15 | Water utility network | tool, solver, gate, overlay | L |
| 16 | Faction relations R1–R5 | [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) | L |
| 17 | Smoke columns from GPU fire (ES-4) | real column pass | M |
| 18 | Street furniture along block edges | fences / trees / lamps via `edge()` | M |

---

## 7. Plans to re-grade

| Plan | Open work |
|:---|:---|
| [`plan_close_voxel_water_v1.md`](plan_close_voxel_water_v1.md) | W3 one water look; T1 live trees |
| [`plan_drone_subsystem_fit_v1.md`](plan_drone_subsystem_fit_v1.md) | `ChunkCellStand` not saved |
| [`plan_slice_c_sensory_v1.md`](plan_slice_c_sensory_v1.md) | audio / VisualActionState / ballistic FX gaps |
| [`plan_front_combat_v1.md`](plan_front_combat_v1.md) | likely closed — re-grade |
| [`plan_destruction_presentation_v1.md`](plan_destruction_presentation_v1.md) / GPU presentation | live eye only |
| [`plan_io_notation_upgrade_v1.md`](plan_io_notation_upgrade_v1.md) | operator call list |
| WSS hydro / active-chunk plans | likely obsolete |
| [`plan_visual_perf_production_exec_001_v1.md`](plan_visual_perf_production_exec_001_v1.md) | one 60 s release run p95 < 33 ms |
| June–Sept art-pipeline execs | one pass each |

---

## 8. Parked

| Item | Waiting on |
|:---|:---|
| VD-1 eye pass | operator |
| Ref-books DEFER ×9 | triggers (§5.3) |
| [`plan_production_restock_spine_v1.md`](plan_production_restock_spine_v1.md), [`plan_water_depth_truth_v1.md`](plan_water_depth_truth_v1.md) | DEFER rows |
| [`plan_gpu_terrain_production_exec_001_v1.md`](plan_gpu_terrain_production_exec_001_v1.md) | upstream `bevy_ecs_tilemap` |

Archived plan tails: see [`2026-11-repo-cleanup/MOVED_LOG.json`](../../docs/archive/2026-11-repo-cleanup/MOVED_LOG.json).
