# INV-SAVE: what each saved section promises

Review only, 2026-12-31. Nothing was run. Every cell comes from reading code and test names; grades are **Traced** at best. Test names were listed, not run, so the SAVE-8 evidence is not repeated here.

Count command: `ls src/io/save/*_overlay.rs` (24 overlay files), plus the manifest, chunk bodies, registry copies, shell, blueprints and two domain overlays. 31 rows.

## How to read the table

- Unless a path is shown, the file is `overlays/<section>.ron` in the save folder and the code is `src/io/save/<section>_overlay.rs`.
- **Missing / Older / Newer / Damaged**: what a play load does. "Damaged" means the text does not parse.
- `keep` = the live (previous world's) state stays. `clear` = replaced by empty. `default` = built-in starting value.
- `refused` = the section is skipped with a warning. `silent` = skipped with no message.
- `unchecked` = the version number is never tested, so a newer file that still parses is applied. Fields the reader does not know are expected to be dropped (serde default, not tested).
- `none yet` = no older version of this section exists.

## Table

| # | Section / file | Stores | Hydrated by | Version | Missing | Older | Newer | Damaged | Round-trip test |
|---|---|---|---|---|---|---|---|---|---|
| 1 | manifest, `manifest.ron` (`manifest.rs`, `load.rs` `read_manifest_from_bundle`) | seed, chunk list, registry list, overlay list | `play_session.rs` `drain_play_load_pending_system` | `schema_version` 1 | refused, stays on Load menu | none yet | refused | refused | `incremental_save_writes_manifest_for_dirty_chunks_only` (write side) |
| 2 | chunk bodies, `chunks/x_y.ron` (`dto.rs`, `wire_format.rs`) | material and tag names per cell. No heights | `apply.rs` `apply_pending_save_pipeline_jobs` | body 1, envelope byte | silent: **all** chunks dropped, load still succeeds | raw RON without envelope accepted | refused, drops all chunks, silent | silent, drops all chunks | same test as row 1, absolute folder only |
| 3 | registry copies, `registries/*.ron` (`registry_snapshot.rs`) | copy of the example registries | nobody reads them | none | ignored | ignored | ignored | ignored | none |
| 4 | construction_sites | sites, phase, material bills, placement, dam gates, additions | `construction_sites_overlay.rs` `try_hydrate_construction_sites_on_bundle_dir` | 1, unchecked | silent, no sites committed | serde defaults | unchecked | refused | `placement_roundtrips_all_rotations_and_defaults_legacy_rows`, `repair_save_tests.rs` |
| 5 | destruction | craters, ground delta, mask, site damage, ruins, clearings | seven `hydrate_*_from_destruction_overlay` systems | 2 | keep | refused (v1) | refused | refused | `destruction_write_then_hydrate_round_trip_across_apps` |
| 6 | corridor_network | road and rail lines | `construction::corridor_network::restore_corridor_network_on_play_load` | 1 | clear, warned | none yet | refused, clear | refused, clear | `roads_come_back_with_their_ids_and_the_unfinished_one_still_waits` |
| 7 | transport_r8 | baked graph and works rows | `transport_overlay.rs` `try_hydrate_transport_overlay_on_bundle_dir` | 1 or 2 | silent, keep | v1 migrated | refused at hydrate | silent, keep. Bad ids: live graph cleared, then refused | `transport_overlay_manifest_roundtrip_hydrates_runtime` |
| 8 | corridor_books | bridges, repair list, works bills, links | `corridor_books_overlay.rs` `restore_corridor_books_on_play_load` | 1 | clear (finished lines not billed) | none yet | refused, clear | refused, clear | `a_half_supplied_road_keeps_its_material_and_links_come_back_without_yard_driveways` |
| 9 | road_repairs | road damage, repair jobs | `road_repairs_overlay.rs` `restore_road_repairs_on_play_load` | 1 | clear | none yet | refused, clear | refused, clear | `road_damage_and_an_open_repair_come_back_from_a_save` |
| 10 | utility_network | power and water nodes and links | `utility_overlay.rs` `try_hydrate_utility_overlay_on_bundle_dir` | `UTILITY_NETWORK_SCHEMA_V1` | silent, keep | none yet | silent, keep | silent, keep | `utility_overlay_manifest_roundtrip_restores_player_line` |
| 11 | power_damage | line and yard health, repairs, bills | `power_damage_overlay.rs` `restore_power_damage_on_play_load` | 1 | clear | `works` defaults | refused, clear | refused, clear | `grid_damage_and_queued_repairs_come_back_from_a_save` |
| 12 | grid_frequency | governor state per plant | `grid_frequency_overlay.rs` `request_restore` | 1 | clear | none yet | refused, clear | refused, clear; non-finite rows dropped | `grid_frequency_overlay_survives_late_plant_and_same_slot_legacy_reload` |
| 13 | weather_field | climate, systems, snapshots, random state | weather step through `PendingWeatherRestore` | `WEATHER_FIELD_SAVE_SCHEMA` | silent, keep | v1 migrated | silent, keep | silent, keep | none in `weather_overlay.rs`; elsewhere unknown |
| 14 | settlement_books | towns, districts, blocks | `settlement_overlay.rs` `try_hydrate_settlement_books_on_bundle_dir` | 1, unchecked | silent, keep | unknown (no defaults) | unchecked | silent, keep | none (only a name test) |
| 15 | chunk_cell_stand | trees and burn state per cell | `stand_overlay.rs` `try_hydrate_stand_overlay_on_bundle_dir` | `STAND_STATE_SCHEMA_VERSION` | silent, keep | v1 burn times handled | unchecked | silent, keep. Short lists: **panic** (Traced, TRUST-LOAD) | `a_burn_keeps_its_age_across_a_restart_and_an_earlier_load` |
| 16 | chunk_fire_state | chunk and cell fire, spills, hot units, fire calls | `fire_overlay.rs` `try_hydrate_fire_overlay_on_bundle_dir` | 2, only `< 2` tested | silent, keep (spills and calls too) | v1 heat and fuel only | unchecked | silent, keep. Wrong cell count: unknown | `burning_chunk_round_trips_cell_fire_and_keeps_v1` |
| 17 | voxel_occupation | tile occupation | `voxel_occupation_overlay.rs` `try_hydrate_voxel_occupation_on_bundle_dir` | `VOXEL_OCCUPATION_SNAPSHOT_SCHEMA_V1` | silent, keep | none yet | silent, keep | silent, keep | `voxel_occupation_overlay_round_trip_through_bundle` |
| 18 | atmosphere_clipmap_stack | smoke, fog, ash, heat grids | **no caller writes or reads it**; the manifest still lists it | 1 to 3 | not reached | not reached | not reached | not reached | none |
| 19 | surface_water | water depth and flow, pool, dam crests | **written, no load system reads it** | `SURFACE_WATER_SCHEMA_V1` | not reached | not reached | not reached | not reached | `water_save_roundtrip` (direct calls only) |
| 20 | faction_relations | posture, tension, trust per pair | `faction_relations_overlay.rs` `try_hydrate_faction_relations_on_bundle_dir` | unchecked | silent, keep | unknown | unchecked | refused, keep | `relations_overlay_roundtrip` |
| 21 | facility_buffers | plant stock and contents book | `facility_buffers_overlay.rs` `try_hydrate_facility_buffers_on_bundle_dir` | 1, unchecked | silent, keep | `typed`, `contents` default | unchecked; unknown cargo names dropped | refused, keep | `typed_and_tagged_stock_survive_reload_and_late_second_site` |
| 22 | site_magazines | rounds per site, loss receipts | `site_magazine_overlay.rs` `try_hydrate_site_magazines_on_bundle_dir` | 1, unchecked | loss book clear | `losses` defaults | unchecked | refused, loss book clear | `magazine_overlay_round_trips_spent_and_partial_rounds` |
| 23 | street_lamps | lamp paint, burnt lamps | `street_lamps_overlay.rs` `try_hydrate_street_lamps_on_bundle_dir` | 1, unchecked | clear | unknown | unchecked | refused, clear | `paint_and_residue_roundtrip` |
| 24 | sim_clock | day, day length, speed | sim control through `SimClockRestoreRequest` | 1 | default | none yet | refused, keep | refused, keep | `clock_round_trips_into_a_fresh_app_and_carries_on_without_a_jump` |
| 25 | truck_lots | lots, depot yards, waiting pavings | `construction::site_staging::restore_saved_yards_system` | 1 | keep, queue cleared | `tier`, `waiting` default | refused, keep | refused, keep | `lots_and_a_grown_yard_come_back_in_a_new_session` |
| 26 | ground_jobs | earthwork jobs and progress | `ground_jobs_overlay.rs` `restore_ground_jobs_on_play_load` | 1 | clear | none yet | refused, clear | refused, clear | `jobs_come_back_and_a_save_without_the_file_has_none` |
| 27 | formations | units, vehicle damage, personnel, drone missions | `combat::formation` through `FormationLoadQueue` | 1 | keep | missing fields default | refused, keep | refused, keep | `a_damaged_formation_and_its_used_stock_come_back_once_however_often_it_is_loaded` |
| 28 | logistics_orders (`economy/logistics/orders/persistence.rs`, `plugin.rs`) | order book, trucks, sites, plant stock mirror | `plugin.rs` `try_hydrate_logistics_orders_overlay_on_bundle_dir` | `LOGISTICS_ORDERS_SAVE_SCHEMA` 1 | keep | legacy cargo tags and road cursors repaired | refused, keep | refused, keep | `second_load_restores_orders_without_doubling` |
| 29 | strike packages, `strike_packages_v1.ron` (`combat/fire_mission/persistence.rs`) | strikes, launcher queues, open tasks | `hydrate_strike_package_overlay_system` | 3, only `< 3` tested | silent, keep | matched by entity number | unchecked | refused, keep | `a_loaded_strike_is_fired_by_the_same_formation` |
| 30 | product shell, `product_shell.ron` (`wave_s_artifacts.rs`) | HUD layout | only when `WAVE_S_AUTOLOAD_SHELL` is set, or a restore request that nothing raises | `CURRENT_SCHEMA` | silent | refused | refused | refused, `last_error` set | `wave_s_product_shell_bundle_disk_roundtrip` |
| 31 | blueprints, `blueprints/presets.ron` | blueprint presets | same as row 30 | `CURRENT_SCHEMA` | ignored | refused | refused | `last_error` set | `wave_s_blueprint_presets_disk_roundtrip` |

Not part of the play save: `substrate/persist.rs` keeps its snapshots in memory only (no file writer found), and `systems/transport/persistence.rs` is string conversion for editor files.

## Rebuild after load, in order

From `WorldSaveSpinePlugin::build` in `pipeline.rs`. Only these orderings are declared; anything not listed has no declared order.

1. `drain_play_load_pending_system` reads the manifest and queues chunk bodies.
2. `clear_corridor_works_sites_on_play_load`, `clear_site_repairs_on_play_load` (before corridor books and orders).
3. Reset A, then `restore_corridor_network_on_play_load`, `restore_corridor_books_on_play_load`, `restore_road_repairs_on_play_load`, `try_hydrate_transport_overlay_on_bundle_dir` (chained, before `execute_construction_plans_system`).
4. Utility graph, then power damage (node keys give the new ids). Utility load also clears portal maps and route cache.
5. Reset B, then voxel occupation, then `ConstructionSitesRestoreSet`, then facility buffers, site magazines, dam damage.
6. Destruction: ground delta before `GroundDeformSet::Drain`; mask `MASK_SETTLE_TICKS` after sites resolve.
7. Formations, then vehicle damage and strike packages. Truck lots before `attach_depot_yard_system`.
8. Chunk bodies, then `rebuild_derived_after_chunk_apply` (preview, portals, routes).
9. Fire before `ChunkEnvironmentSet::Fire`. Sim clock before `ApplyOperatorInput`.

## Confirmed defects

None. Nothing here was reproduced by a run.

## Hypotheses (Traced or Suspected)

| Grade | Where | Claim | Reach | Smallest test | Owner |
|---|---|---|---|---|---|
| Traced | `io/save/pipeline.rs` `chunk_artifact_path`, `build_incremental_save_manifest`; `load.rs` `load_chunk_body_from_artifact` | The manifest stores the path with the save folder in it and the loader joins the folder again, so no chunk is found for the default relative folder; `io/streaming/hydrate.rs` `hydrate_all_manifest_chunks` hides the error. | Pause, Save, then Load `saves/play_slot_0` | Save one chunk into a **relative** folder, call `hydrate_chunk_bodies_from_manifest`, expect one body | save |
| Traced | `voxel_occupation_overlay.rs` `write_voxel_occupation_overlay_on_save_flush`; same early return in `surface_water`, `stand`, `fire`, `weather` writers | An empty state writes no file, so an older file stays in the slot and loads later. Voxel is the clearest case (`cell_count() == 0`). | Save with sites, demolish all, save, load | Two flushes into one folder, the second with an empty book; load; expect no cells | save |
| Traced | `systems/transport/snapshot.rs` `hydrate_transport_from_snapshot` | The live graph is cleared before duplicate ids and successors are checked, so a refused file leaves no roads. | edited `transport_r8.ron` | Hydrate two edges with one id into a filled graph; expect the graph unchanged | transport |
| Traced | `pipeline.rs` hydrate systems keyed on `bundle_dir` (all except sim_clock, truck_lots, ground_jobs, formations and the flag-driven road/power restores) | A new game reads whatever is already in `saves/play_slot_0`, because the folder is set by default and no load flag is needed. | Save, restart, start a new game | App with a filled slot and no load armed; expect live books unchanged | save |
| Suspected | `play_session.rs` `drain_play_load_pending_system`, `gui/app_shell.rs` `despawn_generated_world_entities`, `terrain/generation/world_chunks.rs` `sync_world_chunks` | Ground heights are not saved and nothing was found that regenerates them from the seed, so a load from the main menu has no chunks and drops the chunk bodies. | Main menu, Load | Main-menu load of a saved world; expect chunks and `WorldGenDenseTerrainCache` | save, world gen |
| Traced | `async_io.rs` `apply_save_io_completion` | The bodies just saved are queued to be applied back onto the live chunks, which can undo edits made meanwhile. | every Save | Change a cell between flush and poll; expect the change to stay | save |
| Traced | `autosave.rs`, `gui/editor/editor_world_commit_bridge.rs` `RequestWorldSaveFlush`, `pipeline.rs` `build_incremental_save_manifest` | A flush with only a few dirty chunks writes a manifest that lists only those chunks. | editor edit commit (autosave is off by default) | Two flushes with different chunks; expect both listed | save |

## Ten rows with the most unknown or panic cells

Count = cells among Missing, Older, Newer, Damaged that say unknown, panic, unchecked (newer file applied without a test) or not reached. Ties are broken by player impact.

| Rank | Row | Count | Cells |
|---|---|---|---|
| 1 | 18 atmosphere clipmap | 4 | never reached |
| 2 | 19 surface water | 4 | never reached; water is lost on every load |
| 3 | 15 cell stand | 2 | newer unchecked, damaged panic |
| 4 | 16 fire | 2 | newer unchecked, wrong cell count unknown |
| 5 | 14 settlement | 2 | older unknown, newer unchecked |
| 6 | 20 faction relations | 2 | older unknown, newer unchecked |
| 7 | 23 street lamps | 2 | older unknown, newer unchecked |
| 8 | 4 construction sites | 1 | newer unchecked (unknown phase or archetype text falls back to `Planned` or `CivilHousing`) |
| 9 | 21 facility buffers | 1 | newer unchecked, unknown cargo dropped |
| 10 | 29 strike packages | 1 | newer unchecked |

Also at 1: row 22 site magazines.

## Not covered

- No older-version or newer-version fixture was loaded.
- Field-level damage inside `LogisticsOrderSim`, `SavedWorks`, `SavedBridges` and the weather save was not read.
