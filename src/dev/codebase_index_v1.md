# Codebase index v1 · Bevy 0.20

Paths below start at the repository root. Each row points to a definition. Read the plugin's `build` method for registration and ordering. Table order has no scheduling meaning. See [handoff](handoff/README.md) for active lanes and [the board](coder_todos_v1.md) for priorities.

## Simulation and persistence

| Responsibility | Definition | Public types and ECS sets |
|---|---|---|
| Engine phases | src/engine/sets.rs | GameSystemSet |
| Live plugin registration | src/engine/engine_with_worldgen.rs | EnginePlugin::build assembles the app from src/main.rs. src/engine/engine.rs holds the legacy stub. |
| Drone inventory by role and catalog | src/combat/drone_missions.rs | DronePackage, count_catalog |
| Fire material properties | src/terrain/fire/fuel.rs | FuelMaterialKind, FuelMaterialDef, fuel_material_def |
| Operator input and tick advancement | src/systems/sim_control.rs | SimStepClock resource, SimControlSystemSet (LatchStep in First: a single step runs one whole frame; ApplyOperatorInput, AdvanceSimTick); SimDayClock (game clock: HUD, sun, sky, lamps; writer publish_sim_day_clock), SimControlState.day_length_secs (Options → Day length, scenario SetDayLength) |
| Whole-map work spread over frames | src/systems/map_round.rs | MapRound (ROUND_CELLS_PER_FRAME cells a frame; `turn`, `elapsed`, `at_start`). Used by strategic coupling, fuel moisture, chunk ecology, background hydrology, logistics overlay, stand census and flood. Water steps spread separately: WaterAdvance (surface_water.rs), WATER_SPREAD_MS (solver_tick.rs); FloodSiteReadinessBook is a dense grid (`depth_at`) |
| Generated river channels | src/terrain/generation/river_channels.rs | lay_river_channels, RiverChannels (beds, land shape). Called by the world-gen finalize step around apply_water_grid_with_beds |
| River network of a whole map | src/terrain/generation/river_template.rs | draw_template (springs, ways, joins, lakes, side streams, bends), Template, RiverWish. Used by lay_river_channels only |
| Sea share and beaches | src/terrain/generation/coast.rs | limit_sea, max_sea_share, near_sea. Used by compute_tiling_parallel |
| Simulation chunks of menu worlds | src/terrain/generation/world_chunks.rs | sync_world_chunks (chunk spawner outside test scenes), open_world_in_tile_editor |
| Play an edited map | src/terrain/generation/edited_ground.rs | EditedGround, OpenedWorldGround, PlayEditedGround (message). Sent by gui/editor/map_editor/play.rs, applied by world generation |
| A dam's own axes | src/construction/dam_barrier.rs | DamBody::downstream (writer aim_dam_at_its_river_system), DamTurn, dam_powerhouse_tiles; DamBody::powerhouse_causes, damage_cause_line |
| Plan for a dam at any place | src/construction/dam_site_plan.rs | plan_dam_site (pure: level, banks, digging, flooded land), DamSitePlan, DamWish, DamSiteProblem |
| Dam preview and earthworks | src/construction/dam_works.rs | DamPlanView resource (plan under the build ghost, water level the player sets), DamWorks component (open earthworks and planned crest; saved in the destruction overlay), DamWorksPlugin. The dam holds water once DamWorks::done |
| Optional ice age | src/terrain/generation/glacial.rs | GlacialParams, glaciate, GlacialHistory |
| Scenario scripts | src/scenario/scenario_runner.rs | ScenarioScriptSystemSet |
| DamFlood timeline | src/scenario/dam_flood/mod.rs | DamFloodStage, DamFloodBenchmarkBook, DamFloodPlugin |
| Water lab | src/scenario/water_lab/scene.rs | WaterLabScene, WaterLabPlugin |
| Road lab in the game | src/scenario/road_lab_scene/mod.rs | RoadLabScene, RoadLabScenePlugin |
| Simulation effects | src/sim/effects/drain.rs | SimEffectSystemSet |
| Compute dispatch | src/compute/compute_dispatch_graph.rs | ComputeDispatchPlugin, ComputeDispatchSystemSet |
| Chunk generation | src/terrain/generation/chunk_worldgen_scheduler.rs | ChunkWorldgenSchedulerPlugin |
| Terrain deformation | src/terrain/ground_deform.rs | GroundDeformPlugin, GroundDeformSet |
| Atmosphere | src/systems/atmosphere/pipeline.rs | AtmospherePipelineSet |
| Weather | src/systems/weather/mod.rs | WeatherSimulationPlugin |
| Surface water | src/systems/water/solver_tick.rs | WaterClock, SurfaceWaterSolverPlugin |
| Fire chunks without heat | src/systems/fire/chunk_fire_overlay.rs | FireColdChunks (writer: the overlay tick). The ember system skips them; a chunk written after the tick is read again |
| Height changes waiting for terrain | src/substrate/registry.rs | WorldSubstrateRegistry::add_height_delta is the only way in; it marks the chunk pending |
| Water presentation snapshot | src/systems/water/visual_frame.rs | SurfaceWaterVisualFrame |
| Simulation attention | src/systems/sim_attention.rs | SimAttentionFrame, SimAttentionPlugin |
| Street orientation and block edges | src/strategic/settlement/block_frame.rs | BlockFrame, BlockFrameBook, street_edge_tiles |
| Substrate state | src/substrate/registry.rs | WorldSubstrateRegistry resource, SubstratePersistSnapshot |
| Streaming | src/io/streaming/mod.rs | StreamingSpinePlugin |
| World saves | src/io/save/pipeline.rs | WorldSaveSpinePlugin |
| Save file RON I/O | src/io/save/ron_file.rs | `write_ron_file`, `read_ron_file`. Every overlay writes and reads its RON through these. Overlays keep capture, schema checks and migration. |
| Particle raster kernel | src/render/pipelines/particle_raster.rs | `ParticleRasterSpec`, `ParticleRasterLayouts`, `ParticleRasterBindings`. Shared by the fire and water particle passes, which keep their own globals, shader, queue site and draw call. |
| Transport persistence | src/systems/transport/persistence.rs | TransportNetworkPersistencePlugin |

## Construction, networks and economy

| Building catalog (CAT-0 vocabulary) | Definition | Ownership |
|---|---|---|
| Role (was "catalog row") | assets/configs/buildings/<role_id>.json → src/construction/building_definitions.rs `BuildingDefinition` | `init_building_definition_registry` inserts `BuildingDefinitionRegistry`. Role-only rows are process templates, never standalone placement choices. _legacy_plans.json retains historic placements. The role owns the process (inputs, outputs, power, workers), `library_visibility` and `library_subcategory`. The role loader and taxonomy validator exclude the shared Studio limits document by `studio_package_limits_v1` schema; package validation retains its own reader. |
| Studio equipment clearance | src/construction/studio_entrance.rs `EquipmentSpecBook` | Construction reads kit and recipe clearances once at variant registration. Explicit variant radius, including zero, overrides recipe and kit defaults. Block conflicts before profile registration. |
| Building variants (LIB-1) | assets/buildings/studio/*/library.json → src/construction/building_definitions.rs `file_to_definition`, `BuildingDefinition.base_catalog_id` | A variant is the base row plus its package footprint, name and height. Process readers key on `BuildingDefinitionRegistry::process_catalog_id`; studio_estimate::estimate prices bay floors, derives StudioMaterials from decks, foundations and exposed edges and sets framing ticks. Dimension-only legacy variants retain area scaling. Saves carry the variant id; a missing variant loads as its base. |
| Pilot catalog | src/construction/pilot_catalog.rs `PilotCatalog::shared()` | Loaded once through a `OnceLock`; resolvers take `&PilotCatalog`. `load_from_disk` is for `shared()` and tests only. |
| Blueprint presets (FEAT-8) | src/construction/construction_queue_intent.rs `SessionBlueprintPresets`, `ConstructionQueueIntent::CaptureBlueprintPreset` → src/gui/hud/blueprint_presets.rs `BlueprintPresetsPlugin` | Build tray captures the latest staged building and browses captured and imported presets. The UI only writes intents; `apply_construction_queue_intents` owns the store and queue. Captures are session-only. |
| Building library snapshot | src/construction/library_taxonomy.rs `BuildingLibrary` | Sole writer `publish_building_library`, on registry or research change. Map editor toolbox, sim build picker and AI (`mark_locked`) only read it; research locks carry their reason |
| Building Library taxonomy | assets/configs/buildings/library_taxonomy.ron → src/construction/library_taxonomy.rs `LibraryTaxonomy`, `LibraryVisibility` | Menu placement is declared, never inferred. `BuildingDefinitionRegistry::player_defs_in_category` and `menu_rows::category_section` feed the sim picker and editor toolbox. Checked by `tools/validators/building_library.py`. |
| Plan and role preview | tools/mcp/python/rust_engine_mcp/study_plan.py, study_role.py, game_test.py | Plan owns physical edits. Role review projects inputs, outputs and tag effects, then applies only catalog_id. The Studio comparison never writes game state. |
| Local wall finish | tools/mcp/python/rust_engine_mcp/study_wall_finish.py, design_study.py | Model-space wall keys survive camera rotation. Game tests and the export gate share wall_section_problems_for_study; the engine reads the exported sections. |
| Sparse placement | src/construction/preview_commit_guard.rs, src/strategic/site/validation.rs | placement_tiles and PlacementWorldContext::evaluate_placement read the transformed placement snapshot for preview and checked placement. Legacy callers retain rectangular fallback. |
| Design, export, variant | assets/staging/artist_studio/Building/ (design) · assets/buildings/studio/<definition_id>/ (variant package) | Studio owns designs and exports; promote writes variants. See [plan_building_catalog_v1.md](plan_building_catalog_v1.md#the-vocabulary-one-word-per-thing). |
| Parts (was "module library", APS "Catalog" tab) | assets/configs/buildings/_module_index.ron → src/construction/procedural/module_index.rs `ProceduralModuleRegistry` | MCP art lane registers GLB parts; not buildings. |
| Tile states (was tile "variants") | assets/configs/buildings/_variant_catalog.ron → src/construction/procedural/tile_variant_resolver.rs `VariantCatalog` | Conditions of a drawn tile (clean, burning, under construction), not building variants. |

| Streetscape presentation | Definition | Ownership |
|---|---|---|
| District palette | src/construction/procedural/palette_catalog.rs | init_palette_catalog_registry inserts PaletteCatalogRegistry. resolve_palette_variation selects ResolvedPaletteVariation from the lot seed, module and palette. |
| Street furniture | src/construction/procedural/street_furniture.rs | derive_street_furniture turns block footprints (StreetFurnitureSite) into StreetFurnitureItem per TileEdge. Pure and seeded; no production caller yet (FEAT-18). |
| Atlas metadata | src/construction/procedural/tile_atlas_index.rs | TileAtlasRegistry loads TileAtlasEntry.variants from each indexed metadata file. |
| Tile appearance | src/construction/procedural/tile_variant_resolver.rs | resolve_tile_variant_with_palette preserves the simulation frame. src/construction/procedural/tile_visual_state.rs calls the base resolver. Buildings are never stamped into the ground bake. |

Preview submits intent. BuildPlanningPlugin in src/construction/mod.rs schedules `execute_construction_plans_system` from src/construction/construction_pipeline.rs. Keep gameplay mutations in the [execute path](construction_invariants.md).

| Responsibility | Definition | Public types and ECS sets |
|---|---|---|
| Transport topology | src/infrastructure/transport/graph.rs | TransportGraph resource |
| Road widths and cross-section bands | src/construction/road_look.rs | RoadBand, RoadBandKind, tier_width, road_cross_section |
| Drawn road closed by debris (same rule as the routes) | src/construction/road_look.rs | `debris_closes_road`, `RoadLookReads::state` (road drawing, street lamps, road card) |
| Dry start of the premade dam map | src/scenario/dam_flood/author_valley.rs | `dry_dam_water_grid_system` |
| Dam gate and turbine settings in a save | src/io/save/construction_sites_overlay.rs | `SavedDamControl`, `SavedConstructionSite::dam_control` |
| Settled chunks of territory control | src/combat/relax.rs | `PresenceCache` (system `Local`), `ControlRelaxation` |
| Ground hidden from a radar | src/combat/air_defense/coverage.rs | RadarMaskView, RadarEye, hidden_area_strokes; drawn by the front mesh and the air coverage lens |
| Grid node health and knockout preview | src/construction/power_lines/node_damage.rs | PowerNodeDamageBook, PowerNodeHealth, PowerNodeKind, preview_island_offline_from_node_knockout |
| What a power cut would switch off | src/construction/power_lines/cut_input.rs | PowerCutPreview (writer preview_power_cut_hover_system), read by the HUD hover card |
| Fallen bridge rebuild order | src/construction/bridges.rs | BridgeRebuild, bridge_rebuild, line_on_order. The road card (HudRoadRebuildReport) and the AI both queue it |
| Sites trucks cannot reach | src/construction/way_in.rs | WayInBlocked (`named`, `line`), plan_way_in (pure: grading and road tiles), WayInSet |
| Construction machines | src/economy/logistics/orders/machines.rs | VehicleMode::Machine, MachineSpecs (`construction_machines.ron`), BuyMachine / SendMachine / CallBackMachine; snapshot rows `machines`, `machine_yards` |
| Land tools of the Ecology menu | src/construction/land_work.rs | LandTool, LandWorkGhost (preview only), LandWorkPlugin; sends GroundJobRequest::OrderLand |
| Ground jobs that open a way | src/construction/ground_jobs.rs | GroundJobBook (sole writer), GroundJobsFrame (read), GroundJobRequest, MachineWorkRates, GroundJobsSet |
| AI purchase of construction machines | src/ai/faction/machine_yard.rs | AiMachineBuying, ai_buy_machines_system, plan_machine. Sends the same purchase request as the player; yard room through ai_extend_yard_for_a_machine_system in truck_yard.rs |
| Way-in section of the site card | src/gui/hud/ground_job_card_section.rs | GroundJobCardView (sole writer publish_ground_job_card_system), ground_job_lines. Reads GroundJobsFrame and WayInBlocked |
| Ground jobs in the run report | src/dev/sim_run_dump_ground_jobs.rs | dump_ground_jobs_section |
| What damaged a grid node | src/construction/power_lines/node_damage.rs | `PowerNodeHealth::causes`, `damage_node_by`, `damage_cause_line` |
| Edge construction state | src/strategic/construction_book.rs | CorridorConstructionBook resource |
| Transport simulation | src/systems/transport/mod.rs | TransportSimulationPlugin |
| Freight routing and dispatch | src/economy/logistics/mod.rs | LogisticsThroughputPlugin, LogisticsSimulationSet |
| Order processing | src/economy/logistics/orders/plugin.rs | LogisticsOrdersPlugin, LogisticsOrdersSet. PlantStockMirror is written only by apply_logistics_order_requests_system through bridge_plant_stock. settle_contents_releases_system then publishes surviving whole units. LogisticsOrdersSet::Step runs after facility buffer hydrate. |
| Stored plant contents | src/economy/resource_flow.rs | PlantContentsBook (product per tank in `assigned`, sole writer allocate_plant_contents_system), StorageRole, ContentsReleaseQueue, AcceptedReleaseInbox. Fuel by user and tank: src/dev/fuel_audit_v1.md. ResourceFlowNode owns physical inventory and buffer_by_tag. Facility overlay restores typed and tagged stock and contents. |
| Finite spill fire | src/systems/fire/contents_spill.rs | ContentsSpillBook (writer: consume_accepted_releases_system, before site_fire_exposure_tick). Fire overlay saves remaining spills and consumed incident IDs. `Escape` (resource_flow.rs) says how contents left: Struck throws them away from the hit, Split pours them through the tear. burns_out_in_secs gives the time left. |
| Equipment heat | src/construction/studio_equipment_fire.rs | EquipmentHeatBook (writer: warm_equipment_system, after the spill step). enqueue_equipment_fire_damage_system sends wear to StudioEquipmentRequestQueue before StudioEquipmentSet::Apply. Keyed by site id and unit; saved in the fire overlay. |
| Tank burst | src/construction/studio_tank_burst.rs | burst_hits_neighbours_system reads new spills once and sends the shock and flying plates to StudioEquipmentRequestQueue through EquipmentStrike::site (studio_equipment_blast.rs), so one tank can set off the next. |
| Fire department | src/systems/fire/fire_department.rs | FireDepartmentBook (calls and engines out) and FireHoses, sole writer run_fire_calls_system; FireTargets, sole writer list_fires_system. Send or recall with FireDispatchRequest. Spill, ground and equipment heat owners read FireHoses. Station, its engines and their bays (StationBays, sole writer lay_out_fire_stations_system): src/economy/logistics/orders/fire_station.rs, its doors: src/render/pixel_world/fire_station_doors.rs, paving read by trucks: PavedTiles in src/systems/navigation/offroad_speed.rs, its look: src/render/pixel_world/fire_station_look.rs. Panel: src/gui/hud/emergency_panel.rs. The edges of calls: FireCallRings, sole writer mark_fire_calls_system, drawn by src/render/pixel_world/call_ring.rs. Drawing: src/render/fire_vfx/water_jets.rs. Calls are saved in the fire overlay. |
| Vehicle wrecks | src/economy/logistics/orders/wrecks.rs | VehicleWreck in LogisticsOrderSim.wrecks (order sim writes, saved); RoadWrecks (narrow places and turns, not saved), narrows written by publish_road_narrows_system. Read WreckRow from the snapshot. Closed places: publish_wreck_route_blocks_system in debris_block.rs. Clearing: src/construction/wreck_clearing.rs (part of GroundJobBook). Drawn by src/presentation/wreck_view.rs and src/render/fire_vfx/wreck_smoke.rs |
| Hit effect | src/render/fire_vfx/blast_burst.rs | blast_burst_rows, fuel_fireball_rows and split_jet_rows (burning jet from a tank torn by heat), pure functions of seconds since the release. SimStepClock::part_secs gives the time between steps for drawing. |
| Vehicle cargo release | src/economy/logistics/orders/vehicle_cargo_release.rs | cargo_release_done on LogisticsOrderSim, keyed by VehicleId. Pickup clears the key. Fire and blast snapshot aboard cargo before assignment cleanup. |
| Magazine loss | src/combat/magazine_loss.rs | MagazineLossBook.spent keyed by site or callsign. Combat owns remaining rounds. |
| Fixed-site magazine save | src/io/save/site_magazine_overlay.rs | SiteMagazineHydrateState restores rounds and MagazineLossBook after construction sites. ensure_air_defense_sites_system then cannot refill a spent magazine. Hydrate retries until each saved site has a magazine. |
| Truck following and give-way | src/economy/logistics/orders/road_queue.rs | RoadQueue: derived field of LogisticsOrderSim, rebuilt each tick by `advance_vehicles`, read by `advance_road_vehicle`. A truck slows for the one ahead or for a crossing truck nearer the corner, and still creeps |
| Trucks leaving rising water | src/economy/logistics/orders/flood_shelter.rs | FloodShelterTuning (`flood_shelter.ron`); child of the order sim |
| Road span condition | src/economy/logistics/routes.rs | RoadSpanState (`TruckRoadNetwork::edge_span_state`): Open speed, Blocked, or Gone |
| Off-road reluctance | src/economy/logistics/routes.rs | OFFROAD_RELUCTANCE weighs off-road effort against road effort in `truck_road_route` (user decision: take the road even at 10x the length) |
| Off-road runs and mud track | src/economy/logistics/track_wear.rs | OffroadRun, `offroad_runs`, TrackWearBook. A run between two roads (`gap`) wears into a track |
| Flood and fallen-bridge damage to trucks | src/economy/logistics/orders/vehicle_flood.rs | `LogisticsOrderSim::vehicle_water_wait` (trucks waiting short of water), FloodEffect, `flood_effect`, `apply_order_sim_vehicle_flood_system` (inside LogisticsOrdersPlugin), `report_vehicle_flood_losses_system`. Wear and losses are written only through `LogisticsOrderSim::apply_vehicle_flood` |
| Replacing a truck that is cut off from its loads | src/economy/logistics/orders/fleet_growth.rs | `CUT_OFF_TICKS`, `LogisticsOrderSim::pickup_cut`, `LogisticsOrdersSnapshot::pickup_cut` |
| Clear an area, felled timber | src/construction/land_clearing.rs | `LandClearingRequest` starts or stops a `LandClearing` job (sole writer); it lists felled tiles in `StandClearArea` for ecology (`stand_works::standing_cell` rates the wood) and hauls `Timber` through ordinary orders. Tool preview `ClearAreaGhost`; card in gui/hud/ruin_card.rs; saved in the destruction overlay |
| Rain on fire | src/systems/fire/cell_spread.rs | `fire_strength_in_rain` weakens every fire evenly up to `RAIN_BLOCKS_SPREAD_MM_H` (5 mm/h), which puts it out; read by the cell, chunk, ember, site and bridge fires. Rain levels: assets/configs/weather/weather_v1.ron `low_humidity_load` |
| Road works drop-off yard | src/construction/corridor_works.rs | `drop_off_yard` lays a SiteStagingArea beside the road for each CorridorWorksSite; lines of one owner within its search radius share one yard and one merged bill (`CorridorWorksBook::open_at`); drawn by src/render/pixel_world/yards.rs; gone with the works |
| Where a road's trucks tip, and what depots keep in stock | src/construction/corridor_works/road_tip.rs | `move_road_tips_system` (writes a works site's position), `stock_road_depots_system` |
| Which depot builds a road, and when it starts | src/construction/corridor_works/yard_slots.rs | RoadWorksRules (`road_works.ron`), RoadDepot, YardSlot; `assign_works_yards_system`. RoadDepotChoice (corridor_works.rs, written by the road sheet) |
| How a road depot finds its work | src/construction/corridor_works/yard_reach.rs | YardSearch (automatic or manual, radius), YardSearchRow (saved), YardSearchCommand (applied by `apply_yard_search_commands_system`); card and tool: src/gui/hud/yard_search_card.rs (YardSearchTool, YardSearchRing); drawn by src/render/pixel_world/call_ring.rs |
| Road building stages | src/construction/road_crews.rs | RoadJob in `GroundJobBook.roads` (sole writer `build_roads_system`), RoadStage, RoadLine, RoadCrewSpeeds |
| Road depot building | src/economy/logistics/orders/road_depot.rs | ROAD_DEPOT_CATALOG_ID, `lay_out_road_depots_system`, `tag_road_depots_as_order_sites`; look in `src/render/pixel_world/road_depot_look.rs` |
| Depot jobs | src/construction/corridor_works/yard_reach.rs, yard_slots.rs | `YardSearchCommand` (Raise, Pause, Stop, Help); `settle_stopped_jobs_system` keeps what is laid and sends the rest back |
| Depots that build one road together | src/construction/corridor_works/road_share.rs | Helpers bring an equal part of what is missing; one at the far end builds from there |
| Which lane road work closes | src/construction/corridor_works/lane_closure.rs | One place, one lane on the truck's side; trucks take turns past it |
| Depot extension | src/construction/depot_grow.rs | `DepotGrowQueue`, `GrowOffer`; plan, execute, then `remap_grown_depots_system` moves jobs and radius with the yard |
| Depot row of the road sheet | src/gui/hud/road_depot_row.rs | RoadDepotText, RoadDepotButton |
| Road depot sizes | src/economy/logistics/orders/road_depot.rs | DepotSize (loaders, search radius, longest road), `tag_road_depots_as_order_sites`; looks in src/render/pixel_world/road_depot_look.rs |
| Grading a works yard before it opens | src/construction/yard_grading.rs | YardGrading (sole writer `grade_works_yards_system`) |
| Kerbs, sign and lamps at a yard's gate | src/render/pixel_world/yard_gate_look.rs | GateSpots, `push_gate`; lamps in yard_lights.rs |
| Works yard unloading speed | src/economy/logistics/orders/yard_surface.rs | WorksYardRow, `works_yard_mul`; sole writer `sync_works_yards_system` |
| Yard lighting mast and working beacon | src/render/pixel_world/yard_lights.rs | YardLightPlaces (writer `yards::sync_pixel_world_yard_stock`), YardLampAnchors (writer `sync_yard_lights`) read by the lamp light pool |
| Bins, crew and barriers drawn in yards | src/render/pixel_world/yard_look.rs | StripLayout |
| Parking slots of standing trucks | src/presentation/truck_view.rs `StandSlots` | Drawing only; keeps a parked truck in its slot when others come and go |
| Trucks drawn between bay and road | src/presentation/truck_view.rs | YardDrive component, sole writer `park_trucks_in_yard_bays`: trucks idle, handling or queued to pull out stand in depot bays and drive to and from them |
| Road Lab test-only scale harness | src/economy/logistics/orders/road_lab.rs, road_lab/ | emit_scale; separate graph, order-clock and motion evidence; tools/sim_review/road_lab_scale.mjs validates one case/process |
| Rail reservations and signal snapshot | src/economy/logistics/rail_dispatch.rs | RailSignalFrame |
| Rail route planning and publication | src/systems/navigation/rail_legs.rs | plan_rail_legs_system, publish_rail_signal_frame_system |
| Lot preview | src/construction/lots.rs | LotPaintGhost, LotPaintPointer |
| Yard placement and capacity | src/construction/site_staging.rs | SiteStagingArea, DepotYard, TruckLot, LotPlanQueue, GroundHeights, YardWait, YardTier, WaitingLot, FirstYard, choose_joined_depot_yard, yard_track, yard_way_out and pad_and_exit (YardExit: where a yard meets the road), yard_loop (YardLoop: the one-way round past a bay), yard_driveways (DrivewayLeg: ground its trucks cross, drawn as driveways), drop_driveways_of_removed_yards_system |
| Free sides a yard can grow to | src/construction/lots.rs | YardExtensions, YardExtension |
| First truck arrivals (sole owner) | src/economy/logistics/orders/fleet_arrival.rs | HandLaidFirstYard, WaitingTrucks; a freed bay goes to the waiting kind with the smallest share here |
| Paved yard loading time | src/economy/logistics/orders/yard_surface.rs | PAVED_YARD_HANDLING_MUL, `sync_paved_yards_system` writes `LogisticsOrderSim::paved_yards` |
| Trains and trucks with no friendly end for their load | src/economy/logistics/orders/train_care.rs | `LogisticsOrderSim::vehicle_hold`, `RailBoard::reach` |
| Why a truck stands | src/economy/logistics/orders/train_care.rs | `LogisticsOrderSim::idle_reason` → `IdleReason`; read by the vehicle card (`idle_line`) and the truck dump |
| Broken trucks on the verge (view only) | src/presentation/truck_view.rs | `pull_broken_trucks_onto_verge`, `VergePull` |
| AI yard extension for waiting trucks | src/ai/faction/truck_yard.rs | `ai_extend_yard_for_waiting_trucks_system` queues in `LotPlanQueue` |
| Strikes that can never fire | src/combat/fire_mission/stuck.rs | `end_impossible_strikes_system`, `release_ended_fire_tasks_system`; `FirePlatformStand` keeps a battery's place |
| Strikes waiting for dry firing ground | src/combat/fire_mission/stuck.rs | `wait_for_dry_ground_system` is the sole writer of `StrikePackage::dry_wait` (`DryWait`): retry every 5 s, give up after 300 s of sim time |
| What a strike was aimed at | src/combat/fire_mission/types.rs | `AimedAt` on `TargetEntry`; `remember_strike_aim_system`, `finish_destroyed_targets_system` (stuck.rs) |
| Stored ground of ready-made maps | src/terrain/generation/stored_ground.rs | `OpenPremadeMap` opens one in a single pass |
| Building and dam repairs: orders, bill, crew (sole writer of the book) | src/construction/site_repair.rs | SiteRepairQueue, SiteRepairBook, SiteRepair, RepairRate, SavedSiteRepair, DamGapHeld, SiteRepairWorksSite. Card: src/gui/hud/repair_card_section.rs (RepairSites reads the losses). Window and queue buttons: src/gui/hud/repair_window.rs (RepairWindow). AI: src/ai/faction/site_repair.rs. Scenario step: src/scenario/repair_site.rs |
| Road repair orders (sole writer of the queue) | src/construction/corridor_works/road_repair.rs | RoadRepairQueue, RoadRepairRequest, RoadRepairCancel, RoadRepairJob |
| Road damage; drains finished repairs | src/economy/logistics/road_condition.rs | RoadConditionBook, RoadMendQueue |
| Saved bridges, links, road damage and formations | src/io/save/corridor_books_overlay.rs, road_repairs_overlay.rs, formations_overlay.rs | CorridorBooksOverlaySnapshot, FormationsOverlaySnapshot, SavedVehicleDamage, SavedDroneMissions |
| Saved power line and yard damage, queued repairs | src/io/save/power_damage_overlay.rs | restore_power_damage_on_play_load; yards keyed by node key; unpaid line bills through to_save / restore of `src/construction/power_lines/works.rs` |
| Truck road entry and exit | src/economy/logistics/routes.rs | truck_road_route ranks passable road connections for RoadRouteWorld. The planner in src/systems/navigation/road_vehicles_motion.rs still compares the result with cross-country travel. |
| Industrial activation | src/economy/activation/bridge.rs | IndustrialActivationPlugin |
| Backup power | src/economy/backup_power.rs | BackupPower (sole writer update_backup_power_system), BackupUnit, BackupRating, BackupFuel. Solar, LNG and diesel units carry what the grid does not; facility_inputs adds the share. |
| Plant fans and flares | src/render/particle_domains/exhaust.rs, src/render/pixel_world/plant_motion.rs, src/render/pixel_world/studio_package.rs | PlantOutlets (sole writer publish_plant_outlets) read by the turning fans and flare lights. Placed kit pieces publish their own fan and flare outlets even when the package table is stale. |
| Refinery operation | src/economy/refinery_operation.rs | RefineryOperation, RefineryOperationSet. Refinery shares from equipment and feed grade. |
| Measured refinery limits | src/economy/resource_flow.rs, production_metrics.rs, src/gui/hud/refinery_ops_card.rs | Resource flow publishes RefineryTickMeasurement and RefineryLimit through FlowProductionMeasurements at completed step; UI reads measured output and tied limits, never writes flow. Source pass pending joint verification. |
| Refinery forecast | src/economy/refinery_forecast.rs | Grade records and the shared forecast cascade. Python mirror in tools/mcp/python/rust_engine_mcp/refinery_model.py. |
| Production runtime | src/systems/production/runtime.rs | ProductionRuntimePlugin |
| Published manufacturing rate | src/entities/production/core/manufacturing.rs | ManufacturingNode.current_throughput |
| Power line requests | src/construction/power_lines/request.rs | PowerLineRequest, PowerGridBuildLog |
| Building connections | src/infrastructure/utility/building_attach.rs | PowerAttachBook |
| Power simulation | src/entities/production/power/systems.rs | PowerRuntimePlugin |
| Network flow | src/entities/production/power/flow.rs | compute_power_flow_system owns PowerFlowBook, including GovernorState per plant and IslandFlow.frequency |
| Grid frequency | src/entities/production/power/frequency.rs | prepare_governors publishes GovernorInputs after AdvanceSimTick. The flow pass advances IslandFrequency and reserve from plant limits and fixed steps. GovernorRestore accepts site-keyed requests from src/io/save/grid_frequency_overlay.rs. |
| Grid protection and restart | src/entities/production/power/protection.rs | Load cut in steps by frequency, black islands, `starters` (plants that start alone), return by rank |
| Voltage at each grid node | src/entities/production/power/voltage.rs | Called by the flow pass; the line tool reads it in src/gui/hud/power_far_end.rs |
| Street lamps as grid load, supply as lamps show it | src/entities/production/power/lamp_load.rs, supply.rs | StreetLampLoads, GridSupplyBook; drawn by power_lights/lamp_supply.rs |
| Detail zones of towns, missions and hubs | src/gui/lod_zone_sources.rs | Writes LodZoneRegistry, in map tiles |
| Grid diagnostics | src/dev/sim_run_dump_power.rs, src/dev/sim_run_dump_chain.rs | power_flow islands feed chain_history.grid_islands per row. tools/sim_review/power_frequency_chart.py follows node anchors. ops_strip_chips.rs and power_line_card.rs share power_grid_copy::island_readout. |
| Street light preferences | src/gui/options_street_lights_ui.rs | StreetLightOptionsPlugin loads StreetLightSettings. street_light_option_clicks writes user preferences to street_lights.ron. |
| Machine lamps of a kit | tools/mcp/python/rust_engine_mcp/study_equipment.py | light_rows places the lamps of each installed piece. study_plan.export_lights adds them to the package lights within the 24-light pool. |
| Moving kit parts | src/render/pixel_world/site_gpu.rs, equipment_kits.rs (PartMotion, Drive) | advance_kit_motion writes the working-seconds lane of PixelWorldSiteGpuFrame.lights after submit_site_visibility. pixel_world_site.wgsl moves the boxes. process_kits.motion_problem checks the data. |
| Switching | src/entities/production/power/switches.rs | PowerSwitchBook, PowerSwitchRequest |
| Faction power planning | src/ai/faction/power.rs | PowerStep, plan_power_step, ai_power_grid_system |
| Trips | src/entities/production/power/trips.rs | PowerTripBook |
| Power persistence | src/systems/production/serialization.rs | PowerSerializationPlugin |
| Faction decisions | src/ai/faction/mod.rs | FactionAiPlugin, FactionAiSet |
| AI answer to missing material | src/ai/faction/economy.rs | `shortages` reads demands and open road jobs (`EconomyView::works`); one site over the limit is allowed for a maker |
| Faction start: bases, fleets, first formations | src/ai/faction/start.rs, start_ground.rs | FactionStartConfig, HqPlacement, FactionStartGround (one writer: survey_start_ground_system), StartGround, FactionHq. `NearestGoodGround` for generated worlds, `Tile` for authored maps |
| Research | src/research/mod.rs, src/research/engineering.rs | ResearchCapabilityPlugin, ResearchCommandQueue, ResearchSystemSet. `recipe_from_design` reads `EngineeringDoctrineTable` from `assets/configs/research/engineering_doctrine_v1.ron`; the compiled-in copy is the default, and clamps stay in code. |
| Design points and retools in a save | src/io/save/design_points_overlay.rs | By faction slot and design id |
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
| Air threat edge labels | src/gui/hud/air_threat_edge_pills.rs | AirThreatEdgePillsPlugin, ScreenEdge, classify_offscreen_edge |
| Event log panel (Events tab) | src/gui/hud/event_log_panel.rs | PlayerEventNoticeGroup, group_player_event_notices, player_event_target_tile. Recoveries come from push_recovery_row / is_recovery_label in `src/sim/effects/player_event_log.rs`. Reads PlayerEventLog only; located rows send OpsStripIntelFocusRequest and the minimap focus request. |
| Growth land and pace | src/strategic/settlement/growth_site.rs | GrowthLand (read-only land check for every growth building), GrowthPace (sole writer apply_auto_build_policy_system), GROWTH_BUILDINGS_PER_DAY |
| Settled rubble from terrain deltas | src/render/pixel_world/rubble.rs | PixelWorldRubbleLayer, sync_pixel_world_rubble |
| Ruins of destroyed buildings and their clearing | src/construction/ruin.rs | Ruin, RuinClearing components; RuinBook (tiles, sole writer publish_ruin_book_system); RuinClearRequest message; spawn_ruins_from_destroyed_sites_system, drive_ruin_clearing_system (after LogisticsOrdersSet::Snapshot), dump_rubble_at_sinks_system. Transit: DebrisRouteBlockBook.ruins via publish_ruin_route_blocks_system. Card: src/gui/hud/ruin_card.rs. Draw: src/render/pixel_world/ruin.rs. Save: destruction overlay `ruins` slice |
| Site removal and wreckage eligibility | src/construction/destruction.rs | SiteDestroyed message, DestroyCause, SiteMaterial, drain_collapse_pending_system. Published by execute_demolish_at_tile in src/construction/demolish.rs |
| Fallback image, dirty chunks and raster budget | src/render/tile_world_fallback.rs | TileWorldFallbackRasterCtrl, refresh_tile_raster_budget, tile_world_fallback_rasterize |
| Minimap source choice and camera follow | src/render/tile_world_fallback_minimap.rs | tile_fallback_cpu_minimap_raster_needed, sync_minimap_follow_camera_on_sim_enter, register_minimap_shell_systems |
| Operational minimap | src/render/extraction/visual_domain_snapshots.rs | publish_minimap_operational_unit_markers_system writes MinimapOperationalSnapshot.unit_markers. No live visibility publisher for chunk_samples. |
| Minimap heat | src/render/minimap_compositor/pass.rs | run_minimap_compositor_pass consumes the snapshot via fill_operational_heat_layers in src/render/minimap_compositor/composite.rs |
| HUD markers | src/gui/hud/minimap_markers.rs | collect_minimap_markers_system and collect_minimap_air_markers_system feed sync_minimap_marker_nodes_system independently of the heat layers. |
| Clouds over the voxel view | src/render/weather_vfx/cloud_field.rs | CloudPopulation, written only by advance_cloud_population. src/render/pixel_world/clouds.rs draws it and src/render/weather_vfx/cloud_shade.rs dims the sun with it. |
| Two-way player options (shared section) | src/gui/options_toggle_section.rs | OptionToggle, add_option_toggle; used by reduced motion and the window option |
| Framed or full-screen window (Alt+Enter) | src/gui/options_window_ui.rs | WindowSettings (writers: its section, window_shortcut); apply_window_mode is the sole writer of the primary window's mode |
| Loading cover at the start of play | src/gui/splash.rs | LoadingCover, LoadingCoverSet; lifts when `visible_world_built` (src/render/pixel_world/measure.rs) holds, or after 10 s; off under captures |
| First build of terrain chunks | src/systems/terrain/material_plugin.rs | ChunkMaterializeSet; ground is authored before it. BuiltFromWaterGrid keeps a chunk from being built twice |
| Reduced motion option | src/gui/options_reduced_motion_ui.rs | ReducedMotionSettings, set from the player options; read by src/render/particle_domains/exhaust.rs, src/render/pixel_world/ and src/render/fire_vfx/ (FireAnim::still). |
| Faction relations load | src/io/save/faction_relations_overlay.rs | FactionRelationsHydrateState: relations are read once per load; reset by apply_play_hydrate_reset_a_system. |
| Logistics window advice | src/gui/logistics_orders_advice.rs | Wording for held-up orders, focus after a refresh, scroll limit. Pure functions used by logistics_orders_panel.rs. |
| Road and rail lines, shared sections | src/construction/corridor_network.rs | CorridorNetwork::road_spans gives one section per stretch of road; finish_works lets an upgrade take over a standing road. |
| Landscape atlas stamp queue | src/render/tile_world_fallback_atlas.rs | queue_pixel_world_landscape_atlas_stamps |
| Studio plot | src/scenario/studio_plot.rs | StudioPlotPlugin, StudioPlotScene, PlotSlot, StudioPlotPlacement. Commits catalog copies and asks the grid for separate feeds. Observes requested slot and resulting site ID after commit; dump_studio_package exports studio_plot_placements. PostUpdate checks completed power flow then queues strikes and clock requests for the next Update; the simulation owners consume requests. |
| Studio historical numeric revisions | crates/studio_package/src/manifest.rs | is_legacy_numeric_only_revision: diagnostic-only classification of unindexed numeric-only revision layouts, shared by construction/building_definitions.rs and render/pixel_world/studio_package.rs. Never grants published art validity or changes numeric profile pins. |
| Studio authoring and review | tools/mcp/art_pipeline_suite/{design_lab,studio_shell,studio_timing,studio_landing,role_workspace,equipment_library,study_material_editor,operations_panel,plan_canvas}.py | DesignLab owns draft history, navigation and exported revisions. PlanCanvas keeps review highlights. Role, Equipment, Materials and Operations consume the active study. Promotion checks the current draft and destination before install. |
| Studio model and export | tools/mcp/python/rust_engine_mcp/{study_role_link,study_instances,study_equipment,study_equipment_browser,study_kit_review,study_materials,study_wall_finish,study_wall_pick,study_operations,study_export_extent}.py | Study owns authored data. Placement validates clearance at the mounting level. Wall picks resolve to face keys. Export extent owns the canonical grid and limits. Studio capacity metadata does not drive runtime throughput. Kit review and starter plans are read-only advice over Study. |
| Equipment kit editor | tools/mcp/python/rust_engine_mcp/kit_document.py, tools/mcp/art_pipeline_suite/kit_workspace.py | KitDocument owns edits, drafts and checks. Publishing adds a kit under a new ID and never changes an old one. |
| Studio material lighting | src/render/pixel_world/finish_response.rs, studio_package.rs, layers.rs, src/render/water_ink.rs, tools/mcp/python/rust_engine_mcp/material_view.py | refresh_packages builds FinishMaps on StudioPackageBook before PixelWorldViewSet::Layers. apply_site_mesh binds the site material. load_water_ink reads the two water profiles and water_motion.py mask manifest at startup. WaterInk supplies wave and highlight motion to WaterFieldDrawGlobals and WaterField3dUniform. The shared drifting_layer shader code carries them along the current. wave_layers.py traces the masks and wave_flow.py previews the motion. Studio previews approximate lighting. |
| Material editor | tools/mcp/python/rust_engine_mcp/material_library.py, tools/mcp/art_pipeline_suite/material_workspace.py, tools/mcp/python/rust_engine_mcp/texture_scan.py, tools/mcp/python/rust_engine_mcp/dcc_bridge.py | MaterialLibrary is the editor of profiles and maps, with undo across files. material_textures hashes tell drawn maps from hand-made ones. |
| Vehicle editor | tools/mcp/python/rust_engine_mcp/vehicle_document.py, tools/mcp/art_pipeline_suite/vehicle_editor.py | VehicleDocument is the only Studio writer of assets/configs/vehicles/grammar. Its mesh mirrors vehicle_voxel_mesher.rs through tests/fixtures/vehicle_mesh_v1.json. vehicle_sheets.py bakes staged 2D hull and turret sheets from it and installs approved ones. |
| Vehicles page parts | tools/mcp/art_pipeline_suite/vehicle_{picture,parts_panel,inspector,publish,copy_popup,handles,pose_strip,role_panel,checks_panel}.py | Mixins and widgets of VehiclePage. Handles gives a Change that the page writes once; PoseStrip never touches the document |
| Vehicle parts tree and roles | tools/mcp/python/rust_engine_mcp/{vehicle_tree,vehicle_roles}.py | rows, add_moving, nest, copy, mirror, remove, refusal; RoleDocument (draft and publish of the role file) |
| Studio links, search and layers | tools/mcp/art_pipeline_suite/{studio_links,studio_search,studio_search_box,layer_list,old_page_header}.py | open(lab, kind, id), SearchBox.changed, LayerList with LayerView, PageHeader |
| Turrets on the 2D map | src/presentation/formation_turrets.rs | MemberTurret (child sprite of a member body) reads Formation::aim. VehicleTurretAtlas in vehicle_atlas.rs holds the sheets. |
| Vehicle part damage | src/combat/formation_parts.rs | formation_parts_system is the only writer of MemberDamage and FormationCondition. Reads FormationLoss from combat_resolve_system and the `parts` table of front_balance_v1.ron. Movement and fire read the condition. |
| Military bodies in 3D | src/render/pixel_world/military.rs | sync_pixel_world_military draws the members from formation_view::living_member_set, aimed with formation_turrets::wanted_bearing. Studio house-mounted missile_0 through missile_3 become ImplementJoint.rack_slot. The view reads MissilePackage and distributes rounds over member slots. |
| Vehicle refits | src/combat/formation.rs, src/combat/resolve.rs, src/gui/front_controls.rs, src/render/pixel_world/military.rs, tools/mcp/python/rust_engine_mcp/vehicle_equipment.py | Front controls request vehicle.refit research and enqueue RefitOrders. apply_refits validates ownership, research and inactivity in ZoneAndReadModel, then sets Formation.refitted (saved). `formation.rs` and `resolve.rs` read the `vehicle_refit` table of `front_balance_v1.ron` (motor speed 1.1, sensor visibility add 0.1, barrel firepower 1.1, armour loss 0.9). Combat uses package bonuses. 3D selects the Studio family with suffix _refit, falling back to the base. Studio changes geometry only. |
| Mobile AA stock | src/combat/formation.rs, src/combat/air_defense/sites.rs, src/combat/air_defense/engagement.rs, src/combat/toe_refill.rs | New AirDefense formations carry a saved MissilePackage.mobile_aa rack. sync_mobile_air_defense mirrors stock to SiteMagazine before engagement. The scheduler spends rounds and the front stock pool replenishes only SamShort. |
| Shared editor parts | tools/mcp/python/rust_engine_mcp/undo_document.py, tools/mcp/art_pipeline_suite/studio_fields.py | UndoDocument (kits, vehicles) and FieldPage (typed fields for all three pages). |
| Vehicle shape and state meshes | src/presentation/vehicle_grammar/, src/presentation/vehicle_voxel_mesher.rs | VehicleGrammar (+X forward), VehicleMeshState (NightFull is derived), MovingGroup (turret, gun, wheels, tracks with pivots), VehicleVoxelMeshCatalog baked at startup. |
| Studio damage and distance | src/gui/hud/plant_info_card.rs, src/render/pixel_world/{layers,studio_facade}.rs | Facility card reads SiteColumnIntegrity, SiteFireState and FloodSiteReadinessBook independently. `site_material.rs` `SiteDetail` picks a silhouette below 6 px per tile, full shapes from 6 and carved damage from 24; the site mesh rebuilds on a level change. `SiteMaterial` and `assets/shaders/pixel_world/site_finish.wesl` repeat finishes per face and fade them in from 6 to 14 px per tile through MeshTag. |
| Studio facade and textures | src/render/pixel_world/studio_package.rs, studio_facade.rs, layers.rs | refresh_packages owns StudioPackageBook before BuildingSupply and Layers; site_package resolves placed SitePackagePin and matching extent. Facade shares placed bay geometry with picking. power_lights.rs and exhaust consume same pin selection, with existing SiteOperatingFrame for outlets. Source pass pending joint verification. |
| Studio street entrances and access geometry | src/construction/studio_entrance.rs | StudioEntrances loads frontage.json; optional access v1 uses DoorLayout and SiteEntrances::authored_access with PlacedAccess, PlacedDoor, PlacedTie, PlacedRoute, PlacedPad. Construction commits and releases DoorApproachBook; preview reads it. Legacy doors retain old +Y layout. Invalid authored access is tracked separately from equipment warnings; actual world road service is a separate driveway/staging reader. Integration evidence pending. |
| Studio equipment health | src/construction/studio_equipment_state.rs | StudioEquipmentState, StudioEquipmentRequestQueue, StudioEquipmentSet::Apply, EquipmentHitMark (up to eight per piece), StudioEquipmentFrame (published copy). The one equipment health writer; apply_studio_equipment_requests_system drains requests after AdvanceSimTick and records marks in the same step. Marks do not change health, capacity or operating state. |
| Studio blast damage | src/construction/studio_equipment_blast.rs | enqueue_studio_equipment_blast_damage_system turns blast effects into equipment damage requests. |
| Studio equipment repair | src/construction/studio_equipment_repair.rs | StudioEquipmentCommand covers isolate and restore. StudioEquipmentRepairBook holds repair jobs with time and Steel/Machinery demand. publish_studio_equipment_repair_demands_system publishes material demand for logistics. |
| Equipment scenario steps | src/scenario/equipment_step.rs | DamageEquipment and RepairEquipment steps address a site by catalog id. |
| Plant card refinery section | src/gui/hud/refinery_ops_card.rs | RefineryOpsSection, a child of the plant card. Has controls that send requests only; it writes no state. RefineryHazardFrame is published per site and read by the selected card. Mixed known and unknown slots stay local. |
| Plant card tank rows | src/gui/hud/tank_product_rows.rs | Contents and product buttons of each product tank. Sends TankProductRequest; apply_tank_product_requests_system in economy/logistics/orders/plugin.rs is the only writer of PlantContentsBook. |
| Button look | src/gui/style/widgets.rs | button_node and button_node_compact give the box, UiButton and UiButtonLabel the colours, sync_button_visuals paints idle, hover, pressed, selected and disabled. New buttons use these; do not paint by hand. |
| CPU tree geometry and mesh publication | src/render/pixel_world/layers.rs | sync_pixel_world_trees, TreeMeshOutput, build_tree_chunk |
| Smooth tree size under zoom, shared by main and shadow pass | src/render/pixel_world/tree_growth.rs, assets/shaders/pixel_world/tree_grow.wesl | GrowBand, ShownGrowth, TreeMesh, TreeMaterial. Zoom travels in MeshTag |
| Dam construction sections | src/render/pixel_world/layers.rs | DamWorks shares bed-relative section heights between build_site and publish_pixel_world_site_pick_boxes. SiteStageProgress supplies progress. DamBody retains hydraulic authority. |
| Ground footprint and inclusive edge tests | src/render/pixel_world/instance_cull.rs | GroundCullRect (from_camera_relief covers hills and valleys) |
| GPU compact and finalize dispatch | src/render/pipelines/gpu_frustum_cull.rs | encode_instance_cull, fire_frustum_cull_pass |
| Fleet and repair observation history | src/dev/sim_run_dump_reporters.rs, src/dev/sim_run_dump_construction.rs | DumpChanges is local to each dump system. Retains 64 changed samples at dump cadence and clears on tick rewind. |
| Per-frame terrain and tree costs | src/render/pixel_world/measure.rs | PixelWorldMeasure, reported by dump_pixel_world_measure_section in src/dev/sim_run_dump_reporters.rs |
| Site frame split, mesh upload counts, roof triangles, shadow pass, occlusion | src/render/pixel_world/site_diag.rs, src/render/pixel_world/measure.rs | PixelWorldMeasure site_* and gpu_* fields. `RUST_ENGINE_NO_SITE_DRAW`, `RUST_ENGINE_NO_SHADOWS`, `RUST_ENGINE_SITE_OCCLUSION` |
| Preview assembly | src/preview/job.rs | PreviewAssemblyJob |
| Truck presentation | src/presentation/truck_view.rs | TruckPresentationIndex |
| Truck route progress and steering | src/systems/navigation/road_vehicles_motion.rs | TruckMotionLeg, RoadVehicleKinematics, advance_truck_draw_fraction_system |
| Road surface, deck height and vehicle drawing | src/render/pixel_world/roads.rs | PixelWorldRoadSurface, RoadSurfaceSeg, sync_pixel_world_trucks |
| Street lamp corridors, paint and residual fixtures | src/render/pixel_world/street_lamps.rs | StreetLampCorridorBook, StreetLampPaintBook, StreetLampResidualBook, StreetLampStrokeQueue. apply_street_lamp_residuals is the residual writer. Road card strokes and street_lamps_overlay persist paint. power_lights publishes StreetPowerLights from those books. |
| Kinds of lamp and their shapes | src/render/pixel_world/power_lights/lamp_kinds.rs, lamp_mesh.rs | Rows of `assets/configs/lighting/lamp_kinds.ron`; a new kind needs no Rust |
| Which roads get lamps, and what players changed | src/infrastructure/road_lamps.rs, src/render/pixel_world/power_lights/lamp_places.rs | RoadLampPlan, StreetLampPaintBook, StreetLampStrokeQueue; numbers in `road_lamps.ron` |
| Lamp tool | src/gui/hud/lamp_tool/ | Add, remove, move; sends strokes on release only |
| Which lamps hold a real light | src/render/pixel_world/power_lights/lamp_pool.rs | 24 lights, street lamps first, faded in and out by the step in `lamp_pool.ron` |
| Studio art requests | tools/mcp/python/rust_engine_mcp/art_request.py | Library queue under assets/staging/artist_studio/art_requests. CLI art-request-submit/list/claim/handoff/status. Handoff allowed at any status. |
| Rendered road bends, junctions and deck approaches | src/render/pixel_world/road_mesh.rs | joins, push_section, push_pads called by src/render/pixel_world/layers.rs |
| Tree appearance, species selection and noise | src/render/vegetation_species.rs | VegSpeciesTable, SpeciesDef, species_noise_seed |
| World seed binding for tree visuals | src/render/extraction/vegetation_visual_extract.rs | bind_species_noise_to_world_seed; VegExtractRow::topology_key keeps unburnt plants in place |
| What to tell the player when their side has run out of a building material | src/economy/shortage_hint.rs | shortage_lines, producer_names; HudSiteShortage (writer sync_site_shortage_system, plant_info_card.rs) |
| Yard capacity, waits and stock display | src/gui/hud/yard_card_section.rs | truck_yard_lines, yard_fleet_lines, yard_lines |
| Truck building, one per bay | src/economy/logistics/orders/fleet_growth.rs | saturated_recipes, depot_may_build, YardRoom |
| Dams in a save, failed columns included | src/systems/water/surface_water.rs | SavedDamSite, SurfaceWaterField::hydraulics_for_save |
| Blocked-haul notice (FEAT-11) | src/gui/hud/blocked_haul.rs | BlockedHaulPrompt (sole writer track_blocked_haul_system), BlockedHaulPlugin, format_blocked_haul_line |
| Logistics drawer | src/gui/logistics_orders_panel.rs (registered via src/gui/logistics_targets_panel.rs) | `receiving_sites(snapshot, owner)` limits priority share estimates to the same fleet in the drawer and site card. `LogisticsOrdersPanelPlugin`, `LogisticsOrdersPanelState.visible` is the one open state for the bottom Logistics tab, F6 and Esc. Tabs: Orders, Standing lines, Demands, Fleet, Sites (site tracking), Priorities. Writes `LogisticsOrderRequest` only. |
| Plant and site phase updates | src/presentation/site_operating.rs | PresentationAsmPlugin, resolve_site_visual_phase, SiteOperatingFrame (sole site phase and operating-load writer) |
| Visual phase and age | src/presentation/visual_asm.rs | VisualActionState, VisualActionPhase, tick_visual_action_age |
| Fire frame data | src/render/extraction/sim_visual_extract.rs | FireVisualFrame |
| Fire extraction scheduling | src/render/extraction/fire_visual_extract.rs | FireVisualFramePlugin, FireVisualFrameSet |
| Operating exhaust particles | src/render/particle_domains/exhaust.rs, src/render/pixel_world/studio_package.rs | ParticleDomainId::Exhaust, ExhaustParticleBook; package load fills kit outlets from placed equipment, then catalog looks; appends to WorldFireParticleFrame after blast dust |
| Truck dust and brake lights | src/render/particle_domains/truck_response.rs | TruckMotionBook (sole writer sample_truck_motion), append_truck_response_particles |
| Per-view fire data | src/render/extraction/fire_view_extract.rs | FireVisualFramesByView |
| Overlay buffers | src/render/pipelines/overlay_field_buffers.rs | SharedOverlayFieldBuffers resource |
| Overlay ordering | src/render/pipelines/core2d_overlay_order.rs | Core2dOverlaySet |
| Audio mixing | src/audio/mix_frame.rs | AudioMixSet |

## Review and tools

- Use `node tools/validators/ticket_board.mjs --next` for a shortlist, `<ID> --brief` for one card, `--queue` for all waves and holds, `--astra` for ready decisions or `--audit-a` for every A card and its review status. Omit arguments to validate the [board](coder_todos_v1.md).
- src/dev/sim_run_dump_power.rs owns PowerStageSnapBook, power_flow_value and read-only PowerGridRecordReads. It publishes island dispatch and non-source eligible-load totals (including no-island demand) from PowerFlowBook; pending/intentional idle unavailable unless published. tools/sim_review/power_town_table.py scores the stages. src/dev/sim_run_dump_rail.rs owns RailTrackSeries.

- src/dev/sim_run_dump.rs defines SimRunDumpPlugin, SimDumpSet and SimRunDump. Domain systems publish their sections. The debug writer emits `sim_run_dump.json`.
- `src/dev/sim_run_dump_massing.rs`: `PresentationDumpSeries` / `sample_presentation_series` track existing LOD-adjusted requests and separate pre-LOD `massing_source_columns`, `massing_source_floors_max`, `massing_source_floors_sum` from `StudioMassingOverride`; scorer reads both, no simulation or renderer authority.
- src/render/probes/frame_hitch.rs owns FrameHitchLog and the process-local `RUST_ENGINE_PERF_WINDOWS` switch; frame_performance.rs owns optional FramePerformanceSnapshot, bounded 300-frame windows and StallHistory. SimRunDump publishes perf.performance_windows and perf.performance_windows_enabled; scorer reads them. Turning windows off leaves baseline hitch/frame collection active. Wall intervals and overlapping scope spans are not interchangeable.
- src/economy/logistics/orders/model.rs defines RoadTrip; orders/sim.rs owns accepted geometry, confirmed cursor, hold and arrival. orders/travel.rs exposes planner-owned immutable SiteLegRouteBook through RoadPlan; presentation reads confirmed pose. No managed pose writes outside order sim. `Vehicle::unknown_legacy_held` persists normalized unknown legacy state; `persistence::normalize_legacy_road_positions` validates atomic managed overlay restore via `plugin::install_logistics_orders_save`, increments `LogisticsSiteRegistry::restore_epoch`; snapshot/proxy/positional readers omit unknown pose and progress. `routes::RoadSpan` identifies directed edge, off-road or authored connector; `TruckRoute::provenance` aligns stretches with speed caps. `orders::suffix::{SuffixKey, SuffixResult, SuffixClearance, SuffixFailure}` and `SiteLegRouteBook` are navigation-owned immutable recovery results; `navigation/road_vehicles_motion/suffix.rs` validates under shared budget, `RoutedTravel` exposes clearance, only `advance_road_vehicle` accepts and updates local cursor/cumulative driven metres. Legacy state scoped gate closed; 16/64 exact-position scheduled recovery and unit tests passed. Further specific edge cases and live evidence tracked on board; live held.
- src/economy/logistics/types.rs BlockFlipLog: recent changes of a tile block book, held by FloodRouteBlockBook (water) and DebrisRouteBlockBook (debris_block.rs); the truck route planner reads both per route. orders/suffix.rs NoWay: last failed search of a held truck, in SiteLegRouteBook, written by the planner only.
- tools/sim_review/playcheck.py runs the build, capture and scoring loop. tools/sim_review/score_dump.py produces the matrix and dashboard. tools/sim_review/dump_diff.py compares two dumps field by field and skips the named wall-clock and run-identity paths. tools/sim_review/charts_all.py generates optional charts. See [review instructions](../../tools/sim_review/README.md) and [test commands](../../docs/TESTING.md).
- tools/mcp/python/rust_engine_mcp/server.py is the [MCP server](../../tools/mcp/README.md). See [validators](../../tools/validators/README.md) for standalone checks.

- tools/quality/collect_coverage.py collects current-run instrumented Cargo package test coverage using matching LLVM tools; production.py serializes collection before sweep prepare and writes PQI. tools/quality/recipe.mjs replays a wide mechanical change from a written recipe; dry-run is the default, and `--apply` refuses a wrong hit count.
- tools/mcp/python/rust_engine_mcp/studio_batch.py stages deterministic drafts and validates through Studio and the actual game package checker; missing checker/refusal blocks promotion. crates/studio_package/src/check.rs validates dimensions by checked u32 conversion before geometry or bay budget checks.

- src/gui/hud/plot_editor.rs — PlotEditorPlugin owns PlotEditorState and PlotEditorRoot. The panel blocks map picks through simulation_pointer_gate.rs. Positioning reads PointerGateSet::Publish and sends requests to construction.
- src/construction/site_addition.rs — BuildPlanningPlugin schedules SiteAdditionQueue, SiteAdditionBook and SiteEquipmentAdditions after whole-site upgrades. The works chain supplies and commissions additions. src/io/save/construction_sites_overlay.rs restores SavedSiteAdditions and SavedSiteAdditionWorks.

- [GPU site instances](gpu_site_review_v1.md) - pixel_world/layers.rs submit_site_visibility publishes PixelWorldSiteGpuFrame. pipelines/gpu_pixel_world_sites.rs owns PrepareBindGroups and Core3d MainPass. GPUBufferRegistry IDs 24 through 27 hold unlit rows, visible indices, indirect arguments and light masks. site_visibility.rs compacts per view. PixelWorldSiteGpuReady gates mesh fallback.
