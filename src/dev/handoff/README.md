# Handoff index (2026-12-06)

This is the starting point for any agent, Claude or not, picking up open work. Read `AGENTS.md` first, then the lane note.

## Machine rules (strict: the 16 GB PC has frozen twice)

- Run **one heavy job at a time**. Run every cargo build, check or test and every game run through
  `powershell -NoProfile -File tools/heavy.ps1 <command>`. It holds a machine-wide lock, waits for 5 GB of free memory,
  and logs to `debug_runs/heavy_jobs.log`.
- In a separate worktree, set `$env:CARGO_TARGET_DIR="<repo>\target"` to reuse the build cache.
- Never kill `proc_A_dine01.exe` (the user may be playing).
- Use narrow test filters: `cargo test -p proc_A_dine01 --lib <module>::`.

## Code rules (summary of AGENTS.md)

- A system has at most 8 params and touches one domain. Each domain has one writer; cross-domain writes go through request queues.
- Construction logic lives only in `src/construction/`, behind the single execute funnel. Previews never mutate gameplay.
- Rendering and UI read sim frames only.
- No hardwiring to one scenario. No test-shaped production code. Metric units.
- Review with charts: `python tools/sim_review/playcheck.py --scene dam --charts <domains>`, with charts saved in `charts/<domain>/`.
  Charts are opt-in per question. The catalogue is in `src/dev/plan_review_charts_v1.md`.
- Commit by path on master (or on the lane branch). Don't push.

## How a round works

Follow [`plan_close_partials_v1.md`](../plan_close_partials_v1.md) §1: 1–5 code changes with lib tests, then **one**
playcheck, score it, render only the charts the open checks need, fill the board batch table, and decide each row
(DONE / FIX / CHART GAP / PARK). No code change means no playtest. A row gets 3 rounds at most, then it is PARKED with
its last number. Eye-only checks go to the operator list once.

## Lanes in flight

Each lane note has the state, numbered next steps, files and commands.

| Lane | Where | Note | Goal |
|:---|:---|:---|:---|
| Road mesh v2 (joined bends, markings, shoulders, junction pads, raised rail) | master | [road_mesh_v2.md](road_mesh_v2.md) | 3D road look |
| Chain supply (truck reserve, fleet growth vs demand, road to the front) | master | [chain_supply.md](chain_supply.md) | front formations supplied, construction served |
| Worldgen power grid | master (merged 12-06) | [worldgen_power_grid.md](worldgen_power_grid.md) | worlds build a grid so power limits production |
| Roads: auto LV service drop, full-width grading | master (merged 12-06) | [roads_lv_grading.md](roads_lv_grading.md) | every building powered and connected; real road earthworks |
| Flood aftermath (roads, houses, dam wreck, erosion, water layers) | master | [flood_aftermath.md](flood_aftermath.md) | a flood leaves washed-out roads, wrecked houses, rubble and cut banks; every water layer tracked |
| Rail v2 (RL-10 dump done or in progress → RL-2 blocks → RL-1 double track → RL-3 loops) | master (merged 12-06) | [rail_v2.md](rail_v2.md) + [`plan_rail_v2.md`](../plan_rail_v2.md) | signalled, double-track rail |

All lanes are merged into master (12-06). The roads and worldgen branches both wrote the power-line commit; both building service drops and AI-built lines now go through `commit_power_segments`. The worldgen lane's seeded prebuilt-grid test is green. Fresh maps still start with no grid. `src/economy/logistics/orders/front_roads.rs` is wired into the logistics snapshot set, see the chain_supply note.

## Open, not started (pick from the board)

The board is [`src/dev/coder_todos_v1.md`](../coder_todos_v1.md). Highest value first:

1. **AI extends the power grid as it builds.** Generator, line, substation and LV link go through the construction funnel, in
   procedural worlds without any toggle. Follows the worldgen power grid lane.
2. **Shipping / barges / ports** ([`plan_shipping_v1.md`](../plan_shipping_v1.md), written, not started). Waterways run on `SurfaceWaterField` depth,
   ports work as yards, and the balance is set against rail and trucks with `tools/sim_review/chart_modes.py`.
3. **Rail v2 RL-4..RL-9** (junctions, yards, look, dynamics, electrification, AI), after RL-3.
4. **Warnings cleanup (#24).** 24 dead items: classify before deleting (`src/dev/` cleanup rules).
5. **DamFlood flood stays in the channel** (board row "DamFlood AD flood"). Water lab first, then the dam.
6. **Physics PH-3 / PH-4 / PH-6, world scale WS-1.., 3D units U-2.., drones DR-3..** Large programmes. The lanes and pickup order
   are in board §3.0.

## Done today (12-06, on master)

| Commit | What |
|:---|:---|
| `93f8442b` | Power: one supply model from the flow book, with ratings, trips and merit order |
| `8e388ebb` | Front supply demands rank High |
| `7c587002` | Committed buildings get a Dirt driveway to the nearest road |
| `b8e420d4` | `heavy.ps1` memory guard and job log |

Also landed in the last two days:

- truck dwell in the road pass rate;
- yard transfer time in the rail choice;
- grid-powered air defence with a 600 s backup;
- 3D power lines always drawn;
- a voltage mismatch warning in the line tool;
- opt-in charts (overview, network, economy, logistics modes, chain).
