# Handoff: PLAN-FLOOD-AFTERMATH-v1 (what a flood leaves behind)

Plan: [`../plan_flood_aftermath_v1.md`](../plan_flood_aftermath_v1.md) (causes FA-1..FA-6, fixes, round
findings). Board row: "H — flood aftermath" in [`../coder_todos_v1.md`](../coder_todos_v1.md). Read
`AGENTS.md` first (≤ 8 params, one domain per system, terrain is the sole height writer, look reads
frames only, one heavy job at a time through `tools/heavy.ps1`).

Operator complaint that started it (dam scene, seed 77): flooded roads drawn as bridges, flooded
houses intact, a light-blue "janky" bar and a square cut where the dam was with no rubble, no
erosion (none at the corners), minimap and 3D water disagree, the water colour "cuts off" where
the flood meets the river.

**Operator rule: verify with data, never assume.** Every claim in a report needs a dump number or a
chart. The water-layer rasters below exist for exactly this.

## Done (in code, tests pass: `cargo test -p proc_A_dine01 --lib`, 2979 passed)

| # | What | Where | Test |
|---|------|-------|------|
| FA-1 | Road under > 1 m of water drawn on its ground; every tier erodes; damage ≥ 0.8 = washed out (×25 travel, mud colour) | `render/pixel_world/layers.rs`, `economy/logistics/road_condition.rs`, `construction/road_look.rs` | road condition tests |
| FA-2 | House flood reads water on its footprint and the outside neighbours (`flood_at_footprint_tile`) | `construction/disaster_proxy.rs` | `a_flood_against_the_walls_brings_down_a_dry_floored_house` |
| FA-3a | Breach curtain only where there is a fall (> 1 m) | `render/pixel_world/dam_look.rs` | `a_drowned_breach_draws_no_curtain` |
| FA-3b | Failed dam column leaves a stump + toe heap; rubble chunk layer | `construction/rubble.rs`, `render/pixel_world/rubble.rs` | `a_failed_dam_column_leaves_a_stump_and_a_toe_heap_volume_kept` |
| FA-3c | Broken dam columns drawn as jagged quarter blocks | `render/pixel_world/layers.rs` | `dw3_broken_dam_column_draws_a_notch` |
| FA-3d | **The "light-blue bar" was the fallen concrete bridge** (y 236.5 / 260.5): fallen spans now lie as slabs on the bed under the water, ramps end on abutments | `render/pixel_world/layers.rs` `push_bridge_model` | `a_fallen_bridge_lies_under_the_flood_not_up_to_its_surface` |
| FA-4 | Bed scour of natural ground > 3 m/s (≤ 4 m), wet bank slump over scoured channel | `systems/water/sediment.rs` | `scour_cuts_…`, `a_cut_bank_slumps_…` |
| FA-4b | **Lateral bank erosion**: a bank over fast water (drive = ½ speed along + full speed into it > 3 m/s) is cut back up to 24 m into the channel as loose material | `systems/water/sediment.rs` `bank_moves` | `fast_water_cuts_back_the_bank_it_runs_into` |
| FA-5 | Measure + per-tile rasters of every water layer | `render/pixel_world/measure.rs`, `dev/sim_run_dump_water_layers.rs` | `npy_header_is_aligned_and_holds_the_shape` |
| FA-4c | Cell speed capped at Froude 2 (front-cell artifact read up to 234 m/s) | `sediment.rs` `cell_flow` | `front_cell_speed_stays_physical` |
| FA-7 | **Water clock regression**: water ran at ~19 % of the sim clock at x30 (budget measured fixed cost); fill pacing 60 s skip steps | `systems/water/solver_tick.rs`, `assets/scenarios/tests/dam_flood_df1.scenario.ron` | `small_water_steps_do_not_lock_the_throttle` |
| FA-6 | **Colour seam** where a 12–20 m channel meets 5–7 m flood: the 3D sheet read colour + flow from one texel; now a 2-texel wide read (offline: max colour step between wet neighbours 0.32 → 0.16) | `assets/shaders/water/water_field_3d.wesl` | eye + capture |

## How to check (the tracking tools)

```powershell
$env:VFX_CAPTURE_FOCUS="320,240"; powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --frame 17000 --ticks 30000 --secs 1800 --min-secs 60 --charts all
python tools/sim_review/water_layers_chart.py --label <name>   # or charts_all.py --only water_layers
```

- The debug dump writes `debug_runs/water_layers/t<tick>/*.npy` every 600 ticks: `sim_depth_m`,
  `sim_speed_m_s`, `sim_bed_m`, `sim_barrier_crest_m`, `sim_obstacle_top_m`, `ground_delta_m`,
  `ground_compacted_m`, `view3d_depth_m`, `gpu_depth_m`, `minimap_depth_m`, plus `dam_line.json`.
- `charts/water_layers/<stamp>_<label>/`: `layers_t*.png` (four depth maps, disagreement maps vs
  sim, ground change, flow speed, bank-scale cut), `drain.png` (wet cells per layer, volume either
  side of the dam), `dam_line.png` (barrier crest and water across the dam). `facts.json` beside them.
- Wired into the full sweep (`charts_all.py`, `playcheck --charts all`) and the art MCP tool
  `sim_review_charts(domains="water_layers")`.

## Latest run

See "Round 2" in the plan for the numbers (charts `charts/water_layers/2026-12-12_0128_dam_77/`).
**The capture frame must be ≤ ~15 000**: the dam scene ends near tick 13 900 and frames ≈ ticks × 1.09
(a frame past the end never fires and leaves the previous capture PNG in place — check
`capture_meta_live.json` `frame_in_simulation`).

## Next steps (in order)

0. **Identify the operator's light-blue bar** (pale see-through deck with sloped ends across the
   river at the water surface, after the breach). Ruled out by data: fallen bridges (decks 9 m
   under water), the breach curtain (off on a Collapsed dam), dam columns (none in sim or 3D after
   collapse). Get a capture at the spot (`VFX_CAPTURE_FRAME` ≈ 14 300, focus at the dam
   `320,316`) or ask the operator for the tile coordinates under the cursor.
1. **Eye-check the round 2 capture** (`debug_runs/` capture PNG named in the playcheck output):
   bridge wreck below the water, no pale wall; channel/flood colour one body. If the seam still
   shows, the remaining step is the flow streak pattern (`flow_ripple` advects by local flow): next
   lever is `LOOK_WIDE_TEXELS` 2 → 3, then blending streak contrast by speed over the wide read.
2. **Corner erosion numbers**: `layers_t*.png` bank-scale panel + `facts.json`
   `ground_cut_over_4m_cells` and `fast_cells_over_3_m_s`. If fast water touches the slot corners
   but nothing is cut, check `bank_moves` exclusions (`barrier_crest_m` / `obstacle_top_m` on the
   bank tile) before touching rates. Tune `BANK_RATE_M_PER_S` only against the chart.
3. **House flood damage (FA-2) is still not exercised**: the seed-77 dam flood never reaches a
   house. Needs a scenario with houses in the breach path (a scenario file, not code hardwiring)
   and the check `construction_sites[].flood.depth_max_m > 0` with `damage_stage` past Scarred.
4. **Washed-out roads**: count `road_condition` washed-out in the dump after the flood; eye-check mud.
5. **Minimap**: it downsamples (deepest cell per block), 1.5–9 k cells off vs sim. Decide with the
   operator whether it should paint at sim resolution. Not a water bug.
6. **Dam scene terrain** (flat 505–524 m ridge with a 75–90 m vertical river slot) is a scenario
   seed issue, not water. Park unless the operator asks.

Then fill the board batch table and close / park FA rows per `plan_close_partials_v1.md`.

## State at hand-off (2026-12-12) — read first

Committed **without a final build or test run** (operator asked for no further runs). The last
full `cargo test --lib` (after the power tab + water clock changes, before the pause fix) was
2982 passed, 1 failed: `combat::formation::tests::fortify_order_digs_in_over_time_and_queues_construction_rows`
— passes alone, failed in 2 of 3 full runs (order-dependent flake, not in a touched domain; it
checks `dug_in` after 2 ticks). **First thing:** `cargo test -p proc_A_dine01 --lib` via `tools/heavy.ps1`.

Changed after that test run, never compiled — check these first:

| Change | File | Why |
|---|---|---|
| Scenario `SimAdvance` no longer adds to `SimControlState::steps_remaining` (waits on the clock only) | `src/scenario/script_host.rs` | Operator: pause did not stop the sim, day cycle or trucks in the dam scene. `steps_remaining` is the paused single-step; the script queued every advance there, so `should_tick()` stayed true while paused. Unpaused behaviour unchanged. |
| Truck draw glide returns early while paused | `src/systems/navigation/road_vehicles_motion.rs` `advance_truck_draw_fraction_system` | The glide runs on wall time and could creep one tick step ahead while paused. |

Unverified in the game (no capture yet): FA-6 colour seam, FA-7 water clock (fill should now
track ~1092 m³/s inflow; check `dam_flood_history.rows[].water_s` vs `eco_s`), FA-7b fill
pacing, fallen-bridge look, pause fix. Operator's light-blue bar: still unidentified (step 0).

### Power build tab (operator ask, same session)

Power (Utilities) tab now lists every catalog power building under headings Lines / Generation /
Grid / Dams and hydro / Water, each row with an atlas symbol and a tooltip (output MW, capacity
MVA, draw MW, catalog description). Code: `construction/utilities_menu.rs`,
`gui/hud/sim_build_picker_panel.rs` (`row_symbol`), `gui/hud/power_hud_icon_atlas.rs`
(`for_power_kind`, 8 new ids), `BuildingDefinition::{description, power_kind}`. Atlas baked by
`tools/orchestrator/scripts/bake_power_hud_icon_atlas.py` (deterministic; 80×120 now) + manifest
`assets/configs/ui/power_hud.manifest.ron`. Tests: `power_tab_lists_every_power_building_with_symbol_and_tooltip`,
`every_icon_has_a_cell_in_the_shipped_atlas` (passed). Not eye-checked in game.

### MCP / tooling

`.mcp.json`, `.cursor/mcp.json`, `opencode.json` now use the repo-relative launcher (no machine
paths; CI guard `no_machine_paths.py` was failing on them). The launcher prefers the PATH python
that has the server's packages. `write_cursor_mcp_config.ps1` writes repo-relative repo copies.
`.opencode/plugins/guard.js` blocks writing machine-specific absolute paths into repo files.
`sim_review_charts` (art MCP) and `charts_all.py` include `water_layers`, `air_defense`, `construction`.
Note: the machine paths remain in **git history** (not rewritten).

### Last run (12-12, built before the pause fix; charts `charts/*/2026-12-12_*_dam_77/`)

- **FA-7 water clock fix confirmed**: `water_s` stays ~58 s behind `eco_s` through the whole run
  (was falling to ~19 % of the sim clock).
- **Fill still about half the inflow**: closed impound tick 12 308 → 12 458 gained 0.12 M m³ in
  241 s ≈ 500 m³/s against 1 092 m³/s inflow. The clock is no longer the cause; next suspect is
  where the other ~590 m³/s leaves (outlet flow with `outlet_open01: 0`, seepage, or inflow not all
  reaching the pool window). Measure `outlet_flow_m3s` / `spillway_flow_m3s` / budget per row.
- **Capture did not fire again** (`frame_in_simulation` = 6000 is a stale file): debug frames ran
  at 49.7 ms avg, so the scene ended before frame 14 300. Use a lower frame (≈ 12 500) or capture
  by tick.
