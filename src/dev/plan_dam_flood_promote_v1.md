# PLAN-DAM-FLOOD-PROMOTE-v1 — shrink DamFlood to scenario data, promote the rest

| Field | Value |
|:---|:---|
| **Id** | **PLAN-DAM-FLOOD-PROMOTE-v1** |
| **Status** | **OPEN** 2026-11-30 — P1 Accept · P2 stamp · **P3 slice1** (`ScenarioMapV1` + initial_sites/faction_start peeled from harness); next: play_props/formations + drop fixture roads |
| **Sequence** | [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) W1 |
| **Parent law** | [`plan_scenario_vs_systems_and_research_v1.md`](plan_scenario_vs_systems_and_research_v1.md) smell test 1 |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §4a · index [`development_plan_index.md`](development_plan_index.md) |
| **Goal** | `src/scenario/dam_flood/` holds only what is unique to *this* scenario (stage enum, benchmark latches, valley parameters). Everything a player, the AI or a **scenario editor** needs moves into gameplay domains or the generic scenario system. |

## 0. Survey (1533 lines in `dam_flood/` + ~400 lines of dam seeding in `engine/test_harness.rs`)

Leaks found — generic code paths that import the scenario:

| Where | Leak |
|:---|:---|
| `gui/hud/plant_info_card.rs` | Play UI reads `DamFloodPlayerOwner` to know the local player |
| `gui/hud/dam_ops_card.rs` | Ops card mirrors every action into `DamControlIntent` (second writer of dam control) |
| `scenario/script_host.rs` | Generic `CommitSite` / `SetDamControl` / `IgniteAt` write `DamFloodStage`; `CommitSite` guesses dam-ness by `catalog_id.contains("dam")` |
| `scenario/fire_strike.rs` | Generic `StrikeOrder` writes `DamFloodStage::S5Strike` |
| `engine/test_harness.rs` | `seed_dam_flood_valley_once` / `seed_dam_flood_play_props_once`: hard-coded stub sites, formations, roads, scenario path |
| `engine/launch_args.rs` | `TestScene::is_dam_flood()` gates systems across the engine |

## 1. Classification

### PROMOTE — gameplay domains

| Item (today) | Target | Why |
|:---|:---|:---|
| `DamControlIntent` + `apply_dam_control_intent_to_sites_system` + `sync_dam_control_to_barrier_intent_system` | **Delete.** Scripts/AI/UI enqueue `DamControlRequest { target, gate, outlet, mid, turbines }`; construction drains → writes site `DamControl` only. Existing `mirror_dam_control_to_barrier_system` remains the sole path into water (`BarrierControlBook` / legacy `BarrierControlIntent`). UI must **not** also write barrier intent. | Today: intent + `DamControl` + barrier mirror = three setpoint surfaces; ops card double-writes |
| Turbine helpers (`sync_turbine_aggregate`, `lost_turbine_m3s`, legacy setpoint) | Methods on `DamControl` (or shared with `DamTurbineUnit`) | Already duplicated on intent / barrier |
| `dam_channel_span_footprint` | `construction` placement: "centre footprint on anchor" for any span-type building (dam, bridge) — player build tool uses the same | Player dams today hit the same half-river bug the helper fixes |
| `catalog_id.contains("dam")` | Archetype from the building definition catalog | String sniffing |
| `DamFloodPlayerOwner` | `LocalPlayerOwner` resource in the faction domain; any scenario/start sets it | Play UI must not know scenarios |
| `nearest_dry_tile[_depth]` | `systems::water` query helpers | Spawning, AI and placement all need it |
| Valley authoring **mechanics** (write elevation / moisture / family / water class / static depth into dense cache + chunk matrices; rearm water field, seed latch, raster, hydration gate) | `terrain` **stamp API**: `TerrainStampRequest` (heightfield/family/moisture/water patch) + `TerrainEdited` message; water, render, hydration react to `TerrainEdited` | This is the core of a scenario/map editor brush; today only DamFlood can edit terrain |
| `author_dam_flood_valley_catalog_look_system` (`inject_ns_river_corridor`) | Water visual catalog rebuilds from `WorldWaterGrid` on stamp change | Presentation should follow world truth, not a scenario hint |
| Cooling intakes spawned as bare entities + `DamFloodCoolerTag { design_mw }` | Power plant building definitions declare their `CoolingIntake` + thermal MW; construction attaches on Operational; power reports thermal output | Today a player-built nuclear plant has no intake |
| Stand census in `mirror_stands_into_dam_book_system` (live / drowned / dead / fuel moisture mean / burn rates) | Ecology publishes `StandCensus` resource (own small system) | HUD, AI and dumps all want it; book only reads it |
| G3 surge detection (baseline + margin + consecutive hits) | `GaugeBook` surge/flood-wave flag per gauge | A flood warning is gameplay; the scenario only latches *when* it fired |

### PROMOTE — generic scenario system (what the editor will author)

| Item (today) | Target |
|:---|:---|
| `DamValleyFixture` (gauges, baseflow, faction start, site origins) + harness stub sites, formations, launch pad | `ScenarioMapV1` section of the scenario file: `terrain_stamps`, `river_inflows`, `gauges`, `faction_start`, `initial_sites`, `formations`, `camera` — applied by one generic scenario loader |
| `insert_dam_flood_faction_start_system` | Generic loader applies `faction_start` for any scenario. The map section also reserves a `relations` seed for [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) R0 (sequence #33) |
| `TestScene::DamFlood` / `is_dam_flood()` checks | `--scenario <path>`; DamFlood is a file. `--scene dam` stays as an alias |
| Stage writes from generic steps | `MarkStage { name }` step in RON (+ dam observer system for metric-driven transitions S3/S6/S7) |
| Fixture `supply_roads` / `road_bridge_tile` | **Delete** — the RON already places roads with `PlaceCorridor` / `LinkCorridor` |

### STAYS in `scenario/dam_flood/`

- `DamFloodStage`, `DamFloodBenchmarkBook` and its latches (s0 balance, s2 ratio, s3 peak, s4 hydro peak, s5 impact err, s7 wave arrival, s9 burn ratio) — reading only generic surfaces (`GaugeBook`, `SurfaceWaterField`, `StandCensus`, `DamBody`, `BallisticFlightBook`).
- `ValleyProfile` parameters (walls, abutments, head, terrace) — becomes a producer of one `TerrainStampRequest`. Later: bake to a heightmap asset so the editor can open it.
- Woodland fire-plot coordinates/moisture (data in the scenario map file).
- `dam_flood_df1.scenario.ron`, `dam_valley_v1.ron`, `sim_run_dump_dam_flood.rs` benchmark section (dam *site* dump section moves to a generic `dump_dam_sites`).
- Metric-driven stage observers (S3 drown / S6 leak / S7 collapse) — they latch *when*; the surfaces they read are generic.

### Already gone (do not reintroduce)

- `force_dam_flood_sites_operational_system` — skipped the construction funnel; removed earlier. Timeline uses `CommitSite` + `WaitUntilSiteOperational`.

Target size: ~1500 → ~450 lines, no imports of `scenario::dam_flood` outside `scenario/` and `dev/`.

## 1b. Authority end-state (P1 must name writers)

```text
UI / script / AI  ──DamControlRequest──▶  construction drain  ──▶  DamControl (site)
                                                                      │
                                                                      ▼
                                                         mirror_dam_control_to_barrier_system
                                                                      │
                                                                      ▼
                                                              BarrierControlBook  ──▶ water
BarrierControlIntent  = water-only fallback when book empty / no DamControl yet
UI / script           ⛔ write BarrierControlIntent or a second setpoint resource
```

## 2. Phases

| Phase | Scope | Risk | Accept |
|:---|:---|:---|:---|
| **P1 authority leaks** | `LocalPlayerOwner`; delete `DamControlIntent` → `DamControlRequest`; centred span placement in construction; archetype from catalog; `nearest_dry_tile` → water; `MarkStage` step + **same-PR RON marks** so stage ticks do not drift when generic steps stop writing `DamFloodStage` | Low | `grep scenario::dam_flood src/gui src/construction src/systems` empty; `cargo test -p proc_A_dine01 --lib`; `playcheck.py --scene dam` matrix unchanged |
| **P2 terrain stamp** | `TerrainStampRequest` + `TerrainEdited`; water/render/hydration rearm on it; catalog rebuild from grid; valley becomes a stamp | Medium (water seed ordering) | Valley tests pass unchanged; dam playcheck S0–S7 pass |
| **P3 scenario map file** | `ScenarioMapV1`; generic loader (sites, formations, faction start, inflow, gauges, stamps); `--scenario`; move harness dam seeding out of `test_harness.rs`; drop fixture roads | Medium | DamFlood runs from files only; `is_dam_flood()` gone outside the loader alias |
| **P4 domain surfaces** | Plant cooling intakes from building defs; `StandCensus`; gauge surge flag; dump split | Low–medium | A player-built nuclear plant draws cooling; book mirrors read only generic surfaces |

DF-10 baseline lock should wait until P1–P3 land (the matrix must not move; if it does, the move changed behaviour).
