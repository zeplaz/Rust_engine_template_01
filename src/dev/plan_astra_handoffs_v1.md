# Architecture checklist and worker handoffs

2026-12-17 · [Board](coder_todos_v1.md#wave-26) · [Dispatch rules](../../AGENTS.md)

## Full Track A review

Run `node tools/validators/ticket_board.mjs --audit-a` to include dependent and parked cards. The December 17 review covered all 48. The first ten led to Wave 26. The second pass recorded 32 more decisions on their parent cards and retained six explicit holds. The decisions on dependent cards are conditional designs. A dependency, owner approval or missing observation still blocks implementation where specified.

[Wave 27](coder_todos_v1.md#wave-27) separates the grid cut, clock debt, truck continuity and Studio coordinate checks. See the [clock contract](plan_physics_scale_v1.md), [clearance and bridge billing proposal](plan_voxel_damage_v2.md), [registration inventory](plan_crate_split_v1.md) and [outlet convention](plan_slice_c_sensory_v1.md#operating-effects).

Keep WARN-24, DEFER-RESTOCK, W5, GPU-TERRAIN, PH-RIGID and DX-7 closed to implementation until their recorded triggers change. Only put a new decision on the Astra queue when a worker identifies a concrete unresolved choice.

## Initial ten reviews

Checks mark the design review complete. Implementation, operator approval and scenario acceptance remain on the parent cards. Workers can start the independent checks now. They require no unbuilt interfaces. Load one with `node tools/validators/ticket_board.mjs AIR-DRIFT --brief`.

- [x] **FEAT-6 → AIR-DRIFT** · Check airborne tracer movement. Keep airborne toxicity in AtmosphereClipmapStack L0. FieldFill injects sources, WindAdvect owns transport and washout, and AtmosphereFrame supplies the published value. Keep soil and water out. Do not add exposure to the existing fire proxy twice.

- [x] **FEAT-15 → PIPE-ISOLATION** · Keep water edges out of power reachability. Keep water reachability separate from electricity. The utility owner should project committed pipes into a service result shared by activation and overlay. Missing topology means unavailable. A disconnected service cannot activate a plant.

- [x] **FEAT-16 → REL-DIRECTION** · Check directed relation isolation. Retain R0 behavior for absent R1 permissions. Apply explicit restrictions directionally at logistics order acceptance for both human and AI orders. Check solver bypasses before claiming enforcement. Keep diplomacy and the R5 card separate.

- [x] **PG-SAMPLE → GRID-TARGETS** · Validate named sample strikes. Keep direct entity hydration in the fixture. Playable placement must use hookup_grid.rs and normal repair through tick_power_repair_queue_system. Identify targets by authored names across runs.

- [x] **LV-GRADE → ROAD-UNITS** · Check LV and grading units. Reuse the service-drop planner and construction commit funnel. Apply the 500 m limit in world metres. Keep corridor grading responsible for the entire formation and side slopes. Never compensate for an unconfirmed scale error in display code.

- [x] **SHIP → SHIP-BASE** · Specify the waterway split fixture. Require adjacent navigable cells across coarse boundaries and separate entry and exit depths. A closed dam remains a barrier. Give the full-pool fixture an open bypass that dries at drawdown. Depth changes inside the band must not churn graph revisions.

- [x] **TOWN-CIVIC → CIVIC-FIT** · Check frontage and civic footprint inputs. Map colonial civic grammar to main_street_civic at the grammar boundary only. Keep roofs style-owned. Require a fitted civic footprint through the construction funnel. An unsupported civic lot should stay pending instead of silently shrinking to one housing tile.

- [x] **TIME-DAY → CLOCK-BOUNDARY** · Audit save continuity across midnight. Use a versioned optional save overlay. Sim control owns time, tick, speed, day length and phase anchor. Apply a validated restore before AdvanceSimTick. Legacy absence uses fresh defaults. Reject malformed data atomically. Keep calendar durations independent.

- [x] **FEAT-5 → VEIL-ISOLATION** · Keep marker refresh separate from visibility. Visibility belongs to simulation per viewer, world and revision. Project it once for HUD markers and compositor. Visible implies explored. Unknown availability must not invent enemy positions or erase known terrain. Reject stale viewer revisions and isolate replay.

- [x] **FEAT-14 → SEED-REBIND** · Check seed binding without regenerating stands. Terrain ecology should own species identity, fire owns the fuel mapping and extraction owns shape. Keep the mixer unchanged. A salt collision cannot prove fresh generation lost a seed. Compare the same global cells before and after load.

## Verification

The second review ran 105 passing baseline tests with 25 nonempty filters before the dam and route edits. These do not satisfy runtime, migration or adoption gates.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- ai::faction::power:: road_vehicles_motion:: presentation::truck_view:: sim_control systems::water::sediment water::step_kernel network_junction:: node_damage sim_attention world_map_scale streaming::residency rail_dispatch:: chunk_worldgen_scheduler minimap_window save::pipeline clipmap_levels_initialized sheet_and_minimap_share_the_wet_depth offroad_speed air_vehicle_catalog:: destroyed_standing_site_heaps_rubble_once power_lights:: construction::procedural::footprint_grid:: cli_playquad_maps_quadrant_world medium_small_map_extent minimap_follow_camera_never_suspect
```

One wrapped baseline run passed 51 tests across 11 nonempty filters. These cover existing behavior only. Six new regression tests and four evidence assignments remain on the board. No game run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- atmosphere::advect:: utility::graph:: relations_overlay_roundtrip sample_grid_tests:: service_drop:: corridor_grading:: intermodal::tests:: block_rollout:: day_cycle_tests:: minimap_compositor:: vegetation_visual_extract::
```

## Player checks after adoption

- Compare a working plant and the same plant after shutdown. Exposure should change on the simulation clock and agree with the overlay. Players can inspect cause and recovery before moving homes.
- Inspect disconnected service and the cut location before repair. The activation state and overlay should recover together. Keep a road edge available for future service.
- Compare continuous row frontage to a recessed civic entrance. Check the door and path remain usable from the street and the square stays open.
- After losing sight, keep explored terrain useful for route planning without leaking current opponents. Change viewers and reload near midnight to check stale state separately.
