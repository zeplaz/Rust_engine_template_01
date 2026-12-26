# Keyword index — find the one anchor, not the whole plan

**Use this first to save tokens.** Search this file for the subject word (`grep -n -i <word> src/dev/keyword_index_v1.md`) and open only the linked anchor and the named code owner. Do not read whole plans or the board to locate a subject. Then fetch one card with `node tools/validators/ticket_board.mjs <ID> --brief`.

Status words: **Shipped** · **In code** (waits for a play check) · **Proposed** (plan exists, no authority) · **Missing** (nothing in the repo). Trust the linked plan's status line if it disagrees.

**Maintenance.** When you add a plan, ticket group or important term, add one row per keyword here in the same change. Keep rows to one line. Module-level detail belongs in [`codebase_index_v1.md`](codebase_index_v1.md), not here.

## Command Studio and packages

| Keyword | Status | Read this | Code owner | Tickets |
|:---|:---|:---|:---|:---|
| Shared play checks for implementation batch 30 | Open | [Wave 94](coder_todos_v1.md#wave-94) | Logistics, construction, Studio | CHECK-ROAD-RECOVERY, CHECK-DAM-OPERATIONS, CHECK-STUDIO-PARITY |
| Fuzzing, duplication, clone detection, mutation testing | In code | [Production rounds](../../tools/quality/README.md) | tools/quality, tools/sim_review/playcheck.py | Test tooling |
| Instant pickup, Road Lab charts and HTML review | Verification pending | [Five priorities and report checks](handoff/instant_next_v1.md) | tools/sim_review/road_lab_scale.mjs | PG-20-EVIDENCE, ROADLAB-ACTIVE-ROUTE, PERF-WINDOWS, STU-SLOT-PY, ROADLAB-ORDER-SCALE |
| Bridges look janky, cannot be crossed, bridge rework, deck, approach, abutment | Planning | [Board ticket](coder_todos_v1.md#wave-57) | `src/construction/bridges.rs` | BRIDGE-REWORK |
| Clear area, cut down trees, felling, logging, timber, wood collection, land clearing | Works in a scripted game run; mouse drag and card not checked | [board CLEAR-AREA](coder_todos_v1.md#clear-area-mark-an-area-and-have-it-cleared-with-the-wood-brought-in) | `construction/land_clearing.rs`, `gui/hud/ruin_card.rs` | CLEAR-AREA |
| Rain puts out fire, rain levels, wet weather | Tests pass; not watched in the game | [Module map](codebase_index_v1.md) (Rain on fire) | `src/systems/fire/cell_spread.rs`, `assets/configs/weather/weather_v1.ron` | None |
| Starting base, HQ in water, bad start location, spread of starts on the map, start zone, player picks base | In code, verify | [Board ticket](coder_todos_v1.md#wave-54) | `src/ai/faction/start_ground.rs`, `src/ai/faction/start.rs`, `assets/configs/scenario/faction_start_v1.ron` | START-SPREAD |
| Traffic jam, slowdown, truck following distance, give way at crossings, road works drop-off yard, depot exit queue, trucks stopped in a junction | Tests pass; road run checked, partial | [Board ticket](coder_todos_v1.md#wave-54) | `src/economy/logistics/orders/road_queue.rs`, `src/construction/corridor_works.rs` | ROAD-GAME-LAB |
| Trucks in floods, washed away, flood damage, off-road penalty, mud road, worn track, gap between roads | Tests pass; one dam run, partial | [Board ticket](coder_todos_v1.md#wave-54) | `src/economy/logistics/orders/vehicle_flood.rs`, `src/economy/logistics/track_wear.rs`, `src/economy/logistics/routes.rs` | ROAD-GAME-LAB |
| Complex roads in the real game, stuck, hopping or overlapping trucks, yard bays, `--test roads` | Runs 4 and 5 compared, partial | [Board ticket](coder_todos_v1.md#wave-54) | scenario/road_lab_scene, tools/sim_review/road_lab_game.py | ROAD-GAME-LAB |
| Road Lab scale, district traffic, closures, backlog and physical truck movement | Graph/orders/reporter verified; motion partial | [Road Lab expansion](handoff/road_lab_scale_v1.md) | logistics/orders/road_lab.rs, routes.rs, road_vehicles_motion.rs | ROADLAB-R1, ROADLAB-R2, ROADLAB-R3, ROADLAB-R4, ROADLAB-ACTIVE-ROUTE, ROADLAB-ROUTE-PERF, ROADLAB-ALLOC-PERF, ROADLAB-ORDER-SCALE; CHAIN, TRK-1, TRK-3, FA-1, DF-LONG |
| Exact-pose changed-route suffix, held truck legacy save ambiguity | Decisions adopted (wave 48); implementation waves 49–53 | [Road Lab follow-up](handoff/road_lab_scale_v1.md) | logistics/orders/model.rs, travel.rs, sim.rs, persistence.rs, road_vehicles_motion.rs | ROADLAB-SUFFIX, ROADLAB-LEGACY-MIG, ROADLAB-MIG-STATE, ROADLAB-MIG-UI, ROADLAB-SUFFIX-PROVENANCE, ROADLAB-SUFFIX-PLAN, ROADLAB-SUFFIX-ADOPT, ROADLAB-SUFFIX-READ |
| Region allocator rank, untouched candidate heap, exact weighted fairness | In code, verify | [board wave 49](coder_todos_v1.md#wave-49) | economy/logistics/orders/sim.rs | ROADLAB-ALLOC-RANK |
| DamFlood frame stalls, 300-frame aggregates, worst-stall history, Studio placement slot identity, disconnected terminal | In code / grid trace verified; live hold | [Agent dispatch](handoff/dam_studio_grid_v1.md) | frame_perf, frame_hitch, frame_performance, studio_plot, building_attach | PERF-DAM, PERF-WINDOWS, OPS-WATCH, PG-20, PG-20-EVIDENCE, STU-SLOT-PY, STU-SLOT-PLOT, SEI-PLOT-POWER |
| Frame rate on large maps, stutter, work spread over frames, map round, bigmap, slowest frames of play | In code; release runs measured, debug run open | [Board ticket](coder_todos_v1.md#wave-2) | systems/map_round.rs, water/solver_tick.rs, dev/system_span_timing.rs | PERF-DAM, REV-PERF |
| Refinery, petroleum, crude grades, gasoline, diesel, jet fuel, individual equipment health and operations | Adopted (PK-7), partial | [Studio and engine handoff](handoff/studio_engine_refinery_v1.md) · [PK-7 decision](plan_studio_process_kits_v1.md#pk-7-decision-adopted-by-operator-directive-2026-12-18) | Studio, construction, economy, damage and logistics | PK-7, STU-FLOW, ART-PLACE, PAR-0 |
| Equipment health, damage equipment, StudioEquipmentRequestQueue, RefineryOperation, Gasoline, Diesel, JetFuel, Residue, isolate, repair job, feed grade, aim unit, market draw, JetFuel sortie | In code, signed off 2026-12-19 | [implementation pass](handoff/studio_engine_refinery_v1.md#first-pass-and-the-pk-7-boundary) | `construction/studio_equipment_state.rs`, `economy/refinery_operation.rs`, `construction/studio_equipment_repair.rs`, `gui/fire_control/targeting.rs` | PK-7 |
| DamFlood extended playthrough, Studio comparison plot, evidence audit | Proposed | [scene verification](plan_scene_verification_v1.md) | scenario/dam_flood, scenario/studio_plot.rs, sim_review | V1, D1, S1, V2 handoffs |
| Studio gap audit, missing GLB, refit cancellation, rotated access, kit safety | Open | [Verification gaps](../../docs/archive/2026-12-24-studio-tidy/studio_gap_audit_v2.md) | Studio and construction owners | ART-TILE-LIMIT, GLB-SPAWN-FIX, CAT-9-REFIT, ACCESS-PROX-ROT, ACCESS-ROAD-ATOMIC, ART-KIT-SAFE, AI-MASK-ROT, PK-ROUNDTRIP, ART-GAP-VERIFY |
| ART-TILE-LIMIT, 6 tile ceiling, 24 bay ceiling, silent import clipping, large/sparse footprints, extent budgets | Reopened P0 2026-12-19 | [extent audit](plan_artist_parity_v2.md#extent-audit), [priority](plan_artist_parity_followups_v1.md#priority-and-dispatch) | PAR-PKG shared checker, Studio import/export, construction/render placement readers | ART-TILE-LIMIT, PAR-PKG |
| Artist parity follow-ups, authored access topology, typed reservations, GLB fallback, semantic signage, connector authoring, shared exact placement, refit compatibility, kit workspace | P1-P8 adopted, see December done log and active board for remaining contracts | [decision reconciliation](plan_artist_parity_followups_v1.md#adopted-policy-reconciliation-operator-2026-12-19), [priority lane](plan_artist_parity_followups_v1.md#priority-and-dispatch) | Existing construction, render, Studio, AI and catalog owners | GLB-SPAWN, ART-SIGN, ACCESS-PROX, ACCESS-ROAD-WRITE, PK-3, AI-MASK-PLACE, CAT-9-SIBLING, ART-KIT-EDITOR, ART-SPATIAL-SERVICE, STUDIO-LOOK, CAT-9-REFIT, ART-SPATIAL-CLAIMS, ART-SPATIAL-ROADS, ART-KIT-LINEAGE, ART-KIT-PORTS, ART-KIT-PINS |
| Artist v2 handoff, clearance, sign strokes, promotion and scaling | Partial | [handoff](plan_artist_workflow_v2.md#verification-and-design-review) | DesignLab, study_equipment, study_wall_pick, operations_panel, studio_facade | STU-FLOW, ART-PLACE, PK-5, PAR-0 |
| Plan, Role, Equipment, Operations | Direction adopted | [four layers](plan_artist_review_v2.md#building-design-direction) and [runtime](plan_artist_parity_v2.md#operating-roles-after-placement) | Studio, construction, economy | STU-FLOW, ART-PLACE |
| Toolbox, layout, preview refresh, quality | Proposed | [workspace checks](plan_artist_workflow_v2.md#toolboxes-and-layout) | design_lab.py, plan_canvas.py | STU-FLOW |
| Studio UX polish, signifiers, active tool, selection clarity, hover, focus, terminology and game-test evidence | Open | [UX signifiers](plan_artist_workflow_v2.md#studio-ux-signifiers-and-polish) | `design_lab.py`, `plan_canvas.py`, `studio_shell.py`, `game_test_panel.py` | ART-UX-PAGES, ART-UX-PLAN, STU-FLOW |
| Artist review, refinery acceptance scenario | Direction adopted | [priority](plan_artist_review_v2.md#pickup-order) | Studio and game owners | STU-FLOW, ART-PLACE, PAR-0, PK-2 |
| Draft rotation, resize, facade and equipment picking | Partial | [workflow](plan_artist_workflow_v2.md#pickup-order) | design_lab.py, plan_canvas.py | PK-2, PK-9 |
| Plan masks, gameplay links and equipment damage | Partial | [parity](plan_artist_parity_v2.md#where-the-layout-loses-authority) | studio_package.rs, construction | PAR-0, PK-0 |
| Simulation charts, instrument design, HTML reports | Proposed | [inventory](plan_artist_charts_v2.md#coverage-and-decisions) | tools/sim_review, src/gui | Artist review |
| Command Studio (public Artist Studio) | Proposed | [brief §1](../../prompts/designer_questions/command_stduio_dplomfeed.md#1-operator-intent-cleaned-up-from-the-notes) · [plan](plan_command_studio_v1.md) | `tools/mcp/art_pipeline_suite/` | CSP-NAME |
| Studio package (building) | In code | [SEI-0](plan_studio_engine_ingest_v1.md#sei-0-decision-adopted-by-operator-2026-12-17) | `src/render/pixel_world/studio_package.rs` | SEI-1 |
| Package manifest, revision, content hash (SHA-256) | Adopted (decision pending) | [parity slices](plan_engine_studio_parity_v1.md#slices) · brief C4 | `sha2` dep; `studio_promote.py` | PAR-REV |
| Live load, hot load, quarantine, off-screen validation | Proposed | [plan slices](plan_command_studio_v1.md#slices) · brief C3 | `refresh_packages` | CSP-LIVE, CSP-MENU |
| Studio test in game (`--test studio`) | In code | [ingest verification](plan_studio_engine_ingest_v1.md#verification-per-slice) | `src/scenario/studio_plot.rs`, `rust_engine_mcp/game_test.py` | SEI-* |
| Studio authoring, generators, workflow and editor performance | Selected | [authoring pass](plan_studio_authoring_pass_v1.md#ordered-work) | `study_variants.py`, `design_lab.py`, `game_test.py` | STU-REVIEW, STU-PERF, STU-GEN, STU-WORKFLOW, STU-FAST |
| Bottom Logistics tab, window toggle, panel layout | Open | [Logistics window](plan_studio_authoring_pass_v1.md#game-logistics-window) | `gui/hud/context_tray.rs`, `gui/logistics_orders_panel.rs` | LOG-HUD-TOGGLE, LOG-HUD-LAYOUT |
| Studio use tags (utility, workshop, storage, reinforced) | In code | board APS-TAG-SIM | `construction/building_definitions.rs` | APS-TAG-SIM |
| Studio door spans, frontage, primary door | In code | [frontage](plan_studio_engine_ingest_v1.md#implementation-review-2026-12-17) | `construction/studio_entrance.rs` | APS-PROMO-DOOR |
| Studio access, multi-sided doors, road tie, driveway, courtyard access, loading apron, truck parking and service bays | Contract adopted; implementation/evidence pending | [access design](plan_artist_parity_v2.md#multi-sided-access-and-truck-service-space) | `study_plan.py`, `plan_canvas.py`, `studio_entrance.rs`, `driveway.rs`, `site_staging.rs` | ART-ACCESS-CONTRACT, ART-DOOR-REPRO, ART-DOOR-UX, ART-ACCESS-STUDIO, ART-ACCESS-READ, ART-ACCESS-ROADS, ART-ACCESS-RESERVE, ART-ACCESS-COMPARE |
| Studio variant diagnostic, actual footprint and revision parity | Open | [access dispatch](plan_artist_parity_v2.md#dispatch-and-integration) | `game_test.py`, `studio_plot.rs` | ART-PARITY-REPORT, PAR-0 |
| Derived cost of authored buildings | Proposed | brief Q1 · [plan](plan_command_studio_v1.md#slices) | `construction/building_definitions.rs` | CSP-PRICE |
| Package in saves | Proposed | brief C10 | `src/io/save/manifest.rs` | CSP-SAVE |
| Blueprint, blueprint provenance, rights (use / source / trade) | Shipped (local) / Proposed | brief §4 | `construction/blueprint_preset.rs` | CSP-RIGHTS |
| Equipment kits, process units (refinery columns, crackers, tank farms, pipe racks, conveyors, house parts) | Adopted (PK-0) | [process kits](plan_studio_process_kits_v1.md#kits-by-family) · [decision](plan_studio_process_kits_v1.md#pk-0-decision-adopted-by-operator-2026-12-17) | `studio_package.rs` `PropKind`, `equipment_kits.rs` `EquipmentKitBook`, `study_equipment.py` | PK-0…PK-9, PK-CHEM |
| Backup generator, diesel, gas, solar array, no power, unpowered plant stops, off-grid | Shipped | [backup generators](plan_studio_process_kits_v1.md#backup-generators) | `economy/backup_power.rs`, `economy/facility_inputs.rs`, `process_kits/common.ron` | STUDIO-LOOK |
| Kit review, starter plan, missing unit, aisle to equipment, flare ring, tank spill wall | In code | [kit review](plan_studio_process_kits_v1.md#studio-tools) | `study_kit_review.py`, `operations_panel.py` | PK-4 |
| Propose a building role, dev role, player visibility sign-off | In code | [CAT-0 rule 6](plan_building_catalog_v1.md#cat-0-decision-adopted-by-operator-2026-12-17) | `game_catalog.py` `proposal_errors`, `game_buildings.py` | CAT-6 |
| Equipment footprint modifier, kit variant publishing, replacement, UI signifiers and clearance controls | Open | [equipment modifier](plan_studio_process_kits_v1.md#equipment-footprint-modifier-and-kit-publishing) | `equipment_library.py`, `equipment_variants.py`, `study_equipment_browser.py` | ART-KIT-EDITOR, PK-2, PK-9 |
| Vehicle role, role file, implements in the Studio, parts tree, layer list, show alone, header tabs, pop-ups, vehicle paint, copy a vehicle, Studio export to game load, steps per tab, old catalogue, Studio search | Adopted, being built | [vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow) | `vehicle_atlas.rs`, `truck_view.rs`, `formation_view.rs`, `vehicle_editor.py`, `studio_shell.py` | STU-ROLE-GAME, STU-ROLE-EDIT, STU-LAYERS, STU-NAV, STU-VEH-CHECKS, STU-VEH-PARTS, STU-PLAN-LAYERS, STU-PAINT, STU-EXPORT, STU-FLOW, STU-LINKS, STU-CATALOG |
| Kit editor, update kit, material editor, vehicle editor, old Artist Studio tabs, registry wipe | In code, live look open | [Studio editors](plan_studio_editors_v1.md) | `kit_document.py`, `kit_workspace.py`, `material_library.py`, `material_workspace.py`, `vehicle_document.py`, `vehicle_editor.py` | STUDIO-LOOK, STU-OLD-TABS |
| Specular tint, clearcoat, anisotropy, finish maps, ambient occlusion, material type, water strokes, fabric | In code | [Material toolbox](plan_studio_editors_v1.md#material-toolbox) | `finish_response.rs`, `material_workspace.py`, `water_ink.rs` | None |
| Scan import, TIFF, texture pack, swatch sheet, GIMP plug-in, Blender texture pack, edits made outside the Studio | In code | [Scans and outside programs](plan_studio_editors_v1.md#scans-and-outside-programs) | `texture_scan.py`, `scan_dialog.py`, `dcc_bridge.py`, `material_library.py`, `tools/mcp/gimp/` | None |
| Drawn water, water ink, brush strokes and foam from scanned swatches | In code | [Scans and outside programs](plan_studio_editors_v1.md#scans-and-outside-programs) | `src/render/water_ink.rs` (`WaterInk`), `assets/configs/water/water_ink_v1.ron`, `ink_at` in `assets/shaders/water/` | None |
| Turret, moving parts, gun recoil, aim, engine damage, tyre or track damage, vehicle components, repair | In progress | [vehicle parts](plan_vehicle_parts_v1.md) | `combat/formation_parts.rs`, `pixel_world/military.rs`, `formation_turrets.rs`, `vehicle_voxel_mesher.rs` | VPART-SPLIT, VPART-AIM, VPART-2D, VPART-3D, VPART-EDITOR, VPART-HITS, VPART-EFFECTS, VPART-TRUCKS, VPART-LOOK, VPART-CARD, DX-7 |
| Vehicle grammar, vehicle shape, headlights, sheet angle, baked vehicle sheets, forward axis, loaded truck at night, vehicle publish | Adopted (STU-VEH-CONTRACT) | [decision](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md) | `assets/configs/vehicles/grammar/`, `src/presentation/vehicle_grammar/`, `vehicle_voxel_mesher.rs`, `vehicle_document.py`, `vehicle_sheets.py` | STUDIO-LOOK, VPART-LOOK, VPART-2D, U-6 |
| Equipment finishes, materials and textures for drums, pipes, towers, tanks (cladding, paint, weathered steel, grating, formwork) | PK-9 | [finishes](plan_studio_process_kits_v1.md#studio-tools) | `material_textures.py` `EQUIPMENT_FINISHES`, `equipment_kits.rs` `box_finish`, `studio_facade.rs` `textured_box` | PK-9 |
| Studio design generator, Clear brush, Esc drops tool | STU-1 | [design generator](plan_studio_process_kits_v1.md#studio-tools) | `study_variants.py` `generate_design`, `study_plan.py` `clear_bay`, `plan_canvas.py` `cancel` | STU-1 |
| Building library, variant footprint, `base_catalog_id`, build menu subcategories | Adopted (LIB-0) | [building library](plan_studio_process_kits_v1.md#building-library-in-game) · [decision](plan_studio_process_kits_v1.md#lib-0-decision-adopted-by-operator-2026-12-17) | `gui/hud/sim_build_picker_sheet.rs` `BuildPickerCategory` | LIB-0…LIB-3 |
| Building catalog: role, design, variant, Building Library, parts, revision, lineage, menu visibility | Adopted (CAT-0) | [vocabulary](plan_building_catalog_v1.md#the-vocabulary-one-word-per-thing) · [decision](plan_building_catalog_v1.md#cat-0-decision-adopted-by-operator-2026-12-17) | `construction/building_definitions.rs`, `rust_engine_mcp/studio_promote.py` | CAT-0…CAT-9 |
| Interrupted Studio publish, retry, replacement rollback | Done | [Done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md) | `studio_promote.py` | ART-PUB-RECOVER, ART-PUB-REPLACE |
| Refit, pinned revisions, publish as new revision or new variant, retired / replaced_by, withdrawn (broken art), recalled (faulty sim data) | Adopted (PAR-REV) | [PAR-REV decision](plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17) · [revision rule](plan_building_catalog_v1.md#revision-rule) | `construction/site_upgrade.rs`, `rust_engine_mcp/studio_promote.py` | PAR-REV, PAR-PIN, PAR-REVDIR, CSP-SAVE-REV, PAR-REVDRAW, CAT-4, CAT-9 |
| Simulation profile, `sim_profile.json`, `profile_sha256`, `-p<k>` definitions, pinned numbers, free look update | Adopted (PAR-PIN) | [PAR-PIN decision](plan_engine_studio_parity_v1.md#par-pin-decision-adopted-by-operator-2026-12-17) | `construction/building_definitions.rs`, `rust_engine_mcp/studio_promote.py` | PAR-PIN, CAT-4, CSP-SAVE-REV, CAT-9, PAR-REVDRAW |
| Ecology rail slot (firebreak, tree planting, earthworks), Shops and logistics slot | In code | board RAIL-SHOPS | `construction/build_strip.rs` `ToolContext`, `gui/hud/build_rail.rs` | RAIL-SHOPS |
| Event log, Events tab, notice groups, category filter, click to pan | In code | board FEAT-13 | `gui/hud/event_log_panel.rs`, `sim/effects/player_event_log.rs` | FEAT-13 |
| Construction machines, bulldozer, digger, excavator, front end loader, grader, earth moving, blocked site, way in, access track, implement, blade, bucket, level ground, fill crater, raise ground, land order, Ecology tools | Adopted in outline | [machines plan](plan_construction_machines_v1.md) | `terrain/ground_deform.rs`, `construction/corridor_works.rs`, `construction/land_work.rs`, `vehicle_voxel_mesher.rs`, `vehicle_document.py` | MACH-WAY, MACH-ART, MACH-MESH, MACH-FLEET, MACH-JOB, MACH-LOOK, MACH-CARD, MACH-LAND |
| AI town growth, needs, pace, free land, block lots, population, homes, jobs, new streets, town focus | Steps 1-2 in code, rest proposed | [growth plan](plan_ai_town_growth_v1.md) | `strategic/settlement/growth_site.rs`, `policy.rs`, `block_rollout.rs`, `faction_step.rs` | GROW-STACK, CIVIC-FIT, TOWN-CIVIC, GROW-COUNT, GROW-NEED, GROW-PLACE, GROW-WAR, GROW-CONTROL, GROW-CATALOG, GROW-STREETS |
| Radar masked by hills, shaded sectors, radar placement preview | Open | [air defence plan](plan_air_defense_v1.md) | `src/combat/air_defense/placement_preview.rs`, `terrain_los.rs` | AD-MASK-VIEW |
| Play this map, drawn roads lost, map editor road markers | Open | [hydrology plan](plan_glacial_hydrology_v1.md#maps-from-the-editor) | `src/gui/editor/map_editor/play.rs` | EDIT-ROADS |
| AI build order, faction projects, town road first, plant siting, buy or sell power, power agreement | Proposed | [settlement plan](plan_ai_settlement_v1.md) | `src/ai/faction/`, `construction/corridor_link.rs`, `strategic/relations/` | SETTLE-SPOT, SETTLE-ROAD, SETTLE-PROJECT, SETTLE-SOURCE, SETTLE-SELL, SETTLE-BUY, SETTLE-VIEW |
| Rebuild time baseline, `build.rs` rerun, no-op build, `rerun-if-changed` | Measured (CS-0); fixed (BUILD-RERUN) | [CS-0 baseline](plan_crate_split_v1.md#cs-0-baseline-measured-2026-12-17) | `build.rs` | CS-0, BUILD-RERUN (done) |
| Catalog pickup order (which CAT / LIB / PAR card next) | Adopted | [pickup order](plan_building_catalog_v1.md#pickup-order) | — | LIB-1, CAT-*, PAR-PIN |
| Pilot catalog per-frame disk load | Proposed | board PILOT-RES | `construction/pilot_catalog.rs`, `gui/map_tile_atlas_stamp.rs` | PILOT-RES |
| Library taxonomy file, `library_visibility`, `library_subcategory`, menu placement validator | In code (CAT-2) | [CAT-0 decision](plan_building_catalog_v1.md#cat-0-decision-adopted-by-operator-2026-12-17) | `construction/library_taxonomy.rs`, `tools/validators/building_library.py` | CAT-2 |
| Art request (agent → Studio Library) | In code | [art requests](plan_street_lamps_art_requests_v1.md) | `rust_engine_mcp/art_request.py` | ART-REQ |
| In-match request (player → faction) | Proposed | brief §1.3 · C6 | `src/ai/faction/orders.rs` | CSP-REQ |

## Engine ↔ Studio parity

| Keyword | Status | Read this | Code owner | Tickets |
|:---|:---|:---|:---|:---|
| Parity, readiness gate | Adopted | [parity plan](plan_engine_studio_parity_v1.md) | — | PAR-READY |
| Studio ↔ engine loop map, capability map | Adopted, open | [parity gaps](plan_engine_studio_parity_v1.md#where-parity-breaks-today-2026-12-17-trace) | read-only | PAR-0 |
| Package schema (`artist_bays_v1`), limits (storeys, light pool, masks) | Adopted | [PAR-SCHEMA decision](plan_engine_studio_parity_v1.md#par-schema-decision-adopted-by-operator-2026-12-17) | `studio_package.rs` → `fn load(` | PAR-SCHEMA |
| Promote revisions (pinned, `rev_<n>/`, SHA-256 manifest) | Adopted (PAR-REV) | [PAR-REV decision](plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17) | `rust_engine_mcp/studio_promote.py` | PAR-REV |
| Shared tag numbers fixture (power, workers, buffer) | PAR-NUM done | [parity slices](plan_engine_studio_parity_v1.md#slices) | `building_definitions.rs` `studio_*` fns | PAR-NUM |
| Limits bubble up together (one source, same verdict every layer) | Adopted | [parity rule](plan_engine_studio_parity_v1.md#rule-limits-bubble-up-together) | `studio_package` crate (planned) | PAR-SCHEMA, PAR-PKG |
| `studio_package` leaf crate, `studio_package_check` binary | Adopted | [crate track](plan_engine_studio_parity_v1.md#crate-reorganization-along-the-way) | `crates/studio_package/` (planned) | PAR-CRATE, PAR-PKG |
| Studio seam, crate reorganization | Adopted | [crate track](plan_engine_studio_parity_v1.md#crate-reorganization-along-the-way) · [pilot note](plan_crate_split_v1.md#pilot-leaf-from-the-parity-plan-added-2026-12-17) | 31 files grep `studio` | PAR-CRATE, CS-3 |
| Studio ingest (SEI) | In code | [priority todo](plan_studio_engine_ingest_v1.md#priority-todo) | `render/pixel_world/` | SEI-* |

## Trade, diplomacy and multiplayer

| Keyword | Status | Read this | Code owner | Tickets |
|:---|:---|:---|:---|:---|
| Faction relations, diplomacy, posture | R0 shipped | [relations §1](plan_faction_relations_v1.md) | `strategic/relations/book.rs` | FEAT-16 |
| Transfer permission, tariff (`Licensed price_mul`), embargo, market | Proposed | relations §1 · brief C11 | not in code (book holds posture only) | FEAT-16, CSP-TRADE |
| Alliance level, treaty, deal, gift, barter, credit, loan, debt, reference value | Proposed | [trade and deals](plan_trade_deals_v1.md) | `strategic/relations/`, `economy/logistics/orders/sim.rs` | TRADE-GATE, TRADE-LEVELS, TRADE-DEALS, TRADE-AI, TRADE-VIEW, SETTLE-SELL |
| Currency, money, exchange rate, interest rate, money loan, inflation, gold | Later; barter only for now | [currencies](plan_currencies_v1.md) | `strategic/relations/` | TRADE-CURRENCY |
| Enemy of my enemy, outsourced orders | Proposed | brief §7 | `src/ai/faction/` | CSP-TRADE, CSP-REQ |
| AI faction orders (headless) | Shipped | brief C12 | `src/ai/faction/decide.rs`, `orders.rs` | — |
| Multiplayer, dedicated server, netcode | Missing | brief C7 · [plan](plan_command_studio_v1.md#slices) | none | CSP-NET |
| Encryption until authorised, grants | Proposed (reframed) | brief C8, Q4 | none | CSP-NET |
| Determinism, lockstep | Proposed, required early | [physics at scale](plan_physics_scale_v1.md) | sim clock | PH-1 |
| Crate split, `engine_core` / `engine_sim` / `engine_client` | Proposed | [crate split](plan_crate_split_v1.md) | workspace | CS-0 (open 12-17)…CS-7, pilot PAR-PKG |

## Gameplay feedback and the front

| Keyword | Status | Read this | Code owner | Tickets |
|:---|:---|:---|:---|:---|
| Control versus entropy | Proposed | [sequence](plan_program_sequence_v1.md#control-versus-entropy) | per domain | FEAT-11, FEAT-13 |
| Feedback cycles, multi-cadence feedback | Proposed | [sequence](plan_program_sequence_v1.md#increasing-feedback-cycles) | per domain | FB-1, FB-2, REV-SENSORY |
| Affordances and signifiers | Proposed | [UI-7](plan_play_ui_polish_v1.md#affordances-and-signifiers) | `src/gui/` | UI-7 |
| Factory smoke, steam, exhaust | In code | [factory activity](plan_slice_c_sensory_v1.md#factory-activity) | `render/particle_domains/exhaust.rs` | STUDIO-LOOK, FB-4, FB-5 |
| SEAD, saturation → recon → hunter → advance | Proposed | [REV-FRONT](plan_military_presentation_v1.md#reading-a-contested-front) | `combat/fire_mission/adapters.rs` | REV-FRONT |
| Radar coverage | Shipped | [air defence](plan_air_defense_v1.md) | `combat/air_defense/coverage.rs` | AD-9, AD-11 |
| Jammer, jamming | Missing | brief C14 | none | GN-JAM |
| Street furniture, edge fences, frontage trees | Rules in code; not wired | [board wave 13](coder_todos_v1.md#wave-13) | `construction/procedural/street_furniture.rs` | FEAT-18 |
| Street lamps | In code | [lamps](plan_street_lamps_art_requests_v1.md) | `render/pixel_world/street_lamps.rs` | SL-LAMP |
| Ruin, rubble clearing, destroyed building, Clear button, rubble to depot | In code | [board RUIN-1](coder_todos_v1.md#ruin-1-turn-fully-destroyed-buildings-into-ruins-that-players-clear-with-trucks) | `construction/ruin.rs`, `gui/hud/ruin_card.rs` | RUIN-1 |
| Flaky fortify test, dropped deployment order, parallel test failure | Open | [board TEST-FORT](coder_todos_v1.md#test-fort-find-why-the-fortify-order-is-dropped-under-the-parallel-test-run) | `combat/formation.rs`, `combat/orders.rs` | TEST-FORT |
| Refinery outage study on the Studio plot, studio facade fit, open yard edge | Verified 2026-12-18 | [test round](handoff/test_round_2026-12-18.md#results-2026-12-18) | `tools/sim_review/refinery_outage_plot.py`, `render/pixel_world/studio_facade.rs` | PK-7 |
| Delivery priority, site priority 1–15, truck share | In code | [board LOG-PRIO](coder_todos_v1.md#log-prio-player-delivery-priority-115-per-site-trucks-shared-on-a-curve) | `economy/logistics/orders/sim.rs` | LOG-PRIO |

## Terrain and water generation

| Keyword | Status | Read this | Code owner | Tickets |
|:---|:---|:---|:---|:---|
| River network, river template, rivers joining, springs, branches, headwaters, river mouths, river size and width, river beds, valleys, lake shores, lake outlets | Shipped | [rivers](plan_glacial_hydrology_v1.md#rivers-in-every-generated-world) | `src/terrain/generation/river_channels.rs`, `src/terrain/generation/river_template.rs` | — |
| Dam anywhere, dam preview, flood preview, reservoir level, earth banks, dig orders of a dam | In code | [dam anywhere](plan_glacial_hydrology_v1.md#a-dam-anywhere-on-a-river) | `src/construction/dam_site_plan.rs`, `src/construction/dam_works.rs` | — |
| Sea share of a map, too much water, beach width | In code | [sea and beaches](plan_glacial_hydrology_v1.md#sea-and-beaches) | `src/terrain/generation/coast.rs` | — |
| Play an edited map, map editor water | In code | [editor maps](plan_glacial_hydrology_v1.md#maps-from-the-editor) | `src/terrain/generation/edited_ground.rs`, `src/gui/editor/map_editor/play.rs` | — |
| Straight shorelines, noise warp, towns on dry ground | In code | [shores and towns](plan_glacial_hydrology_v1.md#shorelines-and-towns) | `src/terrain/generation/terrain_noise.rs`, `src/strategic/settlement/town.rs` | WG-1, WG-2 |
| Glacial history, ice age, overdeepening | In code | [plan](plan_glacial_hydrology_v1.md) | `src/terrain/generation/glacial.rs` | — |

## Process and rules (pointers only)

| Keyword | Read this |
|:---|:---|
| Ticket workflow, A/B/C tracks, Astra | [AGENTS.md](../../AGENTS.md#ticket-workflow) · [board dispatch](coder_todos_v1.md#dispatch-and-completion) |
| Primary path, side lanes, third path | [program sequence](plan_program_sequence_v1.md#wave-map-primary-path) · [third path](plan_program_sequence_v1.md#third-path--player-features-and-gameplay-needs) |
| Design review (agency, room, readability) | [design review](plan_program_sequence_v1.md#design-review) |
| Module map (structs, resources, sets) | [`codebase_index_v1.md`](codebase_index_v1.md) |
| Book lookups | [`ref_books_index/systems.md`](ref_books_index/systems.md) |
| Voxel environment test isolation, parallel from_env failure | Test follow-up (done) | [Board](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md) | strategic/site/voxel_occupation.rs | TEST-VOXEL-ENV |
| Truck route re-planning, rubble or flood on a route, cut-off truck searches the map | Route planning cost (wave 42) | [Board](coder_todos_v1.md#roadlab-route-perf-profile-the-route-search-scaling-slope-against-live-route-requests) | economy/logistics/types.rs (BlockFlipLog), orders/suffix.rs (NoWay), systems/navigation/road_vehicles_motion.rs | ROADLAB-ROUTE-PERF |
| Clouds, cloud shadow, soft shade, sun through cloud, cloud kinds, cloud drift | In code; play check open | [Board](coder_todos_v1.md#wave-75) | `src/render/weather_vfx/cloud_field.rs`, `cloud_shade.rs`, `src/render/pixel_world/clouds.rs` | CLOUD-1 |
| Missing dump values, evidence fields, water at walls, trucks on the road over time | Open | [Board](coder_todos_v1.md#wave-75) | `src/dev/sim_run_dump_reporters.rs` | EVIDENCE-DUMP |
| Load the same save twice, orders missing after load, strike packages after load | Done | [Done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md) | `src/economy/logistics/orders/plugin.rs`, `src/combat/fire_mission/persistence.rs` | SAVE-RELOAD |
| Trucks on an unfinished bridge, shut in at a river crossing | Open | [Board](coder_todos_v1.md#wave-75) | `src/construction/bridges.rs` | RIVER-CROSS |
| Truck leaves the road at the yard, slides across a corner, trip start, unload tile | In code; play check open | [Board](coder_todos_v1.md#wave-68) | `src/systems/navigation/road_vehicles_motion.rs` | TRUCK-START |
| Messy base, ledge at a yard, loose road stub, half-built link, old driveway left behind, blinking truck, trees popping in at start | In code; game check open | [Board](coder_todos_v1.md#wave-75) | `src/construction/site_staging.rs`, `src/construction/corridor_link.rs`, `src/systems/ecology/vegetation_field.rs` | BASE-TIDY |
| Doubled roads, merge road sections, leftover junction, road upgrade keeps old road open | In code; play check open | [Board](coder_todos_v1.md#wave-68) | `src/construction/corridor_network.rs` | ROAD-MERGE |
| Truck yard, truck lot, parking, extend a yard, one truck per bay, paved yard, yard tiers, workshop, lot price | Lots and paving in code; workshop open | [Yard tiers](plan_truck_yards_v1.md#yard-tiers) | `src/construction/site_staging.rs`, `src/construction/lots.rs` | TY-LOTS, TY-TIERS |
| First yard, trucks at the start, truck arrival, waiting trucks, empty start | In code; game check open | [Board](coder_todos_v1.md#wave-77) | `src/economy/logistics/orders/fleet_arrival.rs`, `src/ai/faction/start.rs` | FIRST-YARD |
| Repair a building, repair a dam, repair cost, Repair button, repair window, queue all repairs, REPAIR-BILL | In code; game check open | [Board](coder_todos_v1.md) | `src/construction/site_repair.rs`, `src/gui/hud/repair_card_section.rs`, `src/gui/hud/repair_window.rs` | REPAIR-BILL, DAM-REPAIR |
| Road repair, washed-out road, broken road, flood damage on a bridge road | In code; game check open | [Board](coder_todos_v1.md#wave-76) | `src/construction/corridor_works/road_repair.rs`, `src/economy/logistics/road_condition.rs` | ROAD-REPAIR, RD-10 |
| Trees popping in, growing too fast, trees wiped by new works, stand age | In code; game check open | [Board](coder_todos_v1.md#wave-78) | `src/systems/ecology/landscape_grammar_lg2.rs` | YARD-LOOK |
| Slow test start, world generator on ready-made maps, stored map | In code | [Board](coder_todos_v1.md#wave-78) | `src/terrain/generation/stored_ground.rs`, `src/engine/test_harness.rs` | YARD-LOOK |
| Trucks crossing grass, yard entrance, bare ground around a yard | Open | [Board](coder_todos_v1.md#wave-78) | `src/presentation/truck_view.rs` | YARD-LOOK |
