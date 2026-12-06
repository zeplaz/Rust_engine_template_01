# Flood-killed trees: sim → render → charts (2026-12-05)

## Verdict
The chain works in a real run. Stands that stay flooded past their tolerance die, and after the
water goes down they stay dead: bare brown-to-grey snags and fallen logs, never healthy again.

## Sim (already in place, verified in a run)
- `src/systems/ecology/stand_flood.rs` + `cell_stand.rs`: the drown clock runs on the live water
  field only. Tolerances: grass 5 d under water, woody 7 d under water; wet roots with the crown
  above water 14 d (grass/brush), 28 d (timber). Fast deep flow (h·v² ≥ 4 brush / 15 timber)
  sweeps woody stands to bare ground. Dead is permanent: nothing resets `flood_dead` except
  `clear_cell`.
- Time-skip applies: `now = sim_time + SlowDomainElapsedSecs`. At normal play (×30) 5–28 game
  days is about 4–22 h real time; at max speed (~1800×) it is about 4–22 min.
- **Why the parent's earlier DamFlood dumps show `peak_drowned 0`:** those runs never got past
  `S1Build`. The dam was never Operational, so the reservoir never filled and time-skip was never
  armed. That is a scenario/logistics progress problem, not ecology.
- Run used here: scratch scenario `dam_flood_ecoflood.scenario.ron` (DF1 map, `InstallBarrier`
  z=320 crest 20 m instead of building the dam, then 240 s skip fill, then 24000 s × 130 skip
  (~36 d), breach, then 3600 s × 50 skip recession). Copy at
  `C:\Users\oz\AppData\Local\Temp\claude\s\372510585436\scratchpad\dam_flood_ecoflood.scenario.ron`.
  Launched with `FLOOD_ECO_CAPTURE=1 python tools/sim_review/playcheck.py --scene dam --scenario <that> --ticks 2700 --secs 1200 --min-secs 0 --frame 1500`.
- Counts: flooded-alive rose to 524 → drowned 545 after the skip → after the breach 424 dead
  exposed, 91 still drowned under the leftover pool. 229 downstream stands were wetted briefly
  by the breach water and survived (a short flood, as intended). Dump: `ecoflood1_dump.json`.

## Render (changed)
- Before: drowned/dead (`CELL_DEAD`) were already drawn as bleached grey snags (`Cover::Dead`).
- Now `DeadTreeLook::of(rand)` in `src/render/world_map_vegetation_mesh.rs` is shared by the flat
  and voxel views: about 40% of trees are fallen logs (along x or y, with an upturned root plate),
  the rest standing bare snags. Bark runs from brown (wet rot) to bleached grey. No crown in
  either case. The voxel version is in `src/render/pixel_world/layers.rs` `Cover::Dead`. Render
  only reads the stand codes.

## Dump + charts (new)
- `src/dev/sim_run_dump_ecology_flood.rs` → section `ecology_flood`: counts per sample
  (live / flooded / drowned / dead / swept / burnt) and 4×4-tile maps (first, peak flood, latest,
  plus a thinned history). One system, 7 params, reads ecology only.
- `tools/sim_review/ecology_flood_chart.py [dump] --out DIR --tag T` writes `*_maps.png`
  (before / peak / after), `*_history.png` and `*_counts.png`.
- Dev stills: `src/dev/diagnostics/flood_ecology_capture.rs` (env `FLOOD_ECO_CAPTURE=1`) writes
  `debug_runs/captures/flood_eco_{1_flooded,2_drowned,3_after}.png`, centred on the stands
  concerned. Strip: `flood_eco_strip.png`. Close-up of the dead banks: `flood_eco_3_after_zoom.png`.

## Tests
`dead_tree_look_mixes_fallen_and_standing_brown_to_grey`, `fallen_dead_tree_lies_low_standing_snag_stays_tall`,
`flood_code_tracks_live_flooded_drowned_dead_and_swept`, `block_code_is_majority_with_rare_states_winning_ties`,
`shots_follow_flood_drown_recession_order`, plus the existing `stand_flood::tests` (all pass).

## Open / follow-ups
- Dead ground never regrows (permanent snags). A slow succession back to grass and shrub over
  months is a possible follow-up.
- The scratch barrier only flooded a strip 2–3 tiles wide on each bank. A full-reservoir check
  needs the DF1 dam to actually get built (the S1Build stall).
