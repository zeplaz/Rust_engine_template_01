# TRUST-LOAD: damaged save, package, scenario and map files

Review only, by reading code. Nothing was run, built or tested, so no row is graded Shown.
Paths are under `src/`. Line numbers are approximate: several folders were being edited. Search by symbol.

Command behind the line numbers (run in `src/`):

```
grep -n "<symbol or expression>" <file>
```

Every test file content below was written from the struct declarations and has not been run.
"Panic (debug)" means integer overflow that panics with overflow checks on (the dev profile default) and wraps in release.

## Confirmed defects

None (no run or test).

## Hypotheses

Value is followed to its first use as size, index, path, loop bound or allocation.

### 1. Save bundle

How a player supplies it: files placed in `saves/play_slot_0`, then main menu Load. There is no file picker. Hydrators keyed on the bundle folder also read that folder without a Load (see `inv_save_v1.md`). Owner: `io/save` unless stated.

| # | Field read | Path to first use | Fault | Reach | Grade | Smallest test: file content |
|---|---|---|---|---|---|---|
| S1 | stand row `full_cap`, `fuel_cap`, `burnt_at` lengths | `io/save/stand_overlay.rs` `apply_stand_row_to_components` ~137 copies the lists as they are. `systems/ecology/cell_stand.rs` tick ~644 checks only `kind.len()`, then `stand.full_cap[i]` ~715 | unchecked index: panic | Load with `overlays/chunk_cell_stand.ron` | Traced | `(schema_version:2,rows:[(chunk:(0,0),kind:[0 x N],full_cap:[],fuel_cap:[],burnt_at:[],seeded:false)])` where `[0 x N]` is one zero per chunk cell, written out. A wrong `kind` length is safe (the stand is rebuilt) |
| S2 | strike `entity_bits` | `combat/fire_mission/persistence.rs` `hydrate_strike_package_overlay_system` ~316 `bits.map(Entity::from_bits)`; Bevy 0.20 `from_bits` panics when the low 32 bits are 0. Owner: `combat/fire_mission` | panic | `strike_packages_v1.ron` in the bundle folder; schema below 3 and no formation roster from the save | Traced | `(schema_version:2,book:(packages:[],next_package_seq:0,next_target_seq:0,selected_package_id:None),platforms:[],active_tasks:[(entity_bits:0,package_id:"a",target_id:"b",remaining_rounds_in_volley:0,locked_target_pos:(0.0,0.0),state:MovingToRange,timer_sec:0.0)])` |
| S3 | truck lot `lo`, `hi` | `io/save/truck_lots_overlay.rs` `into_queue` to `construction/site_staging.rs` `restore_saved_yards_system` ~2735 to `LotPlan::tiles` ~2148 `collect()` | unbounded allocation; `tile_count` `(s.x*s.y) as u32` overflow. Owner: `construction` | Load with `overlays/truck_lots.ron` | Traced | `(schema_version:1,lots:[(owner_slot:0,lo:(0,0),hi:(2000000,2000000))],yards:[])` |
| S4 | site `footprint_w`, `footprint_d` | `io/save/construction_sites_overlay.rs` `SavedConstructionSite::commit_event` ~129 applies only `.max(1)`; `FootprintMatrix::from_size` ~178 does `(width * depth) as usize` then `vec![..; n]` (`construction/building_catalog.rs` ~23) | panic (debug) or unbounded allocation | Load with `overlays/construction_sites.ron`, row with `quarter_turns: Some(..)` | Traced | `(schema_version:1,sites:[(site_id:1,archetype:"Factory",phase:"Operational",operational_readiness:1.0,origin_x:0,origin_z:0,footprint_w:65536,footprint_d:65536,layer:"Surface",catalog_id:None,quarter_turns:Some(0),concrete_required:0.0,steel_required:0.0,fuel_required:0.0,machinery_required:0.0,delivered_concrete:0.0,delivered_steel:0.0,delivered_fuel:0.0,delivered_machinery:0.0,consumed_concrete:0.0,consumed_steel:0.0,consumed_fuel:0.0,consumed_machinery:0.0)])` |
| S5 | same, row without `quarter_turns` | `strategic/site/systems.rs` `footprint_affected_chunk_coords` ~38 loops depth x width | unbounded loop | as S4 | Suspected (the call from the commit funnel was not read) | as S4 without `quarter_turns`, sides 1000000 |
| S6 | transport edge `id` | `systems/transport/snapshot.rs` `hydrate_transport_from_snapshot` ~157 stores it in the edge directory; `economy/logistics/solver.rs` `sync_solver_capacity_from_graph_system` ~233 `ensure_len(max_id + 1)` resizes four vectors. Also `engine/play_scenario.rs` ~158 | unbounded allocation | Transport file of the bundle | Traced to the directory; Suspected that no road rebuild replaces it first. Owner: `systems/transport`, `economy/logistics` | `(schema_version:2,edges:[(id:4000000000,head:"a",tail:"b")])` |
| S7 | transport edge and successor counts | same function ~194: `snap.edges.iter().any` for each successor | quadratic loop (long stall). Graph is also cleared ~177 before this check | as S6 | Traced | generated: 100000 edges, each with `successors` naming the last id |
| S8 | manifest `artifact_path` | `io/save/load.rs` `load_chunk_body_from_artifact` ~42 `bundle_dir.join(artifact_path)`; also used for weather, transport, utility and settlement overlay entries | path can leave its folder (read only; absolute or `..`) | Load with `manifest.ron` | Traced | a valid manifest with one entry changed to `artifact_path: "../../outside.ron"` |
| S9 | chunk body cell count | `io/save/apply.rs` `apply_saved_body_to_materialized_chunk` ~122-144 resizes the chunk to `len.div_ceil(width)` rows | unbounded growth; wrong chunk shape, no panic seen | Load | Suspected (chunk bodies may not load at all, `inv_save_v1.md`) | a chunk body with many more cells than 32 x 32 |
| S10 | chunk coords in fire and stand rows | `io/save/fire_overlay.rs` ~370 spawns a chunk entity for every unknown coord | unbounded entity growth | Load | Traced | a fire overlay with 1000000 rows, each a different `chunk` |
| S11 | any overlay or manifest file size | `io/save/load.rs`, `io/save/ron_file.rs` `fs::read` with no size cap | unbounded allocation | Load | Suspected | a manifest padded to several GB |

Checked and found guarded: chunk artifact wrapper lengths (`wire_format.rs` `unwrap_chunk_artifact_body`); weather `dims` against snapshot lengths (`systems/weather/field.rs` `from_save`, though `dims[0]*dims[1]` is an unchecked `u32` multiply); ground restore cells (`terrain/ground_deform.rs` `apply_restore`); cleared cell indices (`ChunkCellStand::clear_cell`); road trip segment index (`orders/persistence.rs` `normalize_legacy_road_positions`); site magazine class index.

### 2. Studio package

How an artist supplies it: a folder in `assets/buildings/studio/<id>/`, read at startup; drafts through the `STUDIO_PLOT` variable.

| # | Field read | Path to first use | Fault | Reach | Grade | Smallest test: file content |
|---|---|---|---|---|---|---|
| P1 | `library.json` `footprint.w` = 0 with a non-empty `cells` | `construction/building_definitions.rs` `register_studio_variants` ~1394, `read_studio_variant` ~1096, `studio_variant_mask_error` ~1044 `i as u32 % w` | divide by zero: panic at startup, all build profiles | Publish or copy a package | Traced. Owner: `construction` | `library.json`: `{"variant_id":"<base>.z","base_catalog_id":"<base>","display_name":"z","footprint":{"w":0,"d":0,"cells":[1]},"height_m":1.0}`; `building_bays.json`: `{"width":0,"depth":0}`. Folder is named `<base>.z`, `<base>` a known role id |
| P2 | `footprint.w`, `footprint.d` large | same function ~1022 `(w * 4, d * 4) != bays`, later `(w * d) as usize` | panic (debug) | as P1 | Traced | as P1 with `"w":1073741824,"d":1,"cells":[]` |
| P3 | `library.json`, `building_bays.json` size | `read_studio_variant`; `render/pixel_world/studio_package.rs` `StudioPackage::load` ~653 `std::fs::read` | unbounded allocation | as P1 | Suspected | a very large JSON file |
| P4 | number of packages | `refresh_packages`: atlas side grows with the package count | unbounded growth | many published packages | Suspected (owner: `render/pixel_world`) | many copies of one package |

Checked and found guarded: the render loader runs `check_bays` (`crates/studio_package/src/check.rs`): footprint budget 65536 bays, 1 to 12 storeys, unique cells; `thumbnail` must be a bare file name; finish ids are letters, digits and `_` (`valid_finish_id`); `signs.png` height at most 64 px.

### 3. Scenario file

How a user supplies it: the editor scenario panel lists the scenario folder; `resolve_scenario_path` also accepts an absolute path.

| # | Field read | Path to first use | Fault | Reach | Grade | Smallest test: file content |
|---|---|---|---|---|---|---|
| C1 | `CommitSite` `width`, `depth` | `scenario/script_host.rs` ~435 applies only `.max(1)`, then `PlacementCheckedCommitRequest` | unbounded loop or allocation over the footprint | scenario panel | Suspected (`construction/checked_site_commit.rs` was not read) | `(schema_version:2,metadata:(id:"t",display_name:"t",author:None,description:None),steps:[CommitSite(origin_x:0,origin_z:0,width:100000,depth:100000)])` |
| C2 | file size | `gui/editor/scenario_script_panel.rs` `read_scenario_file` ~109 `read_to_string` | unbounded allocation | scenario panel | Suspected | a very large `.ron` file |
| C3 | test fixture width and height | `engine/debug_maneuver.rs` ~91 `width.max(64)`, no upper bound | unbounded world allocation | developers only (command line or variable) | Suspected | a fixture with width 4000000000 |

Checked and found guarded: `TriggerEffect` ids are validated before they form a path (`is_valid_trigger_id`); `ClearArea` is clamped to 32 tiles a side; `InstallBarrier` `half_span` only filters the grid width.

### 4. Edited map

How a user supplies it: `assets/saves/maps/last.ron`, then Load in the map editor. Owner: `terrain/editor`, `gui/editor/map_editor`.

| # | Field read | Path to first use | Fault | Reach | Grade | Smallest test: file content |
|---|---|---|---|---|---|---|
| M1 | v1 `width`, `height` | `terrain/editor/map_snapshot.rs` `load_map_snapshot_bundle_from_ron` ~138 loops `height` x `width` before any `validate()` | hang, then panic (debug) at `z * v1.width + x` ~140 | editor Load | Traced | `(schema_version:1,width:4294967295,height:4294967295,cells:[])` |
| M2 | v2 `road_marker_tiles` | v2 path validates cells only; `gui/editor/map_editor/transport_io.rs` ~421 `(z * w + x) as usize` | panic (debug); markers outside the map are still spawned | editor Load | Traced | `(schema_version:2,width:2,height:2,cells:[(height:0.5,terrain_family:"Grassland"),(height:0.5,terrain_family:"Grassland"),(height:0.5,terrain_family:"Grassland"),(height:0.5,terrain_family:"Grassland")],road_marker_tiles:[(0,4294967295)])` |

## Not finished

- Save bundle: formation, settlement, faction, vehicle damage, utility and destruction overlays were not followed field by field (destruction was spot-checked only). Atmosphere and surface water files have no game loader, so they were left out. Road network node coordinates and the logistics order id counter were not followed to a first use.
- Studio package: `verify_revision` hashing, `equipment_kits.rs`, `studio_entrance.rs` and `street_lamps.rs` readers, and `sim_profile.json` fields are not finished.
- Scenario file: the `map` block, fire cell lists, corridor point lists and most step kinds are not finished.
- Edited map: both formats were followed. The hybrid transport file the editor also loads was not.
- The cached ground file (`terrain/generation/stored_ground.rs`) is a further entry kind outside this ticket.
