# PLAN-FLOOD-AFTERMATH-v1 — what a flood leaves behind

Status: **IN CODE, unverified** (2026-12-11). One code pass for every row, then **one** dam run
(`--test dam`, seed 77) and the checks below. No partial playtests.

Operator report (dam run, 12-11): flooded roads look like bridges; flooded houses stand intact;
where the dam stood is a blue bar and a square cut with no rubble; the 3D water does not match
the minimap (the minimap is right); no ground erosion at all.

## Causes found

| # | Symptom | Cause (code) |
|---|---------|--------------|
| FA-1 | Flooded road drawn as a white bridge over the water | `RoadHeights::at` lifted every road over the water sheet; floods only eroded dirt tiers |
| FA-2 | Houses in the flood stay Intact | Water sim treats a standing building as an obstacle (DW-4 `obstacle_top_m`): water flows round it, its own tiles read 0 m. `flood_foundation_integrity_proxy_system` read the footprint tiles only |
| FA-3a | Blue bar across the river at the dam | Breach curtain (`dam_look::push_curtain`) drawn over every notch run whenever breach flow > 1 m³/s, from the column top down to the toe, even after the reservoir drained to tailwater (no drop left) |
| FA-3b | No rubble where the dam was | A failed column drops a low remnant and a thin fan (`breached_dam_rubble_ops`); the drawn ground was a smooth tint. Thin fan stays under the rubble chunk cut |
| FA-3c | Square cut through the banks | Failed columns are drawn as clean lowered boxes; water-cut ground has vertical walls (nothing slumps) |
| FA-4 | No ground erosion | DW-5 wash (`systems/water/sediment.rs`) moves only loose and compacted fill (ground delta > 0); natural ground is never scoured, banks never slump |
| FA-5 | 3D water ≠ minimap | Unknown. Thresholds already match (`WET_R` = `WET_DEPTH_M`). Measure first: drawn-vs-sim scan in the dump |

## Fixes (all game-wide, none scenario-only)

| # | Fix | Where | Test |
|---|-----|-------|------|
| FA-1 | Road under > 1 m of water drawn on its ground (under the sheet); every tier erodes in a flood (paved ×0.5, concrete ×0.35); damage ≥ 0.8 = washed out (×25 travel time, mud colour) | `render/pixel_world/layers.rs`, `economy/logistics/road_condition.rs`, `construction/road_look.rs` | `floods_wash_out_every_road…`, `road_height_clears…` |
| FA-2 | Each footprint tile reads the deepest water and fastest current on itself and its outside neighbours (water against the walls); dump `flood` per site uses the same rule | `construction/disaster_proxy.rs` (`flood_at_footprint_tile`), `dev/sim_run_dump_construction.rs` | `a_flood_against_the_walls_brings_down_a_dry_floored_house` |
| FA-3a | Curtain only where there is a fall: upstream surface above downstream surface by > `CURTAIN_MIN_DROP_M`; lip at the upstream surface, foot at the downstream surface | `render/pixel_world/dam_look.rs` | `a_drowned_breach_draws_no_curtain` |
| FA-3b | Failed column leaves a broken stump of its own fill (rubble, loose) on its tile and a heavier toe heap; the rubble chunk layer draws it; chunk cut lowered for spread debris | `construction/rubble.rs`, `render/pixel_world/rubble.rs` | rubble op tests |
| FA-3c | Broken dam columns drawn as jagged stumps (per-column random top, no flat box) ; banks slump (FA-4) | `render/pixel_world/layers.rs` | `dw3_broken_dam_column_draws_a_notch` (kept) |
| FA-4 | Scour: water faster than `SCOUR_THRESHOLD_M_S` cuts natural ground (slow rate, capped at `SCOUR_MAX_DEPTH_M` below the original), carried one tile along the flow like DW-5. Slump: a wet cell more than `SLUMP_MAX_STEP_M` above a neighbour sheds the excess as loose material into it | `systems/water/sediment.rs` | `scour_cuts_natural_ground_under_fast_water_only`, `a_cut_bank_slumps_into_the_channel` |
| FA-5 | Dump `pixel_world.water_view_*` (CPU drawn vs sim depth), `water_bed_*` (drawn ground vs sim bed), `water_gpu_*` (GPU texel depth vs sim). The run says which layer drifts; fix that one next round | `render/pixel_world/measure.rs` | — (measure) |

## Checks (one dam run)

- Houses in the flood path: `construction_sites[].flood.depth_max_m` > 0 and `damage_stage` past Scarred; deep ones Collapsed with rubble.
- Roads under the flood: `road_condition` washed-out count > 0; drawn under the water (eye).
- Dam: no curtain once the pool is at tailwater (eye); rubble chunks at the dam line (eye); banks not vertical (eye).
- Erosion: `ground_delta` shows cut cells (delta < 0) along the breach path.
- FA-5: `pixel_world.water_view_mismatch_cells`, `water_bed_mismatch_cells`, `water_gpu_mismatch_cells` — the non-zero one names the drifting layer.

## Round 1 findings (dam run seed 77, 12-11, tick 0..36 000; charts `charts/water_layers/2026-12-11_flood_dam_77/`)

Measured with `water_layers_chart.py` (per-tile rasters of every water layer, every 600 ticks):

- **3D drawn == sim** on every snapshot (0 cells differ); **GPU texture ≈ sim** (≤ ~130 cells, wet/dry edge rounding). The water data chain is not broken.
- **Minimap ≠ sim** by 1 500–9 000 cells: it paints at a lower resolution, deepest cell per block (wider edges, missed strips). Coarser, not more correct.
- **Dam** reads Collapsed from ~tick 14 000; the sim keeps no barrier on any dam tile; ~0.7 m water step across it.
- **"Light-blue bar"** = the fallen concrete bridge at y 236.5 (7/7 spans down; same at y 260.5): each fallen span drew a block from the riverbed to 0.15 above the water, side by side a wall at the surface, plus ramps to the old deck in the air. **Fixed:** spans lie as slabs on the bed under the water, ramps end on an abutment block (`a_fallen_bridge_lies_under_the_flood_not_up_to_its_surface`).
- **Straight flood edges / "square cut"** are the dam scene's terrain: a flat 505–524 m ridge y ≈ 257..336 with the river in a 75–90 m vertical slot; the valley floor outside is 433–444 m. Water fills that shape correctly.
- **Reservoir** is filled by the scene script (0.7 → 41 million m³ between ticks 12 338 and 13 748), then drains smoothly 461.8 → 433 m by tick 36 000.
- **Erosion**: up to ~1 800 cells cut (max 6.4 m), below the dam; none at the dam corners (sheer 75–90 m slot walls, slump rule needs a scoured channel first).

Open for round 2: lateral bank erosion at fast flow (corners); dam scene ridge/slot terrain shape (scenario seed, not water); depth-only sheet tint makes a hard colour seam where 22 m channel meets a few-m floodplain (confirm on capture); house damage not yet exercised (flood did not reach houses this run).

## Round 2 (12-12): bank erosion, colour seam, water clock, fill pacing

Run: dam seed 77, `playcheck --scene dam --charts all` (charts `charts/*/2026-12-12_0128_dam_77/`; the
scene ends near tick 13 900). Water layers at tick 13 808:

- **3D drawn == sim** again (0 cells differ); GPU texture misses 8 cells; minimap 1 480 missing / 2 790 extra (coarse paint).
- **FA-4b bank erosion (new)**: deepest cut 6.4 → **13.9 m**, 224 cells cut > 4 m, along the slot walls below the dam (x ≈ 305 / 335, y 260–336). `bank_moves` in `sediment.rs`.
- **Speed artifact found**: `cell_flow` read 25–234 m/s (Froude 6–32) at the breach front (y 110–135): a deep cell's face flux over a thin cell's depth. 99th percentile Froude of the run is 1.96. **Fix:** speed capped at Froude 2 (`CELL_FLOW_MAX_FROUDE`); it drove bank cuts and the charts.
- **FA-6 colour seam**: wide (2-texel) look read in `water_field_3d.wesl`; offline on the tick-16 808 rasters the largest colour step between wet neighbours halves (0.32 → 0.16). Not yet seen in a capture.
- **FA-7 water clock regression (found from the operator's "fill is way too slow")**: at x30 the water ran at ~19 % of the sim clock. The closed reservoir gained ~206 of 1 092 m³/s inflow (tick 10 913 → 11 495). Cause: the PH-1 frame budget measured cost on 0.2 s steps (mostly fixed cost, ~35 ms per sim second), paid one step a frame, and never measured again. **Fix:** cost measured only on frames that step ≥ 1 s, decays otherwise; budget 16 ms (`next_water_cost`, test `small_water_steps_do_not_lock_the_throttle`). The dump history now carries `water_s` (solver clock) beside `eco_s` to measure the lag.
- **FA-7b fill pop**: the scene filled at 240 s skip steps (level pool) — 431 → 457 m inside ~60 dump ticks. Now 60 s × 2 400 (same sim time), real-speed watch 600 → 300 ticks (`dam_flood_df1.scenario.ron`).
- **Operator's light-blue bar (still open)**: the operator's screenshot shows a pale, see-through deck with sloped ends across the river at the water surface. Checked and ruled out by data: all three bridges are fully fallen (deck 434.7–435.2 m, water 444.6 m); the breach curtain does not draw on a Collapsed dam (dam_line reads Collapsed from tick 12 458); sim and 3D both have no dam columns after collapse. Not identified yet — needs a capture at the time and place (capture frame ≈ tick × 1.09; the scene ends ~tick 13 900, so frame ≤ 15 000) or the tile under it from the operator.
- House flood damage and washed-out roads still not exercised by this scene.
