# Open work board

**2026-12-16 · master · Rust + Bevy 0.20** · [Rules](../../AGENTS.md) · [Index](codebase_index_v1.md) · [Programs](development_plan_index.md) · [Testing](../../docs/TESTING.md) · [Done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)

Start with **PG-20** for the grid owner. Independent workers can review UI-7, FA-PAUSE or RL-10 against existing evidence. The December 10 power note put playchecks on hold after a freeze. The [flood handoff](handoff/flood_aftermath.md) records a December 12 run. OPS-WATCH reconciles the hold before the next power capture. No game was run during this audit.

Print one complete ticket with `node tools/validators/ticket_board.mjs PG-20`. Check the whole board with `node tools/validators/ticket_board.mjs`. IDs preserve program numbers. SAVE-8, TOWN-9, MAP-7 and WARN-24 refer to the old residual list. FEAT-* refers to the separate missing-feature list. AD-6-8 combines AD-6/8. DX-7 also covers DR-DEST-UNITSHELL.

## Dispatch and completion

- **A** stays with GPT-6.3 Astra. Resolve cross-domain interfaces and ownership before assigning implementation. **B** is bounded to one subsystem behind an existing interface. **C** covers evidence, tests, UI, configuration or scripts. A new writer, schema, shared lifecycle or schedule change returns to A.
- Waves order pickup. Finish dependencies before starting dependents. Skip gated rows until their trigger clears. A hold on one branch does not block independent branches. PROPOSED, PLANNING, PARKED, LOCKED, WATCH, BLOCKED, DEFERRED and OPERATOR grant no implementation authority. CODE READY and IN CODE still require evidence.
- Each B/C edit scope is exclusive in its wave. Entry files outside that scope are read-only. Run A reviews separately and serialize shared board/index changes through one integrator. No parallel heavy jobs. A read-only ticket can produce evidence or request a follow-up. It cannot expand its scope.
- Start a fresh session for each pickup with AGENTS.md and the selected card. A signature is a current anchor, including private helpers and test fixtures. It does not declare a missing interface implemented. Gates are future commands, run from the repository root as separate background jobs. Verify nonzero test counts. A smoke run cannot establish a missing scenario, operator judgement or a numerical threshold.
- Follow the [bounded loop](plan_close_partials_v1.md). No code change means no playtest. Reuse one compatible capture across 1–5 changes. Score the dump and record the run ID, actual measurements and PASS, FIX, CHART GAP or PARK per row. Missing evidence stays open. After three rounds park with the last number. Move verified [DONE] rows to the done log and update the module index in the same integration step.

## Track A contract pass

These are design gates. Define the producer, consumers, ownership, message or resource lifetime, set ordering, failure behavior and tests. Reuse existing types first. If new Rust contracts are needed after adoption, compile them with `powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01` before handing off B/C slices. Keep unfinished paths out of scheduled gameplay. No production `todo!()` bodies.

| Contract needed before delegation | Track A tickets |
|---|---|
| Power attachment, service, repair and construction intents | PG-20, PG-6, PG-SAMPLE, LV-GRADE, D-7 |
| Factory activity, damage priority and ownership of presentation state | FB-1 |
| Clock, active sets, conservation and deterministic stepping | PH-1, PH-3, PH-4, PH-6, PH-RIGID |
| Chunk lifetime, residency, generation, overview, saves, GPU pages, routing and atmosphere | WS-1, WS-2, WS-3, WS-4, WS-5, WS-6, WS-7, WS-8, GPU-TERRAIN |
| Rail reservations, network loads, shipping transfers and production ownership | RL-4, RL-7, SHIP, DEFER-RESTOCK |
| Shared visibility, contamination, species, utility, relation and salinity state | FEAT-5, FEAT-6, FEAT-14, FEAT-15, FEAT-16, W5 |
| Review simulation boundaries and allowed presentation data before any new interface | DR-7, DR-5, DR-6, DR-9, DX-7 |
| Crate graph, public re-exports, plugin registration and test consumers | CS-1, CS-2, CS-3, CS-4, CS-5, CS-6 |
| Audit only until a concrete ownership change is proposed | WARN-24 |

## Evidence shared across waves

**Power** follows [the power plan](plan_power_grid_v2.md). R6 checks PG-16, PG-17 and PG-18. R7 checks PG-20 and PG-19 after the R6 evidence. Score PG-11/13/14 from the same full-town dump. Review `charts/power/dam_77/` for seed 77. The isolated town fixture is `assets/scenarios/tests/dam_valley_power_town.scenario.ron`. Record a missing stage explicitly. A library test alone cannot close a town phase.

**Parallel review** uses a separate dam batch. Record all five results, including skipped checks with reasons. Reuse captures wherever possible. Three-seed pairs and the seed 1234 chain run need distinct evidence.

| Check | Evidence to record | Result |
|---|---|---|
| AD-9 | Both existing fixture scores and seed counts | Pending |
| AD-11 | Overlay and edge-label still | Pending |
| RD-8/9/10 | AI, storm and damage observations | Pending |
| RD-FLOW | Congestion and grading measurements | Pending |
| CHAIN | Deliveries and mean supply against the stalled run | Pending |

The December 10 fixes still need runtime evidence. RD-8 covers repeated PaveLeg requests (~419) and requesting a route to the isolated plant. RD-10 covers bridge segment 12 being repaired about every three seconds while overtopped. D-7 retains the missing works bill.

**Status reconciliation.** [DamFlood](plan_dam_flood_benchmark_v1.md) DF-0…10 and promotion P1–P4 stay locked. Check the S9 skip in DF-LONG. Compare same-seed CPU counts and whole-run mass error ≤0.5%. Separate release targets are solver p95 ≤2 ms per 256² step, water upload p95 ≤0.5 ms, S7 p95 ≤16.7 ms at 1× and ≤5 minutes per time-skipped variant. Use [the testing catalog](../../docs/TESTING.md) for current options.

The [voxel plan](plan_voxel_damage_v2.md) and [occupation plan](plan_voxel_occupation_v1.md) close VD implementation and OCC-P5. VD-1 still needs operator review. [MP-6](plan_military_presentation_v1.md) continues through U-3/U-5. PH-2 and PH-8a shipped. PH-5 maps to WS-1/2 and PH-7 to DX-4. DX-2 and DX-5 shipped. RND-02 and RND-12 are adopted in [the ledger](ref_books_index/adoption.tsv). The remaining RND-02 visual check is separate. See [the archive manifest](../../docs/archive/2026-11-repo-cleanup/MOVED_LOG.json) for historical material.

## Wave directory

- [Wave 1](#wave-1) · Power ownership and independent checks · OPS-WATCH, PG-20, PG-11, UI-7, FA-PAUSE, RL-10, PH-8
- [Wave 2](#wave-2) · Grid baseline, feedback contract and capture review · PG-13, PG-14, FB-1, AD-9, AD-11, DR-3, PERF-DAM, DAM-LOOK, AIR-STILLS
- [Wave 3](#wave-3) · Fuel evidence · PG-16
- [Wave 4](#wave-4) · Overload, lights and recovery · PG-17, PG-18, PG-19
- [Wave 5](#wave-5) · Factory cues, flood, supply and road evidence · FB-2, FB-3, FA-1, FA-2, FA-3, FA-4, FA-5, FA-7, DF-WATER, DF-CHANNEL, CHAIN, RD-FLOW, RD-8, RD-9, DR-4, AD-6-8, TY-2
- [Wave 6](#wave-6) · Long-run follow-ups · FB-4, FB-5, FA-6, DF-LONG, RD-10, TY-3
- [Wave 7](#wave-7) · Yards, rail blocks and visual checks · RL-2, TY-1, TY-4, TY-5, SAVE-8, WATER-LAB, LOD-HALO, SHORE, FIRE-DIAL, F7-F8, RND-02
- [Wave 8](#wave-8) · Clock and bounded subsystem work · PH-1, TY-LOTS, RL-1, DX-3, U-3, APS-V1, FEAT-13
- [Wave 9](#wave-9) · Active fields, vehicles and town display · PH-3, RL-3, DX-4, U-4, U-5, TOWN-9
- [Wave 10](#wave-10) · Water, junctions and studio tools · PH-4, RL-4, ROAD-MESH, APS-S1, FEAT-11, PG-6
- [Wave 11](#wave-11) · Attention, queue measurements and presets · PH-6, RL-5, APS-S2, RPC-3-001, FEAT-8
- [Wave 12](#wave-12) · Terrain, rail and vehicle tooling · WS-1, RL-6, RL-8, U-6, FEAT-9
- [Wave 13](#wave-13) · Residency, species and street edges · WS-2, RL-7, FEAT-14, FEAT-18
- [Wave 14](#wave-14) · Generation and shared fields · WS-3, RL-9, FEAT-5, FEAT-6
- [Wave 15](#wave-15) · Overview, persistence and utilities · WS-4, WS-5, WS-8, MAP-7, FEAT-15
- [Wave 16](#wave-16) · World consumers and power sample · WS-6, WS-7, FEAT-16, FEAT-17, PG-SAMPLE
- [Wave 17](#wave-17) · Scale gate and plan reviews · WS-9, REV-WATER, REV-STAND, REV-SENSORY, REV-FRONT, REV-DAMAGE, REV-IO, REV-WSS, REV-PERF, REV-ART
- [Wave 18](#wave-18) · Proposals, operator checks and baseline · DR-7, LV-GRADE, SHIP, D-7, APS-GRAM-P3-002, APS-PROMO-LIGHT, APS-PROMO-MASK, APS-PROMO-DOOR, APS-PROMO-GRAM, APS-PROMO-SCALE, TOWN-CIVIC, APS-VEH-SHEETS, TIME-DAY, APS-BUB-LOAD, APS-BUB-DMG, RD-LINE, VD-1, PT-6, CS-0
- [Wave 19](#wave-19) · Conditional work and deferrals · CIVIC-SCENE, DR-5, CS-1, WH-V2, J-3, WARN-24, EXEC-05, DEFER-BOOKS, DEFER-RESTOCK, W5, GPU-TERRAIN, PH-RIGID, DR-DEST-PVS, DR-DEST-HIZ, DR-DEST-MESHSHADER, DX-7
- [Wave 20](#wave-20) · Interchange and terrain boundaries · J-6, DR-8, CS-2
- [Wave 21](#wave-21) · Presentation boundary review · DR-6, CS-3
- [Wave 22](#wave-22) · Simulation boundary review · DR-9, CS-4
- [Wave 23](#wave-23) · Client boundary review · CS-5
- [Wave 24](#wave-24) · Harness migration review · CS-6
- [Wave 25](#wave-25) · Rebuild comparison · CS-7

## Wave 1

Power ownership and independent checks

### [OPS-WATCH] Check machine stability before capture
- **Track:** C | **Wave:** 1 | **Status:** [WATCH] | **Depends On:** None
- **Subsystem Scope:** `src/render/probes/frame_perf.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/probes/frame_perf.rs` → `pub fn stamped_wall_ms(&self) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Review `tools/heavy.ps1` and existing memory and job logs after the December 10 Windows 0x133 freeze. Record swap-chain timeouts and available memory without inferring cause. Leave live runs on hold pending clearance. Commands below apply only after release of the hold.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_perf::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PG-20] Restore service to the AI town
- **Track:** A | **Wave:** 1 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/ai/faction/power.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/ai/faction/power.rs`, `src/infrastructure/utility/building_attach.rs`, `src/construction/power_lines/hookup.rs` → `pub fn plan_power_step(view: &HookupView, plants_any_phase: usize, plant_tiles: UVec2, t: &HookupTuning, short_on_supply: bool) -> Option<PowerStep>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Prior share was 0.76. A 10 MVA transformer carried 29.5 MW including a 17.5 MW terminal, 5 MW mine and houses. Check the suspected 1 m pass-by attachment in `src/infrastructure/utility/building_attach.rs` before changing it. Verify `fcd022e6` load accounting and shedding, then reconnect the shed load through its own transformer via `src/construction/power_lines/hookup.rs`. Require `P4AiRecover` served share >0.8. Record repair or reclose evidence and remaining outages. Confirm the fix before PG-19. The 12-10 crash left it unverified. Contract first: specify the attachment owner, planner request and restoration feedback. Keep construction execution in its existing funnel.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::power::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [PG-11] Verify two independent towns at P0
- **Track:** C | **Wave:** 1 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/hookup_grid.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/hookup_grid.rs`, `src/dev/sim_run_dump_power.rs` → `pub fn run_hookup_grid_step_system(mut host: ResMut<EngineScriptHost>, inputs: PowerHookupInputs, slots: Query<&FactionSlot>, mut commits: Option<ResMut<Messages<CommitConstructionSiteEvent>>>, mut lines: Option<ResMut<Messages<PowerLineRequest>>>, mut waited: Local<u32>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Trace the suspected orphan plant near 3600 through `src/scenario/hookup_grid.rs` and the island snapshot in `src/dev/sim_run_dump_power.rs`. Compare plant IDs and dispatch before changing attachment. Overload belongs to PG-18. Pass when `P0Separate` has exactly two islands containing both plants and loads, `interconnect_mw < 1`, and no non-gas plant offers >1 MW while dispatching <0.1 MW. Record whether the capture predates PG-20.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_valley_full_scenario_orders_dam_hydro_and_power_stages
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [UI-7] Review six UI captures
- **Track:** C | **Wave:** 1 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/simulation_session.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/simulation_session.rs`, `src/gui/in_game_hud.rs` → `fn suppress_simulation_visual_debug_chrome(mut focus_debug: ResMut<crate::gui::CameraFocusDebug>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Review `src/gui/hud/simulation_session.rs` and `src/gui/in_game_hud.rs` (`SimulationViewportSyncSet`). Save DamFlood stills under `debug_runs/ui_polish/` at 1280, 1920 and 2560 pixels wide, each day and night. Cover strip, each tray tab, rail and every window. Record readability and clipping in all six conditions. Follow [affordances and signifiers](plan_play_ui_polish_v1.md#affordances-and-signifiers). Check discovery before hover, keyboard and pointer parity, disabled reasons, cancellation and distinct pending and completed states.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib simulation_session
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FA-PAUSE] Script pause
- **Track:** C | **Wave:** 1 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs`, `src/scenario/script_host.rs` → `fn advance_truck_draw_fraction_system(time: Res<Time>, ctrl: Option<Res<SimControlState>>, sim: Option<Res<LogisticsOrderSimRes>>, mut q: Query<(&mut TruckMotionLeg, &Waypoints)>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** 12-12 run predates pause change. In src/scenario/script_host.rs confirm SimAdvance waits without queuing steps. Operator pauses during fill, checks clock, lighting and truck glide freeze, then single-steps and resumes.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib paused_run_takes_no_new_trips
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [RL-10] Verify rail evidence
- **Track:** C | **Wave:** 1 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/dev/sim_run_dump_rail.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/dev/sim_run_dump_rail.rs`, `tools/sim_review/chart_rail.py` → `fn dump_rail_track_section(arm: Res<SimDumpArm>, s: Res<RailTrackSeries>, mut dump: ResMut<SimRunDump>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** 5f11ffca landed sampler and tools/sim_review/chart_rail.py. Synthetic test passed. Save real rail_track string lines, blocks, holds, yard queue and mode share under charts/rail/. Report absent train activity explicitly.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_series_tracks_trains
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [PH-8] Correct the physics ledger
- **Track:** C | **Wave:** 1 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/systems/navigation/schedule_plugin.rs` | **Edit Scope:** `src/dev/ref_books_index/adoption.tsv`
- **Contract / Entry Points:** `src/systems/navigation/schedule_plugin.rs`, `src/dev/plan_ref_books_upgrade_v3.md`, `src/dev/ref_books_index/adoption.tsv` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Reconcile V4-PHYS11 in `src/dev/plan_ref_books_upgrade_v3.md` with PHYS-11 DEFER in `src/dev/ref_books_index/adoption.tsv` after CQ-55 deletion. Check CQ-53 against `src/systems/navigation/schedule_plugin.rs` scheduling `potential_field_navigation_system`. MOVE-03/04 already record adoption. Correct stale prose only. Use the following checks only if runtime code changes. Submit the plan correction to the board owner for serial integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib offroad_speed
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 2

Grid baseline, feedback contract and capture review

### [PG-13] Verify that closing the tie merges the towns
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** PG-11
- **Subsystem Scope:** `src/entities/production/power/switches.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/entities/production/power/switches.rs`, `src/scenario/operate_switch.rs`, `tools/sim_review/power_network_chart.py` → `pub fn apply_power_switch_requests_system(mut requests: MessageReader<PowerSwitchRequest>, mut book: ResMut<PowerSwitchBook>, mut events: ResMut<super::events::PowerEventBook>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check `tie_link` in `src/scenario/operate_switch.rs` selects the tie and leaves the plant feeder alone. Trace the request into `src/entities/production/power/switches.rs`. Switch glyphs already exist in `tools/sim_review/power_network_chart.py`. Pass when the same dump moves from two serving islands at `P0Separate` with <1 MW tie flow to one at `P1Tie`. Count only islands with both plants and loads. Report any isolated plant separately.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib tie_link_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [PG-14] Confirm ownership rings
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** PG-11
- **Subsystem Scope:** `src/dev/sim_run_dump_power.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/dev/sim_run_dump_power.rs`, `tools/sim_review/power_network_chart.py` → `pub fn power_flow_value(utility: &UtilityGraph, flow: &PowerFlowBook, attach: &PowerAttachBook, switches: Option<&crate::entities::production::power::PowerSwitchBook>, power_events: Option<&crate::entities::production::power::PowerEventBook>, trips: Option<&crate::entities::production::power::PowerTripBook>, places: &Query<(Entity, &Transform, Option<&PowerPlant>, Option<&BuildingDefinitionRef>)>) -> Value`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Trace edge `owner_slot` through `src/dev/sim_run_dump_power.rs` into `tools/sim_review/power_network_chart.py`. The chart uses the first owner of an island. Use separate P0 islands to verify both colours. A shared island cannot prove individual site ownership. Pass when `P0Separate` includes owners 0 and 1 and a reviewer confirms blue and orange outer rings respectively on plant and load markers in the P0 network chart. Record the chart path.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_fixture_footprint_attach_end_to_end
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [FB-1] Define one owner for factory activity and damage cues
- **Track:** A | **Wave:** 2 | **Status:** [PLANNING] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/mod.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/mod.rs`, `src/presentation/visual_asm.rs`, `src/entities/production/core/manufacturing.rs` → `fn sync_plant_visual_from_mfg(mut q: Query<(&ManufacturingNode, &mut VisualActionState)>)` · `fn sync_site_visual_from_fire(mut q: Query<(&SiteFireState, &mut VisualActionState)>)`
- **Hard Constraints (Bevy 0.20):** Astra reviews the existing PresentationAsmPlugin. Preserve production and fire ownership. No new simulation state, global scheduling changes or worker implementation.
- **Acceptance & Verification Gate:** Trace component overlap and define a sole presentation writer, including activity, damage, destruction, missing input, recovery and pause. Confirm which published data can identify an emitting site and its stack. If that interface is absent, document the gap and keep FB-2 blocked. Follow [factory activity](plan_slice_c_sensory_v1.md#factory-activity). The existing phase test is a regression check only. Run these commands after an adopted code change.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib phase_change_resets_age
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [AD-9] Review both scenario score bands
- **Track:** C | **Wave:** 2 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/dam_flood/fixture.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/dam_flood/fixture.rs`, `tools/sim_review/capture_ad_bands.py`, `assets/scenarios/tests/dam_flood_ad_bad.scenario.ron` → `pub fn load_dam_valley_fixture() -> DamValleyFixture`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the paired fixture list in `tools/sim_review/capture_ad_bands.py`. Check three recorded seeds per variant against the existing score bands. Run the two variants in separate authorized batches. Report missing seeds as a gap.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_valley_fixture_loads_or_defaults
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_flood_ad_good.scenario.ron --seeds 3
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_flood_ad_bad.scenario.ron --seeds 3
```

### [AD-11] Inspect overlay and edge label layout
- **Track:** C | **Wave:** 2 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/air_threat_edge_pills.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/air_threat_edge_pills.rs`, `src/gui/hud/air_defense_hud.rs` → `pub fn classify_offscreen_edge(track_tile: Vec2, camera_tile: Vec2, half_extent: Vec2) -> Option<ScreenEdge>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Verify PixelWorld overlay legibility with the AIR lens enabled. Check marker clipping, edge anchors and stale labels after pan and resize. Save a still and dimensions.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib east_edge_when_far_right
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DR-3] Reconcile catalog inventory evidence
- **Track:** C | **Wave:** 2 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/combat/drone_missions.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/combat/drone_missions.rs` → `pub fn count_catalog(&self, catalog_id: &str) -> u32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare saved counts by catalog ID across an existing inventory change. Confirm generation-specific accounting and no double spend. Record missing evidence in the next dam batch.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dr3_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PERF-DAM] Compare debug performance against the dam baseline
- **Track:** C | **Wave:** 2 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/probes/frame_perf.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/probes/frame_perf.rs`, `tools/sim_review/score_dump.py` → `pub fn stamped_wall_ms(&self) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare `perf.debug.*` in equivalent runs scored by `tools/sim_review/score_dump.py`. List the dominant phases and missing counters. Keep release r28’s ~41 ms mean separate from the 30 fps target (33.3 ms) and from p95.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_perf::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DAM-LOOK] Inspect bridge, powerhouse and conductors
- **Track:** C | **Wave:** 2 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/power_lines/look.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/power_lines/look.rs`, `src/render/pixel_world/dam_look.rs` → `pub fn sag_polyline_3d(a: Vec3, b: Vec3, samples: usize, sag: f32) -> Vec<Vec3>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Capture the paved bridge, toe powerhouse in `src/render/pixel_world/dam_look.rs`, and cable sag and fins. Check ground contact, continuity and silhouette at two zoom levels. Record the frame and view.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sag_polyline_has_midpoint_bow
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [AIR-STILLS] Check capture timing
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/dev/diagnostics/air_event_capture.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/dev/diagnostics/air_event_capture.rs` → `pub fn air_event_capture_enabled() -> bool`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The previous capture covered only the earlier sequence. Confirm that two distinct stills are written for the missing before/during pair. Record filenames and frame times. Flag absent frames.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib an_engagement_gives_before_and_during_stills
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 3

Fuel evidence

### [PG-16] Confirm dry coal offers zero power
- **Track:** C | **Wave:** 3 | **Status:** [PARTIAL] | **Depends On:** PG-13
- **Subsystem Scope:** `src/entities/production/power/systems.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/entities/production/power/systems.rs`, `src/entities/production/power/dispatch.rs` → `pub fn thermal_fuel_cover(plant_type: PowerPlantType, fuel: Option<&super::components::Fuel>, node: Option<&crate::economy::resource_flow::ResourceFlowNode>) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check `thermal_fuel_cover` in `src/entities/production/power/systems.rs` and `dispatch_power_plants_system` in `src/entities/production/power/dispatch.rs`. Runs `20261210_051344` and `20261210_055355` showed dry coal offering 0 MW with 101 MW served. Pass when at least one coal plant has `fuel_cover < 0.01` at `P1cCutCoal` and every dry coal plant offers <0.01 MW. Relative to `P1Tie`, gas dispatch must rise by >1 MW or served power must fall by at most 1 MW. Other plants can carry the load after starting on simulation time.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib thermal_fuel_cover_gates_coal_and_spares_renewables
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

## Wave 4

Overload, lights and recovery

### [PG-17] Verify night lighting and the operations strip
- **Track:** C | **Wave:** 4 | **Status:** [PARTIAL] | **Depends On:** PG-16
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs`, `src/gui/hud/ops_strip_chips.rs`, `src/dev/sim_run_dump_power_lights.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState` · `pub fn power_chip_view(flow: Option<&PowerFlowBook>, wind: f32, solar: f32, offline: u32, trip: Option<&str>) -> PowerChipView`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare served and shed buildings in `src/render/pixel_world/power_lights.rs` with the readout in `src/gui/hud/ops_strip_chips.rs`. Both consume flow state. Inspect the counts published by `src/dev/sim_run_dump_power_lights.rs`. Pass the dump check when `power_lights.counts` is populated. Separately record a night observation of lit served buildings, outage indicators and the matching operations alarm. Leave an unseen night view on the operator list.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_chip_is_fixed_width_and_alarms_on_trip_offline_or_short
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [PG-18] Check overload and reclose timing
- **Track:** C | **Wave:** 4 | **Status:** [PARTIAL] | **Depends On:** PG-13, PG-16
- **Subsystem Scope:** `src/entities/production/power/trips.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/entities/production/power/trips.rs` → `pub fn reclose_lockout_s(shot: u32) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** At `P1bOverload`, require `trips_total > 0`, a trip event, and a transformer within 0.01 MW of 10 MW. Check that the trip is from town load. `fcd022e6` introduced a 30 s backoff doubling to 16 min, reset after 10 quiet minutes. AI allows two recloses per feeder. The count fell from 783 to about 90. Run `20261210_055355` passed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib entities::production::power::trips::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [PG-19] Recheck the outage regression after PG-20
- **Track:** C | **Wave:** 4 | **Status:** [REOPENED] | **Depends On:** PG-20, PG-16
- **Subsystem Scope:** `src/entities/production/power/flow.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/entities/production/power/flow.rs`, `tools/sim_review/power_town_table.py` → `pub fn served_share(&self) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** `20261210_055355` started with an already dark AI town. P2 and P3 stayed at 0.76. Use `tools/sim_review/power_town_table.py` to compare `P1cCutCoal`, P2 and P3 on a healthy baseline. Require at least two completed scenario events and P3 share below the cut stage. Check the strip for `strike` separately. Record the values even if the baseline is invalid.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sample_grid_strike_cascade_timeline_drops_then_recovers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

## Wave 5

Factory cues, flood, supply and road evidence

### [FB-2] Show factory work through animation
- **Track:** B | **Wave:** 5 | **Status:** [OPEN] | **Depends On:** FB-1
- **Subsystem Scope:** `src/presentation/visual_asm.rs` | **Edit Scope:** `src/render`
- **Contract / Entry Points:** `src/presentation/visual_asm.rs`, `src/presentation/mod.rs`, `src/render/extraction/smoke_visual_extract.rs` → `pub fn frame(&self) -> u8` · `pub fn set_phase(&mut self, phase: VisualActionPhase)`
- **Hard Constraints (Bevy 0.20):** Consume the FB-1 presentation contract read-only. Never call set_phase from render. No second extraction, synthetic fire, new shared resource or global schedule change. Escalate any missing producer to FB-1.
- **Acceptance & Verification Gate:** Follow [factory exhaust](plan_final_gpu_presentation_v1.md#factory-exhaust-and-fire-smoke). Compare a working stack, idle stack, non-emitting site and incident at both zoom levels in flat and PixelWorld views. Work stops emitting on interruption and resumes only on confirmed recovery. Check pause, removal, visibility and static fallback. Add focused tests for transitions. Record missing scene coverage if DamFlood lacks a required case.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib phase_change_resets_age
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib smoke_extract_wired_projection_fixture_feeds_stage5_keys
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FA-1] Flooded roads
- **Track:** C | **Wave:** 5 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/road_condition.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/road_condition.rs`, `src/render/pixel_world/layers.rs` → `fn erosion_per_min(tier: RoadTier) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Verify roads under >1 m water stay below the sheet in src/render/pixel_world/layers.rs. Check every tier erodes and damage ≥0.8 gives mud colour and 25× travel time. Latest flood edits were reported uncompiled. Validate seed 77 and capture timing against src/dev/handoff/flood_aftermath.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib floods_wash_out_every_road
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [FA-2] House damage
- **Track:** C | **Wave:** 5 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/disaster_proxy.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/disaster_proxy.rs`, `src/dev/sim_run_dump_construction.rs` → `fn flood_at_footprint_tile(water: &WaterTileProbe, t: IVec2, footprint: &std::collections::HashSet<IVec2>) -> (f32, f32)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Match site flood in src/dev/sim_run_dump_construction.rs to wall neighbours. A dry floor surrounded by fast floodwater must still take damage through construction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_flood_against_the_walls
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [FA-3] Breach remains and pale bar
- **Track:** C | **Wave:** 5 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/dam_look.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/dam_look.rs`, `src/construction/rubble.rs`, `src/render/pixel_world/layers.rs` → `fn breach_fall(up_water: f32, down_water: f32, ground: f32, upm: f32) -> Option<(f32, f32)>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check drowned curtain disappears, toe rubble from src/construction/rubble.rs and jagged stumps remain. Compare fallen bridge slabs at y 236.5/260.5 in src/render/pixel_world/layers.rs with the operator still. Bridge attribution remains unconfirmed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_look::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [FA-4] Scour and banks
- **Track:** C | **Wave:** 5 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/systems/water/sediment.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/water/sediment.rs` → `fn bank_moves(field: &SurfaceWaterField, delta: &GroundDeltaBook, dt_s: f32) -> Vec<(IVec2, IVec2, f32)>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Verify capped scour, slump and downstream material movement through terrain only. Compare slot walls with prior 6.4 → 13.9 m maximum cut and 224 cells over 4 m. Check barrier exclusions before tuning.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sediment::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [FA-5] Water mismatch
- **Track:** C | **Wave:** 5 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/measure.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/measure.rs` → `fn measure_water_view_system(field: Res<super::field::PixelWorldTerrainField>, surface: Option<Res<crate::systems::water::SurfaceWaterField>>, gpu: Option<Res<crate::systems::water::SurfaceWaterGpuField>>, images: Res<Assets<Image>>, mut frames: Local<u32>, mut book: ResMut<PixelWorldMeasure>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare pixel_world.water_view_mismatch_cells, water_bed_mismatch_cells and water_gpu_mismatch_cells with water_layers rasters, dam_line.png and minimap at one tick. Localize drift before changing any layer.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_flood
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [FA-7] Clock and fill
- **Track:** C | **Wave:** 5 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/systems/water/solver_tick.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/water/solver_tick.rs`, `assets/scenarios/tests/dam_flood_df1.scenario.ron` → `fn next_water_cost(prev: f32, ms: f32, stepped_s: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** 12-12 run showed stable ~58 s eco_s minus water_s after prior 19% pace. In assets/scenarios/tests/dam_flood_df1.scenario.ron check 60 s × 2400 fill and 300-tick watch. Reconcile ticks 12308–12458 (~500 vs 1092 m³/s) against outlet_flow_m3s, spillway_flow_m3s and pool budget.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib small_water_steps_do_not_lock_the_throttle
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [DF-WATER] Verify fill, breach and recession
- **Track:** C | **Wave:** 5 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/dam_flood/fixture.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/dam_flood/fixture.rs`, `src/dev/sim_run_dump_dam_flood.rs`, `tools/sim_review/expected/baseline_dam_v1.json` → `pub fn load_dam_valley_fixture() -> DamValleyFixture`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Read `src/dev/sim_run_dump_dam_flood.rs` against `tools/sim_review/expected/baseline_dam_v1.json`. Record S0 gauge balance, S2 downstream ratio, S3 drowning, S4 hydro, S7 wave arrival and S8 inundation. Flag regressions, skips or missing stages. Keep DF-10 locked. A short capture is inconclusive. Check CPU counts against a matching seed and the 0.5% mass-error ceiling.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_valley_fixture_loads_or_defaults
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --release --view voxel --frame 900 --ticks 1200 --min-secs 90 --charts dam_flood
```

### [DF-CHANNEL] Compare channel confinement across valley fixtures
- **Track:** C | **Wave:** 5 | **Status:** [OPEN] | **Depends On:** AD-9
- **Subsystem Scope:** `src/scenario/dam_flood/fixture.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/dam_flood/fixture.rs`, `assets/scenarios/tests/dam_flood_ad_bad.scenario.ron`, `assets/scenarios/tests/dam_flood_ad_good.scenario.ron` → `pub fn load_dam_valley_fixture() -> DamValleyFixture`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare reservoir and floodplain extents at the same stage in the good and bad variants under `assets/scenarios/tests/dam_flood_ad_bad.scenario.ron` and its good counterpart. Record the first divergence before any tuning. Reuse existing paired captures.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_valley_fixture_loads_or_defaults
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_flood_ad_good.scenario.ron --charts dam_flood
```

### [CHAIN] Investigate delivery stalls and front roads
- **Track:** C | **Wave:** 5 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/front_roads.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/orders/front_roads.rs`, `src/economy/logistics/orders/vehicle_fire.rs` → `fn request_front_roads_system(auto: Res<AutoSupplyPolicy>, snapshot: Res<LogisticsOrdersSnapshotRes>, legs: Option<Res<SiteLegRouteBook>>, links: Option<ResMut<Messages<CorridorLinkRequest>>>, mut asked: Local<BTreeMap<(OwnerId, SiteId), Vec2>>, mut last_tick: Local<Option<u64>>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Seed 1234 had 6/7 below 0.5 supply and trucks pinned at 0.939. Fix landed in src/economy/logistics/orders/vehicle_fire.rs. Check rising front deliveries_completed and front_supply.mean_supply, formations_short, vehicle and demand waits, owner roads for player and AI. Inspect reserve of two and steel limits if stalled.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib mild_heat_does_not_pin_the_leg
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual --seed 1234 --ticks 20000 --secs 1800 --charts chain,logistics
```

### [RD-FLOW] Verify congestion and grading
- **Track:** C | **Wave:** 5 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/corridor_grading.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/corridor_grading.rs`, `src/economy/logistics/road_flow.rs`, `src/dev/sim_run_dump_roads.rs` → `fn grading_volume_m3(cells: &[GradedCell]) -> (f32, f32)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Record road_flow.peak_vc from src/economy/logistics/road_flow.rs and corridor.grading cut_m3, fill_m3, formation_tiles, slope_tiles via src/dev/sim_run_dump_roads.rs. Save a full-width still in charts/roads_look/. Explain zero values.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib corridor_grading::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [RD-8] AI infrastructure, code done
- **Track:** C | **Wave:** 5 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/ai/faction/infrastructure.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/ai/faction/infrastructure.rs` → `fn plan_infrastructure(v: &InfraView, t: &AiRoadTuning, rail_reach: f32, rail_min_tiles: f32) -> Option<InfraAction>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Observe one action per configured interval, clearance before upgrades, then off-road paving or heavy-haul rail. Verify owner bill and no duplicate request.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rubble_first_then
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [RD-9] Road look, code done
- **Track:** C | **Wave:** 5 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/road_look.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/road_look.rs` → `fn road_color(tier: RoadTier, state: RoadState) -> UiRgba`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Capture tier widths, amber congestion above 0.8, mud, blocked and flooded colours, rail sleepers and right-hand traffic. Keep interchange work in J-6.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_look::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [DR-4] Check faction variant identity
- **Track:** C | **Wave:** 5 | **Status:** [CODE READY] | **Depends On:** DR-3
- **Subsystem Scope:** `src/combat/air_vehicle_catalog.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/combat/air_vehicle_catalog.rs` → `pub fn get(&self, id: &str) -> Option<&AirVehicleDef>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Confirm displayed faction variants resolve to existing catalog rows in the X-1 batch. Record missing IDs and fallback cases. Preserve the December 9 implementation.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dr4_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [AD-6-8] Review picker focus and pan interaction
- **Track:** C | **Wave:** 5 | **Status:** [CODE READY] | **Depends On:** AD-11
- **Subsystem Scope:** `src/gui/hud/air_defense_hud.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/air_defense_hud.rs` → `pub fn open_air_tray(tray: &mut ContextTrayState, lenses: &mut AirLensState)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** AD-6/8 landed December 9. Verify picker cycle, clear selection and edge-pill pan with one input owner. Operator assesses feel. Event-row pan belongs to FEAT-13.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pill_activates_lenses
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [TY-2] Paint lots
- **Track:** C | **Wave:** 5 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/lots.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/lots.rs`, `src/construction/site_staging.rs` → `fn check_lot_ghost_system(mut ghost: ResMut<LotPaintGhost>, water: WaterTileProbe, network: Option<Res<CorridorNetwork>>, footprints: Query<&SiteFootprint>, pads: Query<&SiteStagingArea>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator drags Roads → Yards boxes. Reject >12 tiles per side, water, verges, roads, footprints, pads and yards. Only release queues a valid plan into src/construction/site_staging.rs. Lots are currently free.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib lot_plans_reject
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [FB-3] Define operating state and building emitters
- **Track:** A | **Wave:** 5 | **Status:** [PROPOSED] | **Depends On:** FB-1
- **Subsystem Scope:** `src/presentation/mod.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/mod.rs`, `src/render/particle_domains/mod.rs`, `src/render/pixel_world/layers.rs` → `fn sync_plant_visual_from_mfg(mut q: Query<(&ManufacturingNode, &mut VisualActionState)>)`
- **Hard Constraints (Bevy 0.20):** Design gate. Presentation only: never feed exhaust into fire, fuel or atmosphere simulation. No second visual writer. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Follow [operating effects](plan_slice_c_sensory_v1.md#operating-effects). Publish one operating level per site from manufacturing throughput, power dispatch and dam turbine flow. Define the per-row emitter table (stack smoke, pipe steam, cooling-tower vapour, vent heat, flare) with local anchors, base rate and colour, scaled by load and bent by wind. Add an exhaust domain to `ParticleDomainId`. Name the B slice (FB-4) and the Studio export (FB-5). Trade-off and play check: plume strength reads as load without hiding the work area.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 6

Long-run follow-ups

### [FB-4] Animate smoke, steam and vapour on operating buildings
- **Track:** B | **Wave:** 6 | **Status:** [PROPOSED] | **Depends On:** FB-3
- **Subsystem Scope:** `src/render/particle_domains/mod.rs` | **Edit Scope:** `src/render/particle_domains`
- **Contract / Entry Points:** `src/render/particle_domains/mod.rs`, `src/render/extraction/smoke_visual_extract.rs` → `pub const fn as_u8(self) -> u8`
- **Hard Constraints (Bevy 0.20):** Use the FB-3 contract and the shared instanced-quad backend. No parallel extraction. Pause freezes emission. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Stack smoke rises grey and lingers, pipe steam is white and fades fast, cooling-tower vapour is a slow broad plume, all bent by wind. Rate follows the operating level. Shutdown stops new particles and lets live ones fade. Damage swaps to ES-4 incident smoke. Far zoom or reduced motion keeps a static operating symbol. Play check: working, idle, shut-down and burning sites side by side at two zooms while the load changes.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib particle_domains
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FB-5] Export emitter anchors from Studio features
- **Track:** C | **Wave:** 6 | **Status:** [PROPOSED] | **Depends On:** FB-3
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `fn build_site(`
- **Hard Constraints (Bevy 0.20):** Studio writes its package only and never engine data. Use the FB-3 emitter table format.
- **Acceptance & Verification Gate:** From [Studio review §7](../../docs/artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). Painted Smokestack, Vent, Tank and Transformer features export as emitter anchors in local metres with their storey height. The Lighting step previews an operating plume at the chosen load. Play check: an imported Studio building smokes from the stack the artist painted.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FA-6] Colour seam
- **Track:** C | **Wave:** 6 | **Status:** [IN CODE] | **Depends On:** FA-5
- **Subsystem Scope:** `src/render/pixel_world/measure.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/measure.rs`, `assets/shaders/water/water_field_3d.wesl` → `fn publish_pixel_world_measure_system(mode: Option<Res<WorldPresentationMode>>, ground: Query<(), With<PixelWorldTerrainChunk>>, trees: Query<(), With<PixelWorldTreeChunk>>, sites: Query<(), With<PixelWorldSiteLayer>>, mut book: ResMut<PixelWorldMeasure>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After FA-5 compare wet neighbours in assets/shaders/water/water_field_3d.wesl with a fresh still. Two-texel sampling halved the offline step 0.32 → 0.16 at tick 16808. Inspect flow_ripple if visible.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_look::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [DF-LONG] Check S9 and long-run truck activity
- **Track:** C | **Wave:** 6 | **Status:** [OPEN] | **Depends On:** DF-WATER
- **Subsystem Scope:** `src/scenario/dam_flood/mod.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/dam_flood/mod.rs`, `tools/sim_review/expected/baseline_dam_v1.json` → `fn observe_mark_stage_system(mut marks: MessageReader<crate::scenario::ScenarioStageMarked>, mut book: ResMut<DamFloodBenchmarkBook>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** [Signed benchmark](plan_dam_flood_benchmark_v1.md). Preserve tools/sim_review/expected/baseline_dam_v1.json. Check S9 drying and burn stage evidence before changing skip. Correlate trucks_on_road=0 with route, vehicle and delivery rows over time. Check the L0–L4 corridor connection residual without reopening DF-10.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_flood
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --release --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,logistics
```

### [RD-10] Weather damage, code done
- **Track:** C | **Wave:** 6 | **Status:** [OPEN] | **Depends On:** FA-1
- **Subsystem Scope:** `src/economy/logistics/road_condition.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/road_condition.rs` → `fn publish_road_condition_system(clock: Option<Res<crate::systems::sim_control::SimStepClock>>, directory: Option<Res<TransportEdgeDirectory>>, flood: Option<Res<crate::systems::water::FloodRouteBlockBook>>, blasts: Option<Res<crate::construction::BlastCraterBook>>, weather: ChunkMoisture, mut book: ResMut<RoadConditionBook>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare wet unpaved slowdown, flood damage and upgrade reset against route times. FA-1 supersedes the old paved exemption. Leave repair to D-7.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_condition::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [TY-3] Extend yards
- **Track:** C | **Wave:** 6 | **Status:** [PARTIAL] | **Depends On:** TY-2
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/site_staging.rs` → `fn grown_box(yard: (IVec2, IVec2), plan: &LotPlan) -> Option<(IVec2, IVec2)>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After TY-2 verify a flush same-span edge relevels the union. Other valid boxes create standalone TruckLot with own Gravel driveway.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_lot_that_squares
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

## Wave 7

Yards, rail blocks and visual checks

### [RL-2] Check rail blocks
- **Track:** C | **Wave:** 7 | **Status:** [OPEN] | **Depends On:** RL-10
- **Subsystem Scope:** `src/systems/navigation/rail_legs.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/navigation/rail_legs.rs`, `src/economy/logistics/rail_dispatch.rs` → `fn publish_rail_signal_frame_system(sim: Option<Res<crate::economy::logistics::orders::LogisticsOrderSimRes>>, book: Res<SiteRailLegBook>, mut frame: ResMut<crate::economy::logistics::rail_dispatch::RailSignalFrame>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-10 audit existing src/economy/logistics/rail_dispatch.rs reservations despite earlier “not started” handoff. Verify follower spacing, opposing holds, tail clearance and read-only signal frame against occupancy before double track.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [TY-1] Depot pads
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/site_staging.rs`, `src/presentation/truck_view.rs` → `fn attach_depot_yard_system(mut commands: Commands, depots: Query< (Entity, &crate::economy::logistics::orders::LogisticsOrderSite, Option<&crate::economy::logistics::orders::FactionSlot>, Option<&SiteStagingArea>), Without<SiteFootprint>, >, water: WaterTileProbe, network: Option<Res<CorridorNetwork>>, mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>, mut seen_revision: Local<Option<u64>>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Verify HQ pads clear junctions, Gravel driveway enters through link book, trips start and end inside the pad and src/presentation/truck_view.rs parks trucks in bays.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib yard_bays_fill_rows
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [TY-4] Capacity
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** TY-3
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/site_staging.rs`, `src/gui/hud/yard_card_section.rs`, `src/presentation/truck_view.rs` → `fn site_bays<'a>(yard: &DepotYard, lots: impl Iterator<Item = &'a DepotYard>) -> Vec<Vec2>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After TY-3 count touching bays in src/gui/hud/yard_card_section.rs and src/presentation/truck_view.rs. Overflow waits hidden in shed per 12-11 decision. Verify AI requests one side after 120 full steps.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_depot_parks_in_lots
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [TY-5] Works pads
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/yards.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/yards.rs` → `fn pad_tris(pad: &SiteStagingArea, flat: &mut FlatTris)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare works pad with TY-1. Capture gravel edge without bay markings. Keep pad geometry separate from parking capacity.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib yard_draws_slab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [SAVE-8] Save/load
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/io/save/post_load_rebuild.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/post_load_rebuild.rs`, `src/io/save/play_session.rs` → `pub fn rebuild_saved_cell_stand_row_derived(row: &mut SavedCellStandRow)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Cold-load a menu save starting with zero chunk entities. Verify restored chunks and overlays once creation completes. Requires a populated save and manual menu pass.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib post_load_rebuild
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [WATER-LAB] Recheck lake fill and river moats
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/water_lab/scene.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/water_lab/scene.rs`, `src/scenario/water_lab/recorder.rs` → `pub fn pin_water_lab_sources_system(state: Res<WaterLabScene>, mut field: ResMut<SurfaceWaterField>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare lake level and adjacent dry cells over time using `src/scenario/water_lab/recorder.rs`. Report persistent moats. Recheck `compacted_m` across save and reload before proposing any persistence change.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib breach_cuts_back_exactly_what_placing_raised_in_the_notch
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene waterlab --view voxel
```

### [LOD-HALO] Inspect plant LOD and selection feedback
- **Track:** C | **Wave:** 7 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/selection_halo.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/selection_halo.rs`, `src/render/world_map_vegetation_mesh.rs` → `fn push_outline(buf: &mut MeshBuf, field: &PixelWorldTerrainField, tiles: &[IVec2])`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Code landed December 4. Pan and zoom across vegetation tiers in `src/render/world_map_vegetation_mesh.rs`. Confirm stable silhouettes, one outline and no stale halo after deselection.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_ring_is_a_closed_band_fading_outward
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [SHORE] Inspect bank slopes after world generation
- **Track:** C | **Wave:** 7 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/terrain/generation/world_gen_dense_cache.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/terrain/generation/world_gen_dense_cache.rs` → `fn soften_water_banks(elevation: &mut [f32], classes: &[WaterClass], w: usize, h: usize)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Inspect a generated coast and river bank. Confirm a continuous ramp and intact bank above the bed. Record the seed, location and still.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib authored_channel_beds_keep_their_banks_above_the_channel
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual --view voxel --seed 77
```

### [FIRE-DIAL] Compare three woodland moisture plots
- **Track:** C | **Wave:** 7 | **Status:** [OPEN] | **Depends On:** DF-WATER
- **Subsystem Scope:** `src/systems/fire/cell_spread.rs` | **Edit Scope:** `src/systems/fire/cell_spread.rs`
- **Contract / Entry Points:** `src/systems/fire/cell_spread.rs` → `pub fn moisture_spread_mul(dest_moisture: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the three equal-density plots in `docs/TESTING.md` §3. After observing the dam, retune the production curve only if needed. Dry should spread, moderate should slow and moist should die out. Record all three outcomes.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib moisture_spread_mul_ranks_dam_flood_harness_bands
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [F7-F8] Review tray craft and Peek transitions
- **Track:** C | **Wave:** 7 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/context_tray.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/context_tray.rs`, `src/dev/plan_fire_mission_control_v1.md` → `pub fn on_tab_pressed(&mut self, tab: ContextTrayTab)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/dev/plan_fire_mission_control_v1.md`. Check opening, Peek, expand and return at each width. Record clipped labels or lost focus. Keep the review visual.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib context_tray_tab_peek_then_expand
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [RND-02] Verify culling while moving the camera
- **Track:** C | **Wave:** 7 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/render/world_map_vegetation_mesh.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/world_map_vegetation_mesh.rs` → `fn frustum_filter_veg_instances(instances: &[VegInstance], lod: VegLod, frustum: &crate::render::culling::FrustumPlanes) -> (Vec<VegInstance>, u32, u32)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Ledger adoption stands. Record matching vegetation views and submitted/visible counts across a pan. Include the DX-2 visual check. Keep RND-12 adopted.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pan_updates_frustum_counters_and_quads_without_resample_or_mesh
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 8

Clock and bounded subsystem work

### [PH-1] Unify simulation time
- **Track:** A | **Wave:** 8 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/systems/sim_control.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/sim_control.rs` → `fn advance_sim_step_clock(time: Option<Res<SimTimeMicros>>, mut clock: ResMut<SimStepClock>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** In `src/systems/sim_control.rs`, the listed function drives whole ticks. On 12-04 frame-slicing tests covered fixed steps, 0.2 s advection and steering, water backlog and folding beyond four substeps. Check fire folding when speed exceeds FPS. Capture seed 77 twice at 1× and 10× with matched simulation time. Compare burnt cells, water volumes and mover tiles. Set speed separately and retain each dump before the next run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_control
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77
```

### [TY-LOTS] Price lot materials and review freehand painting
- **Track:** B | **Wave:** 8 | **Status:** [OPEN] | **Depends On:** TY-2, TY-3
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `src/construction`
- **Contract / Entry Points:** `src/construction/site_staging.rs`, `src/construction/lots.rs` → `fn lay_lot_plans_system(mut commands: Commands, mut queue: ResMut<LotPlanQueue>, mut yards: Query<(Entity, &mut SiteStagingArea, &mut DepotYard)>, footprints: Query<&SiteFootprint>, pads: Query<&SiteStagingArea, Without<DepotYard>>, water: WaterTileProbe, network: Option<Res<CorridorNetwork>>, mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After TY-2/3 route gravel and concrete bills through works. Test shortages and single charge. Separately extend src/construction/lots.rs beyond boxes and x-only bays, testing footprint rejection and preview parity.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_staging::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [RL-1] Track count
- **Track:** B | **Wave:** 8 | **Status:** [PROPOSED] | **Depends On:** RL-2
- **Subsystem Scope:** `src/economy/logistics/rail_dispatch.rs` | **Edit Scope:** `src/economy/logistics`
- **Contract / Entry Points:** `src/economy/logistics/rail_dispatch.rs` → `fn from_points(points: &[Vec2], tile_m: f32, block_m: f32, tracks: &dyn Fn(IVec2, IVec2) -> u8) -> Self`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-2 verify one shared track vs two directional tracks with opposing trains. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [DX-3] GPU tree instances
- **Track:** B | **Wave:** 8 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/instance_cull.rs` | **Edit Scope:** `src/render`
- **Contract / Entry Points:** `src/render/pixel_world/instance_cull.rs`, `src/render/pixel_world/layers.rs`, `src/render/pipelines/gpu_frustum_cull.rs`, `src/render/pixel_world/measure.rs` → `fn overlaps_aabb(self, aabb_min: Vec2, aabb_max: Vec2) -> bool`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Move tree position, species, LOD and burn state into a GPU instance buffer at `src/render/pixel_world/layers.rs` (`sync_pixel_world_trees`). Share `src/render/pipelines/gpu_frustum_cull.rs` with the existing pass. Preserve `src/render/pixel_world/instance_cull.rs` semantics, the listed function. DX-2 already defaults culling on. Compare matching stills with camera motion and stand changes. Only stand changes should remesh. Record near-zero camera remesh time via `src/render/pixel_world/measure.rs` for RND-02.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::layers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [U-3] Render individual member bodies
- **Track:** B | **Wave:** 8 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/formation_view.rs` | **Edit Scope:** `src/presentation`
- **Contract / Entry Points:** `src/presentation/formation_view.rs`, `src/combat/formation_members.rs` → `fn member_facing(f: &Formation, m: &FormationMember) -> u8`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Map each `FormationMember` from `src/combat/formation_members.rs` to a family in `src/presentation/formation_view.rs`. Show posture, engagement and seeded losses from strength. Verify 2–4 appropriate bodies per DamFlood formation without fillers and a distant symbol fallback. Covers the MP-6 stand-in alongside U-5.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib formation_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [APS-V1] Complete family sheets
- **Track:** C | **Wave:** 8 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `assets/configs/vehicles/vehicle_family_spec_v1.json`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `assets/configs/vehicles/vehicle_family_spec_v1.json`, `tools/mcp/python/tests/test_vehicle_family_spec.py` → `fn load_vehicle_grammar_registry() -> VehicleGrammarRegistry`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Ural and bus are present. Civilian `night_e16` remains off-catalog. Reconcile `assets/configs/vehicles/vehicle_family_spec_v1.json` with `tools/mcp/python/tests/test_vehicle_family_spec.py` and verify loading via `src/presentation/vehicle_grammar/validate.rs`. Inspect promoted sheets in 2D without changing civilian art. Coordinate catalog writes with U-5. 2026-12-16: the spec names five military families (`mbt_01`, `ifv_01`, `spg_01`, `aa_01`, `recon_01`) that borrow Ural sheets under MP-6 in `gaps`. The test requires spec ⊆ catalog and that each stand-in borrows only pinned sheets. `test_vehicle_family_spec.py` + `test_vehicle_studio_panels.py` pass 27/27. Open: 2D sheet inspection.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib truck_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FEAT-13] Event log · S
- **Track:** B | **Wave:** 8 | **Status:** [OPEN] | **Depends On:** AD-6-8
- **Subsystem Scope:** `src/sim/effects/player_event_log.rs` | **Edit Scope:** `src/gui/hud`
- **Contract / Entry Points:** `src/sim/effects/player_event_log.rs`, `src/gui/hud/simulation_session.rs` → `fn format_player_event_tray_body(log: &PlayerEventLog) -> String`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Filter existing events by category. Send a pan request for a located row through the camera owner. Verify unlocated rows leave the view unchanged. Cover the AD-6/8 event-row follow-up. At accelerated speed, group repeated notices while retaining first cause, count, latest state and recovery time.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib effects::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 9

Active fields, vehicles and town display

### [PH-3] Process awake fields
- **Track:** A | **Wave:** 9 | **Status:** [OPEN] | **Depends On:** PH-1
- **Subsystem Scope:** `src/systems/water/sediment.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/water/sediment.rs`, `src/systems/fire/chunk_surface_fire.rs`, `src/systems/water/rain.rs`, `src/systems/navigation/offroad_speed.rs` → `fn cell_flow(field: &SurfaceWaterField, x: usize, z: usize) -> (f32, f32, f32)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Limit `src/systems/fire/chunk_surface_fire.rs` to awake chunks plus a ring. Restrict `src/systems/water/sediment.rs` to active wet tiles. Budget `src/systems/water/rain.rs` and refresh only dirty chunks in `src/systems/navigation/offroad_speed.rs`. Compare idle cost at 512² and 2048² with equal awake work. Require flat cost.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib systems::water::sediment
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RL-3] Passing loops
- **Track:** B | **Wave:** 9 | **Status:** [PROPOSED] | **Depends On:** RL-1
- **Subsystem Scope:** `src/economy/logistics/rail_dispatch.rs` | **Edit Scope:** `src/economy/logistics`
- **Contract / Entry Points:** `src/economy/logistics/rail_dispatch.rs` → `fn from_points(points: &[Vec2], tile_m: f32, block_m: f32, tracks: &dyn Fn(IVec2, IVec2) -> u8) -> Self`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-1 prove two opposing trains meet inside a loop and both clear the single-track section. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [DX-4] Kinematic debris
- **Track:** B | **Wave:** 9 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/rubble.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/rubble.rs`, `src/render/pixel_world/field.rs` → `fn tile_chunks(t: IVec2, loose_m: f32) -> Vec<Chunk>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/render/pixel_world/rubble.rs` and `PixelWorldTerrainField` in `src/render/pixel_world/field.rs`. On blast or fire collapse, seed debris by site, vary it by material and footprint, bounce under gravity and settle within 4 s. Fade into the authoritative heap. Capture both causes, demonstrate a bounded live count under repeated collapse and compare unchanged simulation counts. VD-3 is optional.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::rubble
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [U-4] Show vehicle socket states
- **Track:** B | **Wave:** 9 | **Status:** [OPEN] | **Depends On:** U-3
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `src/presentation`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `src/presentation/truck_view.rs`, `src/presentation/formation_view.rs` → `fn validate_vehicle_grammar(grammar: &VehicleGrammar) -> Result<(), String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Read sockets via `src/presentation/vehicle_grammar/validate.rs`. Update `src/presentation/truck_view.rs` and `src/presentation/formation_view.rs` for load, night lights, scorch, attached fire and temporary wrecks. Capture both vehicle classes through damage, burning, wreck and cleanup. Reuse fire particles and remove duplicate wreck sprites.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib required_sockets_present_on_all_families
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [U-5] Bake selected 2D views
- **Track:** B | **Wave:** 9 | **Status:** [OPEN] | **Depends On:** APS-V1
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `assets/configs/vehicles`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `assets/configs/vehicles/vehicle_family_spec_v1.json` → `fn load_vehicle_grammar_from_path(path: &Path) -> Result<VehicleGrammar, String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Audit existing Ural and bus sheets before filling missing states. Bake five military sheets from grammar via ortho or Blender. Record source and seed in `assets/configs/vehicles/vehicle_family_spec_v1.json`. Check `src/presentation/vehicle_grammar/validate.rs`. Verify actual 2D sheets and unchanged handmade civilian art.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ship_grammars_load_without_errors
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TOWN-9] Town growth
- **Track:** C | **Wave:** 9 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/settlement/growth.rs` | **Edit Scope:** `src/gui/construction_growth_inspector.rs`
- **Contract / Entry Points:** `src/strategic/settlement/growth.rs`, `src/gui/construction_growth_inspector.rs` → `pub fn growth_proposal_tick_system(district_book: Res<DistrictBook>, pressure_book: Res<DevelopmentPressureBook>, saturation_book: Res<MarketSaturationBook>, mut queue: ResMut<GrowthProposalQueue>)`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Expose independent Pr/Pc/Pi pressure toggles from existing district data. Confirm each layer and reset visually. See [the original growth plan](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_organic_growth_exec_001_v1.md).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 10

Water, junctions and studio tools

### [PH-4] Step water per island
- **Track:** A | **Wave:** 10 | **Status:** [OPEN] | **Depends On:** PH-1
- **Subsystem Scope:** `src/systems/water/step_kernel.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/water/step_kernel.rs`, `src/systems/water/solver_tick.rs` → `fn wave_substeps(dx_m: f32, h_max_m: f32, dt_s: f32) -> u32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/systems/water/step_kernel.rs` per awake island in `src/systems/water/solver_tick.rs`. Bound face steps by both sides. Accumulate fine flux, apply once per coarse step. Require volume error below 1e-4 and no seam oscillation for one simulated hour between deep and shallow islands. Preserve DF-10 scores and lower full-reservoir solver time.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib water::step_kernel
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RL-4] Interlocking
- **Track:** A | **Wave:** 10 | **Status:** [PROPOSED] | **Depends On:** RL-3
- **Subsystem Scope:** `src/construction/network_junction.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/network_junction.rs` → `fn plan_joins(existing: &[ExistingSpanRef], head: BuildSiteTile, tail: BuildSiteTile, new_class: NewLineClass) -> Vec<PlannedJoin>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-3 check route locks exclude conflicting moves until the tail clears. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib network_junction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [ROAD-MESH] Inspect road mesh v2
- **Track:** B | **Wave:** 10 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/road_mesh.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/road_mesh.rs`, `src/construction/road_look.rs` → `fn joins(paths: &[PathLineRequest], xy: impl Fn(Vec3) -> Vec2) -> Joins`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check existing mitres and tee pads on bends. Capture continuous markings, shoulders, rail crossings and bridge transitions. Keep src/construction/road_look.rs widths authoritative and leave grading untouched.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_mesh::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [APS-S1] Review promotion gates
- **Track:** B | **Wave:** 10 | **Status:** [REVIEW] | **Depends On:** APS-V1
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/presentation/truck_view.rs`, `tools/mcp/art_pipeline_suite/vehicle_families_panel.py`, `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` → `fn point_on_route(route: &[Vec2], along_m: f32) -> Option<(Vec2, Vec2)>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The Families and Workspace shell exists. Refine job status, massing QC and the dashboard vehicle row in `tools/mcp/art_pipeline_suite/vehicle_families_panel.py` and `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` (both `def refresh(self) -> None`). Obtain designer sign-off. Check downstream truck placement in `src/presentation/truck_view.rs`. 2026-12-16: headless helpers cover family stage, job status, massing QC against grammar metres and a dashboard row. The Families tree shows kind, engine status and authored states. Open: designer sign-off on copy and layout.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib truck_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FEAT-11] Blocked hauls · S–M
- **Track:** C | **Wave:** 10 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/runbook_rounds.rs` | **Edit Scope:** `src/gui/hud/simulation_session.rs`
- **Contract / Entry Points:** `src/strategic/runbook_rounds.rs`, `src/gui/hud/simulation_session.rs` → `fn reroute_recommended(route_congestion: f32, edge_damage: f32) -> bool`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Surface the blocking location from logistics and show reroute_recommended only when the existing predicate agrees. Compare a brief peak, persistent saturation and recovery using published queue and delivery figures. A shutdown can empty a queue without restoring service. Clear the prompt on confirmed recovery. Report unavailable data. See [control versus entropy](plan_program_sequence_v1.md#control-versus-entropy).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib runbook_rounds
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [PG-6] Verify transformer damage and district preview
- **Track:** A | **Wave:** 10 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/power_lines/node_damage.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/power_lines/node_damage.rs`, `src/construction/power_lines/cut_input.rs` → `pub fn knockout_preview_message(kind: PowerNodeKind, offline: u32) -> String`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Follow plan_power_grid_v2.md. Recheck transformer fire damage over time and show the affected district name in the knockout preview. Confirm preview leaves state unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib node_damage
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 11

Attention, queue measurements and presets

### [PH-6] Apply field attention tiers
- **Track:** A | **Wave:** 11 | **Status:** [OPEN] | **Depends On:** PH-3, PH-4
- **Subsystem Scope:** `src/systems/sim_attention.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/sim_attention.rs` → `fn tier_for_chunk(&self, coord: IVec2) -> AttentionTier`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/systems/sim_attention.rs` for full-rate focus, distant 2×2 water and slower fire. Promote before incoming events, use hysteresis and PH-4 seams, and split volume by bed height on refinement. Move a far flood into focus alongside near fire. Require volume error below 1e-4, no visible ring and the plan’s p95 target.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_attention
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RL-5] Yard limits
- **Track:** B | **Wave:** 11 | **Status:** [PROPOSED] | **Depends On:** RL-4
- **Subsystem Scope:** `src/dev/sim_run_dump_rail.rs` | **Edit Scope:** `src/dev/sim_run_dump_rail.rs`
- **Contract / Entry Points:** `src/dev/sim_run_dump_rail.rs` → `fn sample(&mut self, tick: u64, sim: &LogisticsOrderSim, leg_m: &dyn Fn(SiteId, SiteId) -> Option<f32>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-4, measure platform queue and crane-limited transfer rate against yard capacity. Limit this slice to evidence. A new capacity model needs architecture review. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_series_tracks_trains
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [APS-S2] Refine the Studio workspace
- **Track:** B | **Wave:** 11 | **Status:** [REVIEW] | **Depends On:** APS-S1
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` → `fn validate_vehicle_grammar(grammar: &VehicleGrammar) -> Result<(), String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Expose tag vocabulary, generation history and promotion checks in `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` (`VehicleWorkspacePanel`). Walk one rejected and one valid family through the UX rubric. Verify the consumer in `src/presentation/vehicle_grammar/validate.rs` sees only promoted content. 2026-12-16: the workspace shows artist tag vocabulary, generation history, ten promotion checks (Blocked, Promoted with gaps, Promoted) and game-read notes. Tests walk `civ_truck_01` to Promoted and `mbt_01` to Blocked. Open: operator rubric walk. Blocked stand-ins remain in the engine catalog by design.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RPC-3-001] Separate fallback raster responsibilities
- **Track:** B | **Wave:** 11 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/tile_world_fallback.rs` | **Edit Scope:** `src/render`
- **Contract / Entry Points:** `src/render/tile_world_fallback.rs`, `src/render/tile_world_fallback_atlas.rs`, `src/render/tile_world_fallback_minimap.rs` → `pub fn resize_for_world(&mut self, tex_w: u32, tex_h: u32)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check remaining responsibilities beside `src/render/tile_world_fallback_atlas.rs` and `src/render/tile_world_fallback_minimap.rs`. Move only cohesive helpers. Preserve dirty-region budget and minimap parity. RPC-3-003 is closed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib tile_world_fallback::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FEAT-8] Blueprint presets · S–M
- **Track:** B | **Wave:** 11 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/blueprint_preset.rs` | **Edit Scope:** `src/gui`
- **Contract / Entry Points:** `src/construction/blueprint_preset.rs`, `src/construction/pending_construction.rs`, `src/gui/hud/context_tray.rs` → `fn pending_entry_from_preset(entry: &BlueprintPresetEntryR8) -> PendingBuildBlueprint` · `pub fn on_tab_pressed(&mut self, tab: ContextTrayTab)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the preset store for capture and browse. Apply through construction execution only. Verify cancel changes nothing and apply happens once. Keep the store and execute queue read-only from the UI except for submitting intent.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib blueprint_preset
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 12

Terrain, rail and vehicle tooling

### [WS-1] Make chunks authoritative
- **Track:** A | **Wave:** 12 | **Status:** [OPEN] | **Depends On:** PH-1
- **Subsystem Scope:** `src/terrain/world_map_scale.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/terrain/world_map_scale.rs`, `src/terrain/generation/world_generator_enhanced.rs` → `fn tiles_per_axis(self) -> u32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Retire play and generation use of `PerTileEntities` in `src/terrain/world_map_scale.rs` (`TerrainFieldStorage`, extent helper the listed function) and `src/terrain/generation/world_generator_enhanced.rs`. Migrate consumers that scan tile entities. Count zero such entities through generation and play at 1248².

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib world_map_scale
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene bigmap
```

### [RL-6] Train dynamics
- **Track:** B | **Wave:** 12 | **Status:** [PROPOSED] | **Depends On:** RL-5
- **Subsystem Scope:** `src/systems/navigation/rail_legs.rs` | **Edit Scope:** `src/systems/navigation`
- **Contract / Entry Points:** `src/systems/navigation/rail_legs.rs` → `fn plan_rail_legs_system(registry: Option<Res<LogisticsSiteRegistry>>, roads: TruckRoadNetwork, clock: Option<Res<SimStepClock>>, mut book: ResMut<SiteRailLegBook>, mut last: Local<Option<(u64, u64)>>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-5 compare braking, acceleration and gradient response for loaded and empty trains. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [RL-8] Look
- **Track:** B | **Wave:** 12 | **Status:** [PROPOSED] | **Depends On:** RL-2
- **Subsystem Scope:** `src/systems/navigation/rail_legs.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/systems/navigation/rail_legs.rs`, `src/render/pixel_world/road_mesh.rs` → `fn publish_rail_signal_frame_system(sim: Option<Res<crate::economy::logistics::orders::LogisticsOrderSimRes>>, book: Res<SiteRailLegBook>, mut frame: ResMut<crate::economy::logistics::rail_dispatch::RailSignalFrame>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-2 compare signal aspects, switches and spacing to frame snapshots in src/render/pixel_world/road_mesh.rs. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_mesh::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [U-6] Build the Blender vehicle module
- **Track:** B | **Wave:** 12 | **Status:** [OPEN] | **Depends On:** U-5
- **Subsystem Scope:** `src/presentation/vehicle_grammar/mod.rs` | **Edit Scope:** `tools/mcp`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/mod.rs`, `tools/mcp/python/rust_engine_mcp/server.py`, `tools/mcp/schemas/vehicle_grammar_v1.schema.json` → `fn load_vehicle_grammar_registry_system(mut res: ResMut<VehicleGrammarRegistryRes>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Add seeded `module_vehicle` through `tools/mcp/python/rust_engine_mcp/server.py` using `tools/mcp/schemas/vehicle_grammar_v1.schema.json`. Headless Blender was reported ready 12-01. Validate GLB bounds, materials and sockets before promotion. Verify matching ground contact and voxel fallback through `src/presentation/vehicle_grammar/mod.rs`.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib required_sockets_present_on_all_families
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FEAT-9] Streetscape palettes · S–M
- **Track:** B | **Wave:** 12 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/palette_catalog.rs` | **Edit Scope:** `src/construction/procedural`
- **Contract / Entry Points:** `src/construction/procedural/palette_catalog.rs`, `src/construction/procedural/tile_variant_resolver.rs` → `pub fn init_palette_catalog_registry(mut commands: Commands)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check registry loading before wiring `__pal_` variants. Verify deterministic choices and missing-palette fallback.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib palette_catalog
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 13

Residency, species and street edges

### [WS-2] Page resident fields
- **Track:** A | **Wave:** 13 | **Status:** [OPEN] | **Depends On:** WS-1, PH-3
- **Subsystem Scope:** `src/io/streaming/residency.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/io/streaming/residency.rs` → `fn chunk_window_coords(focus: IVec2, radius: i32) -> Vec<IVec2>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Build one residency authority around `src/io/streaming/residency.rs`. Page water, ground deltas, travel cost and terrain cache. Retain edits across eviction. At 3424² check memory follows the resident window and revisiting restores edits.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib streaming::residency
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [RL-7] Electrification
- **Track:** A | **Wave:** 13 | **Status:** [PROPOSED] | **Depends On:** RL-6, PG-20
- **Subsystem Scope:** `src/systems/navigation/rail_legs.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/navigation/rail_legs.rs` → `fn plan_rail_legs_system(registry: Option<Res<LogisticsSiteRegistry>>, roads: TruckRoadNetwork, clock: Option<Res<SimStepClock>>, mut book: ResMut<SiteRailLegBook>, mut last: Local<Option<(u64, u64)>>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-6 and power adoption verify catenary load reaches the supplying island and loss of service affects electric trains. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [FEAT-14] Tree species · M
- **Track:** A | **Wave:** 13 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/vegetation_species.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/vegetation_species.rs`, `src/terrain/fire/fuel.rs` → `pub fn species_noise_seed(authoring: u32, world: u64) -> u32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Reproduce the seed defect first. Verify reproducible species and fuel mapping from shared simulation inputs without reading the renderer back.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vegetation_species
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [FEAT-18] Street furniture · M
- **Track:** B | **Wave:** 13 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/edge_adjacency.rs` | **Edit Scope:** `src/construction/procedural`
- **Contract / Entry Points:** `src/construction/procedural/edge_adjacency.rs`, `src/construction/procedural/palette_catalog.rs` → `fn check_footprint_adjacency(grid: &FootprintGrid) -> Vec<AdjacencyViolation>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check edge() availability against block footprints. Place fences, trees and lamps along eligible edges. Verify shared edges produce no duplicates.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib edge_adjacency
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 14

Generation and shared fields

### [WS-3] Generate chunks lazily
- **Track:** A | **Wave:** 14 | **Status:** [OPEN] | **Depends On:** WS-2
- **Subsystem Scope:** `src/terrain/generation/chunk_worldgen_scheduler.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/terrain/generation/chunk_worldgen_scheduler.rs` → `fn pop_job(&mut self) -> Option<ChunkGenJob>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/terrain/generation/chunk_worldgen_scheduler.rs` with a coarse river, road and settlement plan. Hash early and late generation of the same seeded chunk and check rivers and roads join across edges.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib chunk_worldgen_scheduler
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [RL-9] AI upgrades
- **Track:** B | **Wave:** 14 | **Status:** [PROPOSED] | **Depends On:** RL-7
- **Subsystem Scope:** `src/ai/faction/infrastructure.rs` | **Edit Scope:** `src/ai/faction`
- **Contract / Entry Points:** `src/ai/faction/infrastructure.rs` → `fn plan_infrastructure(v: &InfraView, t: &AiRoadTuning, rail_reach: f32, rail_min_tiles: f32) -> Option<InfraAction>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-7 check loops before double tracking and platform additions under persistent queue pressure. Verify owner billing. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rubble_first_then
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [FEAT-5] Visibility display · M–L
- **Track:** A | **Wave:** 14 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/minimap_compositor/state.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/minimap_compositor/state.rs`, `src/gui/hud/minimap_markers.rs` → `pub fn minimap_terrain_source_bind(terrain: &Handle<Image>, bake_handle: Option<&Handle<Image>>) -> MinimapTerrainSourceBind`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use visible and explored data for tray flags once the owning simulation publishes it. Verify display transitions and absence of synthetic data.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap_compositor
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [FEAT-6] Contamination · M–L
- **Track:** A | **Wave:** 14 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/systems/atmosphere/update.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/atmosphere/update.rs`, `src/strategic/settlement/growth.rs` → `pub(crate) fn mean_f32_slice(values: &[f32]) -> f32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Identify the field owner before adding spread and decay. Verify health and growth readers and a read-only overlay agree over time.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib atmosphere::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 15

Overview, persistence and utilities

### [WS-4] Draw the overview
- **Track:** A | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** WS-3
- **Subsystem Scope:** `src/gui/hud/minimap_window.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/hud/minimap_window.rs` → `fn minimap_image_transform(rotation: f32) -> UiTransform`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Publish coarse world data for far terrain, strategic AI and the minimap. Preserve `src/gui/hud/minimap_window.rs` as a consumer. Verify full 3424² coverage and matching far views while detail pages remain unloaded.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap_window
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [WS-5] Save chunk deltas
- **Track:** A | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** WS-2
- **Subsystem Scope:** `src/io/save/pipeline.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/io/save/pipeline.rs` → `fn chunk_artifact_path(bundle_dir: &Path, chunk: IVec2) -> PathBuf`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Extend `src/io/save/pipeline.rs` to persist the overview and touched deltas. Page on demand after load. Compare a few edits with many at 3424², measure load time and verify revisited state. Save growth should follow edits.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib save::pipeline
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [WS-8] Scale atmosphere coverage
- **Track:** A | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** WS-2
- **Subsystem Scope:** `src/substrate/atmosphere/mod.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/substrate/atmosphere/mod.rs` → `fn clipmap_l0_smoke_max(stack: &AtmosphereClipmapStack) -> f32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Extend `src/substrate/atmosphere/mod.rs` (`AtmosphereClipmapStack`, the listed function) with coarse world coverage and a moving fine level at max size. Existing 4096-tile coverage fits base and large. Verify continuity at both ends of 6240².

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib clipmap_levels_initialized
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [MAP-7] Minimap data
- **Track:** C | **Wave:** 15 | **Status:** [PARTIAL] | **Depends On:** FEAT-5
- **Subsystem Scope:** `src/gui/hud/minimap_markers.rs` | **Edit Scope:** `src/gui/hud/minimap_markers.rs`
- **Contract / Entry Points:** `src/gui/hud/minimap_markers.rs`, `src/render/minimap_compositor/composite.rs` → `fn marker_colour(kind: MinimapMarkerKind) -> Color`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The old seed_minimap_m3_fow_ew_witness symbol is absent from src. Trace real snapshot consumption and verify empty input shows no invented markers.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap_markers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [FEAT-15] Water utilities · L
- **Track:** A | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/infrastructure/utility/graph.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/infrastructure/utility/graph.rs`, `src/infrastructure/utility/activation_link.rs` → `pub fn node_position_for_key(key: &str, index: usize) -> Vec2`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Start with utility authoring and solver ownership. Test disconnected and restored service at the activation gate. Verify the tool and overlay agree.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib utility::graph
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 16

World consumers and power sample

### [WS-6] Page the terrain bake
- **Track:** A | **Wave:** 16 | **Status:** [OPEN] | **Depends On:** WS-4
- **Subsystem Scope:** `src/render/pixel_world/water_gpu.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/water_gpu.rs` → `fn texel_surface(t: SheetTexel, height_scale: f32) -> Option<f32>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Page the near-camera bake and GPU fire and water fields. Preserve surface sampling in `src/render/pixel_world/water_gpu.rs`. Record bounded GPU memory and clean far-corner stills at 6240². Add origin shifting only for measured jitter.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sheet_and_minimap_share_the_wet_depth
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [WS-7] Route across world regions
- **Track:** A | **Wave:** 16 | **Status:** [OPEN] | **Depends On:** WS-2, WS-4
- **Subsystem Scope:** `src/systems/navigation/offroad_speed.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/navigation/offroad_speed.rs` → `fn ground_scar_speed_mul(delta_m: f32, t: &OffroadTuning) -> f32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Route logistics over chunk portals and refine locally using lazy `OffroadSpeedField` in `src/systems/navigation/offroad_speed.rs`. Time cross-world queries at 3424² and 6240². Require bounded work without whole-map rebuilds.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib offroad_speed
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [FEAT-16] Relations R1–R5 · L
- **Track:** A | **Wave:** 16 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/relations/book.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/relations/book.rs`, `src/io/save/faction_relations_overlay.rs` → `pub fn relation(&self, from: u8, to: u8) -> DirectedRelation`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Preserve adopted R0 and its three-faction save round trip. Review R1 access, R2 events, R3 status, R4 diplomacy and R5 player card in plan_faction_relations_v1.md order. R5 requires operator review. Require a contract for changes to shared relation state and save compatibility.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib relations::book
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FEAT-17] Smoke ES-4 · M
- **Track:** B | **Wave:** 16 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/extraction/smoke_visual_extract.rs` | **Edit Scope:** `src/render`
- **Contract / Entry Points:** `src/render/extraction/smoke_visual_extract.rs`, `src/systems/fire/chunk_smoke_field.rs` → `pub fn build_smoke_visual_extract(coherence: Option<Res<crate::render::FireExtractDiagnostics>>, smoke: Res<SimChunkSmokeVisualExtract>, mut witness: ResMut<SmokeVisualBridgeStats>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the existing GPU fire visual input for the column pass. Verify columns appear with active smoke and disappear on clear without duplicate extraction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib smoke_visual_extract
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [PG-SAMPLE] Make the sample grid playable
- **Track:** A | **Wave:** 16 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/entities/production/power/sample_grid_tests.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/entities/production/power/sample_grid_tests.rs`, `assets/scenarios/tests/power_grid_sample_v1.ron`, `src/scenario/hookup_grid.rs`, `src/construction/power_lines/repair.rs` → `fn load_grid() -> SampleGrid`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The RON at `assets/scenarios/tests/power_grid_sample_v1.ron` is a test fixture. Route playable placement through `src/scenario/hookup_grid.rs` and normal restoration through `src/construction/power_lines/repair.rs`. Confirm loss and recovery in play. Dam is only a regression check until the playable scenario exists.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sample_grid_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 17

Scale gate and plan reviews

### [WS-9] Validate the 6240² map
- **Track:** C | **Wave:** 17 | **Status:** [OPEN] | **Depends On:** WS-3, WS-4, WS-5, WS-6, WS-7, WS-8
- **Subsystem Scope:** `src/engine/launch_args.rs` | **Edit Scope:** `src/engine/test_harness.rs`
- **Contract / Entry Points:** `src/engine/launch_args.rs`, `src/engine/test_harness.rs` → `pub const fn stress_map_tiles(self) -> Option<u32>`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Extend `src/engine/test_harness.rs` with a max-size fixture and check launch routing in `src/engine/launch_args.rs`. Existing bigmap and hugemap reach 1248² and 3424² only. Establish the 6240² scenario before max validation. Run multiple fronts, save/load and end-to-end camera travel against WS-0 memory, frame and load budgets.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stress_map_params_match_ws0_extents
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [REV-WATER] Review water W3 and trees T1
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/systems/water/visual_frame.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/water/visual_frame.rs`, `src/render/vegetation_species.rs` → `pub fn publish_surface_water_visual_frame_system(field: Res<SurfaceWaterField>, mut frame: ResMut<SurfaceWaterVisualFrame>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Review a single water appearance and live trees visually. Keep both grades separate. Review plan_close_voxel_water_v1.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib water::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [REV-STAND] Recheck stand persistence
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** SAVE-8
- **Subsystem Scope:** `src/io/save/stand_overlay.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/stand_overlay.rs`, `src/io/save/pipeline.rs` → `pub fn apply_chunk_cell_stand(snapshot: &ChunkCellStandSnapshot, world: &mut World)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Recheck the old unsaved ChunkCellStand claim. Pipeline registers write and hydration. Confirm roundtrip_preserves_burnt_clock and a cold reload before updating status. Review plan_drone_subsystem_fit_v1.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stand_overlay
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-SENSORY] Review sensory feedback
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/visual_asm.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/presentation/visual_asm.rs`, `src/sim/effects/player_event_log.rs` → `pub fn tick_visual_action_age(time: Res<Time>, mut q: Query<&mut VisualActionState>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Audit audio, VisualActionState and visual effects separately. Follow [the five feedback cycles](plan_program_sequence_v1.md#increasing-feedback-cycles) from input through long-term recovery at 1× and accelerated speed. Compare FB-2 activity cues with production and actual deliveries. Recheck with audio muted and motion reduced. Record unavailable states as gaps.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib visual_asm
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-FRONT] Recheck front presentation
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/gui/front_controls.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/front_controls.rs`, `src/strategic/frontline.rs` → `fn tile_center(t: IVec2) -> Vec2`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Re-grade plan_front_combat_v1.md separately from [the contested-front proposal](plan_military_presentation_v1.md#reading-a-contested-front). Review saturation, current and stale reconnaissance, confirmed disabled versus unknown radar and jammer status, Hunter role identity and personnel movement acknowledgements. Check that hidden state never leaks through animation. Keep completed MP phases closed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib front_controls
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-DAMAGE] Review destruction and GPU presentation
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/construction/destruction.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/destruction.rs`, `src/render/extraction/sim_visual_extract.rs` → `pub fn leaves_wreckage(&self) -> bool`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Live visual review only. Record discrepancies between visible damage and the published state. Review plan_destruction_presentation_v1.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::destruction
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-IO] Resolve notation decisions
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/io/save/wire_format.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/wire_format.rs`, `src/io/save/pipeline.rs` → `fn active_save_wire_format() -> SaveWireFormat`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator decides the outstanding call list. Keep notation changes pending that decision. Review plan_io_notation_upgrade_v1.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib wire_format
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-WSS] Reassess legacy water plans
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/substrate/hydrology/background_tick.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/substrate/hydrology/background_tick.rs`, `src/systems/water/solver_tick.rs` → `pub fn hydrology_background_tick_system(base: Res<State<BaseState>>, mut registry: ResMut<WorldSubstrateRegistry>, mut tick: ResMut<HydrologyTickState>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Likely obsolete. Compare plan_wss_hydro_runtime_exec_001_v1.md and plan_wss_active_chunk_001_v1.md with current owners before retiring either.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib hydrology::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [REV-PERF] Measure release frame time
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/render/probes/frame_perf.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/probes/frame_perf.rs`, `src/lib.rs` → `pub fn stamp_frame_wall_pre_egui(mut wall: ResMut<FrameWallClock>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** One 60 s release visual run without RASTER_* overrides. Verify measured frame p95 < 33 ms. A timeout or absent measurement is inconclusive. Review plan_visual_perf_production_exec_001_v1.md. Keep the release gate separate from the S7 budget.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_perf
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual --release --min-secs 60 --ticks 0
```

### [REV-ART] Audit June–September art runs
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/tile_atlas_index.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/procedural/tile_atlas_index.rs`, `src/construction/procedural/load.rs` → `pub fn init_tile_atlas_registry(mut commands: Commands)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Inventory dated executions under plan_art_pipeline_suite_exec_v1.md and plan_designer_mcp_art_toolchain_exec_001_v1.md. Review once per execution. Engine checks only cover asset consumption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib tile_atlas_index
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 18

Proposals, operator checks and baseline

### [DR-7] Review the shared simulation boundary
- **Track:** A | **Wave:** 18 | **Status:** [PLANNING] | **Depends On:** DR-4
- **Subsystem Scope:** `src/combat/air_vehicle_catalog.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/air_vehicle_catalog.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn get(&self, id: &str) -> Option<&AirVehicleDef>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Document current producer and consumer ownership before opening a coding slice. Preserve the DR-7 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib air_vehicle_catalog::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [LV-GRADE] Plan LV service and full-width slopes
- **Track:** A | **Wave:** 18 | **Status:** [PLANNING] | **Depends On:** None
- **Subsystem Scope:** `src/construction/power_lines/service_drop.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/power_lines/service_drop.rs`, `src/construction/corridor_grading.rs` → `fn plan_service_drop(lo: Vec2, hi: Vec2, graph: &UtilityGraph) -> ServiceDropPlan`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Attach one roads card before new code. [Handoff](handoff/roads_lv_grading.md) records f431816a and existing src/construction/corridor_grading.rs. Verify nearest compatible LV within 500 m via owner commit, no MV shortcut. Reuse congestion evidence for shoulders, cut 1V:1.5H and fill 1V:2H.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib service_drop::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [SHIP] Review shipping, barges and ports
- **Track:** A | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/intermodal.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/intermodal.rs` → `fn plan_intermodal_system(clock: Option<Res<SimStepClock>>, snapshot: Option<Res<LogisticsOrdersSnapshotRes>>, rail: Option<Res<SiteRailLegBook>>, mut book: ResMut<IntermodalBook>, mut requests: MessageWriter<LogisticsOrderRequest>, mut last: Local<u64>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Planner must adopt [shipping plan](plan_shipping_v1.md) and write SH-1 card before code. Existing rail adapter is a regression reference. Specify depth graph hysteresis, waterways dump and draft chart. Fixture connects reservoir and river at full pool then splits at drawdown before ports or barges.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib intermodal::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [D-7] Define rubble removal and repair billing
- **Track:** A | **Wave:** 18 | **Status:** [DEFERRED] | **Depends On:** None
- **Subsystem Scope:** `src/construction/rubble.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/rubble.rs`, `src/dev/plan_voxel_damage_v2.md` → `pub fn rubble_heap_op(tiles: &[IVec2], height_m: f32, material: SiteMaterial) -> Option<GroundDeformOp>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Add a proposal to `src/dev/plan_voxel_damage_v2.md` covering labour, clearance and rebuild via construction. Include the residual free bridge repair when a works bill is absent. Require adoption before coding and prove one charge per job.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib destroyed_standing_site_heaps_rubble_once
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-GRAM-P3-002] Refresh stale placement examples
- **Track:** C | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/gui/map_tile_atlas_stamp.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/map_tile_atlas_stamp.rs`, `tools/mcp/python/rust_engine_mcp/assembly.py`, `tools/mcp/schemas/assembly_graph_node_v1.schema.json` → `pub fn variant_key_for_site_phase(phase: SiteConstructionPhase) -> &'static str`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** `placement_rule_id` already landed in `tools/mcp/python/rust_engine_mcp/assembly.py` and `tools/mcp/schemas/assembly_graph_node_v1.schema.json`. Inspect sample snapshots and Studio copy. Refresh only stale examples and verify IDs survive regeneration. Engine checks cover consumption only. 2026-12-16: 10 example snapshots lacked IDs on all 301 placements. `assembly.placement_rule_id` now replaces the two duplicated inline blocks. `backfill_placement_rule_ids` added only the missing field. `test_placement_rule_backfill.py` shows a backfill equals a fresh grammar generate and that no example is stale. Studio UI has no stale copy. `variant_key_switches_on_abandoned` passed. Ready for the done log once the integrator agrees.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib variant_key_switches_on_abandoned
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-PROMO-LIGHT] Verify supply-scaled window light in play
- **Track:** C | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** PG-17
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs`, `src/render/pixel_world/layers.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Promoted from [Studio review §7](../../docs/artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). Window strips scale with supply: served 1.0, short 0.35, shed or disconnected dark. Strips sit on surviving exterior faces. 2026-12-16: `power_lights::` passed 14/14 on the working tree. Still open: one night still at the overload stage showing served, short and shed buildings side by side. Record whether 35% reads as a shortage at play zoom. Studio tests pin the same 35% value. 2026-12-16 run (`debug_runs/rounds/20261216_215311_debug_*`): the frame-1800 still shows Day 1 00:09 under daylight, grid 85% and a substation offline with no load. It is before the dam operates (S4 at tick ~11,500) and shows no served, short and shed row. Retake later in the run at night.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
```

### [APS-PROMO-MASK] Define the studio bay-mask adapter
- **Track:** A | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** PG-17
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs`, `src/render/pixel_world/power_lights.rs` → `fn build_site(` · `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Design gate. Attach to `RepresentationResult` and the existing site mesh. No parallel extraction and no second light writer. Presentation only.
- **Acceptance & Verification Gate:** Studio exports `building_bays.json` (`artist_bays_v1`) with three emission lookups indexed by bay, face and floor. The engine draws proxy strips. Define the loader, the local-to-site rotation, the fallback when no package exists and which system owns the lookup. Name the B slice and its test. Trade-off and play check: lit windows follow the real facade without hiding damage.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-PROMO-DOOR] Reserve multi-bay entrances from studio door spans
- **Track:** A | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/footprint_grid.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/procedural/footprint_grid.rs` → `pub fn street_facing_door_column(`
- **Hard Constraints (Bevy 0.20):** Design gate. Construction stays in its single execute funnel. Preview never mutates gameplay.
- **Acceptance & Verification Gate:** Studio `entrance_review` reports the indexed door span and blocked bays. The engine picks one street door column. Reuse the APS-PROMO-MASK adapter. Define how a painted multi-bay entrance reserves its span and resolves competing openings. Check frontage and circulation against [urban rooms](plan_town_growth_v1.md#urban-rooms). Play check: the entrance faces the street at the painted span.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::procedural::footprint_grid::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-PROMO-GRAM] Check grammar variety at play zoom
- **Track:** C | **Wave:** 18 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/assembly_snapshot.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/procedural/assembly_snapshot.rs` → `pub fn grammar_rule_chain_snapshot(result: &GrammarGenerateResult) -> AssemblyGrammarRuleChain`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The grammar set reports tier G4. Capture two districts and count the distinct rule chains, then note which differences a player can see at play zoom. Each visible difference stays. Each invisible one is a candidate for a stronger silhouette, roof or entrance cue. Record one promote or keep decision per rule in Studio review §7. 2026-12-16: `python -m rust_engine_mcp.cli grammar-variety` sweeps every archetype and district over 24 seeds. It reads the grid unit, floor height and footprint shapes from engine source. It finds 41 distinct rule chains over 120 buildings, and 23 of 24 massing pairs differ in footprint, size or height. Play extraction takes only the footprint from the grammar and resolves the roof from the style pack's base slot, so grammar roofs do not reach play. Only IndustrialWarehouse has catalog buildings. CivicBlock roof slots `roof_flat_parapet` and `roof_terrace` are not slots in `style_colonial` or `style_victorian`. CivicBlock `stepped_block` and `row_infill` match in metres and are a candidate in §7. District, facade, detail and age change only tags, weathering or materials. `test_grammar_variety.py` passes. Open: the two-district capture at play zoom.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::procedural::assembly_snapshot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-PROMO-SCALE] Keep vehicle sprites at grammar metres
- **Track:** C | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `src/presentation/vehicle_atlas.rs`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs`, `src/presentation/truck_view.rs` → `pub fn sprite_size_for_family(`
- **Hard Constraints (Bevy 0.20):** Presentation only. Test the existing sizing. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Promoted from [Studio review §7](../../docs/artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). The sprite is a square sized from the longest grammar side. Drawn length to width holds only if every cell is square, every sheet matches its grid and the 5–16 m clamp never rescales a catalog family. Per-facing art proportions stay with the studio's `vehicle_massing_qc`. 2026-12-16: `catalog_sprites_keep_grammar_metres` checks all eight catalog families and their sheets. `vehicle_atlas::` passes 3/3. Open: one play look at a bus beside a Ural truck.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TOWN-CIVIC] Carry civic grammar through town growth
- **Track:** A | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/settlement/block_rollout.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/settlement/block_rollout.rs`, `src/strategic/settlement/execute.rs`, `src/construction/procedural/mod.rs` → `fn growth_proposal_for_lot(`
- **Hard Constraints (Bevy 0.20):** Design gate. Construction stays in its single execute funnel. Preview never mutates gameplay. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** From [Studio review §7](../../docs/artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). Colonial block recipes place `CivicBlock` lots in district `colonial`, which the civic grammar does not define. Growth files them as `CivilHousing` with a 1×1 footprint. Define the recipe-to-grammar district mapping, the site archetype and footprint for civic lots, and a frontage rule: `row_infill` keeps the street wall and `stepped_block` steps back to a forecourt. Decide whether grammar roof slots reach play extraction or stay with the style pack. Trade-off and play check: a civic street reads as continuous frontage that opens into a square ([urban rooms](plan_town_growth_v1.md#urban-rooms)).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib block_rollout
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-VEH-SHEETS] Author loaded, night and military vehicle sheets
- **Track:** C | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `assets/textures/vehicles`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs`, `assets/configs/vehicles/vehicle_atlas_catalog.ron`, `assets/configs/vehicles/vehicle_family_spec_v1.json` → `pub fn family_for_unit_kind(`
- **Hard Constraints (Bevy 0.20):** Art pipeline only: seeded batches, no AI-generated final art, designer sign-off before promotion. Catalog writes coordinate with U-5.
- **Acceptance & Verification Gate:** From Studio review §7 (simulation readability). Ural and bus gain loaded and night sheets. `mbt_01`, `ifv_01`, `spg_01`, `aa_01` and `recon_01` gain own art and drop their Ural stand-ins. Each sheet passes `vehicle_massing_qc` and `catalog_sprites_keep_grammar_metres`. Play check: a loaded and an empty Ural and a night convoy read differently at play zoom.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TIME-DAY] One adjustable day clock for HUD, sun and lamps
- **Track:** A | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/gui/tactical/sim_map_rtt.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/tactical/sim_map_rtt.rs`, `src/render/pixel_world/camera.rs`, `src/gui/hud/ops_strip.rs`, `src/render/pixel_world/power_lights.rs`, `src/systems/ecology/cell_stand.rs` → `pub fn sim_map_daylight_factor(sim_time_micros: u64) -> f32`
- **Hard Constraints (Bevy 0.20):** Design gate. One sim-owned day clock; render and UI read it. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Found 2026-12-16. The sun, sky, tactical map and lamps cycle every 480 s of sim time (`SIM_MAP_DAY_CYCLE_MICROS`). The HUD clock (`format_sim_tick_line`) and ecology (`GAME_DAY_SECS`) use 86,400 s, so "Day 1 00:09" renders in daylight and about 180 visual days pass per clock day. Define one day-length resource, adjustable in options and scenarios, that drives the HUD clock, sun, sky, lamps and ecology. Choose a default that gives a good flow of day and night at play speeds. Trade-off and play check: the HUD reads night when windows light, and players can tune how often night returns.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib day_cycle_tests
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-BUB-LOAD] Show the game's electrical load in the studio
- **Track:** C | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/entities/production/power/ratings.rs` | **Edit Scope:** `tools/mcp/python`
- **Contract / Entry Points:** `src/entities/production/power/ratings.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `pub fn catalog_load_mw(power_consumption: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Studio reads engine data and never writes it. No engine edits. Load stays catalog `power_consumption` ÷ `consumption_units_per_mw`.
- **Acceptance & Verification Gate:** Bubbled up from Studio review §7: a transformer marker or utility tag does not create demand. A project can name its catalog row. `power_review` reports the game load in MW and its share of one transformer yard. It warns when markers suggest a load the game does not have. The export package carries the review. The brownout map follows the studio's single 35% value, which the tests compare with the engine's. 2026-12-16: `Study.catalog_id` and the Game row picker added (now in the Plan page Game checks). `power_review` reads `power_ratings.ron`, the catalog JSON and the grid-equipment roles from `utility_infrastructure_role.rs`. `abm_site_v1` reads 4.5 MW, or 45% of a 10 MVA yard. `test_study_plan.py` passes. `test_design_lab_walk.py` drives the real Tk Design lab: no row, then `abm_site_v1` at 4.5 MW and 45%, shown again in Review & export. Open: an artist using the panel.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib entities::production::power::ratings::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-BUB-DMG] Preview damage roles in the studio
- **Track:** B | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/construction/damage_read.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/construction/damage_read.rs` → `pub fn site_structure_damage_read(`
- **Hard Constraints (Bevy 0.20):** Studio mirrors engine damage stages and never defines its own. No engine edits.
- **Acceptance & Verification Gate:** Artists cannot see how a design breaks or burns. Add a damage-stage preview that uses the engine's stage names and column integrity. Show at least intact, damaged and ruined on the current plan. Play check: a studio ruin matches the same building after a blast in play. 2026-12-16: `tools/mcp/art_pipeline_suite/study_damage.py` ports the D-1 stage pattern (16 m tile = 4 bays) and the site damage ladder. The Plan page has a preview-only Damage preview picker. The plan shows floors lost in red. `test_study_damage.py` reads the stage triples, salt, hash constants and collapse integrity from Rust. The automated Tk walk steps through all four stages and confirms the preview never changes the design. Open: the in-play blast comparison. Placement moves which tiles break.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::damage_read::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [RD-LINE] Inspect the line tool
- **Track:** C | **Wave:** 18 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/construction/roads/input.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/roads/input.rs` → `fn update_road_path_preview_system(tool: Res<ActiveBuildTool>, keys: Res<ButtonInput<KeyCode>>, pick: ConstructionMapPick, snap: Res<RoadSnapSettings>, roads: Res<crate::construction::CorridorNetwork>, mut placement: ResMut<ActiveRoadPlacement>, mut feedback: ResMut<ConstructionPathFeedback>, water: WaterTileProbe)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Park until human session. Exercise road and rail bends, snapping, cancellation and commit. Compare ghost and finished route. Confirm preview leaves gameplay unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib egr_armed_road_preview
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [VD-1] Capture the voxel damage sequence
- **Track:** C | **Wave:** 18 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/rubble.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/rubble.rs`, `src/dev/plan_voxel_damage_v2.md` → `fn tile_chunks(t: IVec2, loose_m: f32) -> Vec<Chunk>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator stills only. Compare damage, collapse, debris and ground treatment against `src/dev/plan_voxel_damage_v2.md`. Leave unseen stages parked.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_rubble_heap_gets_chunks_a_thin_spill_does_not
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PT-6] Inspect tile variants in play
- **Track:** C | **Wave:** 18 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/gui/map_tile_atlas_stamp.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/map_tile_atlas_stamp.rs`, `src/dev/plan_procedural_building_tiles_production_v1.md` → `pub fn variant_key_for_site_phase(phase: SiteConstructionPhase) -> &'static str`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Record stamp transitions and missing atlas entries against `src/dev/plan_procedural_building_tiles_production_v1.md`. Check warehouse frames 5–8 only after the art blocker clears. Shopfront and bunker remain dropped.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib variant_key_switches_on_abandoned
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-0] Measure the rebuild baseline
- **Track:** C | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/engine/engine.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/engine/engine.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Record cold and warm timings with a fixed profile and feature set. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption. Time the wrapped check with Measure-Command and record cache state and profile.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 19

Conditional work and deferrals

### [CIVIC-SCENE] Grow one civic street and square in a test scenario
- **Track:** C | **Wave:** 19 | **Status:** [PROPOSED] | **Depends On:** TOWN-CIVIC
- **Subsystem Scope:** `src/strategic/settlement/block_rollout.rs` | **Edit Scope:** `assets/scenarios/tests`
- **Contract / Entry Points:** `src/strategic/settlement/block_rollout.rs`, `assets/configs/settlement/block_recipes/low_density_res_v1.ron` → `pub fn release_staged_block_lot_proposals_system(`
- **Hard Constraints (Bevy 0.20):** Scenario data only. Consume the TOWN-CIVIC contract. No scenario-specific gameplay fixes.
- **Acceptance & Verification Gate:** Add a test scenario that rolls out one colonial block with civic lots beside a square. Capture at street and map zoom. Check that `row_infill` holds the street wall, `stepped_block` opens a forecourt and the civic entrances face the square. Record the ROOM-1 review in the ticket.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib block_rollout
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DR-5] Review degraded-link state presentation
- **Track:** A | **Wave:** 19 | **Status:** [PLANNING] | **Depends On:** DR-7
- **Subsystem Scope:** `src/combat/air_vehicle_catalog.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/air_vehicle_catalog.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn get(&self, id: &str) -> Option<&AirVehicleDef>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** List the available state labels and missing UI transitions. Preserve the DR-5 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib air_vehicle_catalog::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-1] Map core type ownership
- **Track:** A | **Wave:** 19 | **Status:** [PROPOSED] | **Depends On:** CS-0
- **Subsystem Scope:** `src/engine/engine.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/engine/engine.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Specify dependency-free types and the public re-export boundary. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [WH-V2] Complete burn frames
- **Track:** B | **Wave:** 19 | **Status:** [BLOCKED] | **Depends On:** None
- **Subsystem Scope:** `src/gui/map_tile_atlas_stamp.rs` | **Edit Scope:** `tools/mcp`
- **Contract / Entry Points:** `src/gui/map_tile_atlas_stamp.rs`, `tools/mcp/python/tests/test_warehouse_v2_full_spec.py` → `fn variant_key_for_site_phase(phase: SiteConstructionPhase) -> &'static str`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Node 22 was found during the audit. Check Blender and the bake dependencies. Supply Blender burn keyframes, pack the atlas and correct lookup and stamp selection. Check `tools/mcp/python/tests/test_warehouse_v2_full_spec.py` and `src/gui/map_tile_atlas_stamp.rs` (the listed function, `stamp_request_for_site`). Confirm each burn frame resolves and displays, including damaged and ruined states. Keep blocked until assets and runtime lookup both work. If runtime stamp logic needs edits, return a separate GUI ticket to the integrator.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib map_tile_atlas_stamp
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [J-3] Check service-drop junction reuse
- **Track:** C | **Wave:** 19 | **Status:** [DEFERRED] | **Depends On:** None
- **Subsystem Scope:** `src/construction/network_junction.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/network_junction.rs`, `src/construction/power_lines/service_drop.rs` → `fn plan_joins(existing: &[ExistingSpanRef], head: BuildSiteTile, tail: BuildSiteTile, new_class: NewLineClass) -> Vec<PlannedJoin>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Power owner checks existing src/construction/power_lines/service_drop.rs mid-span tee against split-link semantics, mismatch warning and isolated crossings. Keep adopted junction rows closed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib network_junction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [WARN-24] Warnings
- **Track:** A | **Wave:** 19 | **Status:** [DEFERRED] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/settlement/growth.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/settlement/growth.rs`, `src/lib.rs` → `pub fn growth_proposal_tick_system(district_book: Res<DistrictBook>, pressure_book: Res<DevelopmentPressureBook>, saturation_book: Res<MarketSaturationBook>, mut queue: ResMut<GrowthProposalQueue>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Round 3 CLOSED. No 15+ arity, TMA 302→259. Residual ≤14 deferred pending a v5 decision under plan_compile_warnings_v4.md. Run only for a reopened domain.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [EXEC-05] Keep attention consumers independently owned
- **Track:** C | **Wave:** 19 | **Status:** [LOCKED] | **Depends On:** None
- **Subsystem Scope:** `src/systems/sim_attention.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/sim_attention.rs`, `src/dev/ref_books_index/adoption.tsv` → `pub fn tier_for_chunk(&self, coord: IVec2) -> AttentionTier`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The scaffold is sufficient. Keep the partial lock in `src/dev/ref_books_index/adoption.tsv`. Require a named consumer, a production caller and before/after cost before opening another attention task.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib tier_for_chunk_uses_chebyshev_rings
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DEFER-BOOKS] Review the nine reference-book triggers
- **Track:** C | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/render/stage6_virtualization.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/stage6_virtualization.rs`, `src/dev/ref_books_index/adoption.tsv`, `src/dev/plan_ref_books_defer_unlock_v1.md` → `pub fn chunk_in_residency_consumer_window(coord: IVec2, frame: &Stage6VirtualizationFrame) -> bool`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/dev/ref_books_index/adoption.tsv` and `src/dev/plan_ref_books_defer_unlock_v1.md`. Keep LEARN-02, TAC-10, RND-07, RND-06, TAC-14, ANIM-03, PHYS-11, DEC-09 and DES-03 deferred until each trigger and owner charter are recorded. The entry and commands here concern RND-07 only. Require a measured atlas bottleneck.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib intersect_visible_chunks_with_residency_window
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DEFER-RESTOCK] Revisit deferred production recipes only on demand
- **Track:** A | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/economy/supply_chain.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/supply_chain.rs`, `src/dev/plan_production_restock_spine_v1.md` → `pub fn insert_supply_chain_runtime_for_catalog(commands: &mut Commands, entity: Entity, catalog_id: &str, registry: &BuildingDefinitionRegistry)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Keep P0–P6 shipped in `src/dev/plan_production_restock_spine_v1.md`. Name a blocked consumer before adding recipe depth. On reopening, demonstrate registry lookup and one haul to consumption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib supply_chain_catalog_covers_concrete_and_aluminum_steps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [W5] Keep salinity separate from the water class
- **Track:** A | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/systems/water/salinity.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/water/salinity.rs`, `src/dev/plan_water_depth_truth_v1.md` → `pub fn at_world(&self, wx: i32, wz: i32) -> Option<f32>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Reopen `src/dev/plan_water_depth_truth_v1.md` only for an identified consumer. Specify field ownership, bounds and persistence. Test freshwater defaults and outside-map access.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib water_at_a_sim_time_is_the_same_at_any_frame_rate
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [GPU-TERRAIN] Revisit the tilemap adapter
- **Track:** A | **Wave:** 19 | **Status:** [BLOCKED] | **Depends On:** None
- **Subsystem Scope:** `src/terrain/generation/chunk_worldgen_scheduler.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/terrain/generation/chunk_worldgen_scheduler.rs`, `src/dev/plan_gpu_terrain_production_exec_001_v1.md` → `pub fn queue_mission_hint_jobs(mut hints: ResMut<ChunkGenMissionChunkHints>, mut queue: ResMut<ChunkGenQueue>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Wait for compatible upstream `bevy_ecs_tilemap` support per `src/dev/plan_gpu_terrain_production_exec_001_v1.md`. Verify compatibility against `Cargo.toml` before enabling anything. Prove unchanged chunk ownership and CPU fallback.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib queue_dedupes_same_coord
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PH-RIGID] Assess deterministic rigid bodies only if requested
- **Track:** A | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/systems/sim_control.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/sim_control.rs`, `src/dev/plan_physics_scale_v1.md` → `pub fn sim_step_due(clock: Option<Res<SimStepClock>>) -> bool`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Require an adopted body-contact use case per `src/dev/plan_physics_scale_v1.md`. Prove same-seed replay on the simulation clock with one writer before selecting a crate.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib fixed_sim_steps_split_sub_steps_and_fold_only_past_the_cap
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DR-DEST-PVS] Retain the portal decision
- **Track:** C | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/instance_cull.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/instance_cull.rs` → `fn contains_point(self, p: Vec2) -> bool`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Open terrain lacks enclosed cells. Keep DX-2/3 culling in `src/render/pixel_world/instance_cull.rs`. No portal implementation is queued. The checks cover existing visibility.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::instance_cull
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [DR-DEST-HIZ] Hierarchical depth culling
- **Track:** B | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** DX-3
- **Subsystem Scope:** `src/render/pixel_world/measure.rs` | **Edit Scope:** `src/render/pixel_world/measure.rs`
- **Contract / Entry Points:** `src/render/pixel_world/measure.rs` → `fn note_remesh(&mut self, chunks: u32, ms: f32, pending_after: u32)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Revisit only if DX-1 measurement after DX-2/3 shows hill overdraw limits frames. Compare hill and open views using `src/render/pixel_world/measure.rs` plus GPU timings. Remesh counts alone cannot establish overdraw.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::instance_cull
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [DR-DEST-MESHSHADER] Mesh shaders
- **Track:** B | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** DX-3
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `src/render/pixel_world/layers.rs`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs` → `fn tree_chunk_key(row: &VegExtractRow, keep_step: i32, field_rev: u64) -> u64`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Require Bevy pipeline cache and material support plus measured vertex saturation after DX-3. Keep the fallback in `src/render/pixel_world/layers.rs`. Compare GPU time and fallback stills before adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::layers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [DX-7] Per-unit damage volumes
- **Track:** A | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/formation_view.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/formation_view.rs` → `fn phase_for(f: &Formation) -> VisualActionPhase`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Require DX-6 and an adopted simulation requirement for per-unit damage volumes. Preserve the display boundary in `src/presentation/formation_view.rs`. Check that visual changes leave simulation counts unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib formation_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 20

Interchange and terrain boundaries

### [J-6] Review interchange geometry
- **Track:** B | **Wave:** 20 | **Status:** [DEFERRED] | **Depends On:** RD-9
- **Subsystem Scope:** `src/construction/network_junction.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/construction/network_junction.rs`, `src/render/pixel_world/road_mesh.rs` → `fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RD-9 scope motorway ramps and deck look in src/render/pixel_world/road_mesh.rs. Preserve separated crossings and verify only ramps connect.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib motorway_crossing_is_grade_separated
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [DR-8] Review selectable body presentation
- **Track:** C | **Wave:** 20 | **Status:** [PLANNING] | **Depends On:** DR-5
- **Subsystem Scope:** `src/gui/hud/context_tray.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/context_tray.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn on_tab_pressed(&mut self, tab: ContextTrayTab)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check labels, focus and dismissal in the existing picker. Preserve the DR-8 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib context_tray_tab_peek_then_expand
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-2] Define terrain dependencies
- **Track:** A | **Wave:** 20 | **Status:** [PROPOSED] | **Depends On:** CS-1
- **Subsystem Scope:** `src/terrain/world_map_scale.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/terrain/world_map_scale.rs`, `src/dev/plan_crate_split_v1.md` → `pub const fn tiles_per_axis(self) -> u32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Prove terrain generation can remain independent of presentation. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib medium_small_map_extent
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 21

Presentation boundary review

### [DR-6] Review aircraft catalog integration
- **Track:** A | **Wave:** 21 | **Status:** [PLANNING] | **Depends On:** DR-8
- **Subsystem Scope:** `src/combat/air_vehicle_catalog.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/air_vehicle_catalog.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn get(&self, id: &str) -> Option<&AirVehicleDef>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Record missing catalog references and presentation gaps only. Preserve the DR-6 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib air_vehicle_catalog::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-3] Remove reverse presentation dependencies
- **Track:** A | **Wave:** 21 | **Status:** [PROPOSED] | **Depends On:** CS-2
- **Subsystem Scope:** `src/gui/view_authority.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/view_authority.rs`, `src/dev/plan_crate_split_v1.md` → `pub fn view(&self, id: ViewId) -> Option<&ViewInstance>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Inventory simulation imports from view code and define immutable projections. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap_follow_camera_never_suspect
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 22

Simulation boundary review

### [DR-9] Review AI score reporting
- **Track:** A | **Wave:** 22 | **Status:** [PLANNING] | **Depends On:** DR-6
- **Subsystem Scope:** `src/combat/air_vehicle_catalog.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/air_vehicle_catalog.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn get(&self, id: &str) -> Option<&AirVehicleDef>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check whether the existing report exposes a stable explanation and faction identity. Preserve the DR-9 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib air_vehicle_catalog::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-4] Define the engine_sim boundary
- **Track:** A | **Wave:** 22 | **Status:** [PROPOSED] | **Depends On:** CS-3
- **Subsystem Scope:** `src/engine/engine.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/engine/engine.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Map the simulation plugin and set ownership to an acyclic crate graph. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 23

Client boundary review

### [CS-5] Define the engine_client boundary
- **Track:** A | **Wave:** 23 | **Status:** [PROPOSED] | **Depends On:** CS-4
- **Subsystem Scope:** `src/engine/engine.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/engine/engine.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Show client registration above the simulation and preserve startup order. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 24

Harness migration review

### [CS-6] Map tests and tools
- **Track:** A | **Wave:** 24 | **Status:** [PROPOSED] | **Depends On:** CS-5
- **Subsystem Scope:** `src/engine/test_harness.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/engine/test_harness.rs`, `src/dev/plan_crate_split_v1.md` → `pub fn reset_dam_flood_latches(&mut self)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** List which harnesses and tooling resolve through the new public paths. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_flood
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 25

Rebuild comparison

### [CS-7] Repeat the baseline
- **Track:** C | **Wave:** 25 | **Status:** [PROPOSED] | **Depends On:** CS-6
- **Subsystem Scope:** `src/engine/engine.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/engine/engine.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare the same edit and build profile with CS-0 and document costs. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption. Time the wrapped check with Measure-Command and record cache state and profile.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```
