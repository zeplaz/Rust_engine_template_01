# AUDIT-HIDDEN: what the simulation reads that is not game state

Review only, 2026-12-31. Nothing was built or run, so no row is graded Shown. Other work was in progress in `src/construction`, `src/economy/logistics/orders`, `src/gui/hud` and `src/render/pixel_world`; go by file plus symbol when a line has moved.

Scope: `src/{economy,construction,combat,systems,strategic,terrain,infrastructure,ai}`; `src/gui` for table 3. Paths below are under `src/`. Method: [coupling audit](../rule_deep_review_v1.md#1-coupling-audit).

## Counts and commands

```
python tools/validators/determinism_lint.py
rg -n "(^|\s)static\s+(mut\s+)?[A-Z_]+\s*:" src/{economy,construction,combat,systems,strategic,terrain,infrastructure,ai}
rg -n "fs::(read|read_to_string|read_dir)|File::open|read_ron_file|load_from_path|include_str!|\.exists\(\)" <same folders>
rg -n "Instant::now|SystemTime|\.elapsed\(\)|Time<Real>" <same folders>
rg -n "env::var|env!\(" <same folders>
rg -n "thread_rng|rand::random|DefaultHasher" <same folders>
rg -n "crate::(gui|render)\b" <same folders>
```

A short script applied the same patterns, dropped comments and string text, and counted `#[cfg(test)]` blocks and test-only module files apart (`economy/logistics/orders/road_lab*` is test only: it is declared in `orders/tests.rs`). The plain `rg` lines therefore give higher totals. Matching lines:

| Pattern | Non-test | Test |
|---|---|---|
| `static` items (3 are constant tables) | 23 | 1 |
| File reads, embedded files, `.exists()` | 118 | 82 |
| Wall clock | 27 | 46 |
| Environment (compile-time `env!` included) | 48 | 48 |
| Random or hasher | 30 | 0 |
| Lines naming `crate::gui` or `crate::render` | 234 (83 files) | 47 |

`determinism_lint.py`: rng 3, wall_clock 18, real_time 37, hash_iter 161; baseline 224 known, 1 new, 6 fixed. It does not scan `terrain` or `infrastructure`. No `thread_local`, `lazy_static` or `once_cell` in scope. No `static mut` item in scope (dismissed: the earlier count was `&'static mut` in query types).

Verdict words: **startup only** = read while the app is built or first set up; **per tick** = can be read after startup, in a running game (the "When" text says how often); **test only**.

## Findings that matter first

| # | Where | Claim | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| H1 | `systems/sim_control.rs` `advance_sim_tick` (781-799), `sim_delta_micros_from_frame` | Sim time grows by the frame's wall duration times speed, so two runs with one seed do not step the same sim time per tick. | Every unpaused frame. `TimeUpdateStrategy::ManualDuration` outside tests appears only in `dev/diagnostics/visual_capture_probe.rs`. | Traced | Headless app with manual frame time, same seed, two runs, equal dump; then vary the frame time and compare at equal `SimTimeMicros`. | systems |
| H2 | `systems/water/solver_tick.rs` `step_surface_water_system`, `run_spread`, `next_water_cost`, `water_ticks_in_budget` | How much water is stepped, in what step size and over how many frames depends on measured `Instant` milliseconds. | Any wired water map (dam, river) while sim time runs. Backlog above `WATER_MAX_BACKLOG_MICROS` is dropped. | Traced | Feed two runs the same sim times with different `ms_per_sim_s`; compare depth fields. | systems (water) |
| H3 | `systems/water/solver_tick.rs` `hitch_water_step_cap`; `combat/relax.rs` `hitch_relax_substep_cap` | A slow previous frame (render resource `FrameHitchLog`) lowers the water step cap from 8 to 1 and the front-control sub-step cap, and relax then discards sim time above the cap. | Any frame of at least half `STALL_MS`. | Traced | Same sim input with and without a hitch entry; compare water depth and control cells. | systems, combat |
| H4 | `terrain/voronoi_enhanced.rs` `generate_sites` (34), weighted and power variants (168, 208), called by `terrain/generation/world_generator_enhanced.rs` `generate_regions` | Region sites come from `thread_rng`, so the world seed does not fix `region_index`. `generate_regions` takes a seeded `rng` but uses it for weights only. | New World in the menu; all region methods call these. A stored `.ground` file may hide it on later launches. | Traced | Make the same seed twice with an empty store; compare `region_index_raster`. Which sim systems read the raster was not traced. | terrain |
| H5 | `construction/dam_tour_tmp.rs`, registered by `construction/dam_works.rs` `DamWorksPlugin::build` (`DBG-TOUR`) | A temporary debug tour is compiled into the game: with `DAM_TOUR` set it presses keys, moves the camera authority, writes screenshots and sets a `ConstructionSite` to `Operational`. | Only with the `DAM_TOUR` environment variable. | Traced | Build a test app with `DAM_TOUR` set and see the system added. Fix: remove the file and the two lines. | construction |
| H6 | `render/pixel_world` `DestructionMaskBook`, written by `construction/{blast,build_interaction,dam_barrier,demolish,destruction}.rs`, `systems/fire/entity_exposure.rs` | Damage state that the sim reads and the save keeps (`io/save/destruction_overlay.rs`) lives in a render module. | Blast, demolish, fire and repair in normal play. | Traced | Module check: no sim file imports from `render`. | construction with render |
| H7 | `infrastructure/utility/activation_link.rs` `power_blocked_link_ids`; `construction/power_lines/damage.rs` (180), `node_damage.rs` `sync_power_node_damage_to_presentation_system` | Which power links are blocked is read from the render resource `PowerMapOverlayPresentation`, one writer assigning and another extending the same set. | Cut or knock down a line, then plants attach and activate. | Traced | Destroy a node, run without the presentation sync; the link must still be blocked. | infrastructure, construction |
| H8 | `economy/activation/concrete_chain_e2e.rs` `seed_stage7_play_concrete_chain_once`, `seed_ind_e03_grid_overload_witness_once` | Proof seeding is in the play schedule and reads environment variables every frame in Simulation while they are off. | Every normal game (registered in `economy/activation/bridge.rs`). | Traced | Run 10 frames with a counter around the env read. | economy |
| H9 | `gui/hud/simulation_session.rs` `seed_minimap_m2_ecology_construction_on_simulation_enter` | UI code inserts 18 invented rows into `CorridorConstructionBook` for test launches. | Only `--test` mode or a test scene, so playcheck dumps include them. | Traced | Start a test scene and count book rows with no transport edge. | gui / render |
| H10 | `ai/faction/power.rs` and others (lint `hash_iter`); new: `economy/logistics/road_flow.rs` `for id in works.iter().flat_map(\|w\| w.by_edge.keys())` | `HashMap` order can differ between processes; 161 lines match, not triaged here. | Varies per line. | Suspected | Two processes, same input, compare the output of the named function. | per module |

## 1. Process-wide state

None of these is written to a save. A load in the same process keeps the current value; a new process rebuilds it.

| Where (symbol) | Claim | Writer | Readers | Save and load | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|---|---|
| `infrastructure/road_tier.rs` `road_tier_table::TABLE` | RON read once at first use; a later edit is ignored until restart. | first caller | road speed, wear, bills (45 call sites) | not saved; a changed file changes a loaded game | any road | Traced | edit file between save and load, compare bill | infrastructure |
| `infrastructure/bridge_types.rs` `bridge_type_table::TABLE` | Same, for bridge types. | first caller | `BridgeType::spec` | not saved | any bridge | Traced | same | infrastructure |
| `road_tier.rs` / `bridge_types.rs` `default_table::DEFAULT` | Built-in fallback from code. | first caller | loader above | not saved | file bad or missing | Traced | none needed | infrastructure |
| `terrain/family.rs` `default_terrain_families::CACHE` | Family registry read once; panics if unreadable. | first caller | world gen, editor, raster | not saved | any map | Traced | remove both files, start | terrain |
| `construction/pilot_catalog.rs` `shared::CATALOG` | Pilot catalogue read once. | first caller | building definitions, tile stamp, fire effects | not saved | building menu | Traced | load twice after edit | construction |
| `construction/pilot_catalog.rs` `SITE_GRID_CACHE` (`Mutex`) | Grows during play: each grid is read at its first request. | `load_site_zone_grid_cached` | `site_zone_grid_for_arch_dna_preset` (site stub overlay) | not saved | first ghost or stub of a preset | Traced | request after deleting the file | construction |
| `construction/grammar_labels.rs` `labels_cache::CACHE` (`Mutex`) | Labels read once, never written again. | first caller | label functions | not saved | UI text | Traced | none needed | construction |
| `construction/studio_equipment_state.rs` `component_table::TABLE` | Holds the built-in default table, not the RON that `load_equipment_components` reads. | first caller | equipment state | not saved | damaged Studio equipment | Traced | change a RON threshold, check the state uses it | construction |
| `combat/air_vehicle_catalog.rs` `embedded::CAT` | Parsed embedded RON. | first caller | fallback flight figures | not saved | any sortie with unknown id | Traced | none needed | combat |
| `construction/build_interaction.rs` `TWO_CLICK_MODE_LOCKS`, `TWO_CLICK_LMB_COMMITS` | Counters; getters re-exported, no caller found. | build input | none | not saved, not reset | placing a building | Traced | remove; build passes | construction |
| `construction/place_feedback.rs` `PLACE_FEEDBACK_STARTS`, `_COMPLETES` | Counters read only by this file's tests. | pulse system | tests | not saved, not reset | placing | Traced | same | construction |
| `construction/defense_concrete_stock.rs` `PLACE_BLOCKED_NO_STOCK`, `PLACE_OK_CONSUME` | Counters never read. | stock gate | none | not saved | placing fortifications | Traced | same | construction |
| `construction/defense_staging_stock.rs` `PLACE_BLOCKED_NO_STOCK`, `PLACE_OK_DEBIT`, `AI_COMMIT_GATED` | Counters; getters re-exported, no caller found. | staging gate | none | not saved | placing mines, teeth | Traced | same | construction |
| `terrain/editor/map_snapshot.rs` `MAP_SNAPSHOT_ROAD_STRIP_LOGGED` | Log-once flag; never reset, affects logging only. | snapshot export | same | not saved | editor save | Traced | none needed | terrain |

Dismissed: `systems/navigation/logistics_floodfill.rs` `DX`, `DY` and `systems/atmosphere/validation_layout.rs` `ATMOSPHERE_VALIDATION_LAYOUT_V1` are immutable constants. `road_lab.rs` `IDENTITY` is test only.

Not process-wide but also lost on load: `WaterClock` (`Local` in `step_surface_water_system`: backlog, step under way, measured cost).

## 2. Outside inputs

Smallest test for every per-tick row: same seed, two runs, equal dump, with the file, variable or clock value changed between them where the row names one.

### 2a. File reads

| Where (symbol) | Claim | Reach | Verdict | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| `construction/site_upgrade.rs` `verify_look_update_profiles` 465 | Reads two `sim_profile.json` files when an upgrade is validated; the answer decides the command. | Apply a look update to a Studio building | per tick (on command) | Traced | same seed, two runs, one file changed after startup | construction |
| `construction/pilot_catalog.rs` `load_site_zone_grid_cached` via `site_zone_grid.rs` 50 | First use of each grid reads a file in play. | Stub or ghost of a preset | per tick (once per grid) | Traced | same | construction |
| `infrastructure/road_tier.rs` 408, `bridge_types.rs` 176, `terrain/family.rs` 272 | Lazy reads; first use decides when. | First road, bridge or map | per tick (once) | Traced | same | infrastructure, terrain |
| `combat/fire_mission/persistence.rs` `hydrate_strike_package_overlay_system` 276, `read_strike_package_overlay` 121 | Save overlay read once per load. | Load Game | per tick (on load) | Traced | save, load twice, equal dump | combat |
| `economy/logistics/orders/persistence.rs` `read_logistics_orders_overlay` 161 | Save overlay. | Load Game | per tick (on load) | Traced | same | economy |
| `systems/transport/persistence.rs` `transport_network_snapshot_from_path` 105 | Snapshot read on a load message. | Load | per tick (on load) | Traced | same | systems |
| `strategic/site/voxel_occupation.rs` 432 | Save overlay. | Load | per tick (on load) | Traced | same | strategic |
| `terrain/generation/stored_ground.rs` `stored_or_made_in` 140 | A stored ground file replaces computing it; keyed by settings, code text and samples. Regions (H4) are not reproducible without it. | New World | per tick (on world gen) | Traced | same seed with and without the file, compare tiles | terrain |
| `terrain/generation/tuning_io.rs` 45-66 | Tuning overlay merged at world gen and from the world-gen panel. | New World | per tick (on world gen) | Traced | same | terrain |
| `combat/warheads.rs` 93 as called by `scenario/studio_plot.rs` `strike_studio_plot_copy_system` | Also read at strike time in the Studio plot scene. | Studio plot strike | per tick (once) | Traced | same | combat |
| `ai/faction/start.rs` `load_path` 188 | Read by menus and scenario start (`gui/app_shell.rs` `spawn_load_menu`, `scenario/scenario_map.rs`). | Menu, scenario | per tick (on menu action) | Traced | same | ai |
| Plugin build and startup: `cargo_registry.rs` 139; `machines.rs` 96; `ground_jobs.rs` 159; `construction/{blast.rs 105, building_definitions.rs 719, 1067-1459, corridor_works/yard_slots.rs 38, grammar_labels.rs 27, library_taxonomy.rs 59, pilot_catalog.rs 136-185, studio_entrance.rs 854, 1313, 1324, 1690, studio_equipment_parts.rs 362}`; `construction/procedural/{arch_build_grammar_v0.rs 175, 189, building_grammar/grammar_deserialize.rs 17, 41, load.rs 131, 153, module_index.rs 514, palette_catalog.rs 164, 280, tile_atlas_index.rs 262, 402, 476, tile_variant_resolver.rs 100}`; `combat/{air_vehicle_catalog.rs 549, balance.rs 633, capability_toe.rs 250, warheads.rs 93}` | Config read before play. A save does not record which file version was used. | Every launch | startup only | Traced | edit between save and load | owning module |
| Same, continued: `systems/{ecology/cell_stand.rs 204, landscape_atlas_registry.rs 114, 151, landscape_grammar.rs 397, 403, landscape_grammar_map.rs 45, vegetation_suitability.rs 126, vegetation_variant_catalog.rs 120, navigation/path_concerns.rs 143, terrain/material_plugin.rs 87-109, weather/air_ops.rs 141, weather/tuning.rs 250}`; `strategic/{relations/seed.rs 15, 50, settlement/block_archetype.rs 229, block_recipe.rs 222, 236}`; `terrain/{family.rs 118, 126, material/registry.rs 310-481, rules.rs 52, tags.rs 99, 105, mobility/mod.rs 82, registry_serde_path.rs 39}`; `infrastructure/profiles/mod.rs 167` | Same. | Every launch | startup only | Traced | edit between save and load | owning module |
| `construction/build_readability_harness.rs` 124; `voxel_massing.rs` 154, 219, 377 | Harness and env override for massing. | Harness, or env var set | startup only | Traced | none needed | construction |
| `systems/transport/persistence.rs` 99; `terrain/material/registry.rs` 339; `systems/ecology/landscape_grammar_map.rs` 348 | No production caller found. | Not reached | startup only | Traced | remove, build | systems, terrain |
| `include_str!`: `cargo_registry.rs` 14, `refinery_forecast.rs` 76, `studio_equipment_parts.rs` 21, `air_vehicle_catalog.rs` 31, `balance.rs` 15, `capability_toe.rs` 69, `cell_stand.rs` 46, `path_concerns.rs` 14, `weather/air_ops.rs` 32, `weather/tuning.rs` 14, `stored_ground.rs` 27-33 | Compile-time text, fixed per build. | Not a runtime read | startup only | Traced | none needed | owning module |

`economy/logistics/orders/road_lab*`: test only.

### 2b. Wall clock and frame time

| Where (symbol) | Claim | Reach | Verdict | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| `systems/water/solver_tick.rs` 398-466; `surface_water.rs` `advance`, `begin_advance`, `run_advance`, `finish_advance` 1551-1645 | `Instant` milliseconds steer water stepping (H2). | Water running | per tick | Traced | H2 | systems |
| `systems/ecology/stand_census.rs` `publish_stand_census_system` 50 | `Time<Real>` sets how often the census runs; `scenario/dam_flood/scene_seed.rs` latches stages from it. | DamFlood | per tick | Traced | two runs, compare latch ticks | systems |
| `construction/roads/input.rs` `road_path_input_system` 472; `power_lines/input.rs` `apply_power_line_click` 354 | Real time only times clicks. | Drawing roads or lines | per tick (input only) | Traced | none needed | construction |
| `systems/water/gpu_field.rs` 299-354; `terrain/generation/world_generator_enhanced.rs` 886-1376; `world_gen_diagnostics.rs` 221 | Timing figures and a report time stamp; not used in decisions seen. | Water view, world gen | per tick (report only) | Traced | two runs, compare tiles | systems, terrain |
| `Res<Time>` delta in sim: `strategic/sim.rs` `settlement_and_corridor_tick`, `hybrid_brain.rs` `hybrid_emotion_drift_system`, `systems/ecology/chunk_ecology.rs` `chunk_ecology_tick`, `vegetation_field.rs` `vegetation_field_tick`, `systems/transport/mod.rs` `transport_field_integrate`, `construction/history.rs` `advance_early_construction_phases_system`, `terrain/dynamic_overlay.rs` (3 systems, also via `systems/terrain/material_plugin.rs` 613-631) | These integrate in `Update` by frame duration, so results depend on frame rate. | Every running frame | per tick | Traced | run the same sim span at 30 and 60 frames/s, compare | owning module |
| `systems/atmosphere/gpu_field_bridge.rs` 121, `incremental_schedule.rs` 430-472 | Frame time sets when visual fields refresh. | Weather view | per tick | Suspected | compare atmosphere fields | systems |
| `construction/build_interaction.rs` 163, `place_feedback.rs` 145, `sessions.rs` 46, `systems/fire/fire_light_emission.rs` 109, `navigation/road_vehicles_motion.rs` 1301, `sim_control.rs` `advance_sim_visual_time` | Draw and input timing only. | Play | per tick (visual) | Suspected | not needed for dump equality | owning module |

### 2c. Environment variables

| Where | Claim | Reach | Verdict | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| `concrete_chain_e2e.rs` 367 (`RUST_ENGINE_STAGE7_PLAY_SEED`), 529 (`RUST_ENGINE_IND_E03_SEED`), 245 (`RUST_ENGINE_CONSTRUCTION_INSTANT`) | Env switches change what is spawned or how fast it builds (H8). | Variable set; 367 and 529 are polled | per tick | Traced | two runs, variable on and off | economy |
| `dam_tour_tmp.rs` 19, 87, 232 | H5. | `DAM_TOUR` | per tick | Traced | H5 | construction |
| `world_generator_enhanced.rs` 150 (`WORLD_GEN_SEED`), 186 (`WORLD_GEN_GLACIAL`), 1367 (`WORLD_GEN_TENSORS`) | Read whenever default settings are built, or after tiling. | New World | per tick (on world gen) | Traced | two runs, variable on and off | terrain |
| `world_scale_contract.rs` 87 (`RUST_ENGINE_MAP_ZOOM_LEGACY_FIT`), called by `render/tile_world_fallback.rs` | View zoom only. | Entering Simulation | per tick (view) | Traced | none needed | terrain |
| `sim_control.rs` 744 (pause at start), `voxel_occupation.rs` 55 (two cutover flags), `placement_debug.rs` 46, `voxel_massing.rs` 363 | Read once. | Variable set | startup only | Traced | two runs, variable on and off | systems, strategic, construction |
| `CARGO_MANIFEST_DIR` (runtime `var_os` and compile-time `env!`): `construction/{building_definitions.rs 25, build_toolbox.rs 664, grammar_labels.rs 19, pilot_catalog.rs 128, corridor_works/yard_slots.rs 37}`, `construction/procedural/{arch_build_grammar_v0, assembly_snapshot, building_grammar/grammar_deserialize, load, module_index, palette_catalog, tile_atlas_index, tile_variant_resolver}.rs`, `combat/balance.rs`, `systems/{ecology/*, terrain/material_plugin, weather/*}`, `strategic/settlement/*`, `terrain/{family, generation/passes/p4_hydrology, generation/stored_ground, material/registry, material/rules}.rs`, `infrastructure/profiles/mod.rs`, `ai/faction/start.rs` | Chooses the folder files are read from. | Every launch | startup only | Traced | run the binary from another folder | owning module |

### 2d. Random

| Where (symbol) | Claim | Reach | Verdict | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| `terrain/voronoi_enhanced.rs` 34, 168, 208 | Unseeded (H4). | New World | per tick (on world gen) | Traced | H4 | terrain |
| `world_generator_enhanced.rs` `default` 153 `rand::random` | Intended fresh seed when `WORLD_GEN_SEED` is unset; the seed is in `WorldGenParams`. | New World | startup only | Traced | save, load, same seed | terrain |
| `DefaultHasher::new`: `corridor_link.rs` 1528, `grammar_evaluation.rs` 42, `roads/input.rs` 227, `site_staging.rs` 1250, `fire_mission/adapters.rs` 311, `warheads.rs` 163, `ember_spot_ignition.rs` 41, `construction_book.rs` 235, `spatial_network.rs` 282-316, `terrain/family.rs` 255, `material/dependency.rs` 18-160, `building_attach.rs` 44-275 | Dismissed as random: fixed keys, same input gives the same value in one build. The value can change with a Rust release, so it should not be saved or used as a lasting roll. | Play | per tick | Traced | same input, two processes | owning module |

## 3. Mixed layers

### 3a. Simulation code that names a `gui` or `render` type

All 83 files, by what they do. Line numbers are the first match in the file.

| Where | Claim | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|
| State in render: `construction/{blast 315, build_interaction 1040, dam_barrier 661, demolish 277, destruction 285, disaster_proxy 12, site_repair 38, structural_cascade 10}`, `systems/fire/entity_exposure 391` | H6. | Damage in play | Traced | H6 | construction, render |
| State in render: `infrastructure/utility/{activation_link 147, building_attach 314}`, `construction/power_lines/{damage 8, node_damage 11, input 10}`, `economy/activation/power_island_ux 6` | H7; `compute_island_partition` is a sim calculation inside `render/pipelines`. | Power damage | Traced | H7 | infrastructure, construction |
| Render or frame data steering sim: `combat/relax 492`, `systems/water/solver_tick 360` | H3. | Slow frame | Traced | H3 | combat, systems |
| Sim reads or writes view state: `systems/atmosphere/{field_page_residency 238, gpu_field_bridge 11, incremental_schedule 19, mod 88, visual_extract 13}`, `systems/weather/{mod 171, overlay_bake 25, weather_visual 14, camera_local 5, player_read_hud 5}`, `systems/fire/play_fire_visibility 11` (writes `HudOverlayTrayState`), `systems/{sim_attention 9, sim_frame_delta 158, water/gpu_field 18, water/probe 12}`, `strategic/stage7_behavioral 6`, `combat/air_defense/coverage 19` (`AirLensState`), `strategic/settlement/{admin_ink 7, block_lod_impostor 13, block_street_visual 207}` | View adapters live in sim folders; `play_fire_visibility` writes UI state. | Play | Traced | module check: these move to `render` or `gui` | owning module |
| World gen: `terrain/generation/{world_generation_plugin 3, world_generator_enhanced 43, world_gen_dense_cache 15}`, `terrain/stamp 12` | World gen sets raster-dirty flags and UI lifecycle, and reads UI cancel messages. | New World | Traced | run world gen with no UI plugins | terrain |
| Player tools inside sim folders (UI by role): `construction/{build_interaction, build_mode 248, build_toolbox 10, demolish, land_clearing 31, land_work 30, lots 22, map_egui_projection 8, map_pick_params 7, placement_debug 23, power_lines/cut_input 8, power_lines/input, roads/input 14, roads/popup 15, staged_ghost_panel 9, tile_visual 76, utilities_menu 3, industrial_menu 46, zones/input 7}`, `economy/logistics/intent_draw 15`, `systems/sim_control 40` | Input, pointer and camera types in construction; they must only push requests. | Build tools | Traced | run the queue owners with no `gui` plugin | construction |
| Colours and draw helpers: `construction/{ghost_visual 10, place_feedback 65, road_look 19, site_addition 665, site_zone_grid 77, visual_authority 30, world_map_frame 97, zones/ghost 5, phase_visual 4, voxel_massing 393, procedural_build_spawn 11, procedural/assembly_quality_gate 11, build_readability_harness 31}` | `UiRgba`, view mode and bundle types only. | Drawing | Traced | none needed | construction |
| Schedule and registration only: `construction/{mod 418, dam_works 34, ground_jobs 1283, way_in 624}` | Run conditions and set ordering against `gui`; `ground_jobs` and `way_in` sim systems run only in Simulation or Editor states. | Play | Traced | headless run in those states | construction |
| Debug writes to camera: `construction/dam_tour_tmp 5` | H5. | `DAM_TOUR` | Traced | H5 | construction |
| Profiling and catalogue ids: `systems/{ecology/cell_stand 633, fuel_moisture 130, stand_flood 31, vegetation_field 549, fire/chunk_fire_overlay 396}` (`PerfScope`), `economy/activation/concrete_chain_e2e 222` (tile id from `gui`) | Harmless except that `PerfScope` sits in `render`. | Play | Traced | none needed | systems, economy |

### 3b. `gui` code that takes `ResMut`, `&mut` or `Commands` on a simulation type

Request queues drained by their owner are the intended pattern and are listed last.

| Where | Claim | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|
| `gui/hud/simulation_session.rs` `seed_minimap_m2_ecology_construction_on_simulation_enter` 151 (`CorridorConstructionBook`) | H9. | Test launches | Traced | H9 | gui |
| `gui/editor/map_editor/transport_io.rs` `map_editor_dev_load_hybrid_world` 199-203 (`TransportTopology`, `TransportFieldStore`, `TransportEdgeDirectory`, `TransportLastHydratedSnapshot`, `CorridorConstructionBook`) | UI hydrates transport directly, past the load message. | Editor dev load | Traced | load through `LoadTransportNetworkSnapshotFromDisk`, compare | gui, systems |
| `gui/editor/editor_world_commit_bridge.rs` 105-112 (`ChunkGenQueue`, `ChunkCellMatrix`, `ChunkDirty`, `WorldPreviewState`) | UI module writes chunk truth for brush commits. | Editor brush | Traced | run the commit system with no `gui` | terrain |
| `gui/editor/map_editor/brush.rs` `map_editor_apply_brush_strokes` 339 (`&mut Height`, `&mut TerrainType`) | UI writes tile components, although its comment says only tiles of the editor grid. | Editor brush | Traced | same | gui |
| `gui/editor/map_editor/play.rs` 76, `app_shell.rs` 80, `transport_io.rs` 256, `world_preview/world_gen_panel.rs` 1479 (`WorldGenParams`); `world_preview/{preview_readiness 223, render_raster 101, texture_cache 56}` (`WorldPreviewState`); `play.rs` `open_generated_world_in_editor`, `leave_map_editor` (`Commands` spawn and despawn of world entities) | Menu and editor own world setup from UI code. | New World, editor | Traced | none needed before a split | gui, terrain |
| `gui/logistics_orders_panel.rs` 2002 (`AutoSupplyPolicy`) | Panel writes the policy directly. | Orders panel toggle | Traced | toggle while paused, check dump | economy |
| `gui/hud/{dam_ops_card 253, 562, 722}` (`DamControl`), `ops_strip 274`, `options_day_length_ui 130` (`SimControlState`), `dock_shell 158` (`StrategicOverlayDisplayPolicy`), `growth_approve_panel 254-287` (`GrowthProposalQueue`, `AutoBuildPolicyBook`, `PendingConstructionQueue`), `yard_card_section 199` (`YardExtensions`) | Direct writes of control settings. | Cards and panels | Traced | each write has one owner system test | owning module |
| `gui/hud/{sim_power_tool_sheet 54-56, sim_road_power_sheets_bevy 667-760, sim_road_tool_sheet 55-59}`, `build_rail 101-102`, `emergency_panel 173, 214`, `sim_build_picker_panel 1541`, `context_tray_build_egui 35-42` (`ConstructionHistory`, `StagedPlacementBook`, `PowerLineWorksBook`, `UtilityGraph` and others), `road_depot_row 40, 56`, `plot_editor 870`, `fire_control/panel 174-208`, `targeting 180`, `world_representation 1035` | Tool state and, in the power sheets and context tray, sim books taken mutably. | Build and fire tools | Suspected (mutable access seen, not every write read) | change-detection test per resource | owning module |
| Queues (sanctioned): `ConstructionPlanQueue`, `SiteUpgradeQueue`, `SiteRepairQueue`, `SiteAdditionQueue`, `PowerRepairQueue`, `LotPlanQueue`, `DepotGrowQueue`, `DeploymentOrderQueue`, `RefitOrders`, `StrikePackageIntentQueue`, `MissionIntentQueue`, `AirDefenseSiteCommandQueue` | Request queues. | Player actions | Traced | none needed | owners |

No `gui` line in non-test code inserts or spawns a simulation component or resource by type name with `Commands` (search for `insert`, `insert_resource`, `spawn`, `remove_resource` followed by a sim type).

## PARITY-DUMP rows on the card

Not traced to a source here. H1, H2, H3 and the frame-delta row in 2b are likely causes of late-run `truck_track`, `rail_track` and water differences (Suspected). `history[n].frame_ms` is wall time by design (`dev/sim_run_dump.rs`) and belongs on the `dump_diff.py` ignore list.

## Not covered

- `hash_iter` lines were counted, not read one by one.
- Readers of `region_index` (H4) and every write behind the `Suspected` row in 3b.
- `src` folders outside the eight named and `gui`.
