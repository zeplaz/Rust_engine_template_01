# PLAN-SHIPPING-v1 — barges and ports on the water the sim already has

Status: **PROPOSED** 2026-12-06. Split out of [`plan_rail_v2.md`](plan_rail_v2.md) ("not in scope: shipping").
Owner: `coder` (sim, routes, order sim), `designer` (look, port card, tool UX). Charts: `charts/logistics_modes/`, new `charts/shipping/`.

## Why

Rivers and the dam reservoir are already simulated (`SurfaceWaterField`: depth, bed, flux per cell). A third freight mode
gives the water a use beyond flooding: very cheap per tonne, very slow, tied to where water is deep enough. It also makes
the dam matter to logistics: a full reservoir is a lake you can ship across, a drawdown strands barges, a breach wrecks a
port. Balance over realism: shipping should win for bulk over long distances **along** a river or lake, lose to rail where a
line runs straight, and never be the default for short hauls.

## Model (one rule set, re-using rail's pieces)

| Piece | What | Re-use |
|:---|:---|:---|
| **Waterway graph** | Cells with `depth_m - draft_m >= keel_clearance_m` over a run of `min_width_cells` form navigable water. A coarse graph (one node per `waterway_cell_m` block of navigable cells, edges between touching blocks) is rebuilt when depth crosses the threshold (hysteresis band, so a rain pulse does not re-plan every tick). Locks / dam: a dam is a wall unless it has a ship lock (construction item). | Same block-cell idea as rail (`rail_dispatch::BlockId::Cell`); one writer (`plan_waterway_legs_system`, like `rail_legs.rs`). |
| **Ports** | A port is a yard for ships: `SiteRole::Port`, must touch navigable water and a road. Truck ↔ barge transfer at a port (`ship.transfer_s`, cranes later like RL-5). | Intermodal planner gets a third leg kind (truck → port → barge → port → truck); same chain / revert code as rail. |
| **Barges** | `VehicleMode::Barge { hulls }` in the order sim: capacity hulls × `hull_capacity` (bulk + liquid), speed `ship.speed_kmh` against / with the current (`qx, qy` along the leg: upstream slower). Load / unload slower per hull like wagons. | One more mode in `mode_travel_ticks`; `TravelModel::water_travel_ticks`. |
| **Traffic** | Ships pass each other on open water; narrow stretches (width < `two_way_width_cells`) are single-lane sections with the same direction lock as single-track rail. | The rail dispatcher kernel (`RailBoard` sections) — **no second dispatcher** (`plan_anti_clone_kernel_v1.md`). |
| **Water changes** | Leg re-planned when the waterway graph changes. A barge on a leg that loses depth grounds: it waits (hold cause `low_water`) until depth returns or the leg is re-planned; cargo stays aboard. Flood-speed current above `max_current_mps` closes the stretch. | Leg book revision / unreachable handling as for truck and rail legs. |

## Balance targets (check with `chart_modes.py`, extended with a ship column)

- Per tonne-km: barge cost ≈ 0.3 × rail, rail ≈ 0.5 × truck (build cost per unit of capacity and running time).
- Speed: barge ≈ 12 km/h (with current ±), rail 80 km/h, truck 30–60 km/h.
- Crossover: barge beats rail only when the water route is < 1.3 × the rail route and the haul > ~15 km; beats trucks from
  ~10 km on a river route. Port transfer (`ship.transfer_s` ≈ 150 s) makes short water legs lose.
- A barge convoy carries ~4 × a 12-wagon train; a port has 1–2 berths (queue like a yard, RL-5).

## Phases

| # | Phase | Done when | Size |
|:---|:---|:---|:---|
| SH-1 | Waterway graph from `SurfaceWaterField` depth (navigable cells, block graph, hysteresis), dump `waterways` + chart (navigable map over time, draft line). | Dam valley reservoir and river below the dam form one graph at full pool, split at drawdown (test on a fixture field) | M |
| SH-2 | Ports (`SiteRole::Port`, buildable, must touch navigable water + road) and barges in the order sim (`AddBarge`, `BuildBarge`), legs port → port. | A port pair moves 1200 t across the reservoir; barge leg time follows the current (tests) | M |
| SH-3 | Intermodal with three modes: truck / rail / water chosen by time per unit incl. transfers. | `chart_modes.py` shows the three crossovers; dam dump shows a water share once ports exist | M |
| SH-4 | Single-lane narrows on the rail dispatcher kernel; grounding on low water; ship lock at the dam. | Opposing barges never meet in a narrows (test); drawdown grounds a barge and it resumes (test) | M |
| SH-5 | AI builds ports for heavy flows along water; look: hulls on the water surface, port cranes, berth queue on the port card. | AI dam faction ships aggregate across the reservoir in a run (dump); eye check | L |

## Rules

- `SurfaceWaterField` stays the only water truth; the waterway graph reads it, never writes it.
- Ports and locks are built through the construction funnel; ships are order-sim vehicles (no second fleet store).
- One dispatcher kernel shared with rail; systems ≤ 8 params, one domain each.

## Not in scope

Sea shipping, passengers, naval combat (ships as targets come with the 3D units plan), dredging.
