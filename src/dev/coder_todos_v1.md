# Open work board

**Updated:** 2026-12-01 · **Branch:** `master` · **Bevy 0.20**.

Only work still **to do** or **partly done** lives here. Each row links the plan that owns the detail.
When a row is finished, move it (with date / commit) to the done log:
[`docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md`](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

- Sequence: [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) (waves W0–W6 + side lanes). Legacy packets: [`parallel_board_packets_v1.md`](parallel_board_packets_v1.md).
- How to check a run: [`AGENTS.md`](../../AGENTS.md) "Review path" (`sim_run_dump.json` → `tools/sim_review/score_dump.py`).

Status words: **OPEN** not started · **PARTIAL** some of it shipped (what is left is written) · **BLOCKED** needs something outside the code · **PARKED** waiting on a decision.

---

## 1. Up next

| # | Item | Plan | Status / what is left |
|:---|:---|:---|:---|
| 36 | Voxel damage queue — next **VD-4** flood flow force | [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) · §3 | **PARTIAL** — VD-0 / D1 / 2 / 3 done; VD-1 parked; VD-4 … VD-8 open |
| 11 | Map editor brush + scenario Load / Run / Stop | sequence W4 · §6 #4 | **OPEN** — `emit_editor_tile_commit_for_brush` has no callers; nothing sends map save/load; `scenario_script_panel.rs` is empty stubs |
| 24 | Warnings clean + push | — | **OPEN** — lib test build carries ~14 warnings (unused imports in `ai/faction/infrastructure.rs`, `gui/world_presentation_mode.rs`, `construction/power_lines/mod.rs`, …) |

## 2. Fixes found 2026-12-01 (DamFlood play review)

| Item | Where | Status / what is left |
|:---|:---|:---|
| Trucks jump: an unreachable leg "holds" ~8 s then the truck snaps to the destination — the hold route's 1e-4 m/s cap is floored to 0.1 m/s in `TruckRoute::time_s` | `economy/logistics/routes.rs` `time_s`; `systems/navigation/road_vehicles_motion.rs` hold route | **OPEN** — treat unreachable as unreachable (not a short wait); check dam-site corner (154,159) on the abutment |
| Trucks jump sideways when roads change mid-leg (route swapped, same time fraction); straight line until the planner reaches a pair | `road_vehicles_motion.rs` waypoint sync | **OPEN** — re-project onto the new route or re-time the leg |
| Trucks move in steps (fraction only changes on order ticks); fast speeds teleport | `orders/model.rs` leg fraction; `presentation/truck_view.rs` | **OPEN** — interpolate between ticks |
| Truck targets are site footprint corners, not centres | `economy/site_placement.rs` `site_world_position` | **OPEN** |
| Minimap view frame is the 2D tactical box, not the 3D camera's ground footprint | `gui/minimap_viewport_frame.rs` | **OPEN** — use `PixelWorldCameraFrame` when active |
| Minimap logistics / construction heat specks are placed by edge-id hash, not position | `render/minimap_compositor/composite.rs` | **OPEN** — make geographic or remove |
| Play UI has a **Diag** tab in the bottom bar (AGENTS "Play UI only") | bottom tray | **OPEN** — remove or move to dev |
| Lib test `cpu_minimap_raster_skipped_on_main_sim_gpu_path` fails | `render/tile_world_fallback.rs` | **OPEN** — check on a clean tree; likely pre-existing |
| Debug perf rows fail (`perf.debug.avg_ms` 71, `p95_ms` 191) on `--scene dam` | playcheck | **OPEN** — compare against an older run before treating as a regression |
| Hydro: old separate `hydro_powerhouse` / `hydro_plant_v1` rows + id aliases still in catalog | `utility_infrastructure_role.rs`, `assets/configs/buildings/` | **OPEN** — remove once nothing loads them |
| Hydro dams have no world-map glyph; AI never orders the powerhouse upgrade | `render/world_map_network_mesh.rs`; AI | **OPEN** |
| Eye-check: paved road bridge in DamFlood after the deck ramp fix; powerhouse model at the dam toe | `--test dam` | **OPEN** (gravel crossing checked) |

## 3. Voxel damage queue — [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) (#36)

Blast writer stays `construction/blast.rs`; demolish stays the terminal funnel.

```text
VD-4 flood force → VD-D2 breach shape → VD-D3 erosion (needs VD-4)
  → VD-5 repair → VD-6 ground read → VD-7 upload budget → VD-8 units/wrecks (#39)
```

| Id | Phase | Size | Deps | Status |
|:---|:---|:---|:---|:---|
| 36.3 | VD-3 physical partial collapse (fire/flood per column + cascade by span) | M | OCC-P5 done | **DONE** 12-01 |
| 36.4 | VD-4 flood flow force ½ρv² (also §6 #12) | M | DamFlood | **OPEN — next** |
| 36.D2 | VD-D2 ragged dam breach notch | M | VD-1 eye preferred | **OPEN** |
| 36.D3 | VD-D3 breach erosion widens notch; re-score DF-10 | M | VD-4 | **OPEN** |
| 36.5 | VD-5 repair + clear rubble + rebuild | M | trucks | **OPEN** |
| 36.6 | VD-6 ground read (crater/rubble tint + move cost) | S–M | VD-1 | **OPEN** |
| 36.7 | VD-7 destruction-mask upload budget | M | perf | **OPEN** |
| 36.8 | VD-8 units in damage model (cover + wrecks) | M | #39 | **OPEN** |
| 36.1 | VD-1 eye pass (stills of every damage path) | M | operator | **PARKED** |

**Extras (DX-*)** — the old "out of queue" list (PVS/portals, mesh shaders, rigid-body debris, unit SDF shells, heat
distortion), re-judged in [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md):

| Id | Slice | Size | Deps | Status |
|:---|:---|:---|:---|:---|
| DX-1 | Measure the frame: real `frame_ms` + PixelWorld draw / instance / remesh counts in the dump | S | — | **OPEN — first** |
| DX-2 | Default-on PixelWorld chunk culling (replaces "PVS/portals") | S | DX-1 | **OPEN** |
| DX-3 | GPU tree instances in PixelWorld, shared frustum-cull kernel | M | DX-2 | **OPEN** |
| DX-4 | Kinematic collapse debris (no physics crate) settling into the rubble heap | S–M | — | **OPEN** |
| DX-5 | Heat shimmer post pass + shared fire → screen heat mask (ES-4 reuses it) | M | DX-1 | **OPEN — priority (after DX-1)** |
| DX-6 | Voxel unit bodies + damaged / wreck states → now **U-1…U-4** in §3c | M | VD-8 | **MOVED** |
| — | PVS/portals as named · mesh shaders · Hi-Z · per-unit damage volumes | — | — | **PARKED** (DR-DEST-*) |

## 3b. Physics at scale — [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) (**PROPOSED**, operator questions §5)

Fields first, one sim clock, sleep everywhere, no rigid-body crate (parked DR-PHYS-RIGIDBODY).

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| PH-0 | Per-system ms in the dump + `--test bigmap` stress scene (shares DX-1) | S–M | **OPEN — first** |
| PH-1 | One clock: fire / atmosphere / steering on `SimStepClock`; water folding off wall-clock hitches (determinism) | M | **OPEN** |
| PH-2 | Mover spatial hash grid (steering O(n²) → ~O(n)); `find_tile_at_position` → field index | M | **OPEN** |
| PH-3 | Iterate only awake: fire active-chunk set, sediment / off-road / rain incremental | M | **OPEN** |
| PH-4 | Water CFL per awake island (+ deterministic parallel islands) | M–L | **OPEN** |
| PH-5 | Big-world storage: chunk-authoritative play default, chunked on-demand field storage, world-sized atmosphere | L | **OPEN** |
| PH-6 | Attention tiers for water / fire (coarse far field) | M | **OPEN** |
| PH-8 | Ledger hygiene (stale V4-PHYS11 / CQ-53 rows, ember tile metres) | S | **OPEN** |

## 3c. 3D units — [`plan_3d_units_v1.md`](plan_3d_units_v1.md) (**PROPOSED**, operator questions §5)

No vehicle / unit 3D models exist (all vehicle art is hand-made 2D sheets; military kinds alias the Ural). Recommended:
procedural voxel vehicle recipes → instanced 3D bodies + re-baked 2D sheets from the same source.

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| U-1 | Vehicle recipe format (RON) + mesher | M | **OPEN** (after operator answers) |
| U-2 | Instanced vehicle layer in PixelWorld (replaces greybox trucks) | M | **OPEN** |
| U-3 | Military families + formation members as bodies | M | **OPEN** |
| U-4 | States on the body: cargo, lights, damage, burning, wreck (= VD-8 / DX-6) | M | **OPEN** |
| U-5 | Re-bake 2D sheets from recipes (seeded) | M | **OPEN** |

## 3d. Air defence — [`plan_air_defense_v1.md`](plan_air_defense_v1.md) (**PROPOSED**, operator questions §9)

Physical missiles (altitude, profiles: cruise / SRBM / quasi-ballistic / hypersonic glide), radar sites with horizon + terrain
masking, interceptor sites (SHORAD / medium SAM / terminal ABM) built through the funnel, PN-guided interceptors, seeded
end-game Pk. Test bed: a separate `dam_flood_ad` scenario (DF matrix untouched).

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| AD-0 | 3D flights + sub-steps + launch / kill queues (DF matrix unchanged) | M | **OPEN — first** |
| AD-1 | Threat catalog, `LaunchSalvo` step, enemy attacker, `dam_flood_ad` scenario + counters | M | **OPEN** |
| AD-2 | Radar sites + track book (range × RCS × weather × EW, horizon, terrain LOS) | M | **OPEN** |
| AD-3 | Interceptor sites + magazines + resupply; stop spending SAMs as strike sorties | M | **OPEN** |
| AD-4 | Engagement, PN guidance, end game, debris, channels | L | **OPEN** |
| AD-5 | Hard threats: manoeuvre, hypersonic, decoys; ABM vs SRBM | M | **OPEN** |
| AD-6 | 3D missiles / interceptors with altitude, flashes, coverage domes | M | **OPEN** |
| AD-7 | Placement preview: radar horizon + envelope while placing | M | **OPEN** |
| AD-8 | Site card: tracks, engagements, magazine, why it leaked | S–M | **OPEN** |
| AD-9 | Scoring bands (3 seeds), good vs bad placement | S | **OPEN** |

## 4. Residuals of adopted programs

| Item | Plan | What is left |
|:---|:---|:---|
| Save/Load (#8) | — | cold main-menu load with zero chunk entities: spawn from manifest |
| Town growth (#9) | `plan_organic_growth_exec_001_v1.md` | Pr/Pc/Pi district pressure overlay toggles |
| Junctions (#38) | [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) | J-3 (folded into power #37), J-6 later |
| Military presentation (#39) | [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) | MP-6 uses the ural stand-in until MCP art |
| Fake FoW/EW seed (#7) | — | `seed_minimap_m3_fow_ew_witness` (deprecated) still called from lib code; it is the only writer of `chunk_samples` — replace with real data (§6 #5) |
| Fire mission (§0) | [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) | Operator F7/F8 live eye (headless PASS; rerun `--test sandbox --stay-open` on a clear desktop) · live tray craft pass + Peek polish · interchange look polish (overpass deck shipped) |
| Forest fire dial | `systems/fire/cell_spread.rs` | retune `MOISTURE_*` after a live dam eye (dry runs, moderate starves, moist gutters) |
| World-gen shore ramp | — | eye-check generated + dam maps |
| Power grid PG-6 (#37) | [`plan_power_grid_v2.md`](plan_power_grid_v2.md) | transformer fire DoT + district name copy in the knockout preview |
| DamFlood | [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md) | S9 skip (third water×fire zone); `trucks_on_road=0` in the long run |

## 5. Programs with open phases

### 5.1 Roads and rail — [`plan_roads_v1.md`](plan_roads_v1.md)

| Item | Who | Status |
|:---|:---|:---|
| Hands-on check of the line tool (RMB vs pan, curves, G assist, T bridge type, ghosts, cursor, type list, panel drag, 2D bridge marks, materials row) | operator | **OPEN** |
| Capture congestion + grading (`road_flow.peak_vc`, grading volume) in a dam dump; narrow road with many trucks | coder | **OPEN** |
| See RD-8 / RD-9 / RD-10 in a real run (AI faction, storm, blasts) | coder | **OPEN** (done in code) |
| Full rubble D-7 repair residual | coder | **OPEN** (deferred) |

### 5.2 Artist Studio vehicles — [`plan_artist_studio_vehicle_refine_v1.md`](plan_artist_studio_vehicle_refine_v1.md)

| Phase | Status |
|:---|:---|
| V1 Studio vehicle family | **PARTIAL** — spec + `atlas_meta` ×3 done (`vehicle_family_spec_v1.json`, tests 6/6); missing keyframe art: ural `full_*` sheets, bus load/night axes. Do not close until rendered or stand-ins accepted. civ `night_e16` off-catalog |
| S1–S2 Studio refine (vehicle tab, promote gates, dashboards) | **OPEN** — route @designer-mcp |

### 5.3 Ref-books — [`plan_ref_books_defer_unlock_v1.md`](plan_ref_books_defer_unlock_v1.md)

| Row | Status |
|:---|:---|
| EXEC-05 | **PARTIAL (locked)** — more consumers are their own slices |
| RND-02 | eye playcheck residual |
| DEFER ×9 (LEARN-02, TAC-10, RND-06, RND-07, TAC-14, ANIM-03, PHYS-11, DEC-09, DES-03) | **PARKED** — waiting on triggers |

### 5.4 Warehouse v2 burn frames + PT-6 — [`plan_procedural_building_tiles_production_v1.md`](plan_procedural_building_tiles_production_v1.md)

**BLOCKED.** v2 atlas has no `burning_*` lookups (staging only `burning_00` × 4 facings), batch `rejected_headless_procedural`, yet
`_tile_atlas_index.ron` row `warehouse_industrial_west_v2` is `ship_allowed: true` (operator call). Spec:
[`tile_batch_warehouse_industrial_west_v2_full_v1.json`](../../tools/mcp/schemas/examples/tile_batch_warehouse_industrial_west_v2_full_v1.json)
(128 stills). Needs Blender + operator keyframes, plus:
1. engine: `VisualState::from_resolved` uses `animation_frame` but burn keys are `burning_NN` @ frame 0 → stamp skipped for frames ≥ 1 (rowhouse + warehouse);
2. `expand_bake_matrix` overwrites `fire_frame` with the loop frame;
3. `_required_lookup_keys` stays 24-cell while visual_config has `minimum_g4_*`;
4. `utils/keyframe_render.py` is 0 bytes since `88fc0420` (5654 B at `a01c9dbf`);
5. headless `blender_exe` unset, `node` absent.
Guard: `test_warehouse_v2_full_spec.py` (7/7). All 8 `burning_*` keys are needed or the resolver clamps to `clean_day`. Same work as `plan_pt5_burning_atlas_followon_v1.md`.

## 6. Features to build (from the 2026-11-30 archive review)

Designed, still fit the game, missing or unwired. ✔ = confirmed by hand.

| # | Feature | In code now | Missing | Size |
|:---|:---|:---|:---|:---|
| 4 | Map editor + scenario tooling | ✔ brush fns, map save/load readers | callers, requests, Load/Save/Run/Stop panel (board #11) | M |
| 5 | Fog of war / recon / EW + force markers on the minimap | compositor FoW/EW buffers; `ew_denial`; `recon_confidence`; **minimap now draws formations / trucks / sites (12-01)** | visible/explored field; recon + logistics-stress tray flags have no renderer | M–L |
| 6 | ✔ Contamination / radiation consequences | 5-channel `ContaminationState`; breach writes `radiation` | no reader: health / growth / habitability, spread/decay, overlay, meltdown VFX; soil/water/bio never written | M–L |
| 8 | Blueprint presets in play UI | `blueprint_preset.rs`, `ApplyImportedPreset`, RON load | capture / browse / apply UI | S–M |
| 9 | Streetscape palette variety | `PaletteCatalogRegistry`, 3 palette RONs | registry never loaded; `__pal_` never applied | S–M |
| 10 | Large worlds: chunk-authoritative terrain in play | `ChunkCellMatrixAuthoritative` (harness) | play defaults `PerTileEntities` (breaks past ~100k tiles) | M–L |
| 11 | Show where a haul is blocked | `RouteProof.blocked_at`, `bottleneck_capacity` | UI; `reroute_recommended` test-only | S–M |
| 12 | Flood damage from water speed | `disaster_proxy.rs` depth only | ½ρv² (= VD-4) | M |
| 13 | Event log filters + click-to-pan | `player_event_log.rs` | category chips; row → pan | S |
| 14 | Tree species matter to fire + seed bug | species render-only | species → fuel/succession; **bug:** species noise ignores world seed (`vegetation_species.rs:294`) | M (bug S) |
| 15 | Water utility network | `UtilityNetworkKind::Water`, `water_pipes` | tool, solver, gate, overlay | L |
| 16 | Faction relations R1–R5 (transfer gates → events / red lines → engagement → AI → player card) | R0 adopted | R1…R5 — [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) | L |
| 17 | Smoke columns from the GPU fire field (ES-4) | placeholder `smoke_volume.wgsl` | real column pass; far-zoom smoke | M |
| 18 | Street furniture along block edges (C6) | `block_street_visual.rs` pilot | fences / trees / lamps via recipe `edge()` | M |

**Lower / only if in scope:** ES-4 haze, heat shimmer, ashfall · stage-ring Tier 1–3 budgets · replay scrub (or drop the toggle) · wind ripples / storm spray · industrial adjacency hints + aluminum templates · minimap intel pins · HQ command range · keyboard focus · rail gauge / electrification · GIS import · mesh-face massing · occupation / heritage metrics. **Eye check:** map zoom ghosting (`SMOOTH_LAMBDA`, `defer_zoom_dirty`).

## 7. Plans to re-grade or board (2026-11-30 triage)

| Plan | Verdict | Open work |
|:---|:---|:---|
| [`plan_close_voxel_water_v1.md`](plan_close_voxel_water_v1.md) | **board it** | W3 "one water system" (static river vs live solver look); T1 live trees not drawn |
| [`plan_drone_subsystem_fit_v1.md`](plan_drone_subsystem_fit_v1.md) + [`plan_weather_wind_v1.md`](plan_weather_wind_v1.md) §4e | **one item** | D0 drone Link/Sensor/Flight envelopes; `ChunkCellStand` not saved (reload resurrects burnt stands) |
| [`plan_slice_c_sensory_v1.md`](plan_slice_c_sensory_v1.md) | re-grade | what of audio bind / `VisualActionState` / ballistic FX is missing |
| [`plan_front_combat_v1.md`](plan_front_combat_v1.md) | re-grade → likely closed | status line predates `combat/resolve.rs`, `front.rs` |
| [`plan_destruction_presentation_v1.md`](plan_destruction_presentation_v1.md), [`plan_final_gpu_presentation_v1.md`](plan_final_gpu_presentation_v1.md) | live eye only | fold into a dam / sandbox playcheck |
| [`plan_io_notation_upgrade_v1.md`](plan_io_notation_upgrade_v1.md) | operator call | "OPEN (need your call)" list at the end |
| [`plan_wss_hydro_runtime_exec_001_v1.md`](plan_wss_hydro_runtime_exec_001_v1.md), [`plan_wss_active_chunk_001_v1.md`](plan_wss_active_chunk_001_v1.md) | likely obsolete | map-sized water field replaced the chunk-slab path |
| [`plan_visual_perf_production_exec_001_v1.md`](plan_visual_perf_production_exec_001_v1.md) | re-grade | one measured 60 s release run (p95 < 33 ms) |
| June–Sept art-pipeline execs ([`plan_art_pipeline_suite_exec_v1.md`](plan_art_pipeline_suite_exec_v1.md), [`plan_designer_mcp_art_toolchain_exec_001_v1.md`](plan_designer_mcp_art_toolchain_exec_001_v1.md), [`plan_artist_vfx_toolchain_v1.md`](plan_artist_vfx_toolchain_v1.md), [`plan_building_tile_spine_001_v1.md`](plan_building_tile_spine_001_v1.md), [`plan_infrastructure_world_layers_exec_001_v1.md`](plan_infrastructure_world_layers_exec_001_v1.md)) | re-grade | one pass each (@designer-mcp / @coder) |

## 8. Parked

| Item | Waiting on |
|:---|:---|
| VD-1 eye pass | operator |
| Ref-books DEFER ×9 | triggers (§5.3) |
| [`plan_production_restock_spine_v1.md`](plan_production_restock_spine_v1.md), [`plan_water_depth_truth_v1.md`](plan_water_depth_truth_v1.md) | DEFER rows only (nuclear depth, W5 salinity) |
| [`plan_gpu_terrain_production_exec_001_v1.md`](plan_gpu_terrain_production_exec_001_v1.md) | upstream `bevy_ecs_tilemap`; P0-C′ fallback is live |

Archived plans with open tails (pull back only if you mean to do them): `plan_ai_fleet_v1.md` (FAI-0…9, not checked), `plan_effects_system_architecture_v1.md`, `plan_production_sim_hud_native_v1.md`, `plan_fire_extract_bounded_p2d_v1.md`, ~90 June exec plans — see [`2026-11-repo-cleanup/MOVED_LOG.json`](../../docs/archive/2026-11-repo-cleanup/MOVED_LOG.json). MAI-1..3, ATR-1..3, ECS-1/2 were found built.

Not work items: [`design_gpu_rtt_bake_water_displace_v1.md`](design_gpu_rtt_bake_water_displace_v1.md) (authority doc), [`interaction_bug_ledger_v1.md`](interaction_bug_ledger_v1.md) (0 open).
