# Open work board

**Updated:** 2026-12-07 · **Branch:** `master` · **Bevy 0.20**.

Only work still **to do** or **partly done** lives here. Each row links the plan that owns the detail.
When a row is finished, move it (with date / commit) to the done log:
[`docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md`](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

- Sequence: [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) (waves W0–W7 + side lanes; W7 = programs #40–#46, lanes in §3.0 here). Legacy packets: [`parallel_board_packets_v1.md`](parallel_board_packets_v1.md).
- How to check a run: [`AGENTS.md`](../../AGENTS.md) "Review path" (`sim_run_dump.json` → `tools/sim_review/score_dump.py`).

Status words: **OPEN** not started · **PARTIAL** some of it shipped (what is left is written) · **BLOCKED** needs something outside the code · **PARKED** waiting on a decision.

### Top priority (12-07) — power to feature completion

**Pick this first.** Plan: [`plan_power_grid_v2.md`](plan_power_grid_v2.md) §2b, phases PG-11 … PG-20.
Scenario on disk: `assets/scenarios/tests/dam_valley_power_town.scenario.ron`.
**Close rule:** town playcheck numbers close a phase, never a lib test alone. Charts land in `charts/power/power_town/`.

#### Honest status (12-07 late)

| Phase | Status | Landed | Still open |
|:---|:---|:---|:---|
| **PG-12** distribution | **DONE** | Valley dumps xfmr×4 + sub×2; LV/MV/HV > 0; stage charts; 1 m route + corner compress | — |
| **PG-11** test town | **PARTIAL** | Playchecks `210532`/`221326`/`001844`; chart readability pass (grid-0 card) | Overload stage (PG-18); orphan plant island |
| **PG-13** switching | **PARTIAL** | Book + OperateSwitch; dump `switches` + chart glyphs | Orphan plant island (3600) keeps live≥2 |
| **PG-14** owners | **PARTIAL** | `owner_slot` stamped; island `owners[]` + `interconnect_mw` in dump/chart title | Owner ring colour on map markers |
| **PG-19** dump + charts | **PARTIAL** | Network + `_grids` page + primary zoom; switches/owners | `power_events` ring + split/merge strip |
| **PG-15** one model | **PARTIAL** | Flow overload emit only in plugin; legacy `emit_grid_overload_signals` removed from chain | Delete rebuild/recalc; migrate spatial_district + e2e |
| **PG-16…18, PG-20** | **OPEN** | — | As in plan §2b |

#### Work loop (every round — do not wait for a check-in)

```text
code  →  playtest (heavy.ps1 playcheck / dump)  →  update board + reports
      →  iterate charts + fixes from evidence  →  only then next round
```

#### Next rounds (do in order)

```text
R1  Close PG-11/12 on the real valley     ✓
R2  PG-13 switching (normally-open tie)   ✓ code; glyphs in chart
R3  PG-14 owners + interconnect report    ✓ dump owners + interconnect_mw
R4  PG-19 dump + stage/event charts       ← switches/owners landed; events strip next
R5  PG-15 one model                       ← legacy emit off; rebuild still transitional
R6  PG-16 fuel → PG-17 lights → PG-18 scale
R7  PG-20 AI grid keeping + final playcheck
```

| Round | Work | Exit (town playcheck / charts) |
|:---|:---|:---|
| **R1** | (a) `playcheck` / sim dump on `dam_valley_power_town` — fix dry spots / settle / TieGrids billing if they fail. (b) Stage dumps → `power_network` panels into `charts/power/power_town/` (P0…P3). (c) One-line cards name MV + xfmr; yard loading bars. (d) Board: mark PG-12 DONE only when dump shows xfmr > 0 and LV/MV/HV lengths > 0; PG-11 stays PARTIAL until R2/R6 fill the missing stages. | `charts/power/power_town/p0…p3_network.png`; dump islands ≥ 2 at P0, 1 after tie; served > 0 both owners |
| **R2** | `PowerSwitchBook` (Closed/Open/Tripped/LockedOut, normally-open); `PowerSwitchRequest`; trips write the same book; scenario `OperateSwitch`; attach book opens non-Closed; rewrite town timeline: open tie at start → close at P1 → open after strike. Chart: switch glyphs. | Opening the tie splits islands in one pass; dump `switches`; chart shows open/closed |
| **R3** | Stamp `owner_slot` on edges + yard nodes at commit; islands list owners; interconnect MW across mixed-owner link. Chart: owner ring (field stays connectivity). | Dump two owners; post-tie island lists both; interconnect callout on chart |
| **R4** | Dump: link ids, node kinds, yard loading, tripped, switches, owners, `power_events` ring. Charts: stage grid from R1 dumps; island split/merge strip. | Operator can name each split from the chart alone |
| **R5** | Classify legacy `ElectricalGrid` chain (cleanup skill); move thermal / `GridOverloadEvent` onto flow loading; fix or justify load-ratio derate; delete radius-era systems. | No `ElectricalGrid` system in `PowerRuntimePlugin`; overload UX from flow |
| **R6** | PG-16 fuel cover gates thermal MW → PG-17 night/ops/toast read served share → PG-18 catalog MW + `power_ratings.ron` + overload stage in town. | Cut coal haul → gas peaks; shed load dark at night; overload trips from RON ratings |
| **R7** | PG-20 AI adds plant when short, repairs yards first, operates switches; full town playcheck + chart pack; move closed rows to done log. | AI faction served > 0.8 after strike repair; board rows closed |

### Next wave (12-02 evening) — parallel lanes, no shared files

Entry slices closed earlier today: play-review trucks/minimap/Diag · site_upgrade/hydro · DX-5 · DX-2 · UI-1 · PH-8a · AD-0 · DR-2 · U-1 · research knowledge-flow · APS Vehicles lane shell (S1).

| Lane | Next slice | Why now | Owner files |
|:---|:---|:---|:---|
| **P0 — player-visible** | **UI-7** eye pass | AD-11 Air surfaces landed; UI-2…6 chrome landed | `gui/hud`, `gui/style` |
| **A — scale** | **PH-1** one `SimStepClock` for fire/atmosphere/steering | Unlocks PH-2 / WS-1; determinism before scale | `systems/fire`, `systems/water`, nav, atmosphere |
| **E — air** | **AD-1…AD-5 + AD-11 DONE** → **AD-9** scoring (or AD-6/7/8) | Tracks / sites / PN / Air UI ship; next matrix bands or presentation | `combat/air_defense/`, scenario |
| **F — drones** | **DR-3** production retooling (DR-0 catalog **DONE** 12-05) | catalog ids exist; packages still count by role/class slot | `combat/`, `economy` plants |
| **D — units** | **U-2** instanced vehicle layer | U-1 grammar/mesher done; shares cull kernel idea with DX-3 — **U-2 owns first** | `presentation/`, pixel_world instances |
| **B — render** | **DX-3** GPU trees **after** U-2 lands the shared cull, **or** **DX-4** debris if U-2 owns the kernel | DX-2/5 done | `render/pixel_world` |
| **APS side** | **V2** bind civ_truck atlas → `truck_view` · close S1 promote gates | Studio Vehicles tab exists; engine still proxies | `presentation/truck_view`, registry |
| **Research / eng** | **PLAN-ENGINEERING-QUALITY-FLOWS** EQ-0…5 **ADOPTED** 12-02 | Hybrid DP flows + doctrine + Eng window/tray | `research/engineering.rs`, `gui/hud/engineering_console.rs` |
| **Ops residual** | dam `perf.debug.*` baseline compare · bridge/powerhouse eye | cheap, operator-gated | playcheck |

**Do not start yet:** WS-1 (after PH-1) · U-6 Blender (after U-2/U-5). DR-1 flights + DR-0 catalog landed.

---

## 1. Up next

| # | Item | Plan | Status / what is left |
|:---|:---|:---|:---|
| 36 | Voxel damage queue | [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) · §3 | **DONE** 12-01 — VD-0…8 + D2/D3; VD-1 parked; vehicle shells → #39; DF-10 re-capture residual |
| — | Play-review residual (hydro upgrade funnel + glyph + catalog prune) | §2 below | **DONE** 12-02 |
| 40–46 | New programs (render extras, UI polish, physics, world scale, 3D units, air defence, drones) — lanes + pickup order | §3.0 | **OPEN** — entry slices largely landed 12-02; **next wave** = UI-3→UI-2 · PH-1 · AD-1(+DR-0) · U-2 · truck_view V2 (see § Next wave) |
| 24 | Warnings clean + push | [`plan_compile_warnings_v2.md`](plan_compile_warnings_v2.md) · v3 · [`plan_compile_warnings_v4.md`](plan_compile_warnings_v4.md) | **DONE** rustc 0/0 · clippy auto **1099→920** · **Round 3 CLOSED** TMA **302→259** (no 15+ arity left; worst now 14). Residual ≤14 deferred |

## 2. Fixes found 2026-12-01 (DamFlood play review)

| Item | Where | Status / what is left |
|:---|:---|:---|
| Trucks jump: an unreachable leg "holds" ~8 s then the truck snaps to the destination — the hold route's 1e-4 m/s cap is floored to 0.1 m/s in `TruckRoute::time_s` | `economy/logistics/routes.rs` `time_s`; `systems/navigation/road_vehicles_motion.rs` hold route | **DONE** 12-02 — unreachable → `PlannedLeg::unreachable` / no crawl stub; `time_s` floors at 1e-6 only (game-wide) |
| Trucks jump sideways when roads change mid-leg (route swapped, same time fraction); straight line until the planner reaches a pair | `road_vehicles_motion.rs` waypoint sync | **DONE** 12-02 — re-project `draw_fraction` onto new polyline |
| Trucks move in steps (fraction only changes on order ticks); fast speeds teleport | `orders/model.rs` leg fraction; `presentation/truck_view.rs` | **DONE** 12-02 — `advance_truck_draw_fraction_system` + presentation reads `draw_fraction` |
| Truck targets are site footprint corners, not centres | `economy/site_placement.rs` `site_world_position` | **DONE** 12-02 — `site_world_centre` for spawn/transform |
| Minimap view frame is the 2D tactical box, not the 3D camera's ground footprint | `gui/minimap_viewport_frame.rs` | **DONE** 12-02 — prefer `PixelWorldCameraFrame` ground footprint when active |
| Minimap logistics / construction heat specks are placed by edge-id hash, not position | `render/minimap_compositor/composite.rs` | **DONE** 12-02 — geographic sample from `TransportEdgeDirectory` control points |
| Play UI has a **Diag** tab in the bottom bar (AGENTS "Play UI only") | bottom tray | **DONE** 12-02 — removed from tray enum / spawn |
| Lib test `cpu_minimap_raster_skipped_on_main_sim_gpu_path` fails | `render/tile_world_fallback.rs` | **DONE** 12-02 — passes on clean tree |
| Debug perf rows fail on `--scene dam` | playcheck | **OPEN** 12-04 — r18 dam 57.6 / 77.7 ms (p50/p95); AD 40-min run r23 70 ms avg, 0 stalls; r26 58.2 avg / 48.5 p50 after PH-1 fold fix (water + advect fold past 4 sub-steps per frame). 12-04: off-road field patches ground-edit tiles instead of solving 409,600 tiles per edit (was ~6.3k whole-map rebuilds per run: the debris book was marked changed on every journal read, bypassing the 30-step throttle). r27: 269 full + 1948 patches (was 4382 full), offroad 5.3 -> 0.4 ms/frame, avg 57.8 / p95 89.4 ms. Left: mesh alloc ~7-10, relax ~5, overlay decay/accumulate ~5.7, render schedule ~15. **Release r28 (12-04): avg 41.0 / p95 60.1 ms, 0 stalls** — still under 30 fps; its per-system dump was overwritten by another session's debug run, so playcheck now keeps `debug_runs/rounds/<time>_<build>_{dump,matrix}.json` per run. Debug spans of the same build: render schedule 13.2, water 4.3, relax 4.1, stand-flood 2.2, fuel moisture 1.7 ms/frame |
| Speed bar: manual speed capped at x10; clicking the time zone reset to x1 | `systems/sim_control.rs` `SIM_SPEED_LADDER` / `next_sim_speed`; `gui/hud/ops_strip.rs` | **DONE** 12-04 — ladder to x50 (10/15/20/30/40/50), a faster run is never slowed by "up"; time / weather / power clicks no longer touch speed. x120 was right (~115x measured): the reservoir takes ~6.5 sim hours to fill |
| HUD clock and water animation ignore game speed | `systems/sim_control.rs` `SimVisualTime`; `gui/hud/ops_strip.rs`; water material / surface visual / particles | **DONE** 12-04 — the clock reads sim time (`SimTimeMicros`), water flow / ripple / particle time is `SimVisualTime` (real delta x speed, capped 20x for the shader, stops on pause) |
| Dam stalls at ~91 % on deliveries (idle trucks) | `faction_start_dam_valley_v1.ron` | **DONE** 12-04 — scene concrete 11000 -> 14000 (bridge 1984 + road 672 had eaten the dam's headroom; import terminal stays concrete-free by design). Release run: 8/8 sites operational, dam built before the strike |
| Plant LOD pops in / out on zoom (band swap) | `render/world_map_vegetation_mesh.rs` `sample_row_instances_thinned`; `render/pixel_world/layers.rs` `keep_step` / `crown_scale` | **DONE** 12-04 — nested thinning: zoom-out drops plants one by one from the same set (rank salt), last 30 % of kept ranks shrink in / out, crowns grow continuously with lower density; 8 remesh steps per octave, no burst remesh. Test `zooming_out_drops_plants_one_by_one_from_the_same_set`. Left: eye-check in play |
| No visible marker on the tracked truck / building | `render/pixel_world/selection_halo.rs` | **DONE** 12-04 — soft pulsing ground ring under the focused truck, glowing outline round the focused site footprint; unlit blend, remesh only on key change. Left: eye-check in play |
| Stills of a missile in flight, just before dam impact, intercept before / during | `dev/diagnostics/air_event_capture.rs` (`AIR_EVENT_CAPTURE=1`) | **PARTIAL** 12-04 — probe frames the camera, holds 1x while lining up, writes `debug_runs/captures/air_*.png`. Release run 12-04: missile-in-flight + dam pre-impact stills good; no intercept stills (picked an engagement only once < 9 km apart, which at build speed closes in a frame or two, and a missile follow ignored engagements). Fixed: engagements are taken at launch (the follow holds 1x for the approach) and take over a missile / dam follow. Left: re-run for the two intercept stills |
| DamFlood river drains to a shallow strip before any dam; small reservoir; no water back after the breach | `assets/configs/scenes/dam_valley_v1.ron` `river_baseflow_m3s`; `systems/water/solver_tick.rs` `apply_baseflow` | **PARTIAL** 12-04 — the 640² rescale widened the channel 7 -> 13 tiles but kept the 220 m3/s pin: under the solver's Manning friction that runs ~1.0 m deep (not the 3.5 m bed), the 4x basin filled to ~0.19 Mm3 by the strike, and the post-breach river went back to that strip. Fix: the scene no longer pins (0 = each channel carries its derived baseflow: 13 sources, 1092 m3/s, ~2.7 m deep); outlet flow and min release (default 10 %) follow the real inflow. The pre-stamp world has 487 noise headwaters (83k m3/s) — harmless here (re-seeded after the stamp) but the headwater test (no higher neighbour within 1 mm) is too local for generated worlds. History rows now carry a valley budget (wet cells / volume up and down of the narrows, mass, inflow). Left: verify fill / breach / drain in the release run |
| Water lab: eight rivers (straight / meander / S-bend / diagonal / L; N/S/E/W; 40-300 m3/s) with embankments placed and breached on a timeline, to score the solver against hydraulics | `scenario/water_lab/` (`--test waterlab`, headless `water_lab_record`), `tools/sim_review/water_lab.py` | **PARTIAL** 12-04 — headless recorder writes per-frame depth / qx / qy cell matrices; the analysis derives speed, dh/dt, d2h/dt2, du/dt and scores normal depth, Froude, discharge along the reach, fill rate, overtopping, pool level, breach peak vs critical flow, front speed vs Ritter, drain time (PNG series + maps). r1: mass error 5e-11, Q conserved, pools level, breach peaks near critical flow. Found: the open map edge held every river mouth at its baseline depth, so a reach cut off by a barrier ponded instead of draining — now a normal-depth outfall where the baseline surface falls out of the map (sea / lake edges keep the stage ghost). In-game scene stamps the lab, pins each river's inflow, places / breaches through `GroundDeformOp::Grade`, stills in `debug_runs/water_lab/game/` on capture runs. r2/r3 (natural ground) clean. In game, two shared-terrain bugs found via per-still cell maps (`<still>.cells.f32`, `water_lab.py --game`): (1) the stamp ramped banks off the 42 m generic incision before restoring authored channel beds, leaving moats that drained rivers sideways — fixed (`apply_water_grid_with_beds`); (2) `materialize_chunks` re-eroded every dense-hydrated chunk (p4 hydrology persisted its chunk-local eroded DEM), slumping 36 m cliffs by ~6-15 m and putting chunks out of step with the dense cache — fixed (`persist_eroded_dem` only for noise-filled chunks). Playtest 5: bed error ±0.2 m off barriers, channel wet / depth / mass match headless (7.04 vs 7.05 Mm3), 16.3 ms avg. DamFlood after both: fill 96 % of inflow, collapse + drain, no realism flags. 12-05: ground book tracks engineered fill (`GroundDeltaBook::compacted_m`, Grade / new `Corridor` op); wash moves loose material first and compacted fill only above 2.5 m/s at 1/4 rate (`Loose` op); a road cut never removes engineered fill; laid fill pushes its water aside (`displace_water_from_fill`); debris = loose heaps / holes only (`debris_at`), so AI rubble clearing and site repair no longer flatten dams and causeways (this was the lab's missing 10 m crest cells). Stands: depth-aware flood tolerance (crown under water ~5-7 d, wet roots 14 / 28 d) and h·v² sweep (brush 4, timber 15 m³/s²) — DamFlood breach clears ~7.5k stands; trees now stay drawn in flood water (sheet hides the submerged part) instead of vanishing / freezing. Lakes seed at their own outlet level (were levelled to sea level, so upland lakes started dry: 11 % / 25 % wet on two seeds). Dump: `water_rivers` (wet fractions, moats) and `terrain_sync` (chunk vs dense gap, 0 m on 3 seeds). Left: confirm lake fill on seeds; moat cells (33-73 per seed, up to 70 m) beside procedural rivers; `compacted_m` not persisted in saves |
| DamFlood AD flood stays in the channel: reservoir holds ~250k m³ at the strike, floodplain never wets (`dam.s2` / `s3` fail) | `dam_flood_ad*` scenarios / valley fixture | **OPEN** 12-04 — chain works (build → full-pool wait → strike → breach 1200 m³/s → wave at G3); judge reservoir scale vs. floodplain before tuning |
| Hydro: old separate `hydro_powerhouse` / `hydro_plant_v1` rows + id aliases still in catalog | `utility_infrastructure_role.rs`, `assets/configs/buildings/` | **DONE** 12-02 — deleted standalone JSON; aliases → `dam_*_hydro_v1` |
| Hydro dams have no world-map glyph; AI never orders the powerhouse upgrade | `render/world_map_network_mesh.rs`; AI; `construction/site_upgrade.rs` | **DONE** 12-02 — wired upgrade funnel + dam-card / AI enqueue + flat-map hydro glyph |
| Lib tests failing before this work (12-04 full run) | `cargo test --lib` | **PARTIAL** 12-04 — fixed: `voxel_massing` flags-off (test used `default()`, both flags on since OCC-P5), `cell_stand` ground fire (hand-set burn never woke the stand; test now schedules the refresh), `ground_material` naga-oil scan + `rnd10` PSO table (real bug: `heat_shimmer.wgsl` used `#import`, so the shimmer post pass never compiled — now `.wesl`, LDR/HDR PSO table indexed by the view's main texture format). Left: `combat::formation` fortify / three-to-one (no theater from the test front), and the three power ones below |
| Buildings miss the power graph: `graph_node_id_at_transform` matches an exact `pwr_{x}_{z}` key at the floored transform metre; sites moved to footprint centres (12-02) and line ends snap to 1 m cells, so a building joins only if a node sits on that exact metre | `infrastructure/utility/activation_link.rs`; `entities/production/power/grid_topology.rs`; tests `economy::game_loop_e2e`, `activation::bridge` transformer overload, `spatial_district` clustered load (no `UtilityGraph` at all — radius-era tests) | **PARTIAL** 12-05 — attachment fixed: power domain publishes `PowerAttachBook` (`infrastructure/utility/building_attach.rs`): a building attaches to every node whose 1 m cell lies in its footprint (16 m map tiles → m) or within 1 m of its edge; plant/sub/xfmr footprints fuse into yard buses (plant = source, sub/xfmr = any voltage); loads never conduct. Tests `building_attach::`, fixture `sim_run_dump_power::tests`; `dump_power` section + `tools/sim_review/power_graph_chart.py`. Left: port the three tests to build a graph (still failing, unchanged) |
| Power grid: flows by source type, islanding from missile strikes on transformers (user ask 12-05; lights are a separate row / session) | `entities/production/power/flow.rs`; `construction/power_lines/node_damage.rs`; `assets/scenarios/tests/power_grid_sample_v1.ron`; `tools/sim_review/power_flow_chart.py` | **PARTIAL** 12-05 — landed: `PowerFlowBook` (one writer `compute_power_flow_system`): islands over the conducting graph + yard buses, supply MW by `PowerPlantType`, served share per load (`PowerFlowBook::building`), line MW (BFS-nearest-plant routing, island source mix; estimate, not AC flow). `power_node_blast_damage_system` reads `BlastCraterBook.recent` (every missile / shell detonation) and damages sub/xfmr nodes in the disk (linear falloff) → knocked node opens its feeders and drops its yard bus. Sample grid (6 source types, HV/MV/LV, west-east tie) + staged strike test `power::sample_grid_tests`; `power_flow` dump section; charts `charts/power/grid_flows_*.png` (2100 → 1000 → 300 MW served). Left: a playable scene that loads the sample grid (no world builds lines yet); repair of struck nodes in that scene |
| Eye-check: paved road bridge in DamFlood after the deck ramp fix; powerhouse model at the dam toe | `--test dam` | **OPEN** (gravel crossing checked) |

## 3. Voxel damage queue — [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) (#36)

Blast writer stays `construction/blast.rs`; demolish stays the terminal funnel.

```text
(queue closed — vehicle shells residual on #39; VD-1 parked; DF-10 re-capture residual)
```

| Id | Phase | Size | Deps | Status |
|:---|:---|:---|:---|:---|
| 36.3 | VD-3 physical partial collapse (fire/flood per column + cascade by span) | M | OCC-P5 done | **DONE** 12-01 |
| 36.4 | VD-4 flood flow force ½ρv² (also §6 #12) | M | DamFlood | **DONE** 12-01 |
| 36.D2 | VD-D2 ragged dam breach notch | M | VD-1 eye preferred | **DONE** 12-01 |
| 36.D3 | VD-D3 breach erosion widens notch; re-score DF-10 | M | VD-4 | **DONE** 12-01 (DF-10 re-capture residual) |
| 36.5 | VD-5 repair + clear rubble + rebuild | M | trucks | **DONE** 12-01 (scaffold/truck haul residual) |
| 36.6 | VD-6 ground read (crater/rubble tint + move cost) | S–M | VD-1 | **DONE** 12-01 |
| 36.7 | VD-7 destruction-mask upload budget | M | perf | **DONE** 12-01 |
| 36.8 | VD-8 units in damage model (cover + wrecks) | M | #39 | **DONE** 12-01 (vehicle shells → #39) |
| 36.1 | VD-1 eye pass (stills of every damage path) | M | operator | **PARKED** |

## 3.0 Program queue after the damage work (#40–#46) — for agents picking work

These seven programs were planned 2026-12-01 (operator decisions are in each plan). They run **after / beside the voxel
damage queue (§3)**, in **lanes** that do not share files, so several agents can work at once. Inside a lane, take the
first OPEN slice whose deps are done. Plan detail lives in each plan; the slice tables are §3a–§3g below.

| Lane | Program (#) | Owner agent | Entry slice | Then | Blocked by / shares with |
|:---|:---|:---|:---|:---|:---|
| **M — measure (do first, one slice)** | #40 DX-1 + #42 PH-0 + #43 WS-0 | coder | one combined slice: frame / draw / remesh counts, per-system ms, `bigmap` 1248² + `hugemap` 3424² stress scenes | feeds every lane below | **DONE** 12-01 (multi-front / paging content residual) |
| **A — scale core** | #42 physics → #43 world scale | coder (sim) | PH-8a **DONE** 12-02 | PH-1 one clock → PH-2 mover grid → WS-1 chunk-only terrain → PH-3 → WS-2 residency + paging → PH-4 → WS-3 → WS-4 → PH-6 → WS-5 / WS-7 → WS-6 → WS-8 → WS-9 | lane M; owns `systems/water`, `systems/fire`, `systems/navigation`, `terrain/`, `io/save` |
| **B — render look** | #40 extras | coder (render) | **DX-5 heat shimmer (priority)** | DX-2 cull → DX-3 GPU trees → DX-4 collapse debris; ES-4 smoke reuses the DX-5 mask | lane M; DX-3 and U-2 share one instancing / cull kernel (whoever lands first owns it) |
| **C — play UI** | #41 UI polish | designer + coder (gui) | **UI-7** eye pass | AD-11 Air pill/tab free to land | owns `gui/hud`, `gui/style` |
| **D — units** | #44 3D units | coder (render) + coder-mcp (U-5 / U-6) | U-1 vehicle grammar + mesher | U-2 instancing → U-3 member bodies → U-4 socket states (after VD-8) → U-5 targeted bakes → U-6 Blender `module_vehicle` (Blender ready) | VD-8 for U-4; DR-8 reuses U-1 / U-2 |
| **E — air defence** | #45 air defence | coder (combat) | **AD-5** hard threats landed | AD-9 scoring; AD-6 / AD-7 / AD-8 / AD-11 with lane C | owns `combat/ballistics.rs` + `combat/air_defense/`; PH-1 clock rules apply; PH-2 grid for sensors when ready |
| **F — drones / research** | #46 drone families | coder (combat / economy) | **DR-0 + DR-2 DONE** — next free: DR-3 / DR-4 | DR-0 catalog with AD-1 → DR-1 drones as flights (after AD-0) → DR-3 retooling → DR-4 variants → DR-7 interceptor drones (after AD-4) → DR-5 EW → DR-8 bodies (after U-2) → DR-6 glide + aircraft → DR-9 arms race | lane E owns flights — DR-0 / DR-1 land in AD order, not in parallel with AD-0 |

**Pickup rules for agents**
1. One slice per agent at a time; mark the row **IN PROGRESS** with your session / branch, then **DONE** + move it to the done log.
2. Check the "Blocked by / shares with" column: two lanes never edit the same files at once (e.g. `combat/ballistics.rs` is lane E's; lane F waits).
3. Every slice ends with `cargo test -p proc_A_dine01 --lib` (filtered) and, for sim changes, `python tools/sim_review/playcheck.py --scene dam` with the DF matrix unchanged (air defence uses its own `dam_flood_ad` scenario).
4. Operator questions still open in a plan (drone §8, world scale §5) do not block the entry slices listed here.

## 3a. #40 Destruction / render extras — [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md) (**PROPOSED**)

The old "out of queue" list (PVS/portals, mesh shaders, rigid-body debris, unit SDF shells, heat distortion), re-judged.

| Id | Slice | Size | Deps | Status |
|:---|:---|:---|:---|:---|
| DX-1 | Measure the frame: real `frame_ms` + PixelWorld draw / instance / remesh counts in the dump | S | — | **DONE** 12-01 (`pixel_world` + `perf.frame_ms` in dump) |
| DX-2 | Default-on PixelWorld chunk culling (replaces "PVS/portals") | S | DX-1 | **DONE** 12-02 — on by default; `PIXEL_WORLD_CULL=0` forces off |
| DX-3 | GPU tree instances in PixelWorld, shared frustum-cull kernel | M | DX-2 | **OPEN** |
| DX-4 | Kinematic collapse debris (no physics crate) settling into the rubble heap | S–M | — | **OPEN** |
| DX-5 | Heat shimmer post pass + shared fire → screen heat mask (ES-4 reuses it) | M | DX-1 | **DONE** 12-02 — Core2d tactical path + NDC soft-depth; true depth-prepass parked |
| DX-6 | Voxel unit bodies + damaged / wreck states → now **U-1…U-4** in §3e | M | VD-8 | **MOVED** |
| — | PVS/portals as named · mesh shaders · Hi-Z · per-unit damage volumes | — | — | **PARKED** (DR-DEST-*) |

## 3b. #41 Play UI polish — [`plan_play_ui_polish_v1.md`](plan_play_ui_polish_v1.md) (**PROPOSED**)

Top strip codes / uneven pills, bottom tray mixed with view / objective buttons + a `Diag` tab, clipped rail labels,
debug text over the map, per-window chrome. Do UI-2 / UI-3 before the air-defence AIR pill / Air tab.

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| UI-0 | Fire Control: invisible resize zones + cursor, 1 px divider (no corner squares) | S | **DONE** 12-01 (eye check pending) |
| UI-1 | Style tokens (type, spacing, frames, accent rule, button states) | S | **DONE** 12-02 — `UiSpacing` + `UiPalette` + `widgets` token surface; strip/tray/rail consts read tokens; full strip/tray rebuild remains UI-2/UI-3 |
| UI-2 | Top strip rebuild: grouped icon pills, words not codes at every width | M | **DONE** 12-02 — readable Day/Weather/Power/Intel/Alerts/Map; no compact `r0.0` codes |
| UI-3 | Bottom tray rebuild: one tab row, header controls, no `Diag` in play | M | **DONE** 12-02 — underline tabs; Objectives/View/chevron header-right; Diag gone |
| UI-4 | Left rail: fitted icon + label, clear selected state | S | **DONE** 12-02 — 72 px rail; gold accent selected |
| UI-5 | No unframed text over the map; remove `cursor -` readout; tidy viewport outline | S | **DONE** 12-02 — framed Select strip; cursor readout off; subtle map frame |
| UI-6 | One shared window chrome for every floating window | M | **DONE** 12-02 — `gui/style/window_chrome.rs`; minimap/FC/facility frames + title metrics |
| UI-7 | Eye pass stills at 1280 / 1920 / 2560, day + night | S | **OPEN** |

## 3c. #42 Physics at scale — [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) (**PROPOSED**, decisions locked 12-01: ≈ 400 km² base (sizes in world-scale plan, revised 12-02), 2–5k movers, determinism early, no body contact)

Fields first, one sim clock, sleep everywhere, no rigid-body crate (parked DR-PHYS-RIGIDBODY).

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| PH-0 | Per-system ms in the dump + `--test bigmap` stress scene (≈ 400 km², multi-front, 2–5k movers; shares DX-1) | S–M | **DONE** 12-01 (`system_ms` dump + `--test bigmap` entry; multi-front content residual) |
| PH-8a | Fire / ember scale reconcile (`FIRE_TILE_METERS` 4 m vs 16 m tile) before fire work | S | **DONE** 12-02 — `FIRE_TILE_METERS = TILE_METRES_GAMEPLAY`; landing/spread tests; DamFlood fire-zone unchanged (neighbor spread already 16 m) |
| PH-1 | One clock: fire / atmosphere / steering on `SimStepClock`; water folding off wall-clock hitches (determinism) | M | **PARTIAL** 12-04 — `FixedSimSteps` + `SimSubStepClock` (0.2 s): fire overlay / edge / surface / ember / exposure on whole sim steps (exact while speed <= fps), atmosphere advect + potential-field steering per sub-step, formation slot steer per step, water one `advance(0.2)` per tick with backlog carry. Exact up to 4 sub-steps (0.8 s sim) per frame; past that the whole backlog folds (water into CFL-sized calls, advect / steering into one step) — per-tick calls at DamFlood build speed doubled `upd_water_solver` (10 -> 19 ms) and advect (0.4 -> 3.1 ms) in play25 for no determinism gain. Tests: water + fire same state at any frame slicing. Left: the 1x vs 10x full-scene dump compare in playcheck; the per-frame fire fold above speed = fps |
| PH-2 | Mover spatial hash grid (steering O(n²) → ~O(n)); `find_tile_at_position` → field index | M | **DONE** 12-05 — `systems/navigation/mover_grid.rs`: `MoverSpatialGrid` (2-tile cells, counting-sort rebuild), sole writer `rebuild_mover_spatial_grid_system` once per sim step before steering; `potential_field_navigation_system` reads it through `SteeringNeighborView` (search widened by max drift since rebuild, so every sub-step of a multi-step frame gets the exact brute-force set and order → bit-identical steering). `NavTileIndex` dense field (sole writer `index_nav_tiles_system`, rebuilds on Tile add/change/remove); `find_tile_at_position` is a direct index. Tests `navigation::mover_grid::` (set + order equality vs brute force, stale grid + new movers, identical steering, once-per-step rebuild, tile index). Timing (`ph2_bench`, ~0.25 movers/tile², whole steering pass): 1k 6.9 → 0.63 ms (x11), 2k 21.1 → 1.06 ms (x20), 5k 128.9 → 2.96 ms (x43). Note: no production entity carries `SpeedModifier` or a `terrain::Tile` yet, so potential-field steering is dormant in play until movers are spawned with them; blast casualty / AD sensor queries can read `MoverSpatialGrid::entities_within` (widen the mover filter in the rebuild system when they join) |
| PH-3 | Iterate only awake: fire active-chunk set, sediment / off-road / rain incremental | M | **OPEN** |
| PH-4 | Water CFL per awake island, flux-conservative seams (+ deterministic parallel islands) | M–L | **OPEN** |
| PH-5 | → moved to world-scale WS-1 / WS-2 | — | **MOVED** |
| PH-6 | Attention tiers for water / fire (coarse far field, conservative tier changes, promote before events) | M | **OPEN** |
| PH-8 | Ledger hygiene (stale V4-PHYS11 / CQ-53 rows) | S | **OPEN** |

## 3d. #43 World scale — [`plan_world_scale_v2.md`](plan_world_scale_v2.md) (**PROPOSED**, targets set 12-01)

Base **≈ 400 km²** (1248²), large **≈ 3,000 km²** (3424²), max **≈ 10,000 km²** (6240²) at 16 m tiles (revised 12-02): chunk residency
(seed / overview / resident / active), lazy deterministic world gen, per-chunk deltas, overview layer, chunked saves,
paged rendering (floating origin not needed at these sizes), hierarchical pathfinding.

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| WS-0 | Stress scenes: `bigmap` 1248² multi-front, `hugemap` 3424² sparse; memory / frame / load rows | M | **DONE** 12-01 (CLI + extents; multi-front / paging residual) |
| WS-1 | Chunk-authoritative terrain only (retire `PerTileEntities`) | M | **OPEN** |
| WS-2 | Chunk residency + paged field storage (memory ∝ resident chunks) | L | **OPEN** |
| WS-3 | Lazy deterministic world gen + coarse world plan | L | **OPEN** |
| WS-4 | Overview layer (minimap, far terrain, strategic AI) | M | **OPEN** |
| WS-5 | Chunked delta saves | M | **OPEN** |
| WS-6 | Virtual-textured bake, paged GPU fields; far-corner jitter check (no floating origin expected) | L | **OPEN** |
| WS-7 | Hierarchical pathfinding + lazy cost fields | L | **OPEN** |
| WS-8 | World-sized atmosphere — max size (6240²) only; base / large fit today | S–M | **OPEN** |
| WS-9 | Max-size 6240² (≈ 10,000 km²) validation | M | **OPEN** |

## 3e. #44 3D units — [`plan_3d_units_v1.md`](plan_3d_units_v1.md) (**PROPOSED**, decisions locked 12-01)

One deterministic `vehicle_grammar_v1` per family (sibling of `building_grammar_v1`; sockets, states, seed) feeds both an
in-engine voxel mesher and a Blender / Artist Studio GLB op; instanced bodies for thousands of vehicles; one body per
formation member; 2D sheets baked only where missing.

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| U-1 | `vehicle_grammar_v1` schema + grammars for 9+ families + in-engine voxel mesher | M | **DONE** |
| U-2 | Instanced vehicle layer (thousands; family × state draws) | M | **OPEN** |
| U-3 | Military bodies, one per `FormationMember`, losses follow strength | M | **OPEN** |
| U-4 | States from sockets: cargo, lights, damage, burning, wreck (= VD-8 / DX-6) | M | **OPEN** |
| U-5 | Targeted 2D bakes: Ural / bus states + 5 military sheets (in-engine capture first) | M | **OPEN** |
| U-6 | `module_vehicle` Blender / Artist Studio pass from the same grammar (headless Blender ready 12-01) | L | **OPEN** |

## 3f. #45 Air defence — [`plan_air_defense_v1.md`](plan_air_defense_v1.md) (**PROPOSED**, operator decisions locked 12-01)

Physical missiles (altitude, profiles: cruise / SRBM / quasi-ballistic / hypersonic glide), radar sites with horizon + terrain
masking, interceptor sites (SHORAD / medium SAM / terminal ABM) built through the funnel, PN-guided interceptors, seeded
end-game Pk. Test bed: a separate `dam_flood_ad` scenario (DF matrix untouched).

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| AD-0 | 3D flights + sub-steps + launch / kill queues (DF matrix unchanged) | M | **DONE** 12-02 — `pos3`/`vel3`/class/faction/launcher; sub-steps; profile kinematics; `FlightLaunchQueue`/`FlightKillQueue`; `speed_m_per_step`; cruise_subsonic maps today's 180/128 launches |
| AD-1 | Threat catalog, `LaunchSalvo` step, enemy attacker, `dam_flood_ad` scenario + counters | M | **DONE** 12-02 — `missiles_v1.ron` · `LaunchSalvo` · `dam_flood_ad.scenario.ron` · `AirDefenseCounters` dump |
| AD-1b | Minimal AI salvo planner: picks targets, mixes / staggers threat classes | M | **DONE** 12-02 — `AirAttackPlanner` · `plan_ai_salvo_wave` · decoy soak lines |
| AD-2 | Radar sites + track book (range × RCS × weather × EW, horizon, terrain LOS) | M | **DONE** 12-02 — `RadarSite` · `AirTrackBook` · horizon/RCS detect (terrain LOS residual) |
| AD-3 | Interceptor sites + magazines + resupply; stop spending SAMs as strike sorties | M | **DONE** 12-02 — `InterceptorSite`/`SiteMagazine` · catalog buildings · SAMs not strike |
| AD-4 | Engagement, PN guidance, end game, debris, channels | L | **DONE** 12-02 — PN + seeded Pk + channels (debris residual) |
| AD-5 | Hard threats: manoeuvre, hypersonic, decoys; ABM vs SRBM | M | **DONE** 12-02 — weave amp · decoy flag · class Pk table (bands → AD-9) |
| AD-6 | 3D missiles / interceptors with altitude, flashes, coverage domes | M | **DONE** 12-02 — 2D + PixelWorld elevated bodies/trails (`BallisticPresentFrame`); click-to-pan residual |
| AD-7 | Placement preview: radar horizon + envelope while placing | M | **DONE** 12-02 — `AirDefensePlacementPreview` ghost rings (horizon-clamped); terrain LOS shading residual |
| AD-8 | Site card: tracks, engagements, magazine, why it leaked | S–M | **DONE** 12-02 — AD section on facility card · weapons hold/free queue · `AirLeakEventLog` |
| AD-11 | Air defence UI on existing surfaces: AIR pill, Air tray tab (tracks, sites, leak reasons, elevation profile), world lenses, minimap air layer | M | **DONE** 12-02 — `AirPictureSnapshot` · AIR pill · Air tray · coverage/arcs lenses · minimap air markers (PixelWorld coverage paint residual → AD-6/7) |
| AD-9 | Scoring bands (3 seeds), good vs bad placement | S | **DONE** 12-02 — `scoring.rs` §5 bands · dump kill/intercept series · matrix AD-9 rows · `ad_bands_v1.json` (3-seed good/bad scenario capture residual) |

## 3g. #46 Drone & munition families — [`plan_drone_families_v1.md`](plan_drone_families_v1.md) (**PROPOSED**, questions §8)

Families with generations (prop → anti-jam → jet one-way attack, loitering, FPV radio → fibre, recon, interceptor drones,
decoys, glide kits), faction variants as data, per-faction research + retooling, every type a physical flight.

| Id | Slice | Size | Status |
|:---|:---|:---|:---|
| DR-0 | Unified `air_vehicles_v1.ron` (missiles + drones + glide); catalog ids replace `DroneRole` / `MissileClass` arrays | M | **DONE** 12-05 — `assets/configs/combat/air_vehicles_v1.ron` supersedes `missiles_v1.ron` (threat ids kept) · `combat/air_vehicle_catalog.rs`: one `flight_stats(id)` kernel + `AirVehicleSlot` adapters (`DroneRole` / `MissileClass` → id bound in data) · drone sorties, air-op missile sorties, `LaunchSalvo`, AI planner read it (hard-coded `drone_flight_params` / 128 m/step gone) · RON/JSON by extension · tests: load, every used id exists, legacy numbers locked. Residual → DR-3: packages still store counts per enum slot (move to per-id when generations ship); interceptor kinematics (`InterceptorKind`) still in code, speeds test-locked to catalog |
| DR-1 | Drones as physical flights (after AD-0) | M | **DONE** 12-02 — `DroneSortieLaunchQueue` → `FlightClass::DroneOneway`; stats from DR-0 catalog ids |
| DR-2 | Research v2: per faction, prerequisites, cost / time, `UnlockResearch`; fixes "nothing ever unlocks" (`manuf.cruise_line`) | M | **DONE** — `ResearchCommandQueue` + driver unlock `uas.owa_jet` / `manuf.cruise_line`; plants gate per faction slot |
| DR-3 | Production lines + retooling by catalog id; drone stock in starts / scenarios | M | **OPEN** |
| DR-4 | Faction variants (data deltas) + per-faction catalogs | S | **OPEN** |
| DR-5 | EW: GNSS drift, link loss by autonomy, anti-jam / fibre counters | M | **OPEN** |
| DR-6 | Glide munitions + aircraft release sortie | L | **OPEN** |
| DR-7 | Interceptor drones via the AD engagement kernel; retire `cruise_threat` / `cuas_intercepts` scalars | M | **OPEN** |
| DR-8 | Drone / munition bodies + FC picker by family / generation | M | **OPEN** |
| DR-9 | AI arms race + scoring by family / generation | M | **OPEN** |

## 4. Residuals of adopted programs

| Item | Plan | What is left |
|:---|:---|:---|
| Save/Load (#8) | — | cold main-menu load with zero chunk entities: spawn from manifest |
| Town growth (#9) | `plan_organic_growth_exec_001_v1.md` | Pr/Pc/Pi district pressure overlay toggles |
| Junctions (#38) | [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) | J-3 (folded into power #37), J-6 later |
| Military presentation (#39) | [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) | MP-6 uses the ural stand-in → replaced by #44 U-3 (3D bodies) and U-5 (military 2D sheets) |
| Fake FoW/EW seed (#7) | — | `seed_minimap_m3_fow_ew_witness` (deprecated) still called from lib code; it is the only writer of `chunk_samples` — replace with real data (§6 #5) |
| Fire mission (§0) | [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) | Operator F7/F8 live eye (headless PASS; rerun `--test sandbox --stay-open` on a clear desktop) · live tray craft pass + Peek polish · interchange look polish (overpass deck shipped) |
| Forest fire dial | `systems/fire/cell_spread.rs` | retune `MOISTURE_*` after a live dam eye (dry runs, moderate starves, moist gutters) |
| World-gen shore ramp | — | eye-check generated + dam maps |
| Power grid PG-6 (#37) | [`plan_power_grid_v2.md`](plan_power_grid_v2.md) | transformer fire DoT + district name copy in the knockout preview |
| DamFlood | [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md) | S9 skip (third water×fire zone); `trucks_on_road=0` in the long run |

## 5. Programs with open phases

### 5.1 Roads and rail — [`plan_roads_v1.md`](plan_roads_v1.md)

| Item | Who | Status |
|:---|:---|:---|
| Hands-on check of the line tool (RMB vs pan, curves, G assist, T bridge type, ghosts, cursor, type list, panel drag, 2D bridge marks, materials row) | operator | **OPEN** |
| Capture congestion + grading (`road_flow.peak_vc`, grading volume) in a dam dump; narrow road with many trucks | coder | **OPEN** |
| See RD-8 / RD-9 / RD-10 in a real run (AI faction, storm, blasts) | coder | **OPEN** (done in code) |
| Mode balance (12-05): load / unload 20 s, yard transfer 90 s in the rail choice, 25 t bulk hauler, track / dirt capacity 60 / 90 veh/h; chart `tools/sim_review/chart_modes.py` → `charts/logistics_modes/` | coder | **DONE** 12-05 — rail beats trucks on latency from ~7.6 km, on steel from ~1 km |
| Rail v2: block signals, double track, passing loops, junction interlocking, yard capacity, electrification, look — [`plan_rail_v2.md`](plan_rail_v2.md) | coder / designer | **PROPOSED** — start RL-10 dump → RL-2 blocks |
| Shipping / barges / ports (waterways on `SurfaceWaterField` depth) | planner | **OPEN** — needs its own plan |
| AD sites on the grid: `powered` from the site's power connection, 600 s backup generator (`combat/air_defense/site_power.rs`) | coder | **DONE** 12-06 `9cc200c5` |
| 3D power lines always drawn (dark conductor; overlay = bright), sag pole to pole, edge-on fin | coder | **DONE** 12-06 `91750ba1` — eye check in PixelWorld open |
| Power tool flags a join onto another voltage without a transformer | coder | **DONE** 12-06 `3fb2ccd9` |
| Audit 12-06 (roads / connections / power) next slices: ~~auto driveway, "no legal assist corridor" fallback, `CorridorLinkBook` HUD dual writer~~ (12-06 `7c587002`) · ~~one power supply model + ratings / trips / merit order~~ (12-06 PG-10 `93f8442b`, [plan](plan_power_grid_v2.md)) · 3D road mesh v2 (joined bends, markings, shoulders, junction pads, raised rail) **in progress** (uncommitted; its after-run was cut by the 12-06 freeze) · auto LV service drop · full-width grading with side slopes | coder | **PARTIAL** |
| Chain review 12-06 ([note](../../charts/notes/chain_charts_note.md)): (1) no world builds power lines, so power never limits production · (2) front supply drains — ~~fronts ranked below construction~~ (`8e388ebb`, player front now gets 4 lines) but 6 / 7 formations still short: 30 / 32 trucks busy, main road over capacity · (3) player has no road to its front · (4) construction starved (22 unserved demands) | coder | **OPEN** — `a7b4179f` truck reserve, fleet growth toward demand (see handoff); fronts still short: trucks stall near the front point. Next: [handoff/chain_supply.md](handoff/chain_supply.md) (stalled trucks, wire `front_roads.rs`, personnel source); worldgen power grid in another lane |
| PC froze 12-06 ~04:26 during a single debug playcheck (road-mesh after-run, seed 77); no crash dump (hard hang), second freeze after 12-05. `tools/heavy.ps1` now waits for 5 GB free memory and logs every job to `debug_runs/heavy_jobs.log` | coder | **WATCH** — match the next freeze to the log |
| Full rubble D-7 repair residual | coder | **OPEN** (deferred) |

### 5.2 Artist Studio vehicles — [`plan_artist_studio_vehicle_refine_v1.md`](plan_artist_studio_vehicle_refine_v1.md)

| Phase | Status |
|:---|:---|
| V1 Studio vehicle family | **PARTIAL** — spec + `atlas_meta` ×3 done (`vehicle_family_spec_v1.json`, tests 6/6); missing ural `full_*` sheets and bus load/night axes are now baked by **#44 U-5** from the vehicle grammar. civ `night_e16` off-catalog |
| S1–S2 Studio refine (vehicle tab, promote gates, dashboards) | **PARTIAL** — Vehicles lane Families+Workspace shell in APS; promote gates + V2 `truck_view` bind still OPEN |

### 5.3 Ref-books — [`plan_ref_books_defer_unlock_v1.md`](plan_ref_books_defer_unlock_v1.md)

| Row | Status |
|:---|:---|
| EXEC-05 | **PARTIAL (locked)** — more consumers are their own slices |
| RND-02 | eye playcheck residual |
| DEFER ×9 (LEARN-02, TAC-10, RND-06, RND-07, TAC-14, ANIM-03, PHYS-11, DEC-09, DES-03) | **PARKED** — waiting on triggers |

### 5.4 Warehouse v2 burn frames + PT-6 — [`plan_procedural_building_tiles_production_v1.md`](plan_procedural_building_tiles_production_v1.md)

**BLOCKED.** v2 atlas has no `burning_*` lookups (staging only `burning_00` × 4 facings), batch `rejected_headless_procedural`, yet
`_tile_atlas_index.ron` row `warehouse_industrial_west_v2` is `ship_allowed: true` (operator call). Spec:
[`tile_batch_warehouse_industrial_west_v2_full_v1.json`](../../tools/mcp/schemas/examples/tile_batch_warehouse_industrial_west_v2_full_v1.json)
(128 stills). Needs Blender + operator keyframes, plus:
1. engine: `VisualState::from_resolved` uses `animation_frame` but burn keys are `burning_NN` @ frame 0 → stamp skipped for frames ≥ 1 (rowhouse + warehouse);
2. `expand_bake_matrix` overwrites `fire_frame` with the loop frame;
3. `_required_lookup_keys` stays 24-cell while visual_config has `minimum_g4_*`;
4. `utils/keyframe_render.py` is 0 bytes since `88fc0420` (5654 B at `a01c9dbf`);
5. ~~headless `blender_exe` unset~~ (fixed 12-01: Blender 4.5.10 LTS + `tools/mcp/config.local.json`); `node` still absent.
Guard: `test_warehouse_v2_full_spec.py` (7/7). All 8 `burning_*` keys are needed or the resolver clamps to `clean_day`. Same work as `plan_pt5_burning_atlas_followon_v1.md`.

## 6. Features to build (from the 2026-11-30 archive review)

Designed, still fit the game, missing or unwired. ✔ = confirmed by hand. (Large worlds → #43 WS-1; flood force → VD-4 done; minimap force markers / FoW → partly done 12-01.)

| # | Feature | In code now | Missing | Size |
|:---|:---|:---|:---|:---|
| 5 | Fog of war / recon / EW + force markers on the minimap | compositor FoW/EW buffers; `ew_denial`; `recon_confidence`; **minimap now draws formations / trucks / sites (12-01)** | visible/explored field; recon + logistics-stress tray flags have no renderer | M–L |
| 6 | ✔ Contamination / radiation consequences | 5-channel `ContaminationState`; breach writes `radiation` | no reader: health / growth / habitability, spread/decay, overlay, meltdown VFX; soil/water/bio never written | M–L |
| 8 | Blueprint presets in play UI | `blueprint_preset.rs`, `ApplyImportedPreset`, RON load | capture / browse / apply UI | S–M |
| 9 | Streetscape palette variety | `PaletteCatalogRegistry`, 3 palette RONs | registry never loaded; `__pal_` never applied | S–M |
| 11 | Show where a haul is blocked | `RouteProof.blocked_at`, `bottleneck_capacity` | UI; `reroute_recommended` test-only | S–M |
| 13 | Event log filters + click-to-pan | `player_event_log.rs` | category chips; row → pan | S |
| 14 | Tree species matter to fire + seed bug | species render-only | species → fuel/succession; **bug:** species noise ignores world seed (`vegetation_species.rs:294`) | M (bug S) |
| 15 | Water utility network | `UtilityNetworkKind::Water`, `water_pipes` | tool, solver, gate, overlay | L |
| 16 | Faction relations R1–R5 (transfer gates → events / red lines → engagement → AI → player card) | R0 adopted | R1…R5 — [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) | L |
| 17 | Smoke columns from the GPU fire field (ES-4) | placeholder `smoke_volume.wgsl` | real column pass; far-zoom smoke | M |
| 18 | Street furniture along block edges (C6) | `block_street_visual.rs` pilot | fences / trees / lamps via recipe `edge()` | M |

**Lower / only if in scope:** ES-4 haze, ashfall (heat shimmer is now DX-5, priority) · stage-ring Tier 1–3 budgets · replay scrub (or drop the toggle) · wind ripples / storm spray · industrial adjacency hints + aluminum templates · minimap intel pins · HQ command range · keyboard focus · rail gauge / electrification · GIS import · mesh-face massing · occupation / heritage metrics. **Eye check:** map zoom ghosting (`SMOOTH_LAMBDA`, `defer_zoom_dirty`).

## 7. Plans to re-grade or board (2026-11-30 triage)

| Plan | Verdict | Open work |
|:---|:---|:---|
| [`plan_close_voxel_water_v1.md`](plan_close_voxel_water_v1.md) | **board it** | W3 "one water system" (static river vs live solver look); T1 live trees not drawn |
| [`plan_drone_subsystem_fit_v1.md`](plan_drone_subsystem_fit_v1.md) + [`plan_weather_wind_v1.md`](plan_weather_wind_v1.md) §4e | **one item** | drone envelopes now ride #46 (per-family `AirOpsProfileId`); still open here: `ChunkCellStand` not saved (reload resurrects burnt stands) |
| [`plan_slice_c_sensory_v1.md`](plan_slice_c_sensory_v1.md) | re-grade | what of audio bind / `VisualActionState` / ballistic FX is missing |
| [`plan_front_combat_v1.md`](plan_front_combat_v1.md) | re-grade → likely closed | status line predates `combat/resolve.rs`, `front.rs` |
| [`plan_destruction_presentation_v1.md`](plan_destruction_presentation_v1.md), [`plan_final_gpu_presentation_v1.md`](plan_final_gpu_presentation_v1.md) | live eye only | fold into a dam / sandbox playcheck |
| [`plan_io_notation_upgrade_v1.md`](plan_io_notation_upgrade_v1.md) | operator call | "OPEN (need your call)" list at the end |
| [`plan_wss_hydro_runtime_exec_001_v1.md`](plan_wss_hydro_runtime_exec_001_v1.md), [`plan_wss_active_chunk_001_v1.md`](plan_wss_active_chunk_001_v1.md) | likely obsolete | map-sized water field replaced the chunk-slab path |
| [`plan_visual_perf_production_exec_001_v1.md`](plan_visual_perf_production_exec_001_v1.md) | re-grade | one measured 60 s release run (p95 < 33 ms) |
| June–Sept art-pipeline execs ([`plan_art_pipeline_suite_exec_v1.md`](plan_art_pipeline_suite_exec_v1.md), [`plan_designer_mcp_art_toolchain_exec_001_v1.md`](plan_designer_mcp_art_toolchain_exec_001_v1.md), [`plan_artist_vfx_toolchain_v1.md`](plan_artist_vfx_toolchain_v1.md), [`plan_building_tile_spine_001_v1.md`](plan_building_tile_spine_001_v1.md), [`plan_infrastructure_world_layers_exec_001_v1.md`](plan_infrastructure_world_layers_exec_001_v1.md)) | re-grade | one pass each (@designer-mcp / @coder) |

## 8. Parked

| Item | Waiting on |
|:---|:---|
| VD-1 eye pass | operator |
| Ref-books DEFER ×9 | triggers (§5.3) |
| [`plan_production_restock_spine_v1.md`](plan_production_restock_spine_v1.md), [`plan_water_depth_truth_v1.md`](plan_water_depth_truth_v1.md) | DEFER rows only (nuclear depth, W5 salinity) |
| [`plan_gpu_terrain_production_exec_001_v1.md`](plan_gpu_terrain_production_exec_001_v1.md) | upstream `bevy_ecs_tilemap`; P0-C′ fallback is live |

Archived plans with open tails (pull back only if you mean to do them): `plan_ai_fleet_v1.md` (FAI-0…9, not checked), `plan_effects_system_architecture_v1.md`, `plan_production_sim_hud_native_v1.md`, `plan_fire_extract_bounded_p2d_v1.md`, ~90 June exec plans — see [`2026-11-repo-cleanup/MOVED_LOG.json`](../../docs/archive/2026-11-repo-cleanup/MOVED_LOG.json). MAI-1..3, ATR-1..3, ECS-1/2 were found built.

Not work items: [`design_gpu_rtt_bake_water_displace_v1.md`](design_gpu_rtt_bake_water_displace_v1.md) (authority doc), [`interaction_bug_ledger_v1.md`](interaction_bug_ledger_v1.md) (0 open).
