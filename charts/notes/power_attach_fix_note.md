# Power: buildings miss the power graph — fix note (2026-12-05)

Board row "Buildings miss the power graph" (`src/dev/coder_todos_v1.md`) → **PARTIAL** (attachment fixed; porting the three radius-era tests is still open). Nothing committed.

## Root cause (two bugs, not one)
1. `graph_node_id_at_transform` matched an exact `pwr_/plant_/sub_/xfmr_{x}_{z}` key at the floored transform metre. Sites sit at footprint centres; line ends snap to 1 m cells beside the building, so loads never found a node.
2. Even a plant that *did* find its own node (`plant_x_z`, registered at its centre) was an island: the line ends at its yard edge are different nodes. So nothing downstream of a plant could be powered.
3. Scale trap found in the DamFlood dump: `SiteFootprint.tiles` are **16 m map tiles** (`TILE_METRES_GAMEPLAY`), node keys are metres. Any footprint lookup must convert tiles → metres. (`gui/hud/power_node_hover.rs::footprint_center_world` still treats tile + 0.5 as metres — separate bug, not touched.)

## Fix (power/utility domain only)
- New `src/infrastructure/utility/building_attach.rs`:
  - `NodeCellIndex` buckets nodes per 16 m tile; `attach(rects, snap_m)` returns every node whose 1 m cell centre is inside the footprint (tiles × 16 m) or within `POWER_ATTACH_SNAP_M = 1.0` m of its edge, nearest first. Bare entities use the 1 m cell under their transform.
  - Utility buildings form `PowerBus`es over their attached nodes: plant bus = source, sub/xfmr bus = passes any voltage. A knocked-out sub/xfmr loses its bus. Plain loads never conduct (a factory between two lines does not join them).
  - `PowerAttachBook` resource, one writer `publish_power_attach_book_system` (7 params): per-entity attach nodes, buses, powered node set (blocked links/works/KO applied once per frame, not per building as before).
- `activation_link.rs`: bus-aware `reachable_/powered_utility_node_ids_with_buses`, shared `power_blocked_link_ids`; `sync_utility_connection_power_system` now just reads the book (2 params); `graph_node_id_at_transform` = nearest node within 1 m of the transform's cell.
- `entities/production/power/grid_topology.rs`: hosts and members attach via the book (fallback: snap ring on the transform cell); islands use the buses.
- `economy/activation/bridge.rs`: registers the book + publish system between graph registration and sync.
- Dump: `src/dev/sim_run_dump_power.rs` → `power` section (nodes/edges with XZ m, buildings with footprint box in m, connected, attach count). Chart: `tools/sim_review/power_graph_chart.py <dump...> --labels ... -o out.png`.

## Tests
`cargo test -p proc_A_dine01 --lib --features fast_dev,perf_spans -- power` → **81 passed, 0 failed** (with `building_attach activation_link` too: 91 passed).
New: `building_attach::tests` (key parse; 1-cell snap but not 1.5 m; 16 m-tile footprint from the real DamFlood site; nearest-first; plant+sub buses power a load, HV can't step down without the sub; a load does not bridge two lines) and `sim_run_dump_power::tests::power_fixture_footprint_attach_end_to_end` (production register → publish → sync → dump systems on a game-scale layout).
Still failing, unchanged and out of scope (board row "Left"): `economy::game_loop_e2e`, `activation::bridge::transformer_bus_emits_overload_when_smelters_cluster`, `spatial_district::clustered_smelters_raise_load_ratio_more_than_spread` — they build no graph / use old 160 m keys.

## Charts (repo `debug_runs/sim_review/power/`)
- `fixture_before_after.png` — game-scale fixture: before 1/7 connected (only the plant's own node; every line node unpowered), after 5/7; controls stay dark (house with no line; house whose line stops 1.5 m out). Before panel = the old exact-metre rule on the same layout (kept as a test-only reference); `fixture_before_1m_tiles_genuine.json` is a genuine pre-fix run of an earlier 1 m-tile version of the fixture (also 1 connected: plant only).
- `dam_before.png`, `seed_before.png` (pre-fix exe): **no power lines exist in either world** — nothing (AI, scenarios, world gen) builds lines; only the player tool does. DamFlood: 1 power building (`materials_import_terminal`), 0 nodes. Seed 14046650793090929382 @300 s: 0 power buildings, 0 nodes.
- `dam_before_after.png`, `seed_before_after.png` (post-fix exe, same scene/seed, 300 s): identical to before (1 building / 0 nodes; 0 / 0). The fix can't show in these worlds until something builds lines.
- Perf, post-fix: no panics. Seed: avg 18.5 ms, p95 30.8, 0 hitches (pass). DamFlood debug: avg 58.9 vs 49.1 ms before, 2 load-time stalls at frames 1381/1382. Hitch attribution puts them on `upd_eco_vegetation_field_tick` / `upd_veg_extract_frame`, the same spike as before (frames 1264/1265, 651 ms). No power system appears in the attribution. With 0 graph nodes the new systems do almost nothing, so the gap is likely other sessions' builds and games sharing the machine. Not re-measured on a quiet machine.
- Dumps/logs: `dump_{before,after}_{dam,seed}.json`, `playcheck_*.log` in the same folder.

## Follow-ups worth a row
- Real worlds have no power network at all, so this whole domain is only exercised by player line placement and tests. A scenario or AI step that lays a feeder would make playcheck cover it.
- `power_node_hover.rs::footprint_center_world` tile/metre mix-up (see 3).
