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
