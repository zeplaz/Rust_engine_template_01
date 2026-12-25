# Handoff index (2026-12-17)

- [Studio and engine refinery handoff](studio_engine_refinery_v1.md) · Individual equipment health, graded crude, separate fuels, construction and measured operations. Signed off 2026-12-19. First pass carries equipment IDs into sites and saves; live economy stays on generic Fuel until PK-7.
- [Big test round 2026-12-18](test_round_2026-12-18.md) · Every uncommitted change, grouped, with the commands and play checks for one joint round.


## Low-cost worker pickup

**Done 12-17:** GRID-CUT, AIR-DRIFT, PIPE-ISOLATION, REL-DIRECTION, GRID-TARGETS, VEIL-ISOLATION and SEED-REBIND (11 new tests, focused run 32/32). Findings and gaps are on each parent card (PG-20, FEAT-6, FEAT-15, FEAT-16, PG-SAMPLE, FEAT-5, FEAT-14); entry in the [done log](../../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

For the next pickup run `node tools/validators/ticket_board.mjs --next`. Use one fresh worker per ID with `node tools/validators/ticket_board.mjs <ID> --brief`. Workers return the changed path, test name and gaps to one integrator. The integrator runs only the applicable filters together, checks each new test ran, then updates the board. No game capture for test-only changes.

This is the starting point for any agent, Claude or not, picking up open work. Read `AGENTS.md` first, then the lane note.

Use [AGENTS.md](../../../AGENTS.md) for the canonical checkout, Bevy version, code rules and serialized commands. Follow the [open board](../coder_todos_v1.md) for current priorities and [round procedure](../plan_close_partials_v1.md) for scoring. The dated notes below describe prior work.

## Lanes in flight

Each lane note has the state, numbered next steps, files and commands.

| Lane | Where | Note | Goal |
|:---|:---|:---|:---|
| Road mesh v2 (joined bends, markings, shoulders, junction pads, raised rail) | master | [road_mesh_v2.md](road_mesh_v2.md) | 3D road look |
| Chain supply (truck reserve, fleet growth vs demand, road to the front) | master | [chain_supply.md](chain_supply.md) | front formations supplied, construction served |
| Worldgen power grid | master (merged 12-06) | [worldgen_power_grid.md](worldgen_power_grid.md) | worlds build a grid so power limits production |
| Roads: auto LV service drop, full-width grading | master (merged 12-06) | [roads_lv_grading.md](roads_lv_grading.md) | every building powered and connected; real road earthworks |
| Flood aftermath (roads, houses, dam wreck, erosion, water layers) | master | [flood_aftermath.md](flood_aftermath.md) | a flood leaves washed-out roads, wrecked houses, rubble and cut banks; every water layer tracked |
| Street lamps and Studio art requests | master | [`plan_street_lamps_art_requests_v1.md`](../plan_street_lamps_art_requests_v1.md#slices) | lamps follow road damage; Library shows art tickets with handoff at any status |
| Rail v2 (RL-10 dump done or in progress → RL-2 blocks → RL-1 double track → RL-3 loops) | master (merged 12-06) | [rail_v2.md](rail_v2.md) + [`plan_rail_v2.md`](../plan_rail_v2.md) | signalled, double-track rail |

All lanes are merged into master (12-06). The roads and worldgen branches both wrote the power-line commit; both building service drops and AI-built lines now go through `commit_power_segments`. The worldgen lane's seeded prebuilt-grid test is green. Fresh maps still start with no grid. `src/economy/logistics/orders/front_roads.rs` is wired into the logistics snapshot set, see the chain_supply note.

## Current pickup

Use the [wave directory](../coder_todos_v1.md#wave-directory) for priorities, owners and dependencies. The historical lane notes above may predate the latest checks.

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
