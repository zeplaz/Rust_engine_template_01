# Handoff: front supply chain (chain review 12-06, items 2 and 3)

## Goal
- **Item 2:** fronts stay supplied. Today 6 of 7 formations sit below 0.5 supply in seed 1234.
- **Item 3:** every front has a road from its owner's depot, for the player and the AI. This must be a general rule, not tied to one scene.
- **Out of scope:** the worldgen power grid (item 1), which another lane owns.

## Done (on master)

| Commit | Change |
|---|---|
| `8e388ebb` | Front demands are published at `High` (`src/combat/supply.rs`). A standing line ranks by the higher of its own priority and its demand's priority (`orders/sim.rs effective_weight`). The logistics dump gets `order_rows_…`. |
| `a7b4179f` | Truck reserve: while an owner's `High`+ line feeds a short sink, lower orders may not take the last `SimConfig.priority_reserve_vehicles` (2) free trucks. Held-back orders read "no free vehicles". |
| *(this commit)* | Fleet growth toward demand: `fleet_growth.rs demand_vehicle_deficit` counts `trucks_needed` minus trucks on the line, for short demands. It builds front (`High`+) shortage first. `open_need` stops a depot from building trucks out of materials its own demands still need. The dump gains `vehicle_rows_…` and round-trip / trucks-needed figures on `draw_demand_rows`. |

**Seed 1234, debug build, about 20k–23k ticks:**

| Run | Mean formation supply | Short formations | Coverage (player / AI) | Starving demands | Trucks |
|---|---|---|---|---|---|
| Baseline | 0.36 | 6/7 | 0 % / 25 % | 22 | 32 |
| After `8e388ebb` | 0.43 | 6/7 | 21 % / 45 % | 22 | 32 |
| After `a7b4179f` | 0.43 | 6/7 | 21 % / 45 % | 22 | 32 |
| Fleet growth run | 0.36 | 6/7 | 0 % / 25 % | 22 | 32 |

- Before `8e388ebb` the player front had no supply lines. After it, the player front has 4 `High` lines.
- The fleet growth run used the build before the `open_need` fix.
- In that run, 26 of 32 trucks were busy, so growth never triggered (the busy threshold is 85 %).

## What actually blocks the fronts
- Round trips to the fronts are only about 4 min (`round_trip_ticks` 230–280).
- Yet the vehicle rows show 5 AI trucks hauling to front site 8, all frozen at the same route fraction, 0.939.
- A player truck to site 7 sits at 0.80.
- So trucks stall just short of the front supply point. This is the next thing to fix. Truck count and priority are no longer the limit.
- Personnel had no source (`served_by 0`, advisor gap `NoSourceWithStock`). Depots now start with a pool and refill it (item 3).

## Left (numbered)
1. **Stalled front trucks — mild heat no longer pins the leg.** `apply_vehicle_fire_hits` used to add at least 1 tick of delay on any heat over the threshold. The order step runs next and subtracts 1, so a truck in mild front-line heat never moved (the shared 0.939 fraction). Delay now applies only when exposure ≥ 1/3, and it stretches `remaining` and `total` together. Unit test `mild_heat_does_not_pin_the_leg`. Hot fire still stretches the leg and can destroy the truck. **Still to eye-check:** a seed 1234 playcheck where `deliveries_completed` to the front sites rises and `front_mean_supply` climbs.
2. **Road to the front is wired.** `request_front_roads_system` runs after `grow_yard_trains_system` in `LogisticsOrdersSet::Snapshot`. It asks for a gravel `CorridorLinkRequest` along any standing line into a `SiteRole::Front` that is mostly off-road, for every owner with auto-supply on, and again when the front moves 8 tiles. Unit test `off_road_front_leg_wants_a_road_and_a_road_leg_or_a_site_leg_does_not` passed. Still to eye-check: the player is billed and has the materials.
3. **Personnel has a depot source.** The demand is the TOE tag from `combat/toe_demand.rs` (not `draw_by_tag`). Each HQ stockpile starts with 48 personnel (`faction_start_v1.ron`). `replenish_depot_personnel_system` adds 6 per depot per simulated minute up to 120. Unit test `drip_fills_toward_the_cap_and_then_stops`.
4. **Construction starvation (22 demands).**
   - Construction draws are scheduled rates (about 117 t/min of concrete per site), far beyond any fleet.
   - Decide whether starving construction is fine (it just builds slower) or whether draws should scale to the fleet (`construction_demand.rs construction_draw_per_min`).
5. Update the board row `Chain review 12-06` in `src/dev/coder_todos_v1.md` as items close.

## Commands (one heavy job at a time, always through heavy.ps1)
```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- economy::logistics combat:: sim_run_dump ai::faction
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --seed 1234 --ticks 20000 --secs 1800 --charts chain,logistics
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts chain,logistics
python tools/sim_review/chain_charts.py supply   # or: cascade
```

What to read after a run:
- `debug_runs/sim_run_dump.json`, at:
  - `front_supply.mean_supply` / `formations_short`;
  - `logistics.order_rows_…` (status and wait reason per line);
  - `logistics.vehicle_rows_…`;
  - `logistics.draw_demand_rows`.
- Copy the charts into `charts/chain/<label>/`.

## Known risks
- The shared checkout often holds other sessions' half-finished edits that do not compile. Test in a copy if needed:
  - `git archive HEAD | tar -x -C <dir>`
  - overlay your files
  - set `CARGO_TARGET_DIR`
- The truck reserve keeps 2 trucks back from construction while any front is short. Small fleets build slower.
- Fleet growth now fires on demand deficit, but it is still gated by `busy_fraction` 0.85 and `max_fleet` 64. `open_need` can block growth entirely while construction holds all the steel.
- Front roads cost materials and engineer time. On a contested front the link can fail or build into the line.
