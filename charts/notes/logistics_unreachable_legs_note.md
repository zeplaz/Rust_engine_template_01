# DamFlood "leg N->M unreachable" spam — cause, fix, charts (2026-12-05)

Nothing committed. Charts, dumps and logs are in
`side-session-notes/local_e3db97c0-38b3-45fd-a99e-a91e6a81ca63/` (`charts/*.png`, `dam1_*` = before, `dam2_*` = after,
`proc1234_*` = procedural seed 1234 after).

## What the failing legs were (from the dump, charted)
Site IDs move between runs. The user's `3->18 (334,258)` / `3->19 (362,258)` are the **works sites of the two
east-bank gravel lines** (HQ (280,280) -> (296,260) -> (376,260)). Here they show up as `1->17` / `1->16`.

1. **East-bank gravel works (the logged 3->18/19):** a scenario construction order, not a router bug. The
   gravel line crosses the river at z=260 on a pontoon bridge that is its own line (segment 11). Until that line
   is built, nothing on the east bank is reachable: no road and no ford (13 water-wall tiles, x 314..326). Once
   it finishes, the legs resolve (before-run: at tick ~3 040). The scenario builds bridge and far-bank stretches
   at the same time, so trucks wait for the bridge. If that wait is unwanted, it needs a scenario/AI change
   (build the crossing first, or don't queue far-bank works until it is up). Not changed.
2. **Real bug, never resolved: works site mid-river.** `corridor_works` puts a line's works site at its
   middle node. For the paved bridge line (segment 1) that is (320.5,236.5), mid-river. The point-site approach
   (`site_approach_tile` -> `nearest_passable_near`) searched only 4 tiles for dry ground, so the leg was
   unreachable forever: 17 failed plans, line 1 **0 % delivered**, and trucks parked "Loading" at the HQ waiting
   to retry.
3. Minor: self-pairs (`4->4`, `5->5`, vehicle already at its stop) were planned and logged as unreachable.
4. Spam: unreachable legs retried every 120 steps whenever any wall/water edge opened anywhere. That is a
   whole-map search each time, and the log line repeats.

## Fix (logistics/navigation only)
- `src/systems/navigation/road_vehicles_motion.rs`
  - `bank_toward()`: when a point site and its 4-tile ring are walled, take the dry tiles within 24 tiles that
    are at most 4 tiles farther than the nearest one. Of those, pick the one nearest the other end of the leg
    (the near bank / bridge head). Works 1 now unloads at (312.5,243.5).
  - Exponential back-off: `unreachable_retry_steps(failed_plans, roads_changed)` = 120 << (failed-1), capped at
    3 840 steps when only walls/water moved and 480 when the road network changed.
  - Self-pairs are skipped (the order sim already times them as 0).
  - The log line now carries try count and sim tick.
- `src/economy/logistics/orders/travel.rs`: `PlannedLeg` gains `failed_plans`, `from_tile`, `to_tile`.
  `rail_legs.rs` constructor uses `..Default::default()`.
- New tests: `works_site_mid_wide_river_pulls_up_on_the_near_bank` and
  `unreachable_legs_back_off_harder_when_only_walls_move`.

## Dump + charts
- New `src/dev/sim_run_dump_legs.rs` (debug only, registered with the roads/traffic dump group):
  - `logistics_legs`: legs, aim tiles, failed plans, routes, sites, and a hex raster of the off-road field
    (land wall / water wall / speed), whole map at stride 4 plus full resolution round the failing legs.
  - `road_graph`: router edges, lines with open works and delivered share, bridges.
- `tools/sim_review/chart_legs.py --dump D --log L --out DIR --tag T` draws `T_legs_map.png`,
  `T_legs_detail.png` and `T_legs_retries.png`.

## Numbers
| run | tick | unreachable legs | failed plans (log lines) | line 1 (paved bridge) delivered |
|---|---|---|---|---|
| before (dam1) | 7 268 | 3 (1->7 x17 never resolves) | 53 | 0.00 |
| after (dam2)  | 6 518 | 4 (east bank waiting for pontoon line 11 at 0.83; 16/17->1 are stale x2) | 30 | 0.72 |
| proc seed 1234 after | 20 198 | 0 | 0 | — |

The original user log had 77 unreachable lines in about 6 minutes, retrying every ~120 steps. After the fix,
retries are spaced 120 -> 240 -> 480 steps.

Tests: `cargo test -p proc_A_dine01 --lib --features fast_dev,perf_spans -- logistics navigation` gives
230 passed, 1 failed: `game_loop_e2e`, a known pre-existing power assertion.

## Not done / follow-ups
- No procedural "before" run. Seed 1234 had no unreachable legs after the fix, so there was nothing to compare.
- Trucks waiting on an unreachable sink sit in `Loading` with `UNREACHABLE_RETRY_TICKS` (order sim). An order
  whose sink stays unreachable for a long time still ties up trucks. Possible follow-up: release or reassign them.

# Follow-up: truck #1 "sitting on the bridge with a speed" + stuck-truck watchdog (2026-12-05)

## Cause
- **Speed:** the vehicle card printed `v.speed_mps`, the truck's rated top speed (43 km/h), on the Home line,
  whether it moved or not.
- **Position:** a truck that is not driving (idle, loading or unloading) was drawn at its site's registered
  point (`truck_view.rs`, `truck_world_xz` -> `site_xz(v.at)`). Works 1, the works site of the paved bridge
  line, is registered mid-river at (320.5,236.5), on the deck. My earlier fix made that site deliverable, so
  trucks unloaded there and then stood "on the bridge" idle. The other session's still confirms it: truck #1
  idle, on the paved bridge, bridge flooded.

## Fixes (nothing committed)
- `src/presentation/truck_view.rs`: `parked_xz()` draws a standing truck where its last leg ended (the unload
  tile it pulled up on) when that is within 32 tiles of the site, else at the site's point.
  Test: `a_truck_at_a_site_stands_where_it_pulled_up_not_on_the_sites_point`.
- `src/gui/hud/vehicle_info_card.rs`: the card shows `Speed: <actual> km/h · top 43 km/h`,
  `0 km/h · stuck (replan|reseat|recall)` or `stopped`. Actual speed comes from the watchdog's trip
  position. The order sim and watchdog are grouped as one logistics `SystemParam` (`VehicleCardSources`), so
  the system stays at 8 params.
- **Watchdog**, new `src/economy/logistics/orders/stuck_watchdog.rs` (logistics domain, 6 params, sole writer
  of `TruckStuckBook`):
  - **Stuck:** a road truck on a trip (to pickup / hauling) that covered less than 2 m in 60 sim s.
    Tunable via the `TruckStuckTuning` resource. Idle, loading, unloading and trains are exempt.
  - **Trip position:** the point along the planned route at the leg's progress. An unplanned pair uses the
    straight line, which is how the order sim times it. A pair planned unreachable means standing at the origin.
  - **Ladder:** (1) **replan**: the pair goes to the new `LegReplanRequests` queue, which the route planner
    drains first, past its back-off. (2) **reseat**: if the pair now has a drivable route, `retime_trip`
    re-times the leg on it, keeping the share driven, and presentation re-projects the truck onto the nearest
    point of the new road route. (3) **recall**: if there is no route, `recall_vehicle_home` releases the
    trip back to its order (cargo on board goes back to the source) and the truck is sent home idle.
  - The literal "snap to the nearest road/rail node" is done as the reseat, because the order sim has no
    free truck position of its own.
  - **Dump:** `truck_stuck` section (counts plus `[tick, vehicle, rung]` events) and a `truck_track` series
    (8 trucks: drawn position, order/drawn progress, phase). Both in the new file `src/dev/sim_run_dump_trucks.rs`.
  - **Chart:** `tools/sim_review/chart_trucks.py` plots actual km/h, progress, phase, bridge spans and
    watchdog rungs.
- **Tests:** watchdog threshold, ladder, trip position and speed in `stuck_watchdog.rs`;
  `stuck_truck_retime_keeps_progress_and_recall_releases_the_trip` in `orders/tests.rs`; card test updated.
  Result: 238 passed, 1 failed (`game_loop_e2e`, the known power assertion).

## DamFlood run with all of the above (dam3, tick 5 978)
- **Watchdog:** 8 replans, 0 reseats, 5 recalls, all 5 after a failed reseat. These were trucks 13, 21, 22,
  23 and 35 at ticks 451/511, sent toward east-bank works whose pairs turned out unreachable (the bridge was
  not built yet). They were recalled home instead of sitting there.
- **Trucks:** the 8 tracked trucks drive the HQ->dam run continuously (about 18 km/h actual, 43 km/h top);
  none stand on a bridge. Chart: `charts/dam_after_trucks_trucks.png`.
- **Not verified:** truck #1 itself is not in the 8 tracked ids. The `roads.truck_rows` check covers only
  12 of 77 trucks, and none of those 12 is on a deck. The bridge freeze fix rests on the unit test and on
  code plus the still, not on a captured before/after of truck #1.
