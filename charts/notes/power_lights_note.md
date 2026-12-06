# Power-state lights (stand-ins) — hand-over note

Session: power-lights (started by water-visuals). Nothing committed.

## What it does
- **Building lamps**: one lamp on the roof of each power-consumer building (sites carrying a
  `UtilityConnection` of kind Power; plants/dams and unbuilt sites excluded).
  Yellow = powered. Red = `connected == false`, `FacilityInputs.power_state == Disconnected`,
  or `Overloaded` with supply ratio < `SHORT_SUPPLY_RATIO` (0.95), i.e. islanded and short.
- **Street lamps** (player option, default on, 30 m, 10–120 m in 5 m steps): along committed
  roads (`PixelWorldRoadSurface`, chained across bridge-deck splits, spacing carried across
  vertices), standing at the road edge, on the deck over water. Plus entrance lamps on the
  footprint edge facing the nearest road. Each road lamp takes the state of the nearest grid point
  within 96 m (graph nodes from `UtilityGraph` + `PowerAttachBook.powered`, and power-consumer
  buildings): yellow fed, red dead feed, dark grey no grid in reach. Entrance lamps follow
  their building.
- **Decision: street lamps are a derived presentation of roads, not construction.** No cost, no
  sim effect, nothing to demolish, so the construction execute funnel would add a gameplay entity
  with no gameplay.
- Rendering: one merged vertex-coloured **unlit** mesh (one draw call) on the PixelWorld layer,
  rebuilt only when a lamp state / road set / shell height changes, ground re-drape at most every
  30 frames. Not per-entity GPU instancing: at a few thousand lamps one batched mesh is cheaper
  and matches the poles/sites layer contract. Cap of 6000 street lamps.
- UI: "Street lights" section inside the Options panel (the same panel as key bindings): roads
  on/off, spacing −/+, entrances on/off. In-memory only; not persisted to RON yet.

## Power data read (read-only, no power-domain files touched)
`UtilityConnection`, `FacilityInputs` (power, power_state), `UtilityGraph.nodes`,
`PowerAttachBook.powered`, via `utility_node_cell` for node metres.

## Files
New:
- `src/render/pixel_world/power_lights.rs` — state rules, spacing, books, publishers, lamp layer, plugin, 8 tests
- `src/gui/options_street_lights_ui.rs` — `StreetLightSettings` + Options section, 1 test
- `src/dev/sim_run_dump_power_lights.rs` — `power_lights` dump section (metres)
- `tools/sim_review/power_lights_chart.py` — matplotlib chart of the section
Edited (one or two lines each):
- `src/render/pixel_world/mod.rs` — `pub mod power_lights;` + `add_plugins(PowerLightsPlugin)`
- `src/gui/mod.rs` — module + `pub use StreetLightSettings`
- `src/gui/options_keybindings_ui.rs` — `add_plugins(StreetLightOptionsPlugin)`
- `src/dev/mod.rs`, `src/dev/sim_run_dump.rs` — register the dump section

## Checks
`cargo test -p proc_A_dine01 --lib -- power_lights street_lights` → 9 passed.
Chart / still: see below.

### DamFlood run (seed 77, voxel, frame 600; dump kept as debug_runs/rounds/20261205_140809_debug_*.json)
- Chart: `charts/dam_power_lights.png` (copy in scratchpad). `power_lights.counts`:
  building_unpowered 1, entrance_unpowered 1, street_dark 205, street_unpowered 5.
- Still: `charts/dam_window.png` + `charts/dam_window_zoom.png`: lamp posts at 30 m along the
  road edges, all dark.
- **Why nothing is yellow:** this DamFlood dump's `power` section has **0 graph nodes, 0 edges**
  and one power-consumer building (materials_import_terminal, not connected). No live grid
  exists in the scene, so dark/red is the correct read. Yellow lamps will show once
  power-graph-links puts a grid in DamFlood (or on a procedural world with one). The 5 red street
  lamps are the ones within 96 m of that cut-off building.
- Perf: debug avg 39 ms / p95 69 ms. That build is unoptimised; the lamp layer rebuilds only on change.

## Follow-ups
- Persist `StreetLightSettings` with the per-user options RON.
- Re-run the chart once DamFlood has a powered grid, to see yellow/red islands after a strike.
