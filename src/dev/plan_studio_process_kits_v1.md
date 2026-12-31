# PLAN-STUDIO-PROCESS-KITS-v1 · Equipment kits for Studio buildings

**Status:** PK-0 and LIB-0 ADOPTED 2026-12-17 · PK-1 to PK-5, PK-7, PK-9 and LIB-1 done; open: PK-6, PK-8, PK-CHEM, LIB-2 · **Owner:** Studio tools (`tools/mcp/art_pipeline_suite/`, `rust_engine_mcp/study_*`), render/pixel_world (package read, drawing), MCP art lane (GLB pieces), economy (optional unit effects) · **Parent:** [Studio ingest](plan_studio_engine_ingest_v1.md) · **Board:** PK-*

## Product stance (operator)

A refinery must look like a refinery, not a brick box with a chimney. Every building family ships with a kit of the parts that make it what it is: distillation columns, fired heaters, crackers, tank farms, pipe racks, conveyors and flares for oil; reactors, spheres and scrubbers for chemicals; kilns and preheater towers for cement; porches, dormers, chimneys and gardens for houses. The artist picks pieces from the kit for that family, places and connects them in the Studio, and the game draws the same pieces in the same places. A building that lacks the parts its process needs gets a warning in the Studio before export.

## Where it stands (2026-12-17 trace)

| Layer | Today | Gap |
|---|---|---|
| Studio painting | Bay grid (4 m bays, up to 12 storeys) plus five one-bay features: Vent, Smokestack, Tank, AC, Transformer (`study_plan.py` `PROP_MODULES`) | No multi-bay equipment, no pieces taller than the building, no family filter, no connectors |
| Package | `building_bays.json` (`artist_bays_v1`), `prop_hint` per bay, FB-5 `outlets` | No `equipment` or `connectors` table |
| Engine | `PropKind` in `render/pixel_world/studio_package.rs` maps the five hints; anything else is `Generic` and draws a proxy. SEI-6P places them | One silhouette per kind, roof-mounted only |
| Module registry | `_module_index.ron`: 7 props, walls, roofs, doors, windows, corners, two yard kits (substation, nuclear) | No process equipment pieces |
| Catalogs | `industrial_fuel_refinery` is 3×3 tiles (48 m square), one output (`Fuel`). No chemical plant. Residential has no catalog rows | Nothing says which parts a process needs |
| Old work | [Industrial facility grammar](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_industrial_facility_grammar_suite_v1.md) (archived) bound catalog → site zones → grammar. Its rule holds: the catalog is the authority; visuals express it and never invent power or inputs | The equipment layer it implied was never built |

## Model

Three pieces of data, one owner each:

1. **Equipment piece** (kit library, Studio tools own). One record per piece: `piece_id`, families, footprint in bays (w × d), height in metres, a **primitive recipe** (column, drum, sphere, box, lattice, stack, dome, cone) with dimensions so a missing GLB still draws the right silhouette, optional `module_id` for a promoted GLB, **ports** (pipe, conveyor, power, rail; local metres and facing), FB-5 **outlets** (stack smoke, pipe steam, cooling-tower vapour, vent heat, flare), light anchors, and a damage class (open frame, pressure vessel, tank, building).
2. **Kit recipe** per catalog row (Studio tools own, catalog stays authoritative). `required` units, `optional` units, `connectors` allowed and a spacing rule. Example below.
3. **Placed equipment and connectors** in the package (`building_bays.json` gains optional `equipment` and `connectors` arrays; absent = today's behaviour). Equipment: `piece_id`, bay origin, quarter turn, variant. Connectors: kind (pipe run, pipe rack, conveyor, rail spur, cable), polyline of bay points snapped to ports, tier height.

The engine reads placed equipment through a render-side book next to `StudioPackageBook` (SEI-0 rule: package data never enters `BuildingDefinition`). Draw order: GLB from the registry if promoted, else the primitive recipe, else today's proxy. One draw path; SEI-6P's five `PropKind`s become the first five pieces.

### Footprint belongs to the variant, not the catalog (operator 2026-12-17)

`industrial_fuel_refinery` hard-codes 3×3 tiles today. That is wrong for a library: a player should be able to choose a small topping refinery, a mid-size cracking refinery or a large integrated complex, each a different size and layout. Rule:

- The **catalog row** owns the process: role, inputs, outputs, base power and workers. It does **not** own the footprint.
- A **library variant** (a promoted Studio package, `assets/buildings/studio/<variant_id>/`) owns its footprint, height, equipment, doors and looks, and names the catalog role it fulfils. Many variants share one role.
- Size and installed units scale the catalog numbers through one declared rule (PK-7), so a bigger refinery with a hydrocracker produces more and different products than a small one, and costs more.
- Construction reads the footprint from the variant at placement (ghost, validity, reservation, save). A row with no variant keeps its catalog size as fallback.

This touches construction (footprint at placement), the catalog loader and save data, so it is decided in PK-0 with the construction owner, and built in LIB-1.

### Scale

The game compresses plants. Real units are large (an atmospheric column is 4–8 m across and 40–60 m tall; a crude tank is 20–80 m across). Each piece stores a **reference size** (real, for proportion) and a **game size** (what is drawn). Families use one compression factor so pieces stay in proportion. Larger variants are how a plant gets room for more units, not bigger pieces.

## Building library in game

The build menu today is one flat sheet per rail slot (`BuildPickerCategory` in `src/gui/hud/sim_build_picker_sheet.rs`: Zone, Roads, Industry, Utilities, Shapes, Defense). With libraries of variants it gets cramped and hard to scan. Replace it with a library:

- **Category → subcategory → variant.** For example Industry → Refineries → *Topping refinery 4×4*, *Cracking refinery 6×5*; Industry → Chemicals; Industry → Cement; Residential → Houses → *Terrace*, *Detached*; Residential → Flats; Shops; Utilities → Power, Grid; Logistics; Defense.
- **Layout.** Category tabs across the top of a library window; subcategory list down the side; variant cards in a grid. Each card shows a thumbnail (Studio capture), footprint, cost, power, workers, outputs and installed optional units. Detail pane on hover or focus. Search and filters (size, era or style pack, has hydrocracker).
- **Taxonomy comes from data.** Subcategory and family come from the catalog and kit library, so a newly promoted Studio variant appears in the right place with no UI edit.
- **Rail stays.** The rail opens the library at its category; recent and pinned variants stay one click away.
- **Accessible.** Keyboard navigation across tabs, list and grid; disabled variants (no unlock, no space) show why.

## Kits by family

Game sizes in bays (4 m). Heights in metres. **R** = required by the kit recipe, **O** = optional.

### Oil refinery (`industrial_fuel_refinery`)

| Unit | Pieces | Game size | R/O |
|---|---|---|---|
| Crude distillation (atmospheric) | tall column with trays and side platforms, overhead condenser | 2×2, 40 m | R |
| Vacuum distillation | wide short column | 2×2, 28 m | O |
| Fired heater | box furnace with its own stack | 2×3, 22 m (stack 35 m) | R |
| Hydrocracker | 2–3 vertical reactors, high-pressure separator drums, compressor shed | 3×4, 30 m | O |
| Fluid catalytic cracker | reactor and regenerator in a steel structure, tall flue | 4×4, 50 m | O |
| Catalytic reformer | row of 3–4 short reactors beside a heater | 2×4, 20 m | O |
| Hydrotreater | reactor pair, separator | 2×3, 22 m | O |
| Delayed coker | drum pair on a tall frame, derrick | 3×3, 60 m | O |
| Sulfur recovery | low furnace box, incinerator stack | 2×2, 12 m (stack 40 m) | O |
| Tank farm | floating-roof and cone-roof tanks in bunded pens | 3×3 per pen, 14 m | R |
| Flare stack | thin stack with pilot, keep-out ring | 1×1, 45 m | R |
| Cooling cells | row of fan cells | 2×4, 12 m | R |
| Pipe rack | 2–3 tier steel rack | connector, 2 bays wide, 8–12 m | R |
| Loading rack | truck or rail gantry | 2×4, 8 m | O |
| Control room, workshop | ordinary Studio bays | painted | R |

Optional units are the player-facing choice: they say which products the plant can make (PK-7).

### Oil well (`industrial_oil_well`)

Pumpjack (1×2, 8 m, animated beam), wellhead tree, separator drum, tank battery (2×3), small flare, flowline connector. Required: pumpjack or wellhead, tank battery.

### Chemical and petrochemical plant (no catalog yet, PK-CHEM)

Stirred and tubular reactors, distillation train (2–4 columns of stepped height), pressure spheres (Ø 12–16 m real), bullet tanks on saddles, scrubber tower, cooling cells, bagging warehouse, pipe racks, flare. Required: reactor, column, storage (sphere or bullet), pipe rack.

### Power

Coal: boiler house, turbine hall, hyperbolic or cell cooling tower, coal yard with stacker, conveyor gallery, tall stack, precipitator. Gas turbine: turbine enclosure, heat-recovery boiler, stack. Nuclear keeps `kit_nuclear_pwr_production_001` and gains the dome and cooling tower as pieces. Substation keeps its yard kit.

### Cement, aluminium, steel

Cement: rotary kiln (long inclined drum on piers), preheater tower, clinker cooler, raw and cement silos, conveyor galleries. Alumina: digesters, settling tanks, calciners, residue pond edge. Smelter: long potline halls, rectifier yard. Steel: blast furnace with hot-blast stoves, coke ovens, converter shop, ladle cranes.

### Logistics

Dock doors (exist), silos, gantry crane, canopy, rail spur connector, truck bays.

### Houses and flats (residential, retail)

House pieces: chimney (exists as prop), porch, veranda, dormer, bay window, garage, shed, fence, hedge, garden bed, tree, rain tank, satellite dish, AC. Flats: stair core, balcony stack, roof water tank, lift overrun, laundry lines. Shops: awning, sign band, shutter. Recipes are soft here: a terrace row needs a door and windows on its street face and a back yard; no unit is mandatory beyond that.

## Studio tools

### Equipment footprint modifier and kit publishing

Operator 12-18: footprint modifier is difficult to use; organize tool controls and make resizing, clearance and publication obvious. Current `equipment_library.open_footprint_editor` redraws/rescales a fixed grid on each numeric edit, so click coordinates can change underneath the pointer. It offers "Save variant" but does not explain that it publishes a RON/JSON kit pair via `equipment_variants.save`, distinct from editing the placed instance.

Use a stable grid transform during a click/drag; dimension steppers and direct handles, metric readout, clearance/inherited toggle, current preview/invalid bounds and connector locations. Group footprint/clearance, operational metadata, and publish/replacement. Consistent focus, hover, active mode, disabled reason, reset and cancel. Validate against the kit and selected placement separately (a usable new kit need not fit this instance). Keep the existing root, recipe and instance untouched until the artist deliberately applies a validated variant.

Publish to existing kit family with an explicit source, variant ID, target filenames, change summary and conflict verdict before writing. Existing immutable source/variant IDs are important to placed sites and save data. A bad piece can be replaced with a new compatible kit variant and selected instance reassigned; do not silently alter all old users. A same-ID authoring-only replacement is allowed only if proven unused/unpublished and explicitly confirmed, with atomic paired files and review; otherwise expose a disabled reason and leave published replacement/lineage to its owner. Do not let the preview or a failed save write to the kit library.

Verification: open the modifier for an asymmetric piece, click/step width and depth without moving target under mouse, test explicit clearance zero vs inherited, preview invalid footprint and fixed-module refusal, publish a replacement variant into a temporary family and verify both mirrors, reload, then apply to the selected instance while old ID and other instances remain unchanged. ART-KIT-EDITOR implements bounded controls. Real visual and compile evidence deferred until combined integration round.

- **Equipment palette.** Pieces filtered by the building's catalog family, with search. Place, rotate by quarter turn, move, remove. Multi-bay footprint ghost; pieces may stand on open bays (yard) or on a roof that can carry them. Plan glyph plus 3D preview from the primitive recipe.
- **Connector tool.** Draw pipe runs, racks and conveyors bay to bay; ends snap to ports; tier height per run; crossings rise a tier. Connectors over a door approach or truck lane are refused.
- **Kit review.** In *Review & export*: required units present, optional units listed, every unit reachable from a door or lane by a 1-bay aisle, flare keep-out clear, tank pens bunded. Same capability table as SEI: **Reads / Partly / Not in engine yet**.
- **Finishes (PK-9).** Each piece names a body `material` and a `trim_material` (platforms, legs, frame decks); a primitive part may carry its own (a heater's stack). Finishes are material profiles from `assets/materials/profiles/material_profiles_v1.json` generated by `material_textures.py` (seeded, tileable, one tile = 4 m × 4 m): insulation cladding, painted vessel white/grey/oxide red/machinery green, refractory casing, weathered steel, steel grating, formwork concrete, plus the existing steel, concrete, brick, wood and roof profiles. Category *Industrial → Process equipment* in the APS material tree. The Studio *Finish* picker sets the next placed piece's finish; **F** paints the piece under the cursor; the override exports as the row's `material`. The engine packs each used finish into the Studio atlas and tiles piece faces every 4 m; a finish with no albedo draws the flat damage-class colour.
- **Design generator.** *Generate a design* (Plan → Shape) turns one seed into a whole variant for the linked building type: shape, storeys, wings, setback, façade, entrance, surface material; process plants keep a built back block and lay out their required kit units on the open yard. Same seed, same design; undo steps back.
- **Starter layouts.** Per family, one seeded starter (for example *Small refinery*: column, heater, tank pen, flare, cooling cells, rack) the artist edits rather than a blank grid.

### Detail and light pass

Every kit and building draft gets a tailored detail and light pass before sign-off (operator, 2026-12-31). The checklist and evidence are in the [process kits README](../../assets/configs/buildings/process_kits/README.md#detail-and-light-pass).

## Design review

- **Player agency.** The library lets players compare variants (size, cost, outputs) side by side before placing. Optional units (hydrocracker, cracker, reformer, coker) are a choice the player can inspect and compare before building: what each adds to outputs, power and workers. Starter layouts are editable, never locked. Trade-off: more choice means more catalog rows to balance, so unit effects stay inert until the economy owner signs them (PK-7).
- **Room in the world.** Equipment fills the plot's open ground, so racks and conveyors are the plant's streets: they must leave a truck lane and a 1-bay aisle to each unit, and the flare keeps a clear ring. Tank pens are deliberate edges. Trade-off: a dense plant reads as industry but can choke circulation; kit review blocks that before export.
- **Simulation readability.** Each unit is a visible cause: the cracker's flue smokes with load (FB-4), a missing unit shows as a missing product, damage drops the hit unit. Detail on demand through the plant info card listing installed units. Trade-off: many small parts can clutter at far zoom; far zoom collapses equipment to the primitive silhouettes.

**Play check:** place the Studio refinery with and without a hydrocracker in `--test studio`; from the default camera the two read as different plants, smoke follows load, a truck reaches the loading rack, and the info card lists the units.

## PK-0 decision (adopted by operator, 2026-12-17)

**Decision.**
1. **One kit library**, `assets/configs/buildings/process_kits/*.ron`, one file per family, with a generated `.json` mirror beside each for the Studio (same pattern as `rust_engine_mcp/building_grammar.py`). The RON is the source; a check fails when a mirror is stale.
2. **Piece record:** `piece_id`, `families`, `footprint_bays: (w, d)`, `game_height_m`, `reference_size_m: (w, d, h)`, `primitive` (one of `Column{d, h, platforms}`, `Drum{d, l, axis}`, `Sphere{d, legs}`, `Box{w, d, h}`, `Lattice{w, d, h}`, `Stack{d, h}`, `Dome{d, h}`, `Cone{d, h, top_d}` (optional `top_d` makes a frustum, added in PK-1 for cooling towers), `Group[...]` of those with offsets measured to each part's base centre from the footprint corner). PK-1 writes every primitive as a `Group`, optional `module_id`, `ports: [{id, kind: Pipe|Conveyor|Power|Rail, local_m, facing}]`, `outlets` (FB-5 kinds and rates), `lights`, `damage: OpenFrame|PressureVessel|Tank|Building`, `mount: Ground|Roof|Either`.
3. **Kit recipe:** `catalog_id`, `required: [unit]`, `optional: [unit]`, where a unit is a named set of acceptable pieces (`distillation: [cdu_column_a, cdu_column_b]`), plus `connectors_allowed` and `keep_out` rules (flare radius in bays, tank pen bund).
4. **Package keys** in `building_bays.json`: `equipment: [{piece_id, x, y, turn, variant}]` (bay origin, quarter turns) and `connectors: [{kind, tier, points: [[x, y]]}]` snapped to ports. Absent keys = today's behaviour. `prop_hint` stays readable; the Studio writes the five old features as `equipment` rows from now on.
5. **Engine books:** placed equipment and connectors live in the existing `StudioPackageBook`, beside bays and outlets. Piece definitions (the kit library) load once into a render-side `EquipmentKitBook`, which the package book reads when it resolves rows. No package data reaches `BuildingDefinition`. Draw order per piece: promoted GLB (`module_id` in `ProceduralModuleRegistry`) → primitive recipe → today's proxy. `PropKind` becomes a lookup of the five starter pieces.
6. **Scale:** every family has one compression factor (refinery 0.35, power 0.4, houses 1.0, others set in PK-1). `game` sizes are what draws; `reference` sizes are kept for proportion checks.
7. **Damage:** a carved tile hides the pieces whose origin bay is on it; `PressureVessel` and `Tank` pieces add an incident fire or smoke point through the existing incident path (no new sim state).
8. **Footprint** is owned by the library variant (LIB-0), not the catalog row.

**Invariant.** Package and kit data stay presentation-side: nothing in `process_kits` or `equipment` changes power, inputs, outputs, workers or cost until PK-7 is signed. The Studio and engine read the same kit files; one validator gives the same verdict in both.

**Failure behaviour.** An unknown `piece_id`, a piece outside the plot or overlapping another, or a connector that leaves its port: the row is skipped, logged once, and listed as `fallback` in `dump_studio_package`. A piece with a bad `module_id` draws its primitive. A kit file that fails to parse disables equipment for that family only; buildings still draw.

**Verification.** Rust: parse every kit file; resolve piece → GLB → primitive → proxy; the same placement at four rotations. Python: mirror is current; a round trip through the Studio export keeps every row. Play check: the [design review](#design-review) refinery pair.

**Issues:** PK-1 (content in this schema), PK-2 (palette and `equipment` export), PK-3 (`connectors`), PK-5 (engine draw). PK-6 adds GLBs without touching the schema.

## LIB-0 decision (adopted by operator, 2026-12-17)

**Evidence.** Footprint sits on `BuildingDefinition.footprint` (`construction/building_definitions.rs`), filled from `building_size_x/y` in `file_to_definition`. Placed sites save `PlannedSite.catalog_id` plus a placement snapshot (`strategic/site/components.rs`). `StudioPackageBook` keys packages by definition id from `assets/buildings/studio/<id>/`. Grammar pilots and `mock:<shape>` rows already register extra definitions with their own footprints. About 27 readers match on catalog id to find the process: 18 calls to `IndustrialSupplyChainRole::resolve` or `from_catalog_id`, 9 direct comparisons, and `chain_catalog_order` in `economy/resource_flow.rs`.

**Decision.**
1. **A variant is a derived definition.** Each promoted variant registers one extra `BuildingDefinition` in `BuildingDefinitionRegistry` with id `<base_catalog_id>.<variant>` (for example `industrial_fuel_refinery.cracking_6x5`). It copies the base row and overrides display name, footprint, height and look. Placement, ghost, reservation, save and the package book then work unchanged, because they already key by definition id.
2. **New field `base_catalog_id`** on `BuildingDefinition` (equal to `id` for catalog rows). Every process reader (role, chain order, the 9 comparisons) reads `base_catalog_id` instead of `id`. This is the one sim-side change, done in LIB-1 as a mechanical rename with a test per reader group.
3. **Variant record** `assets/buildings/studio/<variant_id>/library.json`, written only by the promote tool (LIB-3): `variant_id`, `base_catalog_id`, `display_name`, `category`, `subcategory`, `footprint: {w, d, cells}` in tiles, `height_m`, `thumbnail`, `style_pack`, `units`. Catalog rows without a Studio variant keep their existing package folder, so SEI-0 packages keep working.
4. **Numbers.** Until PK-7 is signed, a variant inherits power, workers, inputs and outputs from its base. Construction cost and time scale with footprint area against the base (construction owns cost). The card shows "same output as the base" so the player is not misled.
5. **Taxonomy as data.** `assets/configs/buildings/library_taxonomy.ron` lists categories and subcategories in order: Residential (Houses, Flats), Shops, Civic, Industry (Refineries, Chemicals, Extraction, Cement, Metals, Manufacturing, Arms), Utilities (Power, Grid, Water), Logistics, Transport (Roads, Rail), Defense, Shapes. A catalog row gets its subcategory from a new optional `library_subcategory` field, else from a default per `supply_chain` or `family`; a variant may override it.
6. **One writer, one reader.** Construction publishes a `BuildingLibrary` snapshot (category → subcategory → entries with footprint, cost, power, workers, outputs, units, thumbnail, locked reason) from one system that runs when the registry changes. The library window (LIB-2) reads only that. `BuildPickerCategory` stays as the rail-slot → category mapping.

**Invariant.** One definition id per placeable thing. A variant never changes its base's process. The UI never writes construction state, and the taxonomy never lives in UI code.

**Failure behaviour.** A variant record with a missing base, a bad id, a footprint that does not match its package (package bays ≠ 4 × tiles) or a missing thumbnail is skipped (a missing thumbnail shows a plain card instead), logged once and reported in `dump_studio_package`; the base row stays placeable. A save that names a variant that no longer exists loads as its base id, keeps the recorded placement cells and draws with engine geometry, logged once.

**Verification.** Rust: a variant registers with its own footprint and the base's role; every role and chain reader resolves a variant like its base; save → remove variant → load falls back; `BuildingLibrary` lists the variant under its subcategory. Play check: from the rail, open Industry → Refineries, place a 6×5 variant beside the 3×3 base, save, load, and both keep their size and produce fuel.

**SEI-0 note.** SEI-0 keys packages by `catalog_id`. With variants, that key is the definition id; for catalog rows the two are equal, so existing packages are unaffected.

**Issues:** LIB-1 (`base_catalog_id`, derived definitions, placement and save), LIB-2 (window), LIB-3 (promote writes records and thumbnails). PK-7 later replaces rule 4.

## PK-7 decision (adopted by operator directive, 2026-12-18)

Recorded by the integrator after the operator directed implementation of the [refinery handoff](handoff/studio_engine_refinery_v1.md#first-pass-and-the-pk-7-boundary). Unverified until the joint session; reopen only on conflicting evidence.

**Evidence.** `propagate_resource_flow_system` (`economy/resource_flow.rs`) is the only refinery output writer: `add_production` fills `ResourceFlowNode.production` in list order, every output at the same rate. `ResourceType` has `Oil` and `Fuel`; the tag `"Diesel"` already maps to `Fuel`. `StudioEquipmentState` sits on the site entity that also carries `ResourceFlowNode`, with no writer. `BuildingDamageInfo` has no writer either; site damage and repair use owner-drained queues (`SiteRepairQueue`, `SimEffectQueue`).

**Decision.**
1. **Products.** `ResourceType` gains `Gasoline`, `Diesel` and `JetFuel`. `Fuel` is removed; `Diesel` carries `#[serde(alias = "Fuel")]`, and the cargo and tag normalizers map `"Fuel"`/`"fuel"` to `Diesel`. This is one explicit consumer mapping (construction, depots, fronts, road wear and gensets burn diesel), not a split of old stock. `Oil` stays ungraded crude in the live economy. `Residue` is an accounted tag buffer, never discarded.
2. **Basis.** Petroleum stocks and forecasts use whole kilograms. Grade records carry API gravity, sulfur in mg/kg and density in kg/m³ at 15 °C; volume is derived, never stored.
3. **Refinery output.** A placed refinery has a feed grade (default `LightSweet`, scenario-owned) and output shares per 1000 kg from the shared cascade in `economy/refinery_forecast.rs`, computed from the stages its online equipment provides. `add_production` uses those shares for that node only; nodes without shares are unchanged. Missing required or sour-treatment stages stop the plant with a reason; no stage means no output, never a guessed one.
4. **Equipment health.** One writer: `apply_studio_equipment_requests_system` in `StudioEquipmentSet::Apply`, after `SimControlSystemSet::AdvanceSimTick`, gated by `in_simulation_or_editor`, drains `StudioEquipmentRequestQueue` (damage, repair; site entity plus instance ID, applied in queue order, clamped, idempotent at zero). Operating state derives from health permille: 700+ online, 300–699 derated (capacity = health), 1–299 offline, 0 destroyed. Building damage stays separate; nothing is subtracted twice.
5. **Ordering.** Equipment apply → refinery share recompute (only for sites whose equipment state or feed grade changed) → resource flow. Readers (plant card, dump) see immutable state after the step.
6. **Still inherited.** Power, workers and cost still follow LIB-0 rule 4; only refinery products follow installed units.

**Invariant.** One writer for equipment health, one for refinery shares, one for production. UI and Studio never write them.

**Failure behaviour.** An unknown instance ID in a request is dropped and logged once. A refinery without shares falls back to no output with reason "No process data", never generic fuel. A save naming `Fuel` loads as `Diesel`.

**Verification (joint session).** Two identical hydrocrackers keep separate health; offline one, Diesel and JetFuel shares change and the sibling keeps running; sour feed without hydrotreating stops output with a reason; Python and Rust cascades agree on the shared fixture; an old save with `Fuel` loads as `Diesel`.

## Backup generators

Operator decision 2026-12-23: a plant with no power does not run and reports it, whether its feeder was cut or no line ever reached it. The exception is a plant with its own backup units. They are ordinary kit equipment (field `backup: Some((fuel, mw))`, `common.ron`), so they are placed, paid for, damaged, isolated and repaired like any other unit.

| Unit | Output | Ground | Fuel | Effect |
|---|---|---|---|---|
| Diesel set | 10 MW | 1×2 bays | Diesel from the plant's store, 0.2 t/MWh, tank full when fitted, refilled by logistics | dark smoke from its stack |
| Gas turbine set | 25 MW | 2×3 bays | LNG; burns no stock until LNG-STOCK, so it never runs short | pale hot exhaust |
| Solar array | 5 MW at noon | 4×4 bays | none; nothing from 18:00 to 06:00 | none |

- Units carry only what the grid does not: solar first, then LNG, then diesel. Several units add up. One too small for the plant runs it at that share.
- Exhaust shows only while the unit carries load. Lamps stay lit on backup and turn red when it covers too little.
- The materials import terminal has a 70 MW diesel set built in (`backup_power` in its catalog row). It supplies what power plants are built from, so without it a map with no grid could never start.
- **Agency:** pay in ground, money or deliveries for safety, or rely on the grid. **Room:** solar takes eight times the ground of a diesel set for half the power. **Readability:** smoke, lamps and the plant card (`Power: 60% (on backup: LNG 25 MW, diesel 10 MW)`) show who carries the plant.
- **Play check:** cut the feeder of a plant with a diesel set: it keeps running, its stack smokes, and the card names the unit. Do the same without a set: it stops, goes dark and reports no power.

## Slices

| ID | Track | What | Depends on |
|---|---|---|---|
| **PK-0** | A | Contract: piece and connector schema, file format (RON with a generated JSON mirror, as `building_grammar.py` does), render-side book, damage class mapping, scale rule, and variant-owned footprint (with the construction owner) | SEI-0 (adopted) |
| **PK-1** | C | Kit library content: piece records with reference and game sizes, primitive recipes and ports for the families above; kit recipes per catalog row | PK-0 |
| **PK-2** | B | Studio equipment palette, multi-bay placement, preview from primitive recipes, package `equipment` export | PK-0, PK-1 |
| **PK-3** | B | Studio connector tool and package `connectors` export | PK-2 |
| **PK-4** | B | Kit review in *Review & export* and starter layouts | PK-2 |
| **PK-5** | B | Engine reads `equipment` and `connectors`, draws GLB → primitive → proxy, rotation, damage drop, outlets merged into the FB-5 table | PK-0, SEI-6P |
| **PK-6** | B | Blender geometry jobs and promotion for the first pieces: distillation column, fired heater, floating-roof tank, flare, cooling cells, pipe rack segment, conveyor gallery, pumpjack, rotary kiln, house porch and dormer | PK-1 |
| **PK-7** | A | Optional units as catalog effects (products, power, workers), inert until the economy owner signs, following the APS-TAG-SIM pattern · decision adopted 2026-12-18, implementation partial | PK-0, APS-TAG-SIM |
| **PK-8** | B | Residential and shop kits, terrace and flat starters | PK-2 |
| **PK-9** | B | Finishes: generated equipment material profiles, kit body/trim/part materials, Studio finish picker, engine atlas slots tiled every 4 m | PK-5 |
| **LIB-0** | A | Library taxonomy and variant record: category, subcategory, catalog role, footprint, thumbnail; who writes it (promote tool) and who reads it (construction, build library UI) | PK-0 |
| **LIB-1** | B | Construction reads the footprint from the chosen variant at placement, ghost, reservation and save; catalog size is the fallback. Board wave 6, ready now: SEI-1 dropped 2026-12-17 because this card edits construction only and tests with a hand-written `library.json` | LIB-0 |
| **LIB-2** | B | Build library window: category tabs, subcategory list, variant card grid, detail pane, search and filters, keyboard access; rail opens it. Reads the registry and taxonomy through one adapter until CAT-3 publishes `BuildingLibrary` (rule 6) and swaps it. Board wave 6, resumes when CAT-2's taxonomy loader lands | LIB-0, CAT-2 (taxonomy loader) |
| **LIB-3** | B | Promote tool writes thumbnails and library records; Studio shows where a variant will appear. Board wave 6; unblocks CAT-4 (publish with revisions) | LIB-0, SEI-1 |
| **PK-CHEM** | A | Chemical plant catalog row and supply chain step | PK-0 |

## Out of scope

Pipelines between plants (transport topology), per-unit simulation (each unit is part of one catalog row, not its own building), and AI-generated art (production rules: seeded primitives and Blender jobs only).

## Risks

- Draw cost: tank farms and racks add many parts. Mitigation: primitive recipes batch through the existing mesh path; far zoom shows silhouettes only.
- Footprint pressure: real-proportioned kits do not fit 3×3. Mitigation: PK-0 rules on compression and footprint before PK-1 content is written.
- Schema drift between Studio and engine. Mitigation: one kit library file both sides read, checked by the parity rule ([limits bubble up together](plan_engine_studio_parity_v1.md#rule-limits-bubble-up-together)).
