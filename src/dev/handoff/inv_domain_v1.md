# INV-DOMAIN: state rules of orders, site staging and transport topology

Review only, by reading code. No test or game was run, so "test" means a test that exists and reads as covering the rule.
Paths are under `src/`. Search by symbol; several folders were being edited.

Test names and locations came from:

```
grep -A2 "#\[test\]" <file>        # in src/, per file named below
grep -n "<symbol>" <file>
```

## Logistics orders

Writer: `LogisticsOrderSim` in `economy/logistics/orders/sim.rs`. Tests: `orders/tests.rs`.
No check anywhere compares the whole stock ledger or order counters with the fleet. Most releases use `saturating_sub`, so a broken balance stays silent.

| # | Rule | Enforced | Test | When broken today |
|---|---|---|---|---|
| O1 | Stock `reserved_out` at a site equals the loads of its trips not yet on board | kept by hand in `allocate`, `abort_unloaded_trip`, `finish_leg`, `remove_destroyed_vehicle` | `cancel_aborts_pickups_but_loaded_trucks_deliver`, `hostility_calls_off_an_unloaded_pickup_and_releases_its_claims` (single cases) | silent: stock looks less available |
| O2 | `inbound` at a site equals the loads of all trips heading there | same, plus `rebook_load` | `two_lines_share_one_deficit`, `a_flood_takes_a_truck_with_its_load_and_wears_the_others` | silent: the site is under- or over-supplied |
| O3 | An order's `in_flight` equals the loads of its trips | same | none compares it with the fleet | silent |
| O4 | An order's `trips_in_flight` equals the vehicles assigned to it | same | none compares them | silent: order never closes, or closes with a truck still on it |
| O5 | Cargo leaves `on_hand` at departure and ends in `on_hand` or in `lost` | `finish_leg`, `release_stuck_trip`, `remove_destroyed_vehicle`, `fail_orders_touching`, fire dump | `removing_sink_fails_order_and_frees_vehicles`, flood test above | silent: cargo appears or vanishes |
| O6 | A finished or failed order has no vehicle | `close_finished_orders`, `fail_orders_touching` | `removing_sink_fails_order_and_frees_vehicles` | silent: `if let Some(o)` skips the missing order |
| O7 | A paused, cancelling or finished order gets no new trip | `OrderStatus::accepts_trips` in `allocate` | `paused_run_takes_no_new_trips` | silent |
| O8 | A vehicle only serves orders of its own owner | pool keyed by owner in `free_pool`, `pick_from_pool` | `owners_use_their_own_pools` | silent |
| O9 | An order never has more vehicles than its cap | `allocate` | `vehicle_cap_limits_concurrent_trucks` | silent |
| O10 | A one-off run never assigns more than what is left of its quantity | `Order::run_remaining`, `need` | `run_larger_than_pool_repeats_trips_until_fulfilled` | silent over-delivery |
| O11 | All standing lines into one site share one deficit | `need` reads `projected()` | `two_lines_share_one_deficit` | silent over-ordering |
| O12 | Order and vehicle ids are never reused, also after a load | `next_order`, `next_vehicle` saved with the sim | `ron_round_trip_mid_run_continues_identically` | silent: a new order takes an old one's trucks |
| O13 | The same commands give the same state | ordered maps | `identical_command_streams_are_deterministic` | silent divergence |
| O14 | A rejected or refused command changes nothing | checks before writes, per command | `rejects_bad_commands` (not all commands) | see H1 |
| O15 | A vehicle with an unknown legacy position keeps its claims until it is verified | `cancel`, `RemoveSite`, `remove_destroyed_vehicle` | `managed_road_legacy_unknown_hold_is_atomic_and_conserves_claims`, `snapshot_cancel_refusal_matches_what_the_sim_does` | command refused |

## Site staging

Writer: `construction/site_staging.rs`. Tests are in the same file unless named.

| # | Rule | Enforced | Test | When broken today |
|---|---|---|---|---|
| S1 | A new lot lies only on free ground (no water, road, verge, building, yard or pad) | `LotGround::problem` | `lot_plans_reject_blocked_tiles_and_oversize` (plan check only) | plan dropped with a log line |
| S2 | A lot side is 1 to `LOT_MAX_SIDE` tiles | `lot_plan_problem`; not on load | same test | refused at planning; loaded as is (`trust_load_v1.md` S3) |
| S3 | An automatic depot yard is never put on a road or water, and moves off them | `attach_depot_yard_system` | `a_depot_yard_is_never_put_on_a_road`, `a_standing_yard_still_moves_off_a_new_road` | yard is re-sited |
| S4 | A yard's own driveway does not count as a road over it | `road_over_yard` | `its_own_driveway_is_not_a_road_over_the_yard` | yard would move and leave a new driveway |
| S5 | A yard's `DepotYard` box and its `SiteStagingArea` tiles describe the same ground | every writer inserts both | none | silent: bays drawn off the graded pad |
| S6 | Yard tiles are one filled rectangle (`DepotYard::over` uses only the outer box) | nowhere | none | silent: bays on tiles the yard does not own |
| S7 | Bays lie inside the yard and off the storage row | `DepotYard::over` | `yard_bays_fill_rows_inside_the_yard` | silent |
| S8 | A building's pad is mostly usable ground | `choose_staging_area` (less than half bad) | `dam_pad_goes_on_a_bank_not_into_the_river` | no pad |
| S9 | A building's pad does not lie on another building or pad | nowhere in `attach_site_staging_area_system` (only map edge, roads, water) | none | silent overlap, see H2 |
| S10 | A billed lot is laid only after its material has arrived; only a depot's first yard is free | `lay_lot_plans_system` | `the_first_plan_near_a_depot_is_its_free_yard_and_the_next_is_billed` | silent free lot |
| S11 | A called-off lot holds its ground until the material is back in stock | `lay_lot_plans_system` `settled` | `a_cancelled_lot_gives_its_gravel_back_before_it_goes` (`corridor_works.rs`) | material lost |
| S12 | Each waiting lot has its own works id | `LotPlanQueue::accept` counter | `a_waiting_lot_is_billed_once_and_its_row_goes_with_it` (one lot only) | two lots share one bill |
| S13 | A removed yard takes its driveway with it | `drop_driveways_of_removed_yards_system` | `a_removed_yard_drops_its_driveway` | driveway stays |
| S14 | Levelling a yard again moves no more ground; a moved yard puts the old ground back | `GradedYards` in `grade_depot_yards_system` (not saved) | `levelling_a_yard_again_changes_nothing_and_leaves_no_tall_step`; none across a load | silent scar, see H3 |
| S15 | Loaded lots and yards come back once, without new checks or cost | `restore_saved_yards_system` | `a_second_load_leaves_one_copy_and_drops_later_changes` (`io/save/truck_lots_overlay.rs`) | duplicate lots |

## Transport topology

Writers: `construction/construction_pipeline.rs` `rebuild_corridor_transport` (from `CorridorNetwork::bake_snapshot`), and `systems/transport/snapshot.rs` `hydrate_transport_from_snapshot`.

| # | Rule | Enforced | Test | When broken today |
|---|---|---|---|---|
| T1 | Edge ids are unique | hydrate (`DuplicateEdgeId`) | none for the error | refused, graph left empty (T4) |
| T2 | Every edge end names a node | nodes rebuilt from control points; `UnknownNode` | none for the error; `hydrate_rebuilds_nodes_when_omitted_on_wire` (good case) | refused, graph left partial |
| T3 | Every successor is an existing edge | hydrate (`UnknownSuccessor`) | none | refused, graph left empty |
| T4 | A refused load leaves the old graph as it was | nowhere: the three stores are cleared before the checks | none | silent apart from a warning; roads gone |
| T5 | A successor shares a node with its edge | `bake_snapshot`; not checked on load | `corridor_network.rs` `a_road_ending_on_another_road_joins_it` | a loaded file can join far-apart roads, silently |
| T6 | Road and rail edges never join | `bake_snapshot`; not on load | `rail_and_road_never_share_graph_edges` | silent |
| T7 | A motorway joins other roads only at its ends | `bake_snapshot` | `crossing_roads_share_a_node_but_cross_a_motorway_without_one` | silent |
| T8 | Doubled or overlapping roads are one section | `CorridorNetwork::sections` | `doubled_roads_are_one_section_of_the_better_road_with_no_junction`, `roads_that_overlap_part_way_merge_there_and_part_at_the_ends` | doubled edges |
| T9 | Adding a road does not renumber earlier sections | section order | `a_new_road_does_not_renumber_the_sections_before_it` | per-edge data moves to another road |
| T10 | Removing or splitting a road keeps per-edge data on the same stretch | `follow_sections` for the construction book only | none for fields after a removal | see H4 |
| T11 | Edge congestion, damage, danger and heat survive a rebuild | only on the `TransportGraph` path (`carry_over_edge_fields`) | `resync_keeps_pressure_on_surviving_edges_only` (that path only) | reset on a road rebuild, see H4 |
| T12 | Every topology edge has directory data and a field row | hydrate writes all three | none for a mismatch | save writer returns `Ok` and writes nothing, so an old file stays |
| T13 | Snapshot taken from the world loads back to the same edges | writer and reader | `hydrate_then_snapshot_from_world_round_trip` (count only) | silent |

## `construction_invariants.md` rows and their tests

| Row | Rule in short | Test |
|---|---|---|
| 1 | preview never mutates | `sweep_preview_move_does_not_change_occupation_or_pending`; `hydro_coupling_execute_plan_emits_preview_validate_does_not` |
| 2 | only execute paths commit | **none** for "only" |
| 3 | roads and rail enter through the plan queue | **none** for "only" (`infra_e2_003_execute_road_increments_transport_binds_markers_and_paths` tests the normal path) |
| 4 | `ActiveBuildTool` is the sole tool source | **none** |
| 5 | zone paint queues, never housing sites | partial: `zone_paint_queues_zone_pending_kind` |
| 6 | demolish needs pick then confirm | **none found** |
| 7 | validation before commit | `sweep_occupied_rect_blocks_commit_and_keeps_pending`, `drain_empty_footprint_does_not_commit`, `live_unplaceable_footprint_cannot_queue_commit`, `wet_house_on_water_cannot_commit` |
| 8 | no construction logic outside `construction/` | partial: `no_legacy_gui_build_placement_in_src` |
| 9 | ghosts are disposable | **none** (row text says egui, which is gone) |
| 10 | visual requests own no camera state | **none** |
| 11 | building fields come from config assets | **none** for the rule as written |
| 12 | zoning is not building | **none** |
| 13 | crossings register intersection nodes | partial: `intersection_registry_dedupes_tile` (dedupe only) |
| 14 | proof JSON updated | **none**; row conflicts with the current "no witness" rule in `AGENTS.md` |
| 15 | simulation owns tile set and phase | partial: `studio_masks_keep_open_cells_across_water_and_occupation_probes` |
| 16 | map paints occupation (egui) | **none**; row looks out of date |
| 17 | roads are tile strips | **none found** |
| 18 | textures through `RepresentationResult` | **none** |

The search for tests in rows 2 to 18 covered test names in the main construction files, not every test body.

## Confirmed defects

None (nothing was run).

## Hypotheses

| # | Where | Claim | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| H1 | `orders/sim.rs` `apply_inner`, `BuildTrain` | The cost is taken from stock before `AddTrain` rejects zero wagons, so a rejected command still spends material | only with a rail setting of 0 wagons, capacity or speed; not shown to be reachable | Traced | send `BuildTrain` with `wagons: 0` and a cost; assert `on_hand` unchanged | `economy/logistics` |
| H2 | `site_staging.rs` `attach_site_staging_area_system` | A pad can be chosen on a neighbouring building or pad | two buildings placed close together | Traced | two footprints 1 tile apart; assert the pads miss both footprints and each other | `construction` |
| H3 | `site_staging.rs` `grade_depot_yards_system` | After a load the levelling record is empty, so a yard that moves leaves its old cut and fill | load a save, then move a yard with a new road | Suspected | grade, clear the record, move the yard, compare ground | `construction` |
| H4 | `construction_pipeline.rs` `rebuild_corridor_transport` | Any road rebuild resets congestion, damage, danger and heat in `TransportFieldStore` for every edge, because hydrate replaces the rows with defaults | build any road while another road has danger or damage | Traced (whether `road_condition.rs` writes its damage back was not read) | set `damage` on one edge, add an unrelated road, rebuild, read it back | `construction`, `systems/transport` |
| H5 | `systems/transport/snapshot.rs` `hydrate_transport_from_snapshot` | A refused snapshot empties the live graph | damaged transport save | Traced | hydrate a good graph, then one with an unknown successor; assert the first is still there | `systems/transport` |

## Not covered

- `orders/sim.rs`: rail signalling, machines, road suffix planning and fleet growth were not turned into rules.
- `orders/sim.rs` was read in the command, release, leg, demand and allocation functions, not end to end.
- `site_staging.rs`: authored access paths, lot merging by `grow_target` and the AI yard extension were not turned into rules.
- Transport: the nav export, cost cache and `TransportGraph` sync were not turned into rules.
