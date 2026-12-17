# Codebase index v1 · Bevy 0.20

Paths below start at the repository root. Each row points to a definition. Read the plugin's `build` method for registration and ordering. Table order has no scheduling meaning. See [handoff](handoff/README.md) for active lanes and [the board](coder_todos_v1.md) for priorities.

## Simulation and persistence

| Responsibility | Definition | Public types and ECS sets |
|---|---|---|
| Engine phases | src/engine/sets.rs | GameSystemSet |
| Operator input and tick advancement | src/systems/sim_control.rs | SimStepClock resource, SimControlSystemSet (ApplyOperatorInput, AdvanceSimTick) |
| Scenario scripts | src/scenario/scenario_runner.rs | ScenarioScriptSystemSet |
| DamFlood timeline | src/scenario/dam_flood/mod.rs | DamFloodStage, DamFloodBenchmarkBook, DamFloodPlugin |
| Water lab | src/scenario/water_lab/scene.rs | WaterLabScene, WaterLabPlugin |
| Simulation effects | src/sim/effects/drain.rs | SimEffectSystemSet |
| Compute dispatch | src/compute/compute_dispatch_graph.rs | ComputeDispatchPlugin, ComputeDispatchSystemSet |
| Chunk generation | src/terrain/generation/chunk_worldgen_scheduler.rs | ChunkWorldgenSchedulerPlugin |
| Terrain deformation | src/terrain/ground_deform.rs | GroundDeformPlugin, GroundDeformSet |
| Atmosphere | src/systems/atmosphere/pipeline.rs | AtmospherePipelineSet |
| Weather | src/systems/weather/mod.rs | WeatherSimulationPlugin |
| Surface water | src/systems/water/solver_tick.rs | WaterClock, SurfaceWaterSolverPlugin |
| Water presentation snapshot | src/systems/water/visual_frame.rs | SurfaceWaterVisualFrame |
| Simulation attention | src/systems/sim_attention.rs | SimAttentionFrame, SimAttentionPlugin |
| Substrate state | src/substrate/registry.rs | WorldSubstrateRegistry resource, SubstratePersistSnapshot |
| Streaming | src/io/streaming/mod.rs | StreamingSpinePlugin |
| World saves | src/io/save/pipeline.rs | WorldSaveSpinePlugin |
| Transport persistence | src/systems/transport/persistence.rs | TransportNetworkPersistencePlugin |

## Construction, networks and economy

Preview submits intent. BuildPlanningPlugin in src/construction/mod.rs schedules `execute_construction_plans_system` from src/construction/construction_pipeline.rs. Keep gameplay mutations in the [execute path](construction_invariants.md).

| Responsibility | Definition | Public types and ECS sets |
|---|---|---|
| Transport topology | src/infrastructure/transport/graph.rs | TransportGraph resource |
| Edge construction state | src/strategic/construction_book.rs | CorridorConstructionBook resource |
| Transport simulation | src/systems/transport/mod.rs | TransportSimulationPlugin |
| Freight routing and dispatch | src/economy/logistics/mod.rs | LogisticsThroughputPlugin, LogisticsSimulationSet |
| Order processing | src/economy/logistics/orders/plugin.rs | LogisticsOrdersPlugin, LogisticsOrdersSet |
| Rail reservations and signal snapshot | src/economy/logistics/rail_dispatch.rs | RailSignalFrame |
| Rail route planning and publication | src/systems/navigation/rail_legs.rs | plan_rail_legs_system, publish_rail_signal_frame_system |
| Lot preview | src/construction/lots.rs | LotPaintGhost, LotPaintPointer |
| Yard placement and capacity | src/construction/site_staging.rs | SiteStagingArea, DepotYard, TruckLot, LotPlanQueue |
| Industrial activation | src/economy/activation/bridge.rs | IndustrialActivationPlugin |
| Production runtime | src/systems/production/runtime.rs | ProductionRuntimePlugin |
| Published manufacturing rate | src/entities/production/core/manufacturing.rs | ManufacturingNode.current_throughput |
| Power line requests | src/construction/power_lines/request.rs | PowerLineRequest, PowerGridBuildLog |
| Building connections | src/infrastructure/utility/building_attach.rs | PowerAttachBook |
| Power simulation | src/entities/production/power/systems.rs | PowerRuntimePlugin |
| Network flow | src/entities/production/power/flow.rs | PowerFlowBook |
| Switching | src/entities/production/power/switches.rs | PowerSwitchBook, PowerSwitchRequest |
| Faction power planning | src/ai/faction/power.rs | PowerStep, plan_power_step, ai_power_grid_system |
| Trips | src/entities/production/power/trips.rs | PowerTripBook |
| Power persistence | src/systems/production/serialization.rs | PowerSerializationPlugin |
| Faction decisions | src/ai/faction/mod.rs | FactionAiPlugin, FactionAiSet |
| Research | src/research/mod.rs | ResearchCapabilityPlugin, ResearchCommandQueue, ResearchSystemSet |
| Combat registration | src/combat/mod.rs | CombatPlugin |

## Player UI and presentation

UI and rendering consume simulation snapshots. Reuse the existing representation and extraction paths. In Update, ViewportPipelineSet::Resolve runs inside ViewRepresentationSystemSet::ResolveViewport.

| Responsibility | Definition | Public types and ECS sets |
|---|---|---|
| HUD and map bounds | src/gui/in_game_hud.rs | InGameHudPlugin, SimulationViewportSyncSet |
| Pointer routing | src/gui/hud/simulation_pointer_gate.rs | PointerGateSet |
| View authority | src/gui/view_authority.rs | ViewManager, ViewAuthoritySystemSet |
| View representation | src/gui/view_representation.rs | ViewRepresentationSystemSet |
| Representation policy | src/gui/representation_policy.rs | RepresentationResult |
| Viewport resolution | src/render/viewport_pipeline.rs | ResolvedViewports resource, ViewportPipelineSet |
| Preview assembly | src/preview/job.rs | PreviewAssemblyJob |
| Truck presentation | src/presentation/truck_view.rs | TruckPresentationIndex |
| Plant and site phase updates | src/presentation/mod.rs | PresentationAsmPlugin, sync_plant_visual_from_mfg, sync_site_visual_from_fire |
| Visual phase and age | src/presentation/visual_asm.rs | VisualActionState, VisualActionPhase, tick_visual_action_age |
| Fire frame data | src/render/extraction/sim_visual_extract.rs | FireVisualFrame |
| Fire extraction scheduling | src/render/extraction/fire_visual_extract.rs | FireVisualFramePlugin, FireVisualFrameSet |
| Per-view fire data | src/render/extraction/fire_view_extract.rs | FireVisualFramesByView |
| Overlay buffers | src/render/pipelines/overlay_field_buffers.rs | SharedOverlayFieldBuffers resource |
| Overlay ordering | src/render/pipelines/core2d_overlay_order.rs | Core2dOverlaySet |
| Audio mixing | src/audio/mix_frame.rs | AudioMixSet |

## Review and tools

- Use `node tools/validators/ticket_board.mjs <ID>` for one card and its signatures. Omit the ID to validate the [board](coder_todos_v1.md).
- src/dev/sim_run_dump_power.rs owns PowerStageSnapBook and power_flow_value. tools/sim_review/power_town_table.py scores the stages. src/dev/sim_run_dump_rail.rs owns RailTrackSeries.

- src/dev/sim_run_dump.rs defines SimRunDumpPlugin, SimDumpSet and SimRunDump. Domain systems publish their sections. The debug writer emits `sim_run_dump.json`.
- tools/sim_review/playcheck.py runs the build, capture and scoring loop. tools/sim_review/score_dump.py produces the matrix and dashboard. tools/sim_review/charts_all.py generates optional charts. See [review instructions](../../tools/sim_review/README.md) and [test commands](../../docs/TESTING.md).
- tools/mcp/python/rust_engine_mcp/server.py is the [MCP server](../../tools/mcp/README.md). See [validators](../../tools/validators/README.md) for standalone checks.
