# Process kits

Equipment piece records and kit recipes for Studio buildings (refinery, chemical, power, cement, aluminium, steel, logistics, residential). The format is fixed by PK-0 and content is written in PK-1. See `src/dev/plan_studio_process_kits_v1.md`.

## Compact industrial kits

The RON files contain the source references beside each piece. Reference envelopes include frames and access space. Treat estimated dimensions as art direction. The nominal scale is 0.7, with clearance rounded up to whole 4 m bays. Keep the catalog's production and workforce figures until KIT-NUMBERS.

| Family | New pieces | Reused pieces | Catalog rows |
|---|---|---|---:|
| Mining | jaw_crusher, grading_screen, mine_belt, ore_stockpile, shaft_headframe | truck_scale | 3 |
| Batching | binder_silo, pan_mixer, batch_tower, aggregate_bins | truck_scale, prop_tank | 4 |
| Assembly | press_line, assembly_cell, inspection_stand, clean_room, paint_booth | canopy | 8 |
| Logistics | None | gantry_crane, canopy, truck_scale | 1 |

The developer-only concrete copy keeps the same stages as the basic plant. The supply-chain role and manufacturing plugin both recognize its separate catalog ID. The import terminal uses the logistics family's unloading, covered receiving and outbound weighing equipment.

After changing RON, run `python -m rust_engine_mcp.process_kits --write` with `PYTHONPATH=tools/mcp/python`. Draft with `python -m rust_engine_mcp.studio_batch draft --seed 1 --out <batch-folder> <catalog-ids>`. Check the family sheets before promotion. At play zoom, compare the mine's open machinery, the batching plant's tall silos and the low assembly cells. Check that selection, isolation and repair still work without obstructing the street.

## Detail and light pass

Adopted from the operator, 2026-12-31. A generated layout is a starting point. Every kit and every building draft gets a detail and light pass, tailored to what that plant does, before its sheet goes up for sign-off. A draft with only its required units on one flat surface is not ready.

Ask first: what happens here, what arrives, what leaves, and what would a worker leave lying around? Then design from the answers. Two plants of one family must be told apart at play zoom with their labels hidden.

| Part | What we expect |
|---|---|
| Process | The material path can be followed. Conveyors, pipes and cables run between real ports, in process order. |
| Machines | Each unit has its working parts: legs, ladders, rails, hoppers, guards, hoses, a cab or control panel. No bare boxes. |
| Ground | The surface follows the use: paved truck lanes, worn working ground, planting on edges that face a street or neighbour. Keep lanes, doors and usable gaps clear. |
| Role props | Things that belong to this plant alone: ore heaps by grade, activator tanks, pallets, crates, containers. No filler repeated across the family. |
| Roof and walls | Vents, coolers and stacks that match the work inside. Vary roof heights and wall material with a reason. |
| Light by day and night | Lamps at doors, loading and work spots, with warning lights on tall units. Vary size, colour, brightness and reach to suit the job. Lamps go dark without power. Leave some areas dark. |
| Signs | Symbols and colour, never words. |

- **Keep the rules of the game.** Detail never changes power, workers, output or the footprint. If a detail needs a new number, stop and raise it on the ticket.
- **Be creative and stay repeatable.** Author the idea in the recipe or the kit RON, with a seed where something varies. The same input gives the same building.
- **Doors work.** `entrance_review.blocked` is empty: the wall is wide enough for the chosen door, and a truck can reach it.
- **Evidence.** Show a day sheet and a night sheet per family, plus one line per plant that says what makes it itself.

Worked example: the sixteen compact industrial plants in `assets/staging/building_batch/kit_{mining,batching,assembly,logistics}`.

### Moving parts

A part of a `Group` can carry `motion: Some((kind: Belt, travel_m: 1.05, lift_m: 0.0, rgb: (0.34, 0.225, 0.14)))`. It is display only and travels along the piece's own +Y.

| Drive | Moves |
|---|---|
| `Belt` | Over `travel_m` once a second, then starts again. Space the loads `travel_m` apart, so the belt never seems to jump. |
| `Bridge` | There and back in 24 s, without lifting. |
| `Suspended` | With the bridge, and lifted by `lift_m` before it travels. |
| `Rope` | With the bridge. Only its lower end lifts, so it stays taut. |

Parts move while the plant has power and works, at the speed of its load. They stop for an outage, an incident, a pause, or when the machine is broken or isolated, and stay parked under Reduced motion. `rgb` is the colour while the machine can move, `material` the finish when parked. The checks refuse a part that would leave the footprint. Keep lamps off moving parts, because lamps stand still. Conveyors drawn between two machines move by themselves.
