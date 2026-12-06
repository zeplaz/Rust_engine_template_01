# PLAN-RAIL-v2 — finish rail (signalling, double track, loops, junctions, electrification, look)

Status: **PROPOSED** 2026-12-05. Follows RD-7 in [`plan_roads_v1.md`](plan_roads_v1.md) (rail freight: DONE as a first pass).
Owner: `coder` (sim, routes), `designer` (look, tool UX). Charts: `charts/logistics_modes/`, new `charts/rail/`.

## Where RD-7 left rail

| Have | Basic because |
|:---|:---|
| Trains in the order sim (`VehicleMode::Rail { wagons }`), yard → yard legs (`SiteRailLegBook`) | a train is a point moving along a leg time; no length, no acceleration, no gradient |
| Signals = one token per line: a train never leaves onto track an opposing train holds; followers keep a 60 s headway (`rail_blocked`, `rail_routes_conflict`) | the whole line is one block; yards are the only passing places; a long line carries one direction at a time |
| Intermodal split truck → train → truck (`intermodal.rs`), now with a yard transfer time (`rail.transfer_s`) | yards have unlimited platforms and cranes |
| Level crossings delay road traffic (`level_crossings.rs`) | barriers are a number, not a thing you see |
| Trains drawn in 3D trailing along the track | track itself, signals, catenary, yards: flat 2D marks |
| AI builds rail links for heavy long hauls (RD-8) | always single track, no loops, no upgrade path |

## Goals

1. Rail should be the obvious choice for heavy, long, steady flows, and that should be visible: the network fills up, signals
   hold trains, and the player fixes it with loops, a second track or more yard capacity.
2. Rules a rail player would recognise (blocks, loops, double track, junction interlocking), kept to what the game needs.
3. One rail model shared by sim, routes, AI, look and dump. No second graph, no presentation-side logic.

## Phases

| # | Phase | What | Done when | Size |
|:---|:---|:---|:---|:---|
| RL-1 | **Track count** | Rail corridor edges carry `tracks: 1 \| 2`. On double track each track has a running direction (right-hand by default). Line tool: track-count option; materials ×1.8 for double; upgrade 1 → 2 in place as a construction job (single execute funnel). Save/load and R8 snapshots carry it. | A double-track line lets opposing trains run at once (test); upgrade goes through `src/construction/` | M |
| RL-2 | **Block signalling** | Lines split into blocks at signals: automatic signals every `block_m` (tuning, e.g. 1.5 km) plus at every junction, loop end and yard throat. A train reserves the block ahead before entering and frees the one behind as its tail leaves. Headway now comes from block length and train speed (drop the fixed 60 s). Signal states (red / yellow / green) are published as a read-only `RailSignalFrame` for the look. Replaces the whole-line token. | Two trains in one direction run one block apart; a stopped train holds the one behind at the previous signal (tests); dump `rail.blocks` occupancy | M |
| RL-3 | **Passing loops on single track** | Loop = short double-track stretch with signals at both ends; the dispatcher lets a train into the single section only when it can reserve through to the next loop or yard (no head-on deadlock). Player places loops with the line tool; AI adds one when a line is held more than `loop_hold_share` of the time. | Opposing trains cross at a loop instead of waiting for the whole line (test); no deadlock in a 3-loop, 4-train soak test | M |
| RL-4 | **Junctions and interlocking** | Rail junction tiles from `CorridorNetwork` become switches with a route-setting signal: a train's route through the junction is locked, conflicting routes stay red until it clears. Diamond crossings lock both lines. Routes (`rail_yard_route`) pick track and switch positions. | Two lines sharing a junction never let conflicting moves through (test); route through a switch picks the right track | M |
| RL-5 | **Yards with capacity** | A yard has `platforms` (tracks) and `cranes`; trains queue at the yard signal when platforms are full; transfer time comes from cranes (replaces the flat `transfer_s`); train length must fit the platform (`wagon_m` × wagons). Yard card shows platforms, queue and throughput. | A yard with 1 platform makes the second train wait (test); upgrading the yard shortens the queue | S–M |
| RL-6 | **Train dynamics (light)** | Train length, acceleration and braking from wagons and loco power; ruling gradient limit (heavier trains slower uphill, too steep = unbuildable for rail in the tool); curve speed limits from radius. Leg times come from a speed profile, not one speed. | Loaded 12-wagon train is slower up a 2 % grade than empty (test); tool refuses > `max_grade` | M |
| RL-7 | **Electrification (with power)** | Optional catenary on a line: electric locos draw MW from the grid island the substation feeds (power graph, `plan_power_grid_v2.md`): better acceleration, no fuel. Grid outage on that island stops electric trains at the next signal; diesel locos ignore it. Catenary is a power-network consumer, not a second grid. | An islanding strike stops electric trains on that section (test + strike-cascade chart X2) | M–L |
| RL-8 | **Look and feel** | 3D track with ballast, sleepers and rails; double-track spacing; switch blades; signal masts with lit aspects from `RailSignalFrame`; catenary masts and wire; level-crossing barriers that drop when a train approaches; yard tracks, platforms and cranes. 2D map: track count, signals as dots, blocks tinted by occupancy. Reads sim frames only. | Eye check in the dam valley and a procedural seed; stills in `charts/rail/` | L |
| RL-9 | **AI and player flow** | AI: build double track when a single line runs above `double_track_util`, add loops before that, add platforms when the yard queues. Player: rail line tool track count, loop placement, signal spacing override, train card (block, held at which signal, why). | AI dam faction upgrades a busy line within a run (dump) | M |
| RL-10 | **Dump and charts** | `rail` dump: per block occupancy history, holds by signal and cause, yard queue, per-train speed profile. Charts: **time–distance diagram** (string-line graph: every train as a line over the route, holds and crossings visible), block occupancy heat strip, yard queue, rail vs road share by cargo over time. | `charts_all.py --only rail` renders them from a dam dump | S–M |

## Order

RL-10 dump first (to measure the current single-track holds) → RL-2 blocks → RL-1 double track → RL-3 loops → RL-4 junctions →
RL-5 yards → RL-8 look (can start after RL-2 publishes `RailSignalFrame`) → RL-6 → RL-7 with the power programme → RL-9.

## Rules

- Sim owns blocks, reservations and signal states; routes and AI read them; the look reads `RailSignalFrame` only.
- Rail track count, loops and electrification are corridor properties built through the construction funnel.
- One dispatcher kernel for blocks, loops, junctions and yard throats (no per-feature copies; `plan_anti_clone_kernel_v1.md`).
- Systems ≤ 8 params, one domain each; rail requests to the order sim go through the existing request queue.

## Not in scope here

Shipping / barges / ports (own plan: waterways over `SurfaceWaterField` depth, ports as yards for ships), passenger rail,
timetables (trains run on demand), gauge differences.
