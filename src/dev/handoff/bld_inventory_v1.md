# BLD-INVENTORY: every building and what it needs for the Studio model

Review only; nothing was authored or promoted. No test or playcheck was run. The table comes from a short script (run from a temporary folder) over `assets/configs/buildings/*.json`, `_legacy_plans.json`, `process_kits/*.json`, `assets/staging/building_batch/*/report.json` and `assets/buildings/studio`. Rows for the cement kiln, coal plant, hydro gravity dam and fire station were checked by hand against their files.

**Totals:** 49 building files: 25 plant, 22 structure, 2 leave. Three other JSON files in the folder are not buildings (below). The 16 drafted plants in `kit_mining`, `kit_batching`, `kit_assembly` and `kit_logistics` are staged and **not promoted**. `b1` (9 plants, 2 warehouses) and `s1` (site-scale plans) are staged too. Only the refinery has published packages (three).

## What changed since the card's first findings

- Every plant now has a catalogue kit recipe, and every plant has a staged draft or a published package. No plant is blocked for lack of a recipe.
- Role rows do get a footprint in the game: `construction/building_definitions.rs` `load_building_definitions` builds the placeable row from `_legacy_plans.json` (tiles of 16 m).

## How to read the tables

- **Family** is what `infer_archetype` and `infer_family` give the placeable starter row (`construction/building_definitions.rs`). It is not the kit family.
- **Damage:** "columns + whole" is `SiteColumnIntegrity` carved by `construction/blast.rs` `carve_dam_columns`, with whole-site collapse when mostly gone. "dam body" is `DamBody.column_integrity`, with a breach on collapse. Per-unit health exists only for sites placed from a package with equipment (`StudioEquipmentState`).
- **Readers** of a row's numbers. `all`: placement and bills (`construction`), `economy/resource_flow.rs`, `entities/production/power` (load is catalogue power / 4, `ratings.rs` `catalog_load_mw`) and faction AI. `CH`: `economy/supply_chain.rs` by role. `MF`: `entities/production/core/manufacturing_plugin.rs` by id. `PG`: generation in `entities/production/power`. `GR`: `construction/power_lines/grid_builders.rs`. `AD`: `combat/air_defense/sites.rs`. `RD`: `economy/logistics/orders/road_depot.rs`. `FS`: `.../orders/fire_station.rs`. `FY`: `.../orders/plugin.rs` `tag_freight_yards_as_order_sites`. `DM`: `construction/dam_barrier.rs`, `dam_works.rs`.
- **Equipment numbers:** only refinery pieces and two `common.json` pieces carry workers or power fields. For all other plants the catalogue row stays the source (card KIT-NUMBERS).

## Table

In the kit columns, `a/b` means either piece fills the stage, and `-` means no catalogue recipe or none needed. `no` means no package and no draft.

| Building | Family | Does | Starter footprint | Kit | Required pieces (all exist) | Optional pieces (all exist) | Studio package or staged draft (lot, m) | Damage now | Readers | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| `abm_site_v1` | Industry | Air defence launcher | 5x5 (80x80 m) | - | - | - | no | columns + whole | all, AD | structure |
| `aluminum_alumina_refinery` | Industry | Makes Alumina | 5x4 (80x64 m) | metals | digester_train/digester_row, thickener_tank/settling_tank, calciner_unit/calciner | alumina_silo/silo_pair/prop_tank, precipitator_row | draft: b1 32x32; s1 560x360 | columns + whole | all, CH, MF | plant |
| `aluminum_bauxite_mine` | Industry | Makes Bauxite | 4x4 (64x64 m) | mining | mine_belt, jaw_crusher, ore_stockpile | truck_scale | draft: kit_mining 32x32 | columns + whole | all, CH, MF | plant |
| `aluminum_fabrication_plant` | Industry | Makes Aluminum | 4x3 (64x48 m) | assembly | press_line, paint_booth | canopy | draft: kit_assembly 32x32 | columns + whole | all, CH, MF | plant |
| `aluminum_smelter1` | Industry | Makes Metal, Aluminum | 4x3 (64x48 m) | metals | potroom_hall/potline_hall, rectifier_substation/rectifier_yard | casting_house, anode_plant, gas_treatment_centre/scrubber_tower, alumina_silo/silo_pair | draft: b1 48x32; s1 852x452 | columns + whole | all, CH, MF | plant |
| `concrete_aggregate_mine` | Industry | Makes Gravel, Limestone | 3x3 (48x48 m) | mining | grading_screen, jaw_crusher, ore_stockpile | truck_scale | draft: kit_mining 32x32 | columns + whole | all, CH, MF | plant |
| `concrete_basic_production_plant` | Industry | Makes Concrete | 3x2 (48x32 m) | batching | aggregate_bins, binder_silo, pan_mixer, batch_tower | truck_scale | draft: kit_batching 32x32 | columns + whole | all, CH, MF | plant |
| `concrete_cement_kiln` | Industry | Makes Cement | 4x3 (64x48 m) | cement | kiln_line/rotary_kiln, preheater_tower_large/preheater_tower, clinker_cooler, cement_silo_row/silo_pair | raw_mill_house, clinker_store | draft: b1 32x32; s1 360x240 | columns + whole | all, CH, MF | plant |
| `concrete_cement_kiln_geopolymer` | Industry | Makes Cement | 3x3 (48x48 m) | cement | rotary_kiln, clinker_cooler, silo_pair | - | draft: b1 32x32 | columns + whole | all, CH, MF | plant |
| `concrete_mixer_geopolymer` | Industry | Makes Concrete | 3x2 (48x32 m) | batching | aggregate_bins, binder_silo, pan_mixer, prop_tank | truck_scale | draft: kit_batching 32x32 | columns + whole | all, CH, MF | plant |
| `concrete_mixer_plant` | Industry | Makes Concrete | 3x2 (48x32 m) | batching | aggregate_bins, binder_silo, pan_mixer | truck_scale | draft: kit_batching 32x32 | columns + whole | all, CH, MF | plant |
| `concrete_production_plant_copy` | Industry | Makes Concrete | 3x2 (48x32 m) | batching | aggregate_bins, binder_silo, pan_mixer, batch_tower | truck_scale | draft: kit_batching 32x32 | columns + whole | all, CH, MF | leave: retire from drafts and batches (dev copy) |
| `dam_arch_v1` | Civic (dam) | Holds water | 6x2 (96x32 m) | - | - | - | no | dam body | all, DM | structure |
| `dam_embankment_hydro_v1` | Civic (dam) | Holds water, makes electricity | 12x2 (192x32 m) | - | - | - | no | dam body | all, PG, DM | structure |
| `dam_embankment_v1` | Civic (dam) | Holds water | 12x2 (192x32 m) | - | - | - | no | dam body | all, DM | structure |
| `dam_gravity_hydro_v1` | Civic (dam) | Holds water, makes electricity | 10x2 (160x32 m) | - | - | - | no | dam body | all, PG, DM | structure |
| `dam_gravity_v1` | Civic (dam) | Holds water | 10x2 (160x32 m) | - | - | - | no | dam body | all, DM | structure |
| `dam_weir_v1` | Civic (dam) | Holds water | 6x1 (96x16 m) | - | - | - | no | dam body | all, DM | structure |
| `fire_station_v1` | Retail | Sends fire crews | 3x2 (48x32 m) | - | - | - | no | columns + whole | all, FS | structure |
| `freight_yard_v1` | Industry | Order site for trucks | 8x3 (128x48 m) | - | - | - | no | columns + whole | all, FY | structure |
| `gas_turbine_cc` | Power | Makes Electricity | 5x4 (80x64 m) | power | gt_power_block/turbine_enclosure, gt_power_block/hrsg, gt_power_block/gt_stack | turbine_hall_unit/turbine_hall, switchyard, cooling_cells | draft: b1 32x32; s1 288x192 | columns + whole | all, PG | plant |
| `grid_distribution_transformer` | Power | Grid node | 2x2 (32x32 m) | - | - | - | no | columns + whole | all, MF, GR | structure |
| `grid_substation` | Power | Grid node | 4x3 (64x48 m) | - | - | - | no | columns + whole | all, MF, GR | structure |
| `industrial_fuel_refinery` | Industry | Makes Gasoline, Diesel, JetFuel, Residue | 3x3 (48x48 m) | refinery | cdu_column, fired_heater, crude_tank_large/product_tank_large/crude_tank_floating/product_tank_pen, flare_tall/flare_stack, cooling_cell_bank/cooling_cells | vdu_column, hydrocracker_block/hydrocracker, fcc_unit, reformer, hydrotreater, delayed_coker, sulfur_recovery, loading_gantry/loading_rack | published: pk7_twin_hc, pk7_twin_hc_successor, tank_farm; draft: pk7_twin_hc_successor 112x96; s1 1000x640; tank_farm 164x96 | columns + whole; units in packages | all, CH | plant |
| `industrial_machinery_works` | Industry | Makes Machinery | 3x3 (48x48 m) | assembly | press_line, assembly_cell, inspection_stand | canopy | draft: kit_assembly 32x32 | columns + whole | all, CH | plant |
| `industrial_metal_mine` | Industry | Makes Metal | 3x2 (48x32 m) | mining | shaft_headframe, grading_screen, jaw_crusher, ore_stockpile | truck_scale | draft: kit_mining 32x32 | columns + whole | all, CH | plant |
| `industrial_oil_well` | Industry | Makes Oil | 2x2 (32x32 m) | oil_well | pumpjack/wellhead_tree, tank_battery, test_flare/flare_stack | separator_drum, pump_house | draft: b1 32x32 | columns + whole | all, CH | plant |
| `industrial_steel_mill` | Industry | Makes Steel | 4x3 (64x48 m) | metals | blast_furnace_large/blast_furnace, stove_row/hot_blast_stoves, steel_shop/converter_shop | coke_battery/coke_ovens, sinter_plant, rolling_mill_hall, stock_yard, cooling_cells | draft: b1 32x32; s1 1200x560 | columns + whole | all, CH | plant |
| `logistics_rail_warehouse` | Industry | Stores goods | 6x5 (96x80 m) | logistics | - | gantry_crane, canopy, truck_scale, silo_battery | draft: b1 32x32 | columns + whole | all, FY | structure |
| `logistics_storage_warehouse` | Industry | Stores goods | 5x4 (80x64 m) | logistics | - | canopy, truck_scale, silo_battery, prop_tank | draft: b1 32x32 | columns + whole | all | structure |
| `materials_import_terminal` | Industry | Makes Steel, Machinery, Diesel, Coal, Water, Chemicals | 3x2 (48x32 m) | logistics | gantry_crane, canopy, truck_scale | - | draft: kit_logistics 32x32 | columns + whole | all, CH | plant |
| `missile_body_plant` | Industry | Makes missile bodies | 4x3 (64x48 m) | assembly | press_line, paint_booth, inspection_stand | canopy | draft: kit_assembly 32x32 | columns + whole | all, CH, MF | plant |
| `missile_seeker_plant` | Industry | Makes seekers | 3x2 (48x32 m) | assembly | clean_room, assembly_cell, inspection_stand | canopy | draft: kit_assembly 32x32 | columns + whole | all, CH, MF | plant |
| `missile_warhead_plant` | Industry | Makes warheads | 3x2 (48x32 m) | assembly | assembly_cell, inspection_stand | canopy | draft: kit_assembly 32x32 | columns + whole | all, CH, MF | plant |
| `new_building` | Residential | Nothing (stub) | 1x1 (16x16 m) | - | - | - | no | columns + whole | all | leave: retire (stub, dev) |
| `nuclear_plant_pwr` | Power | Makes Electricity | 6x6 (96x96 m) | power | reactor_containment/containment_dome, nuclear_turbine_hall/turbine_hall, cooling_tower_large/cooling_tower_hyperbolic/cooling_cells | switchyard | draft: b1 32x32; s1 600x440 | columns + whole | all, PG | plant |
| `radar_early_warning_v1` | Industry | Early warning radar | 3x3 (48x48 m) | - | - | - | no | columns + whole | all, AD | structure |
| `road_depot_medium_v1` | Industry | Road crews and trucks | 4x3 (64x48 m) | - | - | - | no | columns + whole | all, RD | structure |
| `road_depot_small_v1` | Industry | Road crews and trucks | 3x2 (48x32 m) | - | - | - | no | columns + whole | all, RD | structure |
| `road_depot_v1` | Industry | Road crews and trucks | 5x4 (80x64 m) | - | - | - | no | columns + whole | all, RD | structure |
| `road_depot_yard_v1` | Industry | Road crews and trucks | 2x2 (32x32 m) | - | - | - | no | columns + whole | all, RD | structure |
| `sam_site_medium_v1` | Industry | Air defence launcher | 5x5 (80x80 m) | - | - | - | no | columns + whole | all, AD | structure |
| `shorad_site_v1` | Industry | Air defence launcher | 4x4 (64x64 m) | - | - | - | no | columns + whole | all, AD | structure |
| `solar_field_pv` | Power | Makes Electricity | 8x8 (128x128 m) | - | - | - | no | columns + whole | all, PG | structure |
| `uas_battery_plant` | Industry | Makes drone batteries | 3x2 (48x32 m) | assembly | clean_room, inspection_stand | canopy | draft: kit_assembly 32x32 | columns + whole | all, CH, MF | plant |
| `uas_fiber_plant` | Industry | Makes fibre | 3x2 (48x32 m) | assembly | clean_room, press_line | canopy | draft: kit_assembly 32x32 | columns + whole | all, CH, MF | plant |
| `uas_final_assembly` | Industry | Makes drones | 4x3 (64x48 m) | assembly | assembly_cell, paint_booth, inspection_stand | canopy | draft: kit_assembly 32x32 | columns + whole | all, CH, MF | plant |
| `utilities_coal_plant` | Power | Makes Electricity | 6x5 (96x80 m) | power | boiler_unit/boiler_house, turbine_hall_unit/turbine_hall, power_stack/coal_stack, coal_stockyard/coal_yard, cooling_tower_large/cooling_tower_hyperbolic/cooling_cells | switchyard, precipitator/scrubber_tower | draft: b1 32x32; s1 640x440 | columns + whole | all, MF, PG | plant |
| `wind_turbine_class_iii` | Power | Makes Electricity | 2x2 (32x32 m) | - | - | - | no | columns + whole | all, PG | structure |

## Rows that are not building files

| Item | Where | Verdict |
|---|---|---|
| `builtin:duplex`, `quadplex`, `highrise`, `3story`, `5story` | `register_builtin_apartments` in `building_definitions.rs` | structure. Player-visible flats; the residential kit targets the Flats subcategory |
| `mock:*` (8 shapes) | `_mock_shapes.ron` | leave (dev test shapes) |
| `pilot:*` rows and `pilots/*.json` | `_pilot_catalog.ron` | leave (dev). Each pilot file is named by a tool, schema example or another pilot; retire none without checking those |
| `examples/massing_preview_pilot_rail_warehouse_v1.json` | used by `construction/voxel_massing.rs` and tool tests | leave |
| `studio_package_limits_v1.json` | limits file | not a building; the loader skips it by schema |
| `visual_config_warehouse_industrial_west_v2.json` and `.example.json` | art config | not buildings. Retire from this folder (see finding 1) |

## Missing equipment pieces

Against the recipes: **none**. All pieces named by every catalogue recipe exist. Against the [kit plan](../plan_studio_process_kits_v1.md#kits-by-family) these are still missing:

| Piece | For | Note |
|---|---|---|
| Residue pond edge | alumina refinery | Card BLD-PIECE-POND (data only, `metals.ron`) |
| Ladle crane | steel mill | Card BLD-PIECE-LADLE (data only, `metals.ron`) |
| Bagging warehouse | chemical plant | No catalogue building yet; fold into PK-CHEM |

Conveyor galleries, pipe racks and flowlines are connectors, not pieces.

## Batches for BLD-BATCH (play dependence first)

| Batch | Buildings | Drafts |
|---|---|---|
| 1 Construction materials (6) | aggregate mine, cement kiln, geopolymer kiln, concrete mixer, geopolymer mixer, basic concrete plant | `b1`, `kit_mining`, `kit_batching` |
| 2 Power and fuel (5) | coal, gas turbine, nuclear, oil well, fuel refinery | `b1`; refinery already published |
| 3 Steel, machinery and aluminium (8) | import terminal, metal mine, steel mill, machinery works, bauxite mine, alumina refinery, smelter, fabrication plant | `b1`, `kit_logistics`, `kit_mining`, `kit_assembly` |
| 4 Drones and missiles (6) | three missile plants, three drone plants | `kit_assembly` |
| 5 Looks only, optional (8) | rail warehouse, storage warehouse, freight yard, fire station, four road depots | `b1` has the two warehouses |

The order is a judgement from the supply chains (materials feed all building work, then power and fuel); it was not measured.

## Decisions needed before promotion (integrator)

1. **Lot size.** The kit and `b1` drafts are 32 m x 32 m (smelter 48 m x 32 m). Plant starter footprints run up to 96 m x 96 m (nuclear) and 80 m x 64 m (alumina). `s1` plans are 288 m to 1200 m long. BLD-BATCH says equipment goes inside the present footprint: say which of the three sizes "present" means.
2. **Power change.** `b1` raises coal and nuclear plant draw from 12 to 15 (common pieces with numbers). The BLD-BATCH card says this needs approval by name.
3. **Promotion approval** for the 16 drafts is still outstanding (KIT-FAMILIES card).

## Findings

All **Traced** (read, not run). Smallest test given.

1. **Art configs load as buildings.** `load_building_definitions` reads every `*.json` not starting with `_`, and `BuildingDefinitionFile` defaults every field. Both `visual_config_*` files therefore register as hidden 1x1 rows. Test: `reg.get("visual_config_warehouse_industrial_west_v2").is_none()`.
2. **Fire station family differs by path.** `infer_archetype` uses size when `role_only` is false and segment when true. The starter row (legacy clone, `role_only = false`, 3x2) is Factory/Retail; a Studio variant built from the role row would be CivilHousing/Residential. Test: publish a temporary fire station variant and compare `family` and `site_archetype`.
3. **Military sites are family Industry** (Factory archetype). `infer_archetype` never returns `RadarSite`. The `SiteArchetype::RadarSite` fallback in `combat/air_defense/sites.rs` never matches a catalogue row; no effect on a catalogue radar was found, because it is matched by id first. Test: assert the archetype of `radar_early_warning_v1`.
4. **The card's count is old.** There are three refinery packages under `assets/buildings/studio`, not one.

## Edits for the integrator

- Board: update the BLD-INVENTORY first findings; add BLD-PIECE-POND and BLD-PIECE-LADLE; add a small fix card for finding 1; put the batch table on BLD-BATCH.
- Keep `concrete_production_plant_copy` loadable for saves and for `supply_chain_role.rs`, `manufacturing_plugin.rs`, `render/particle_domains/exhaust.rs` and the batching recipe; only drop it from batches. `new_building` is also named in the `player_roles_declare_a_known_subcategory` test.

## Not covered

No frame time or in-game damage check. `s1` contents were not reviewed beyond lot sizes.
