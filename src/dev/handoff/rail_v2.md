# Handoff: PLAN-RAIL-v2 (rail signalling, double track, loops)

Plan: [`../plan_rail_v2.md`](../plan_rail_v2.md). Merged to master (12-06). RL-2 is not started. Shipping is a separate plan, written and not started: [`../plan_shipping_v1.md`](../plan_shipping_v1.md). Read `AGENTS.md` first (≤ 8 params,
one domain per system, sim owns signals, look reads frames only, one heavy job at a time).

## Done

| Phase | Commit | What |
|:---|:---|:---|
| RL-10 dump + charts | `5f11ffca` | `src/dev/sim_run_dump_rail.rs`: `rail_track` section (per-train `[tick, from, to, pos_m, leg_m, phase, held, load]`, `yard_queue`, `mode_share`, `holds`, `blocks` — empty until RL-2). Pure `RailTrackSeries::sample(tick, &sim, &leg_m)`, so a headless test can write the same section. `tools/sim_review/chart_rail.py` (string-line, block heat strip, yard queue + holds, mode share); `charts_all.py --only rail`. Test `dev::sim_run_dump_rail::tests::rail_series_tracks_trains_along_the_leg_and_their_holds` passes. |

**Not done for RL-10:** no chart from a real dam dump in `charts/rail/` yet (only a synthetic smoke run, not kept). Run the
dam playcheck below once and commit `charts/rail/dam/`.

Also on the branch: `src/dev/handoff/rail_dispatch_draft.rs` — a **draft, not compiled, not tested** dispatcher kernel
for RL-2/1/3 (`BlockId`, `TrackKey`, `RailPath::from_points`, `RailBoard::{begin_tick, claim, release, check_enter, hold}`,
`HoldCause`, `RailSignalFrame`, `signal_frame`, 3 unit tests). Move it to `src/economy/logistics/rail_dispatch.rs` and
add `pub mod rail_dispatch;` to `src/economy/logistics/mod.rs` to start RL-2.

## Current rail model (what you replace)

- `src/economy/logistics/orders/sim.rs`: `rail_blocked()` = whole-line token + fixed `SimConfig::rail_headway_ticks` (60 s).
  Called in `finish_leg` (Loading → Hauling) and `pick_from_pool` (deadhead). Trains are points: progress = `Leg.remaining`
  decremented in `advance_vehicles`.
- `TravelModel::rail_conflict` + `orders/travel.rs::rail_routes_conflict` decide shared track.
- `src/systems/navigation/rail_legs.rs`: sole writer of `SiteRailLegBook` (yard-pair routes, tile units).

## RL-2 block signalling — steps

1. Move the kernel draft in (above); run its 3 tests.
2. `orders/travel.rs`: add `paths: BTreeMap<(SiteId, SiteId), RailPath>` to `SiteRailLegBook`; `rail_legs.rs` fills it with
   `RailPath::from_points(points, TILE_METRES_GAMEPLAY, block_m, &|_, _| 1)`. Add `block_m: 1500.0` to `RailTuning`
   (`src/infrastructure/road_tier.rs`) and `assets/config/infrastructure/road_tiers.ron`.
3. `TravelModel`: add `fn rail_path(&self, from, to) -> Option<&RailPath> { None }`; `RoutedTravel` returns the book entry.
   Fallback when `None`: `RailPath::whole_line(from.0, to.0, 1.0)` with `pos = leg.fraction()` (keeps old head-on rule).
4. `sim.rs`: add `#[serde(skip)] pub rail_board: RailBoard`. In `advance_vehicles`: `begin_tick`, `claim` every rail
   train in ToPickup/Hauling at `fraction × length`; then before each rail `leg.remaining -= 1`, `check_enter` every span
   crossed this tick; on `Err(h)` don't decrement, `hold(vid, h)`, set `signal_hold`; on Ok `release` + `claim` new pos.
   Replace `rail_blocked` in `finish_leg` / `pick_from_pool` with `check_enter(vid, path, 0)`. Delete `rail_blocked`,
   `rail_headway_ticks`, `rail_conflict`, `rail_routes_conflict`. Add `pub fn rail_hold(vid) -> Option<RailHold>`.
5. Bevy: `RailSignalFrame` resource + `publish_rail_signal_frame_system` (reads `LogisticsOrderSimRes` + `SiteRailLegBook`,
   calls `signal_frame`), registered next to `plan_rail_legs_system` in `src/systems/navigation/schedule_plugin.rs`.
6. Dump: in `RailTrackSeries::sample` use `sim.rail_hold(v.id)` (cause label) instead of `signal_hold`/`"line_token"`,
   and push `blocks` from `sim.rail_board.occupied()`. Vehicle card (`src/gui/hud/vehicle_info_card.rs`) may show the cause.
7. Tests (new file, e.g. `orders/rail_block_tests.rs` or kernel tests with a `TravelModel` that returns a real path):
   two trains one direction run one block apart; a stopped leader holds the follower at the previous signal; opposing
   trains still never share single track. Update `orders/tests.rs::rd7_following_trains_keep_a_headway` (headway now =
   whole-line block on the fallback path, i.e. ≥ trip ticks) and drop `rail_routes_share_track_by_their_line_stretches`.

## RL-1 track count — steps

1. Corridor rail edges get `tracks: u8` (1 | 2) — find the rail edge type in `CorridorNetwork` / `src/infrastructure/`
   and the line tool in `src/construction/`. Save/load and R8 snapshots carry it (`#[serde(default = 1)]`).
2. Line tool option for track count; materials ×1.8 for double; "upgrade 1 → 2" is a construction job through the single
   execute funnel (`src/dev/construction_invariants.md`) — no logic outside `src/construction/`.
3. `rail_legs.rs`: pass the edge track count as the `tracks` closure to `RailPath::from_points`.
4. Test: double-track line lets opposing trains run at once (kernel test exists; add an order-sim test); upgrade test in
   `construction::`.

## RL-3 passing loops — steps

1. A loop = short stretch with `tracks = 2` on a single line (same data as RL-1; the line tool places it).
2. Kernel already: entering a single section reserves the far passing track (`HoldCause::PassingTrackBusy`).
3. AI: add a loop when a line is held more than `loop_hold_share` of the time (read `RailBoard::held_ticks`); request
   it through the construction funnel.
4. Tests: opposing trains cross at a loop instead of waiting for the whole line; **3-loop, 4-train soak, 20 000 ticks,
   assert every train keeps delivering** (no deadlock). Write that soak's `RailTrackSeries` to
   `debug_runs/sim_review/rail_soak.json` (an `#[ignore]` test) and chart it with `--label soak_loops`.

## Commands (always through heavy.ps1, as a background job)

```powershell
$env:CARGO_TARGET_DIR="C:\dev_world\gitstuff\Rust_engine_template_01\target"
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_run_dump_rail
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib orders::tests::rd7
$env:RUST_ENGINE_SIM_DUMP="1"; powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
python tools/sim_review/charts_all.py --only rail --label dam      # -> charts/rail/dam/
```

## Risks

- **Deadlock.** Holds are only safe if every section entry also reserves the far passing track and loops have one track
  per direction; yards are unlimited sinks (until RL-5 gives yards platforms — then a yard throat must reserve a platform
  before a train enters the last section, or trains can block each other at a full yard). Prove with the soak test.
  Junction cells (two lines in one block cell) are merged conservatively; RL-4 replaces that with interlocking.
- **Order-sim queue.** `src/economy/logistics/orders/` is also edited by the fleet-growth work: keep sim.rs hooks small,
  put logic in `rail_dispatch.rs`. Rail changes (AI loops, upgrades) go out as requests through the existing order-sim
  request queue / construction funnel — never write the sim from a Bevy system directly. The board is `#[serde(skip)]`
  and rebuilt each tick from train positions, so saves need no migration.
- Holding a train mid-leg freezes `Leg.remaining`; the stuck-truck watchdog must skip rail vehicles with `signal_hold`
  (check `orders/stuck_watchdog.rs`) or it will "retime"/recall held trains.
