# PLAN-POWER-GRID-v2 — one power grid, easy to build, decent to look at

| Field | Value |
|:---|:---|
| **Id** | **PLAN-POWER-GRID-v2** |
| **Status** | **ADOPTED** 2026-12-01 — PG-0…PG-7 DONE (#37) |
| **Builds on** | archived `plan_power_grid_construction_ux_v1`, `plan_power_grid_art_assets_v1`, `design_power_line_construction_ux_v1`, `design_power_targeting_v1` (all in `docs/archive/2026-11-repo-cleanup/src-dev/`); live design notes `design_power_voltage_picker_v1.md`, `design_power_map_overlay_v1.md`, `design_power_tier_bands_v1.md` |
| **Uses** | [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) (shared snap + junction kernel for lines) |
| **Sequence** | [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) **#37** |

## 0. What exists (survey 2026-11-30)

- **Two grid models that never meet.**
  - (A) ECS `ElectricalGrid` (`entities/production/power/`) does load, shedding, hydro output and the nuclear failure ladder. Its membership is "any building within 48 tiles of a transformer or line host", not topology.
  - (B) `UtilityGraph` (`infrastructure/utility/`) is what player-drawn lines feed. Its BFS starts from nodes whose key contains "plant", but placing a plant adds no node, so the first node becomes the source. A facility counts as connected only if a node sits on its exact origin tile. `VoltageClass` only changes stroke colour.
- **Placement:**
  - Plants and substations use the generic building placement, with no grid hint and no auto-connect.
  - Lines take N clicks plus Shift-click. The rubber-band only shows with Ctrl held.
  - There is no snap to poles, nodes, plants or substations, no collision checks and no cost or bill.
  - `ghost.rs` is a stub.
- **Damage:** ~~only lines~~ → **PG-6** `PowerNodeDamageBook` + demolish knockout; nuclear Manual/DirectHit SCRAM.
- **Visuals:**
  - Flat view: gold ribbons only, with no poles or pylons.
  - PixelWorld: no power lines at all. A power plant is one grey mast; transformers and substations have no distinct look.
  - Production GLBs exist for the substation yard, transformer, PWR kit, cooling tower and stack, but nothing turns them into atlas tiles or voxel massing.
  - ~~No hydro/solar/wind/gas building configs~~ → **PG-5** added configs + DamFlood `hydro_plant_v1` alias.

## 1. Target

A player picks a plant, drops it, drags a line from it toward a town; the line snaps to the plant, follows terrain with poles
every span, tees into the existing line it touches, shows what it will connect and what it costs, and the town lights up when the
hauled works finish. On the map you see pylons and sagging cables; at night lit towns vs dark islands.

## 2. Phases

| Phase | Scope | Accept |
|:---|:---|:---|
| **PG-0 one grid** | `UtilityGraph` becomes the topology truth; plants, substations, transformers are graph nodes placed with the building (node on footprint port, not exact origin tile); ECS grid reads membership from the graph (delete 48-tile radius); source = real plant nodes; voltage classes connect only through a transformer/substation | **DONE** — `register_utility_buildings_on_graph_system`; voltage-aware BFS; `rebuild_electrical_grid_topology` graph islands; tests HV/LV bridge + cut |
| **PG-1 easy placement** | line tool: drag with live rubber-band (no Ctrl), click-to-add bends, double-click/Enter to finish; **snap** to plant/substation ports, poles and mid-span (tee) via the junction kernel; "connects A → B, N poles, cost X, voltage HV" readout; terrain/water/building collision → Risky/Invalid; plant/substation ghost shows nearest grid + "auto-connect" offer (one click lays the short spur) | **DONE** — live rubber-band; Enter/double-click/join finish (no Shift/Ctrl); `snap_power_endpoint` + mid-span split; sheet Path/poles/Steel readout · residual: water/building collision grades + plant auto-connect spur |
| **PG-2 works + cost** | lines and poles get a works bill (steel/concrete/cable) hauled by trucks, like roads; build stages visible (poles first, then cable) | **DONE** — `PowerLineWorksBook` + sites/supply; unfinished links blocked in BFS/infra merge; stages Poles→Cable→Live · residual: overlay stage glyphs |
| **PG-3 look — lines** | pole/pylon glyphs at spans in flat view; PixelWorld: instanced pole (MV) / lattice tower (HV) voxel props + cable segments with sag; voltage class reads by structure size, not only colour; damaged span = dropped cable | **DONE** — `power_lines/look.rs` sag+pole sizing; flat `sync_world_map_power_meshes` poles/sag/dropped stubs; PixelWorld `sync_pixel_world_power`; poles-stage hides cable · residual: true lattice GLB instances |
| **PG-4 look — buildings** | atlas tiles + voxel massing for substation yard, distribution transformer, coal/gas plant, hydro powerhouse, nuclear (from the existing GLBs through the MCP bake → promote pipeline); cooling tower / stack props; lit/unlit night variant | **DONE (lean)** — PixelWorld catalog props (transformer/substation/nuclear/hydro/thermal) replace grey mast; flat glyphs by catalog size · residual: MCP atlas bake of existing GLBs + night lit/unlit |
| **PG-5 plant roster** | building configs for hydro powerhouse (replaces `hydro_plant_v1` stub), gas turbine, solar field, wind turbine; real outputs (replace `variable_renewable_placeholder`, `steam_system_placeholder`) | **DONE** — configs + `plant_definition_id` bind; role aliases; DamFlood `hydro_plant_v1` alias; renewable weather rename; activation tests |
| **PG-6 targeting + damage** | transformer/substation damage + repair (was board §5c #7, now in the done log): blast/fire damage, "knockout darkens {district}" preview, repair queue; nuclear manual SCRAM + direct-hit SCRAM; transformer loss → LOOP | **DONE** — node KO blocks incident links; demolish picks pads; node repair jobs; `NuclearScramReason::{Manual,DirectHit}` + request queue · residual: fire DoT + district name copy |
| **PG-7 night read** | lit vs dark districts at night from island state; outage toast already exists | **DONE** — `PowerNightDistrictPresentation`; PixelWorld window glow + dark dim; flat lit/dark pads; ops `⚠ Island · n offline` + toast on rise |
| **PG-10 one supply model + protection** (12-06) | `FacilityInputs` reads `PowerFlowBook` (per-island served share; Unmodelled / Disconnected / Overloaded kept); the `ElectricalGrid` capacity/load ratio no longer feeds production and its load shedding moves into the flow (shed by rank per island, not sticky; `current_load` = served MW); merit-order dispatch (solar/wind → hydro/nuclear/geothermal → coal/biomass → gas/oil); line ratings by voltage (LV 20 / MV 120 / HV 1200 MW) and yard ratings from `transfer_capacity_mva`; 5 s sustained overload trips the element (`PowerTripBook`, 30 s reclose), the attach book opens it and the grid re-islands (cascade) | **DONE** — `power/flow.rs`, `power/trips.rs`, attach book reads trips; trip toast; dump `power_flow` islands carry dispatch / served share / shed, links carry rating, `tripped` / `trips_total`; tests: cascade across parallel paths, shed/rank, merit, yard loading, the 3 #69 tests on real graphs · residual: `ElectricalGrid` host totals still drive thermal stress + district snapshot + `GridOverloadEvent`; ratings are constants (no RON); no wind row in `plant_definitions.json` |

## 2b. Feature completion (survey 12-06, PG-11 … PG-19)

Survey of `entities/production/power/`, `construction/power_lines/`, `infrastructure/utility/`, `ai/faction/power.rs`, `economy/facility_inputs.rs`, `render/pipelines/power_night.rs`, the dumps and the charts.

**What works.**
- One topology (utility graph) with islands, voltage rules and yard buses.
- Merit-order dispatch, shedding by rank, line and yard ratings, 5 s trip and 30 s reclose.
- Node damage from blasts, repair, prebuilt layer, AI and player hookup, works bills, dump `power_flow`.

**Gaps found (nothing marked done until a production caller and a live number exist).**

1. **No world exercises it.**
   - Seed 1234 ends with 0 lines.
   - DamFlood has one owner, one plant pair and two oil wells.
   - `power_grid_sample_v1.ron` is test-only: it is never played and has no owners.
   - Scenario `initial_sites` carry no owner, so every map-start site belongs to one `ScenarioMapPlayer`.
2. **Planned grids have no distribution level.**
   - `plan_power_hookup` lays plant ─HV─ substation ─LV─ load only.
   - It never places a `grid_distribution_transformer`, and MV appears only for big loads.
   - Transformers exist only in the sample RON.
3. **No switching.**
   - `SwitchComponent`, `SwitchState`, `OperationMechanism` and `SwitchCloseBehavior` have no system.
   - Islands change only by trip, damage or missing lines.
   - Nobody (player, AI or scenario) can open a tie, sectionalise a feeder or run a normally-open interconnect.
4. **No ownership on the network.**
   - `UtilityGraphEdge` stores from, to, link id, throughput and voltage.
   - The request's `owner_slot` is dropped at commit, so the dump and charts cannot say whose line or yard it is, or that two owners share an island.
5. **Two power models still run.**
   - The legacy `ElectricalGrid` chain (`rebuild_electrical_grid_topology` → `recalculate_grid_totals_from_members` → `emit_grid_overload_signals`) still feeds `transformer_thermal_stress_system`, `GridOverloadEvent` (ember producer, overload UX) and `spatial_district`.
   - `update_power_output_system` derates plant output by `(1 - load_ratio * 0.5)`, so a plant gives less as it is asked for more. This looks inverted; it must be checked before anything leans on it.
6. **Fuel does not limit megawatts.**
   - Coal and gas rows consume Coal / Gas / Water, but `update_power_output_system` and dispatch never read `FacilityInputs`, so a plant with no coal still produces.
7. **Night lights and ops ignore served share.**
   - `publish_power_night_districts_system` reads `UtilityConnection`, which means energised, not served.
   - A shed or rationed load still lights up.
8. **The load scale cannot stress the grid.**
   - Catalog loads are `power_consumption / 100` MW (0.1–2 MW) against 650 MW plants, so trips never fire in play.
   - Ratings are Rust constants with no RON.
9. **The dump cannot explain events.**
   - No link ids, node kind or yard ids with loading, no ids of tripped elements, no switch states, no owners.
   - No island history: when an island split or merged, and why.
10. **The AI only grows.**
    - The AI takes one hookup step per 120 sim steps.
    - It has no second plant when short, no transformer level, no repair priority for knocked yards, and no reaction to islanding.
    - Live `links_ai` is still 0 because construction is starved.

| Phase | Scope | Accept (live number, not a lib test alone) |
|:---|:---|:---|
| **PG-11 test town (first)** | Scenario `power_town_v1.scenario.ron` on DamFlood-style fixed terrain:<br>• Two factions (`owner_slot` on `ScenarioInitialSiteV1`; harness spawns one owner entity with `FactionSlot` per slot).<br>• Each faction gets a mid-size town: ~25–40 loads across housing / industry / services, two or three plant types, two substations, three to five distribution transformers.<br>• One HV interconnect with a normally-open switch.<br>• Timeline steps: close the tie, strike a substation, overload a feeder, cut a line, open the tie, repair.<br>Played with `playcheck --scenario`; a headless e2e mirrors it. | Dump at each stage: islands ≥ 2 at start, 1 after the tie closes, ≥ 3 after the strike; `served_mw > 0` for both factions; trips ≥ 1; transformers in graph ≥ 6. Charts render every stage. |
| **PG-12 distribution level** | Planner lays HV → substation → MV feeder → distribution transformer per load cluster → LV drops. Transformer placement uses `place_site_beside`; cluster reach goes in tuning. AI and prebuilt both use it. | Hookup unit tests (cluster → 1 xfmr); in PG-11, every load's path crosses a transformer; dump `xfmr` nodes > 0 on a played seed. |
| **PG-13 switching** | Retire the dormant `SwitchComponent`. Add `PowerSwitchBook` (one writer) with breaker / disconnect per link or yard: Closed / Open / Tripped / LockedOut, normally-open flag, reclose attempts. Commands arrive through a `PowerSwitchRequest` queue (player hover card, AI, scenario `OperateSwitch` step). `PowerTripBook` becomes the protection writer into the same book. `publish_power_attach_book_system` opens everything not closed. | Opening the tie splits one island into two in the same pass; reclose after lockout; dump `switches` with states; chart shows open switches. |
| **PG-14 owners on the network** | Commit stamps `owner_slot` on edges and yard nodes. `power_flow` islands list owners. Links and nodes carry owner. A tie between two owners is an interconnect (flow across it is reported). | Dump shows two owners on PG-11; an island with both owners after the tie closes; chart colours an owner ring while the field stays the island. |
| **PG-15 one model** | Classify first, using the cleanup skill. Move thermal stress, `GridOverloadEvent` and district totals onto `PowerFlowBook` yard and line loading, then delete the radius-era `ElectricalGrid` systems. Fix or justify the load-ratio derate in `update_power_output_system`. | No `ElectricalGrid` system in `PowerRuntimePlugin`; overload UX fires from a flow overload in PG-11. |
| **PG-16 fuel gates megawatts** | Thermal plants scale `current_output` by fuel cover from `FacilityInputs`, and dispatch skips a dry plant. The dump gains `fuel_cover` per plant. | PG-11: a cut coal haul drops that plant's MW and gas peaks in merit order. |
| **PG-17 lights and UX read served share** | Night districts, ops strip and toast read `PowerFlowBook` (shed / rationed = dark or dim), not `UtilityConnection`. | A shed load is dark at night in PG-11 (power_lights dump). |
| **PG-18 load scale + ratings RON** | Catalog MW per building class (housing block 2–8 MW, industry 10–60 MW, town cluster 30–150 MW); `power_ratings.ron` for LV / MV / HV and yard MVA defaults. | PG-11 overload stage trips through ratings from RON, not a forced test. |
| **PG-19 dump + charts** | Dump: link ids, node kind, yard loading, tripped ids, switch states, owners, plus a `power_events` ring (split, merge, trip, reclose, strike, switch). Charts: `power_network` (done in direction; add owner ring, switch glyphs, yard loading), island event strip (split / merge tree over time, not a linear series), a stage grid per PG-11 step. | Every PG-11 stage has a network chart plus one event strip; an operator can name each split from the chart alone. |
| **PG-20 AI grid keeping** | AI adds a plant when its islands are short, adds a transformer level (PG-12), puts knocked yards first in repair, and closes or opens its own switches after a strike (PG-13). | Seed 1234 or PG-11 AI faction: `links_ai > 0`, repair after a strike, served share back above 0.8. |

**Order:** PG-11 skeleton (owners + scenario + headless test) → PG-12 → PG-13 → PG-14 → PG-19 dump/charts → PG-15 → PG-16 → PG-17 → PG-18 → PG-20. Each phase is closed by the PG-11 playcheck numbers, not by lib tests.

**Execution rounds (board 12-07):** R1 close PG-11/12 on valley playcheck + stage charts → R2 PG-13 → R3 PG-14 → R4 PG-19 → R5 PG-15 → R6 PG-16/17/18 → R7 PG-20. Detail + exit predicates: [`coder_todos_v1.md`](coder_todos_v1.md) "Top priority / Next rounds".

### PG-20 proposed recovery contract (2026-12-16, review only)

Recovery precedes PG-19. Stored capture `20261216_215311_debug_dump.json` shows 102.75 MW served of 140.25 MW at P4AiRecover (73.3%, below the required >80%). This measurement alone cannot establish the cause or isolate the effect of `fcd022e6`. Review these two paths separately.

- **Attachment.** In `economy/activation/bridge.rs`, graph registration precedes `publish_power_attach_book_system`, the sole writer of `PowerAttachBook`. Connection sync and power flow consume the result. In `infrastructure/utility/building_attach.rs`, any indexed node within the footprint or its 1 m margin qualifies, even beside a passing line. A segment alone cannot attach. Compare the terminal's actual footprint rectangles, node cells and incident link IDs with the planner's site box at 0 and 1 m before attributing the overload to snapping. Preserve intentional boundary connections.
- **Lost request.** In `construction/power_lines/grid_builders.rs`, `lv_overload_shed_links` excludes normally open links and selects all incident LV links at the largest reachable load. This can include a shared feeder. After shedding 17.5 of 29.5 MW, 12 MW still exceeds 10. Yet `lv_circuit_load_mw` traverses with an empty exclusion set and `PowerHookupInputs::view` counts any incident edge as wired. Thus `hookup.rs::unattached_by_plant_distance` skips even an isolated customer.

Proposed sequence for separate assignments after A approval

1. **Grid planning** (`grid_builders.rs`, `hookup.rs`). Test the above topology across successive decisions. Require an owned, isolatable drop before shedding. Reject shared cuts and foreign links. Exclude confirmed shed cuts consistently from reserved LV demand and service paths. Preserve reservations during temporary trips. Request a dedicated transformer for eligible LV loads. With 10 MVA yards the 80% limit is 8 MW, so use `drop_voltage_for_load` and a substation MV drop for the terminal. A dedicated terminal transformer requires a separately approved rating of at least 21.875 MVA under this rule.
2. **AI feedback** (`ai/faction/power.rs`, `FactionAiSet::Tick`). Track own shed site and link IDs across decisions. Issue `EnsureNormallyOpen` through the switch owner and confirm the cut in `PowerSwitchBook` before requesting replacement service. Leave unrelated ties and player isolation alone. Submit one `plan_power_step` action via `hookup_commands` and existing construction execution. Suppress duplicate pending work. Retire recovery only after fresh `PowerFlowBook::building` shows demand served and yard loading fits. Retry rejected work without reclosing the shed drop.
3. **Evidence.** Test repeated passes, remaining overload, shared drops, manual isolation and completed service. After code changes and OPS-WATCH clearance, use the board's valley gate. Record run ID, repair or reclose, remaining outages and `P4AiRecover` served share strictly above 0.8. Inspect whether the replacement respects existing streets and leaves neighbouring customers supplied. Keep PG-19 gated.

**Progress 12-07…08:**
- PG-12 / PG-11 playchecks + charts; PG-13 switches + NO tie; PG-14 `owner_slot` stamped.
- **PG-15 classify (R5):** `ElectricalGrid` chain = **transitional**. Writers: `rebuild_electrical_grid_topology` / `recalculate_grid_totals_from_members` / purges (`grid_topology.rs`). Consumers: legacy `emit_grid_overload_signals` → UX toast (`grid_overload_ux.rs`), ember producer (`sim/effects/producers.rs`), witness (`resource_flow.rs`), `spatial_district`, activation e2e. Replacement path: `PowerFlowBook.yard_loading` → `emit_grid_overload_from_flow_system` + thermal from flow (landed); remove rebuild/recalc/emit from `PowerRuntimePlugin` once e2e/spatial_district stop reading host totals. `update_power_output` load-ratio derate = **obsolete inverted** → removed.

## 3. Rules

- One topology writer (utility graph). The ECS electrical side reads membership; it does not keep a second radius graph.
- Line commit goes through the construction funnel like roads (works bill, stages).
- Visuals read graph + damage snapshots; they never write back.

### PG-6 residual architecture review (2026-12-17, PARTIAL)

- **Damage ownership.** Construction's Update chain after `PointerGateSet::Publish` registers nodes, applies blasts, advances repairs and commits demolition. Each writes `PowerNodeDamageBook` in its own phase. Extend the blast owner in `power_lines/node_damage.rs` to apply transformer fire exposure via `damage_node`. Consume authoritative fire heat at the pad once per elapsed simulation step, using scaled seconds and zero exposure while paused or extinguished. Keep registration before damage and repair after it. Attachment and presentation read the book. Confirm the heat source, rate and step ordering with the fire owner before implementation.
- **Preview defect.** `cut_input.rs` discards the formatted string after committing. The overlay partition counts all offline nodes, including prior outages. For hover, reuse the pad pick and publish transient copy before clicking. From one immutable `PowerAttachBook` and matching graph, replay the attachment owner's bus-aware reachability with the candidate knockout added, retaining existing opens. Count distinct previously powered loads losing their last powered attachment. Group by affected load district, sort by count then stable ID, show the leading name and remaining district count. Resolve names through an approved load-to-district mapping. `IndustrialDistrictSnapshot` supplies host metrics only. Show counts for unnamed areas and unavailable for missing topology. Leave gameplay and commit feedback untouched.
- **Verification pending.** Test equal exposure across step sizes, pause, extinguish, one knockout and repair. Test alternate feeds, existing outages, multiple districts and unchanged graph, damage, repair and attachment state across repeated previews. In DamFlood hover then cancel, keeping the pad visible with compact copy. Compare a subsequent committed cut against the predicted district and load count. This gives players time to reconsider without covering nearby routes. Record a scenario gap if the run lacks a burning transformer or named district.
