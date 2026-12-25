# Studio to engine handoff · equipment health and refinery operations

18 December 2026 · Signed off 2026-12-19 (PK-7, done log) · master · Bevy 0.20

**First playable goal.** Before buying a crude shipment, compare the products this particular plant can deliver, the consequences of taking one installed machine offline, and the cost of keeping a second route available. After a disruption, the plant card must explain the changed deliveries and give the player a recovery choice.

**Priority.** Individual equipment health and grade-aware petroleum are coequal first work. A generic building health bar or a prettier catalog cannot close this milestone. Do not wait for a global economy rewrite. Old test scenes can be rebuilt. Preserve authoring projects and source assets. Version changed packages and give an actionable rebuild message for incompatible test saves.

## Evidence and authority

- [Petroleum simulation notes, sections 4–16](../../../docs/archive/2026-06-prompts-guides/runbooks/guides/petroleum_industry_simulation_runbook_v1.md) and [petroleum UI notes](../../../docs/archive/2026-06-prompts-guides/ui_phases/guides/ui/petroleum_industry_ui_snippet_v1.md) describe intent. Their example enums, schedules and UI are historical. Use current Bevy UI and engine owners.
- [Artist parity](../plan_artist_parity_v2.md), [artist handoff](../plan_artist_workflow_v2.md#verification-and-design-review), [board](../coder_todos_v1.md). PK-7 is a proposed A design gate dependent on PK-0 and APS-TAG-SIM. Economy owner signs effects before activation. Preserve PG-20 priority for shared grid work. Do not reopen the Bevy migration.
- [Role](../../../assets/configs/buildings/industrial_fuel_refinery.json) still consumes Oil, Labour and Electricity and declares Fuel. [ResourceType](../../entities/types/p_enumz.rs) still has Oil and Fuel. [Kit](../../../assets/configs/buildings/process_kits/refinery.ron) already describes required distillation, heating, storage, flare and cooling, plus optional vacuum distillation, hydrocracking, catalytic cracking, reforming, hydrotreating, coking, sulfur recovery and loading. These declarations do not establish a working process graph.
- [EIA refining inputs and outputs](https://www.eia.gov/energyexplained/oil-and-petroleum-products/refining-crude-oil-inputs-and-outputs.php) and [crude quality](https://www.eia.gov/todayinenergy/detail.php?id=8130) support independent density and sulfur dimensions. Numerical game recipes, limits, resilience and coefficients below are design choices. No real facility or weapon performance data is required.

### Working tree at handoff

Code has been edited. Compilation, board validation, UI walkthroughs, game checks and reload evidence are deferred to a joint session. Earlier failures preceded later edits. No green status carries over.

| Surface | Present in working tree | Remaining |
|---|---|---|
| Plan and doors | Explicit faces, automatic until edited, add/move/remove, primary, approach arrows, crop and undo | Verify empty door set survives save, overlapping spans, courtyard edges, recessed frontage, primary fallback and all eight poses. Align Studio spans with Rust reservation order. |
| Role and catalog | Role-only rows, separate legacy plans, editor and design references, per-floor rate, contextual recipes, concrete limited to mixing roles | Audit every bare-ID fallback, duplicate and publish visibility. Move all remaining geometry assumptions out of role readers. Tie menus to released designs. |
| Equipment | Variant RON and JSON mirror, independent clearance, rating and staffing, placement and promotion checks | Stable per-instance export, explicit connections, live health, repairs, correct profile invalidation on kit edits. |
| Construction | Plan mask, estimated bill, framing time, material gate | Calibrate rates, add foundations, equipment, structural systems and finishes. Persist numeric phase progress for new saves. |
| Operations | Aggregate capacity, staffing and condition factors, projected Studio values | Actual per-tick rather than nominal rates, distinct products, per-unit degradation, live condition coverage and Studio measurements. |

### First pass and the PK-7 boundary

The first pass carries equipment instance IDs from Studio into placed sites and saves. The Studio refinery planner compares four crude grades and one selected unit outage. The live economy still uses generic Fuel until the economy owner signs PK-7. Nothing below is verified: no build, test or reload ran.

| Link | In working tree | Not yet |
|---|---|---|
| Studio IDs | [`ensure_export_ids`](../../../tools/mcp/python/rust_engine_mcp/study_instances.py) mints `eq###` IDs (painted features `paint_x_y[_n]`), charset `[A-Za-z0-9_-]`, at most 32 characters; invalid or duplicate IDs raise. IDs are written into `equipment[]` rows of `building_bays.json`. | `studio_promote.py` install report reads equipment without the ID. [`EquipmentRow`](../../../src/render/pixel_world/studio_package.rs) has no `instance_id` field. |
| Engine parse | [`parse_equipment_instances`](../../../src/construction/studio_equipment_state.rs), called from [`building_definitions.rs`](../../../src/construction/building_definitions.rs), rejects the whole variant on an invalid or duplicate ID. | Rows with no `instance_id` are skipped silently. No connections, ports, capacity or repair class. |
| Placed site | [`commit_construction_site_system`](../../../src/strategic/site/systems.rs) inserts the `StudioEquipmentState` component (health per instance, permille, starts at 1000) when the variant has instances. | No live writer. `apply_damage` and `repair` have no callers. No system set or plugin owns the component. No operating state, reason codes or capacity. |
| Save | `equipment_state` in `overlays/construction_sites.ron` via [`construction_sites_overlay.rs`](../../../src/io/save/construction_sites_overlay.rs); reload restores health for IDs still in the pinned design. An old save without the field starts at full health. | Save and reload not exercised. |
| Grade data | [`refinery_scenarios.ron`](../../../assets/configs/refinery_scenarios.ron) (version 1): LightSweet, LightSour, HeavySweet, HeavySour; mass cuts per 1000 kg for Gasoline, Diesel and JetFuel, remainder Residue; a `sour` flag; conversion stages hydrocracking, catalytic cracking, coking and reforming. Header marks the shares illustrative. | No API gravity, sulfur mass fraction or density basis. No volume conversion. |
| Planner | [`refinery_planner.py`](../../../tools/mcp/art_pipeline_suite/refinery_planner.py) (read-only panel, shown for refinery roles from `role_workspace.py`) with [`refinery_model.py`](../../../tools/mcp/python/rust_engine_mcp/refinery_model.py). Feed mass in kg, results per grade, all-online against one selected unit offline with per-product deltas. Rust mirror [`refinery_forecast.rs`](../../../src/economy/refinery_forecast.rs) reads the same RON. | Excludes rates, utilities and storage. The formula exists in Python and Rust; Python uses unchecked subtraction where Rust uses `checked_sub`. Keep one formula or add a shared fixture test. |
| Live economy | `ResourceType` ([`p_enumz.rs`](../../../src/entities/types/p_enumz.rs)) has only `Oil` and `Fuel`. The refinery role consumes Oil, Labour and Electricity and produces Fuel. `resource_flow.rs` maps the tag `"Diesel"` to `Fuel`. | `petroleum_inventory.rs` and `refinery_forecast.rs` are declared in [`economy/mod.rs`](../../../src/economy/mod.rs) with no callers, plugin or system. No feature flag; the only guard is the doc comment on `refinery_forecast.rs`. |

**Implementation pass (2026-12-18, unverified).** PK-7 was adopted under operator directive ([decision](../plan_studio_process_kits_v1.md#pk-7-decision-adopted-by-operator-directive-2026-12-18)) and steps 1–6 were implemented. Nothing has been compiled, tested, played or reloaded; the joint session owns step 7.

| Step | Landed in working tree |
|---|---|
| 1 Contract | PK-7 decision: products, kg basis, grade fields, one writer per domain, ordering Equipment apply → refinery shares → resource flow. |
| 2 IDs | `EquipmentRow.instance_id` and `PlacedPiece.instance_id` (`studio_package.rs`); `studio_promote.equipment_instance_ids` rejects missing or duplicate IDs for variants and the install report returns `instance_ids`. |
| 3 Health | `StudioEquipmentRequestQueue` drained by `apply_studio_equipment_requests_system` in `StudioEquipmentSet::Apply` (Update, after `AdvanceSimTick`); `OperatingState` 700/300/1/0 thresholds. Sources: `enqueue_studio_equipment_blast_damage_system` (`studio_equipment_blast.rs`) and scenario steps `DamageEquipment` / `RepairEquipment` (`scenario/equipment_step.rs`, site by catalog id). |
| 4 Grades | `refinery_scenarios.ron` v2 with API gravity, sulfur mg/kg and density kg/m³ (834, 844, 921, 933); one integer cascade checked in Python and Rust against `tools/mcp/python/tests/fixtures/refinery_forecast_cases.json`; planner shows API, sulfur and feed m³. |
| 5 Products | `ResourceType::{Gasoline, Diesel, JetFuel}`, `Fuel` removed with serde alias to Diesel; cargo `Diesel`, `Gasoline`, `JetFuel`, `Residue` (depot sink); consumers moved to Diesel. Refinery produces Gasoline, Diesel, JetFuel and Residue through `RefineryOperation` (`economy/refinery_operation.rs`, `RefineryOperationSet`) and `refinery_batch_step` in `resource_flow.rs`, which debits Oil equal to the batch and scales down to the tightest output room. |
| 6 Readers | Plant card child section `RefineryOpsSection` (`gui/hud/refinery_ops_card.rs`); dump `studio_operations.sites[].equipment` and `.refinery`; Studio `study_operations.site_record` and the operations panel show planned share against measured output, "not measured" when absent. |

**Second pass (2026-12-18, unverified).** Outlets, unit-driven numbers, isolate, repair and feed controls, component aiming and a reference scenario landed uncompiled. Nothing here has been built, tested or played.

| Gap closed | Where |
|---|---|
| Blast mapping honours site rotation and mirror | `construction/studio_equipment_blast.rs` `placed_bay_rect` (rear pad assumed 0) |
| Product outlets: depot civil-market draw for Gasoline, JetFuel and Residue; Recon fronts draw JetFuel, 1 per drone sortie | `economy/logistics/orders/plant_demand.rs` `MARKET_DRAW_PER_MIN` (placeholder 30), `cargo_registry.rs` `has_consumer`, `combat/balance.rs` `jet_fuel`, `combat/drone_missions.rs` |
| Installed units drive power, workers, capacity, cost and labour (replaces LIB-0 rule 4 for refineries) | Kit fields `workers_required`, `power_draw`, `rated_capacity_per_tick`, `install_cost` and `install_labour` in `process_kits/refinery.ron` and `common.ron`; `EquipmentNumbers`, `install_totals`; `apply_sim_profile` `equipment_power`; `studio_estimate::estimate(layout, rate, equipment)`; Python `installed_profile`, `resolved_profile` and `construction_cost`; canonical `sim_profile.json` |
| Defender responses: isolate and restore, repair jobs with time and Steel/Machinery delivered by logistics, feed grade choice saved with the site | `construction/studio_equipment_repair.rs` (`StudioEquipmentCommand`, `StudioEquipmentRepairBook`, `publish_studio_equipment_repair_demands_system`), `OperatingState::Isolated`, `RefineryFeedRequest`, overlay `refinery_feed` |
| Plant card controls: feed selector with four-grade comparison, per-unit isolate, restore and repair, one-unit-offline preview, read-only for foreign sites | `gui/hud/refinery_ops_card.rs` |
| Component aiming: a strike click on a foreign unit snaps to it and shows its piece; own sites never snap | `gui/fire_control/targeting.rs` `fire_control_unit_snap_system`, `StrikePackageIntent::{AddTargetAimed, SetTargetAim}`, `TargetEntry.target_instance` |
| Reference scenario and twin-hydrocracker variant | `assets/scenarios/tests/refinery_outage.scenario.ron`, `assets/buildings/studio/industrial_fuel_refinery.pk7_twin_hc/` |
| Stale Fuel expectations and the scenario step's repeated log | `build_toolbox.rs` test, `tools/sim_review/{construction_chart,chain_charts}.py`, `scenario/equipment_step.rs` |

**Known gaps.** No viewer-scoped visibility, so aiming works on any foreign site. Sorties are not gated on JetFuel. Gasoline has only the market sink. Repair jobs are not saved. Sites without a logistics site id never request repair materials. `baseline_dam_v1.json` still records Fuel. Construction calibration (section 6) is not started. The twin variant has no thumbnail or revisions file.

**Joint session checklist.** See [big test round](test_round_2026-12-18.md).

## 1 · Sign the shared contracts first

Proposals for the PK-7 economy owner and PAR-0 integration owner. Record the agreed invariant once. Split implementation into bounded work after sign-off.

| Authority | Owns | Never infer from |
|---|---|---|
| Plan | Bays, floors, doors, actual occupied mask and equipment transforms | Catalog rectangle, role name |
| Role | Compatible process recipes, economic use, allowed resources, pricing policy | Painted area alone |
| Installed equipment | Stable instances, ports, rated capacity, staffing, service requirements, clearance | Mesh visibility or aggregate tags |
| Construction | Quantity takeoff, bill, labour, progress, commissioning | A single fixed building price |
| Operations | Live allocations, material flow, condition, output and downtime | Forecast or visual effects |
| Catalog | Role and published design discovery, categories and visibility | A second placement geometry model |

Use one immutable compiled design per exact variant, profile and revision. Carry its content hash and referenced kit versions. A placed site owns mutable instance states. Reuse Studio instance IDs from `tools/mcp/python/rust_engine_mcp/study_instances.py`. Export them through `study_equipment.export_rows`, `study_plan.export_plan`, `study_export_extent.canonical_layout` and `studio_promote.install_report`. Reject duplicate IDs, invalid references and unknown required kit versions. Coordinates, array indices, piece type, ECS entity handles and draw IDs cannot be persistence keys. Moving or rotating a unit preserves identity. Duplicating it creates a new identity.

**Simulation ownership.** Resolve one site key plus local instance ID against the pinned design. Keep material and health mutations in their existing simulation owners. Publish immutable summaries downstream to View, Render, UI and the review dump. Reuse named system sets, simulation time and pause behavior. No UI writes to simulation truth, second resource ledger, render-side equipment authority or global schedule change by a worker.

## 2 · First milestone A — equipment is individually playable

**P0.** Two identical hydrocrackers on one site must have separate condition, workload, repair queue and history. Removing one from service changes only the feasible routes that depend on that instance. An undamaged sibling continues within its own capacity and available services.

1. Compile an instance table with local footprint, mounting level, bounds, connections, rated units per tick, recipe capability, service requirements and repair class. Map selection through the same rotation, reflection and origin as placement. Distinguish installed machinery from decorative props.
2. Give each instance integrity, serviceability, operating state, available capacity, reason codes and remaining repair work. Distinguish idle, starved, isolated, derated, offline, destroyed and rebuilding. Missing supply never subtracts health. Building damage remains independent. Do not multiply a loss twice through both parent and component.
3. Let a player select a visible in-game component on an opposing site, inspect the known function and issue a component-level order. Resolve visibility, uncertainty and the outcome through existing game combat rules. Use fictional game resilience classes and authored effects. A storage incident may reduce usable inventory and create a local hazard. A processing incident may remove a conversion path. Neither effect is guaranteed. Keep enemy internals hidden unless revealed by game intelligence.
4. Route damage, accidents, wear and maintenance requests through one simulation owner. Apply deterministic ordering, clamp state, make destruction idempotent, and emit a single condition transition. Preserve accounting for inventory retained, transferred, lost or recovered. VFX consumes the result.
5. Let the defender isolate a unit, choose a bypass, reprioritize repairs, reserve spare parts, reroute feed, import products or rebuild. Charge crews, time, materials and restart costs. Never restore inventory by repairing a tank. Changing camera zoom, LOD, view or unload state must have no economic effect.
6. Use per-site dirty sets and a stable ordered instance table. Recompute capability on condition, connection or policy changes. Keep detailed hit selection separate from off-screen simulation fidelity. Save condition, in-process stocks, repair reservations and progress.

**Entry points.** `src/construction/{building_definitions,studio_entrance}.rs`, `src/entities/{damages,components}.rs`, `src/economy/{supply_chain,facility_inputs,resource_flow}.rs`, `src/entities/production/core/manufacturing_plugin.rs`, `src/gui/hud/plant_info_card.rs`. Trace actual combat damage and repair writers before assigning the adapter. A visual piece disappearing alone fails acceptance.

## 3 · First milestone B — buy a grade, sell a product slate

**Resource decision.** Replace generic finished Fuel with **Gasoline, Diesel and JetFuel** at minimum. Use **CrudeOil** plus a grade key for unrefined stocks. Interpret ordinary road petrol as Gasoline. Keep heavy residue as an accounted stream and allow later sale as a separately specified heavy product. Construction fuel must have an explicit consumer mapping, initially Diesel where appropriate. Never auto-convert old Fuel to every new resource.

| Grade preset | What the player compares |
|---|---|
| Light sweet | Baseline lighter feed, lower sulfur burden |
| Light sour | Comparable density, higher treatment demand |
| Heavy sweet | More heavy material to route, lower sulfur burden |
| Heavy sour | Both conversion and treatment constraints matter |

Store a versioned grade record with API gravity, sulfur mass fraction, density basis and authored cut distribution. Source, supplier and extraction method are metadata. Later add viscosity, contamination, wax, seasonal effects, extraction difficulty and transport penalties independently. API gravity and sulfur alone cannot predict a full yield table. Use scenario-owned assay records with explicit gameplay yields. Never hardcode one country's production pattern.

**Mass first.** Track dry mass or a documented fixed mass unit for each stock and flow. Convert volumes using the declared density basis for tanks and quotes. Preserve lot identity across imports, deposits, extraction, pipes, vehicles, terminals, storage, transfers and exports. Start with segregated grades. Explicit blending must conserve mass and sulfur mass and recalculate density from mass and volume. Do not average API values. Reject incompatible tanks before dispatch.

**Recipe graph.** Define a versioned RON table for inputs, intermediate streams, products, service demands, eligible kit capabilities, capacity and operating modes. Distillation partitions feed. Treatment determines eligibility. Optional conversion changes which intermediate streams can become saleable products. Storage and loading constrain dispatch. Distinguish gasoline, diesel, jet blend stock, qualified finished products, residuals and process use. No automatic qualification of an intermediate as aviation fuel. No guaranteed jet or diesel output merely because a machine exists.

- Replace the current global minimum over required pieces with a capability graph. Sum parallel units only when connected and compatible. Shared utilities, storage and labour are allocated once. Equal port kinds alone do not prove connectivity. Require explicit connections or a declared shared bus with capacity.
- On each due tick, read opening stocks, known service allocations and unit condition. Resolve a feasible run against the selected recipe and policy, reserve inputs and all coproduct destinations, then commit once. Use stable ordering, carry fractional remainders and avoid consuming new output twice in one tick. A full residue tank must slow or stop the affected route. No silent disposal.
- Balance opening inventory plus receipts and explicit material additions against closing inventory, shipments, process use and recorded losses. Include work in progress. Electricity, labour and time have separate units. Restrict player priorities to feasible operating modes. No arbitrary sliders generating free fractions.
- Migrate resource readers together. Inventory, depots, vehicles, air operations, generators, construction bills, orders, contracts, routing, reserve policies, prices, AI, UI, scenario seeds and serialization all need typed products. Search `ResourceType::Oil`, `ResourceType::Fuel`, plain string keys and numeric IDs. Rebuild test scenes explicitly. Reject obsolete schemas clearly.
- Preserve the original notes' longer chain. Fields can back up when evacuation fails. Pipelines, loading racks and terminals have finite capacity. Track reserves by finished product, not aggregate oil wealth. Let import lead time and demand forecasts matter.

## 4 · Player loop and feedback

Before purchase, compare delivered price, grade, shipment size, inbound space, compatible lines, expected daily products, treatment load, residue space, utility demand, operating margin and days of cover by product. Include a reversible **one unit unavailable** comparison for the player's own design. Show the affected route, alternate feasible output and recovery time. Let the player reserve capacity or revise the order before committing.

During operation, show **planned / feasible now / measured / delivered** separately. Explain a change with the responsible instance, binding constraint, stock remaining, next unmet order and available responses. Example UI copy — “Conversion line B offline. Diesel deliveries are drawing from reserve. Switch feed, buy diesel or schedule repair.” Suppress unmeasured numbers. Expose the same feasible actions to AI with its own knowledge limits.

**Agency.** Compare a cheap feed contract against treatment cost, redundancy, storage space and service exposure. Automation can maintain reserves within thresholds and must explain overrides. **Room.** Additional trains, tankage and repair access occupy land and can consume courtyard or service frontage. Preserve clear doors and future expansion. **Readability.** Selecting a warning highlights the correct unit and connected route. Provide a compact summary and drill-down without covering the plan.

## 5 · Close the Studio feedback loop

Use the existing game-test exchange first. A completed sample is historical, not a live feed. Do not introduce a new network service just to show the latest run.

| Signal | Existing source or gap | Work |
|---|---|---|
| Available services | `src/economy/facility_inputs.rs` has workforce and power ratios, grid state and town | Add actual headcounts and delivered quantities where measured. An unmodelled default of 1 is unknown. |
| Inventories and throughput | `resource_flow.rs`, manufacturing writers and `facility_report.rs` | Capture actual committed consumption and production per product. Stock change alone includes shipping. Expected rate is not production. |
| Unit and building condition | Optional Operational and BuildingDamageInfo, aggregate ratings | Publish per-instance state, downtime, repair and missing-component flags. |
| Studio transport | `game_test.py`, existing domain dumps, `sim_run_dump.json`, `study_operations.py`, `operations_panel.py` | Join by run, stable site, variant, profile, revision, hash and tick interval. Reject stale comparisons. Label missing, zero, paused and unsupported separately. |

Record transfers, production, consumption, curtailed amounts and reasons in their authoritative writers. Publish read-only summaries after the simulation step. Each dump system owns one domain. Record elapsed simulation time and unit basis. Avoid per-frame histories. A later live viewer can subscribe to the same snapshot contract if needed.

## 6 · Construction, equipment clearance and access

Current provisional formulas use F foundation bays, B summed bay floors, E exposed storey edges. One bay covers 16 m². One tile floor covers 16 bays. Price is ceil(rate × B / 16). Labour is F + B + E. Framing ticks are max(30, labour). Round each cargo quantity up separately.

| Concrete | Steel | Fuel | Machinery |
|---|---|---|---|
| (F+B)/4 | (B+E)/8 | labour/16 | labour/32 |

A 4×4 bay solid block at one storey gives 48 work units and cargo 8/4/3/2. Two storeys give 80 and 12/8/5/3. These are design fixtures, not engineering measurements. Externalize coefficients with units and versioning. Add soil, foundation type, structure, envelope, installed equipment, finishes, crew productivity and commissioning as explicit contributors. Separate cash, materials and time. Show marginal bill changes in Studio and reconcile with actual delivery and framing. Preserve progress on new saves.

The stock flare is 1×1 bay with a refinery rule of three surrounding bays. An explicit variant override including zero takes precedence over recipe then kit default. Clearance is a gameplay placement rule. Studio and Rust must agree on rotated footprints, building clearance, same-level neighbours, reserved door approaches and blocked exports. Current registration is a load-time check. It does not reserve external land beyond the package or handle future moving machinery. Decide any external easement explicitly before extending the placement contract.

Check that a removed automatic door stays removed, moving the primary preserves intent, and changing a roof feature leaves the entrance alone. A south-facing courtyard door is not automatically a street door. Inspect canonical padding and the final package row before diagnosing a recessed driveway. Verify clearances and entrances after reload and every rotation/reflection.

## 7 · Dispatch and acceptance

| Order | Owner and scope | Exit evidence |
|---|---|---|
| 0 | Integrator with economy, construction and damage owners | Approve PK-7 unit identity, quantity basis, product IDs, graph and writer ordering. Inventory existing edits and dependencies. |
| 1A and 1B together | Studio package identity and equipment condition owner alongside petroleum data and logistics owner | Two distinct identical machines survive placement. Four crude grades and three finished products remain distinct end to end. |
| 2 | Economy owner integrates graph and condition with facility inputs | A unit outage changes feasible production. A healthy sibling and unaffected routes keep operating. Material ledger balances. |
| 3 | Operations, plant card and Studio readers | Per-product measured deltas, service limits, recovery actions and matching design revision. |
| 4 | Construction, design tools, logistics and AI | Calibrated quantities, access, product-specific demand, import alternatives and reserve behavior. |
| 5 | Joint verification with user | Rebuild test fixtures, capture evidence, update partial tickets and only then consider closure. |

**Reference scenario.** Compare two plans using the same refinery role and equal starting stocks. Give one an optional conversion path and the other parallel capacity. Compare light sweet against heavy sour, then vary sulfur alone and density alone. Predict outputs before ordering. Commission, run to steady supply, record one baseline interval, take one instance offline via a deterministic scenario event, exhaust a product reserve, redirect a shipment, repair, restart and reload. Repeat with a full coproduct tank, insufficient power and missing ratings. Verify no duplicated stocks, no false output while paused, and no result changes from camera or minimap state. Separately exercise the player selection and visibility rules. Never assume every outage produces the same product deficit.

**Sequencing and rollback.** Keep contract ownership centralized and B/C scopes disjoint. Land data definitions, compiler, runtime writers, readers and fixtures in separate scoped changes. Keep generated assets out of source edits. On contract failure revert the affected feature slice as a unit and regenerate fixtures. Never silently substitute a generic fuel or a healthy building. No automated runs until the joint session. Then use the repository heavy wrapper, one job at a time, focused Python and Rust coverage, a scored Studio playcheck and board validation. Log results against ART-AUTHOR, ART-PLACE, PAR-0 and PK-7 with gaps still open.

## Sign-off status (2026-12-18)

| Order | State | Evidence |
|---|---|---|
| 0 | Adopted under operator directive; economy owner sign-off still pending | [PK-7 decision](../plan_studio_process_kits_v1.md#pk-7-decision-adopted-by-operator-directive-2026-12-18) |
| 1A, 1B | In code, tested | Pinned `-p<k>` ids carry equipment ids; Gasoline, Diesel, JetFuel and Residue stay distinct through the dump |
| 2 | In code, tested on the Studio plot | One hydrocracker down leaves output unchanged (spare line); both down shift 349/316/169/166 ‰ to 250/300/120/330 ‰; repair restores baseline. [Results](test_round_2026-12-18.md#results-2026-12-18) |
| 3 | Partial | `operations_stages` dump and plant card read the shares; Studio reader of measured deltas not run |
| 4 | Open | Calibrated quantities, product-specific AI demand and JetFuel-gated sorties |
| 5 | First joint round done | Remaining: save/reload, old Fuel save, lamps on open-yard-edge designs, re-export of `pk7_twin_hc`, big-map power, `baseline_dam_v1.json` Fuel row, repair jobs in saves |

Handoff to code: the next worker starts from the open rows in this table and the PK-7 card. The intermittent combat test is tracked separately as TEST-FORT.
