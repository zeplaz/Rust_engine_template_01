# PLAN-STUDIO-ENGINE-INGEST-v1 · Artist Studio buildings in the game

**Status:** In code; open: SEI-CLEAR, APS-PROMO-MASK. Order follows the board · **Owner:** construction (placement, damage), render/pixel_world (mesh, lights), presentation (effects), economy (tags) · **Gate:** Artist Studio *Review & export → Test in game*

## Product stance (operator)

What an artist authors in the Studio should show up and behave the same in the game. That covers the building's shape, lights, power states, effects, equipment, doors and use tags. Anything the engine cannot read yet must be visible to the artist before export, not discovered in play. The *Test in game* page is the shared contract. Each authored feature is listed with its status: **Reads**, **Partly** or **Not in engine yet**. The Studio capability table describes support before launch. After launch, the `studio_package` dump reports what the loader actually accepted or ignored. Use `--test studio` to compare the placed building with the design. A source match alone cannot verify the result.

## Priority todo

**Top priority (operator 2026-12-17).** Everything the Studio authors that the game does not show yet gets done, in this order. Each item has a board card at the top of its wave (`node tools/validators/ticket_board.mjs <ID> --brief`).

| # | Card | Wave | Track | What it closes | Start |
|---|---|---|---|---|---|
| 1 | **SEI-PLOT-POWER** | 1 | B | Generator and line on the pad; served, brownout and idle copies | Done |
| 2 | **SEI-NIGHT** | 1 | B | A test can set the time of day (`SetTimeOfDay`, sim control stays the writer) | Done |
| 3 | **SEI-0** | 1 | A | Contract: rotation, package link, height cap, brownout, light budget | **Decided 12-17** |
| 3a | **SEI-ROT** | 1 | B | Rotation survives save and load; Studio plot copies carry a placement | Done |
| 4 | **SEI-CLEAR** | 1 | A | Clear grass and scrub on the whole pad through the stand owner | Decision |
| 5 | **APS-PROMO-MASK** | 1 (was 18) | A | Bay-mask adapter. Decision adopted 12-17; PG-17 no longer blocks | Formal close |
| 6 | **FB-3** | 1 (was 5) | A | Operating state and building emitters (exhaust domain, outlets by catalog and outlet ID) | Decision adopted; FB-4 builds the domain |
| 7 | **SEI-1** | 2 | B | Package loader, validation, promote tool, `dump_studio_package` | Done |
| 8 | **SEI-PLOT-STRIKE** | 2 | B | Damaged copy by a real strike (`BlastIntentQueue`), night runs | After SEI-PLOT-POWER, SEI-NIGHT |
| 9 | **APS-PROMO-DOOR** | 2 (was 19) | A | Door spans reserved in the construction funnel | In code; next Studio comparison round |
| 10 | **APS-TAG-SIM** | 2 (was 19) | A | Use tags become catalog multipliers (power, workers, storage, Reinforced) | In code; next Studio comparison round |
| 11 | **FB-4** | 2 (was 6) | B | Smoke, steam and vapour by load on operating buildings | In code; next Studio comparison round |
| 12 | **FB-5** | 2 (was 6) | C | Studio exports emitter anchors (Smokestack, Vent, Tank, Transformer, AC) | In code; next Studio round with FB-4 |
| 13 | **SEI-2** | 3 | B | Studio heights on placed buildings, cap lifted to 12 storeys | After SEI-1, SEI-ROT |
| 14 | **SEI-3** | 3 | B | Authored lights and window masks (APS-PROMO-LIGHT, BAY-MASK) | After SEI-1, SEI-ROT |
| 15 | **SEI-8** | 3 (was 7) | B | Reinforced rows resist the carve | After APS-TAG-SIM |
| 16 | **SEI-4** | 4 | B | Per-state masks and warning lamp follow supply | After SEI-PLOT-POWER, SEI-3 |
| 17 | **SEI-6P** | 4 | B | Equipment props from `prop_hint` | After SEI-1, SEI-ROT |

Findings from the 12-17 trace that shrink the work:

- **Rotation is already stored.** `commit_construction_site` copies the commit's `CommittedPlacementSnapshot` (with `rotation_quarter_turns`) onto `PlannedSite.placement`. Two gaps lose it: the save overlay restores with `placement: None`, and the studio plot commits with `placement: None` (SEI-ROT, SEI-PLOT-POWER).
- **Strikes have an ingress.** `BlastIntentQueue` is the combat and tools queue drained by `execute_blast_intents_system`. The plot pushes one intent, so there is no second integrity writer.
- **Pad clearing has one owner.** `stand_works_clearing_system` already clears staging areas and access tracks for entities without a footprint. SEI-CLEAR only decides which marker the pad carries.
- **The clock re-anchors already.** `SimDayClock::advance` re-anchors on a day-length change. A time-of-day request uses the same path.

Ordering note (operator 2026-12-17): doors, use tags, Reinforced and smoke/steam are as important as the rest, so APS-PROMO-MASK and FB-3 moved to wave 1, APS-PROMO-DOOR, APS-TAG-SIM, FB-4 and FB-5 to wave 2, and SEI-8 to wave 3. APS-PROMO-MASK's adopted decision had put BAY-MASK after PG-17; it no longer waits. The PG-17 night still is retaken with the SEI-4 plot still.

**Status after the 12-17 evening batch.** Code is in for SEI-PLOT-POWER, SEI-NIGHT, SEI-ROT, SEI-1, SEI-PLOT-STRIKE, SEI-2, SEI-3, SEI-4, SEI-6P (proxies), SEI-YARD, SEI-TWILIGHT and SEI-CLOCK; each waits only for the one Studio comparison play check (strike, props, 17:00 dusk, night side-by-side). **APS-TAG-SIM adopted (all four tags)** and built: promotion writes `studio_tags` shares into the catalog row; `file_to_definition` scales `power_consumption` (Utility room, demand only: flow throughput divides it back out), productive `workers_required` (Workshop), a per-node `output_buffer_cap` (Storage) and `reinforced_share`. **SEI-8 built:** `carve_dam_columns` keeps each column at or above pre-strike × `0.5 × reinforced_share` for one strike; a row at least half Reinforced skips the hit-fraction wipe shortcut. SEI-2 gained a four-rotation 12-storey test; pick and shadows read the facade height. FB-3 decision adopted; FB-4 builds smoke and steam from the site snapshot. APS-PROMO-DOOR decision adopted and in code: spans reserve, primary door exports, blocked primary retries the other door, approach tiles stay clear. FB-5 exports explicit emitter anchors and the engine reads them; both wait for the next Studio comparison round.

### Open issues before dependent work

- **FB-5 is in code.** Export writes local-metre `outlets`. The loader prefers that table; older packages without it still use `prop_hint`. Play check is the next Studio comparison round with FB-4.
- **SEI-3 covers window masks.** Its board scope permits only `power_lights.rs`, while the adopted adapter samples masks in `layers.rs::build_site`. Confirm coverage in the existing mesh code or assign that change separately before editing outside scope.
- **Shared files.** Sequence SEI-PLOT-POWER and SEI-ROT edits to `studio_plot.rs`. SEI-ROT owns placement on every copy.

## Implementation review (2026-12-17)

The Studio test writes its temporary package beside the plot request. For normal play, run `python -m rust_engine_mcp.studio_promote <study_directory> <catalog_id>` from `tools/mcp/python`. Promotion refuses existing destinations. It also writes `frontage.json` with ground bays and door spans for construction. The render loader owns the PNG files. The construction commit attaches street spans, reserves each door approach, and the driveway planner uses the primary approach, retrying the other painted doors if that approach is blocked.

The placed mesh and pick boxes use individual 4 m bays, including stepped roofs. Wall albedo shares an atlas with a white slot for legacy sites. The three masks select powered, short and off glazing. Fixture anchors, facade and street spans follow the committed footprint transform. The older preview arrow uses the opposite quarter-turn convention. Compare against the occupied cells during rotation checks.

Use **Compare day, dusk and night** for three serial runs of the same design at 12:00, 17:00 and 22:00 (dusk moved from 18:00 on 12-17: 18:00 is sunset, where twilight still reads close to night). In the Studio scene, End cycles the requested hour and Page Up or Page Down adjusts sunlight and ambient lighting by ten percentage points. Supply and fixture intensity still come from the existing lighting owner.

The plot temporarily advances simulation at scenario speed until the two feeds start or 1,200 simulation steps pass. A low-demand or priority-shed building may never show a partial supply. Check the recorded state before judging its lighting. Equipment modules, operating effects and use tags remain separate work.

## Baseline before implementation (2026-12-17)

| Studio authors | Engine today | Owner it should feed |
|---|---|---|
| Heights per 4 m bay, up to 12 storeys | **Build ghost only.** `StudioMassingOverride` (`construction/voxel_massing.rs`) is loaded by a debug env var and capped at `MASSING_FLOORS_MAX = 4`. A placed site's height comes from tile count (`derive_massing_floors`, used by `render/pixel_world/layers.rs::site_vertical_extent`) | `build_site` / `site_vertical_extent` (presentation) |
| `building_bays.json` (`artist_bays_v1`) and emission masks | Nothing reads it. `BuildingDefinitionFile` has no package field | New render-side `StudioPackageBook`, keyed by `catalog_id` |
| Lights: 6 kinds, colour, Steady/Blink/Pulse/Flicker, active-when, aim, sweep/rotate | One hard-coded lamp per building plus entrance lamps. `publish_building_power_lights` is the sole writer of `BuildingPowerLights`. Pool of 24 `PointLight`s, 2 shadowed (`render/pixel_world/power_lights.rs`). No spot lights | `power_lights.rs` (APS-PROMO-LIGHT, APS-PROMO-MASK) |
| Power states: running / idle / brownout / unpowered + warning lamp | Per site already. `PowerFlowBook` → `building_light_from_flow` → Powered / Short / Unpowered / Dark | Reuse. Studio "Brownout" = engine `Short` |
| Smoke, steam, fans by load | No exhaust domain. `ParticleDomainId` = Fire, WeatherPrecip, Ash. One throughput threshold in `presentation::sync_plant_visual_from_mfg` | FB-1 → FB-3 → FB-4 / FB-5 |
| Equipment (smokestack, vent, tank, transformer, AC) and `prop_hint` | Props come from archetype look (`push_ad_building_props`) | `ProceduralModuleRegistry` (`_module_index.ron`) |
| Entrances: face, door style, `door_hint` | Painted spans reserve in the funnel. Driveway leaves the primary door and retries the other painted doors. Missing packages keep the legacy `street_facing_door_column` | APS-PROMO-DOOR, in code; play check open |
| Use tags (Utility room, Workshop, Storage, Reinforced) | Not read | APS-TAG-SIM: catalog multipliers in `file_to_definition` |
| Damage | `blast.rs` carve per 16 m column. No per-building resistance | Construction (Reinforced → integrity floor) |
| Placement rotation | Stored on `PlannedSite.placement` at commit. Lost on save and load; the studio plot sends none | SEI-ROT |

Fixed already: `--test buildread` replaced a design loaded at startup with its fixture. It now keeps the design (`construction/build_readability_harness.rs`).

## Slices

The **IDs** are the ones the Studio page prints. Existing board cards are reused, not duplicated.

| ID | Track | What | Board | Depends on |
|---|---|---|---|---|
| **SEI-0** | A | Contract, **decided 12-17** (see below). Rotation stays on `PlannedSite.placement`; package by convention at `assets/buildings/studio/<catalog_id>/`, read by a render-side `StudioPackageBook`. Package data never enters `BuildingDefinition` (sim) | SEI-0, closes the APS-PROMO-MASK loader question | — |
| **SEI-ROT** | B | Rotation survives save and load; Studio plot copies carry a placement | SEI-ROT | — |
| **SEI-1** | B | Loader, validation, and a promote tool that copies `exports/study_*` to `assets/buildings/studio/<row>/`. Verify the promoted row in the existing `--test studio` plot. SEI-PLOT-POWER, SEI-NIGHT and SEI-PLOT-STRIKE own scenario changes. Add a `dump_studio_package` section listing each package field as *read / ignored / fallback* | SEI-1 | — |
| **SEI-2** | B | Per-tile heights from the package in `build_site` and the pick: the tallest of the tile's 16 bays × 3 m. Lift the 4-floor cap for package heights only. The ghost and water keep `derive_massing_floors` | SEI-2 | SEI-1, SEI-ROT |
| **SEI-3** | B | Authored lights in `power_lights.rs`: anchors in local metres, rotated once, and a pure `authored_lamp_on(state, active_when, behaviour, t)`. Aimed kinds borrow fixed spot slots from the pool. Pause freezes the clock. Then mask-driven windows (BAY-MASK) | SEI-3 (APS-PROMO-LIGHT and BAY-MASK) | SEI-1, SEI-ROT |
| **SEI-4** | B | Power states. The package's per-state masks and `active_when` read `BuildingPowerLights.supply(entity)`. Brownout = `Short`. No new sim state | SEI-4 | SEI-3, SEI-PLOT-POWER |
| **SEI-5** | A / B / C | Effects. Exhaust domain from one FB-1 site snapshot, outlets keyed by catalog and outlet ID (Studio Smokestack, Vent, AC). Fans are a mesh animation at the same level | FB-1, FB-3, FB-4, FB-5 | FB-1 |
| **SEI-6** | B / A | Equipment props from `prop_hint` through the module registry, with a proxy when a module is missing (B). Door spans through APS-PROMO-DOOR in the funnel (A) | SEI-6P, APS-PROMO-DOOR | Props require SEI-1 and SEI-ROT. Doors require APS-PROMO-MASK |
| **SEI-7** | A | Use tags become catalog multipliers (power demand, workers, a per-row storage buffer). Each stays inert until its owner signs off | APS-TAG-SIM | APS-PROMO-MASK |
| **SEI-8** | B | Reinforced → per-row `column_integrity_floor` inside the existing carve | SEI-8 | APS-TAG-SIM |

| **SEI-YARD** | B | Courtyard and open-bay fill authored in the Studio (Ground, Grass, Paved, Trees, Pool). Optional `yard` key in `building_bays.json`: `{"seed", "cells": [[x, y, fill]]}`, absent = all ground. Drawn by `studio_facade.rs` at grade; Pool is a look only (no water body) | SEI-YARD | SEI-1 |
| **SEI-TWILIGHT** | B | `voxel_day_pose` blends warm low sun into moonlight through a twilight band, so 18:00 dusk no longer sits on the sunset jump (600 → 260 lx, colour flip) | SEI-TWILIGHT | — |
| **SEI-CLOCK** | B | `day_clock` dump section and a Clock row in *Test in game*. Feed startup re-applies the requested hour on every exit path | SEI-CLOCK | SEI-NIGHT |

**12-17 comparison run findings** (`debug_runs/studio_game_test/sei_courtyard_{day,dusk,night}_100_2_1/`): the 18:00 shot was ~1.7× brighter than 22:00 but blue-tinted, because 18:00 is exactly sunset in `voxel_day_pose` (SEI-TWILIGHT). Each courtyard showed an unlit blue slab about one storey high that hid the lower inner walls while the window glass showed through. Cause: the faction territory wash (unlit, alpha-blended) was draped with the front symbols at ~0.55 units, about three storeys up, and roofs hid it everywhere except courtyards. Fixed 12-17: the wash now drapes just above roads (`GROUND_WASH_LIFT`, `layers.rs`), and the Studio plot turns territory and ZOC off. Rerun `sei_yard_{day,dusk,night}_100_2_1`: Trees courtyard green at noon and dark at night; the Clock row reads 12:04 / 18:04 / 22:04. The report's height row measured the 4-floor ghost massing, not the package mesh.

**SEI-YARD design review.** *Agency:* the artist picks the courtyard's use instead of inheriting an empty hole; per-bay overrides keep mixed yards possible. *Room:* a courtyard is an urban room. Grass and trees keep it open, paving makes it a working yard, and a pool marks it as amenity. None of these blocks frontage or the door spans. *Readability:* the fill is drawn with the walls' shading, so it reads at day and night without glowing. Trade-off: render-only, so a Pool never holds water and trees are not vegetation sim (they don't burn or grow). Play check: at noon an Open U with Grass reads green inside at all four rotations, and at 22:00 the courtyard is dark, with no slab hiding the lower windows.

**Frontage gaps closed 12-17 for APS-PROMO-DOOR:** (1) a blocked primary retries the other painted door spans only (`door_driveway_candidates`, `corridor_link.rs`); (2) the Plan page can mark a primary street door, and export writes `primary`; (3) commit reserves each door approach in `DoorApproachBook` and rejects a neighbour footprint on that tile; preview uses the same check; demolish releases the reservation; save hydrate recommits through the funnel. Driveways still keep out of other site boxes. Play check remains the Studio comparison.

SEI-ROT and SEI-1 land first and are independent of each other. After both, SEI-2, SEI-3 and SEI-6P are independent. SEI-5 and SEI-7 have their own gates.

## Test plot (operator, 2026-12-17)

Building tests must not pay for a full world. Today every `--test` scene runs the full new-game path (`engine/test_harness.rs` bootstrap: preview generation, full generation of a 320² MediumSmall world with rivers and settlements, then entering the simulation). Before 2026-12-17 every scene also spawned the default faction start (HQ depots and starting formations, `ai/faction/start.rs`).

- **Done 12-17:** `TestScene::seeds_faction_forces()` lets isolation scenes (`buildread`, `city`, `vfx`, `subfx`, `weather`, `fire`, `atmosphere`, `waterlab`) skip the default faction start. Normal play, `visual`, `sandbox`, `playquad`, `dam`, `bigmap` and `hugemap` keep it. A scenario that inserts its own start config still gets it.
- **SEI-1a · `--test studio` plot (B) · first cut landed 12-17:** `src/scenario/studio_plot.rs`, registered as `StudioPlotPlugin`.
  - **World:** the smallest world (64², 1 km²), with no rivers, lakes, settlements, towns, armies, fire or weather. The scene sends one `TerrainStampRequest` for a flat, dry pad. The terrain owner applies it; the scene writes no terrain.
  - **Row of slots, after the pad lands:**
    1. The design's own massing: `StudioMassingOverride`, moved onto slot 0.
    2. The linked catalog row, built (`start_built`).
    3. The same row, under construction.

    Both copies go through `CommitConstructionSiteEvent`. Footprints too wide for three slots drop trailing copies.
  - **Input:** `RUST_ENGINE_STUDIO_PLOT` → `studio_plot.json` (`catalog_id`, footprint in tiles), plus the existing massing env. The Studio's *Run game test* writes both and runs `playcheck.py --scene studio --ticks 200 --min-secs 20`.
  - **At first cut, before the implementation above:**
    - The generator still runs a preview pass before the full one (64², so cheap).
    - Powered, brownout and idle copies need a generator and line on the pad (SEI-PLOT-POWER, then SEI-4).
    - A damaged copy needs a harness-side strike through the combat/blast funnel, not a second integrity writer (SEI-PLOT-STRIKE; Reinforced in SEI-8).
    - Night needs the TIME-DAY clock to be settable from the harness (SEI-NIGHT).
    - Copies use tile-count heights until SEI-2.
    - Grass and scrub stay on the pad. Placed buildings clear their own ground and access track only (SEI-CLEAR).

## SEI-0 decision (adopted by operator, 2026-12-17)

1. **Rotation:** no new component. `PlannedSite.placement.rotation_quarter_turns` is the stored rotation, written once at commit. Readers use one helper (absent placement = 0). SEI-ROT keeps it through save and load (`#[serde(default)]` fields on `SavedConstructionSite`; legacy saves load at 0) and the studio plot sends a placement.
2. **Package link by convention:** `assets/buildings/studio/<catalog_id>/building_bays.json`. No new catalog key and no change to `BuildingDefinitionFile`, so the simulation never sees package data and a row can never hold a machine path. A render-side `StudioPackageBook` keyed by `catalog_id` loads it once per catalog revision. Missing package = engine geometry. Invalid package = logged once, engine geometry. The interchange files stay JSON (written by Python); any engine-derived cache is RON.
3. **Height cap:** lifted only for package heights, up to 12 storeys. Pick and shadows follow.
4. **Brownout:** `PowerLightState::Short`. No new state.
5. **Light budget:** shared 24-light pool, 4 spot slots of which 2 are shadowed. Lights beyond the pool draw as additive geometry only.
6. **Tags:** catalog-level multipliers only, never per-bay simulation state (APS-TAG-SIM decides the owners).

Trade-off: the convention ties one package to one catalog row. Two rows that want the same look need two copies, which the promote tool can make. In exchange, linking needs no catalog edit and no simulation change.

## Verification per slice

- **Studio:** *Test in game* shows the slice's row as **Reads** (source scan), and the game run has no **Problem** rows.
- **Engine:** the focused `cargo test` for the owner (`power_lights::`, `construction::`, `presentation::`), run through `tools/heavy.ps1`.
- **Play check (design review):**
  - Lights: a night still with served, brownout and idle buildings side by side, and Studio lights in the same places at four rotations.
  - Effects: plume strength reads as load without hiding roads.
  - Doors: the door faces the street at all four rotations.
  - Damage: the same warhead leaves a Reinforced column standing.
- **Player agency, room, readability:** players see a building's power state and load from its lights and plume. Artists see every gap before export.

## Risks

- **Pick and shadows:** taller package heights feed the voxel pick (OP-1).
- **Light pool starvation:** night cost from authored lights.
- **Doors in render only:** a door that only shows in rendering misleads players about road access, so it must go through the funnel.
- **Machine paths:** a staging path in a catalog row is a machine path (CI `no_machine_paths.py`).
