# DamFlood water visuals: what looked wrong, cause, fix (2026-12-04)

Files changed: `src/render/pixel_world/water_gpu.rs`, new `src/render/pixel_world/water_gpu_tests.rs`,
`assets/shaders/water/water_field_3d.wesl`, `assets/shaders/water/water_field.wgsl` (flat view: shared look/flow block).
`src/systems/water/gpu_field.rs` has a one-line diff (a texture label) that was already there before this work.
No solver, sim_control, navigation or board edits. Nothing committed.
Stills: `water_visual_stills/` next to this note (before on the left, after on the right).

## Problems → cause → fix

1. **Blue blobs on brown ground in the filling reservoir and along terraces; gaps along the banks.**
   - Cause 1: the sheet grid put each field texel's centre on a tile *corner* (vertex at `wx`, UV at `(tx+0.5)/tw`). The water sat half a tile off the voxel columns, so one bank showed a strip of bed.
   - Cause 2: depth and bed were bilinearly interpolated across 8 m voxel terraces (`HEIGHT_STEP` 0.5 u). Between a low and a high column the sheet dropped below the higher column's top. Shallow water was visible only near tile centres.
   - Fix: there is now one vertex per texel *corner*, so each texel is exactly the quad over its own columns. The fragment draws only where its own texel is wet (nearest `textureLoad`), so the shoreline is the wet tiles' edge. Each corner sits at the **highest wet surface** of the up to four texels that touch it (`corner_surface`, the CPU mirror of `corner_y` in the shader). A wet texel's sheet therefore never dips under its own column.
2. **Sheet ramped from the river below the dam up to the reservoir (dam "wedge").**
   - Cause: a dry vertex borrowed the highest water within 3 texels.
   - Fix: dry texels have no say in a corner's height, so the dam row splits the two sheets cleanly. Test: `dry_dam_row_splits_reservoir_and_river_sheets`.
3. **Flow cue pointed the wrong way, plus zig-zag moiré.**
   - Cause: the ripple phase was a fixed world direction, `dot(world_xy, (0.31, 0.47))`. Every water body scrolled north-east whatever its flow, which is upstream for the north→south DamFlood river. The diagonal foam stripes aliased.
   - Fix: a two-phase flow map. The ripple is sampled at `p - flow·t`, with two layers half a cycle apart cross-fading, so the pattern moves downstream at the encoded speed along any axis. Offsets stay bounded (no moiré), and the ripple fades by `fwidth`. Foam is flecks on that same ripple. The block is shared verbatim by the flat and voxel shaders (test `water_flow_look_matches`).
4. **Water glowed at night / ignored the sun.**
   - Cause: an unlit custom fragment.
   - Fix: `pbr_input_from_vertex_output` + `apply_pbr_lighting` + `main_pass_post_lighting_processing`, so the water takes sun, ambient, shadows and fog like the ground. The ripple slope bends the normal. Roughness is 0.55 and reflectance 0.15: a glossy sheet mirrored the pale sky at the map camera's grazing angle.
5. **Rivers read flat grey.**
   - Cause: base alpha 0.70. About 30 % of a bright sand bed showed through (a magenta test confirmed nothing is drawn over the water).
   - Fix: alpha = 0.62 + 0.30·smoothstep(0.02, 0.2, R), max 0.94, so water from about 4 m deep is near opaque and films stay see-through. This change is in the shared look block, so the flat view gets it too.

## System shape (≤ 8 params rule)
The old `sync_pixel_world_gpu_water` took 11 params. It is now split three ways:
- `sync_pixel_world_water_bed` (4 params): owns the bed texture, resource `PixelWorldWaterBed`.
- `sync_pixel_world_gpu_water` (8 params): owns the entity, mesh and material, resource `PixelWorldWaterSheet`. Same name and slot in `mod.rs`.
- `update_pixel_world_water_material` (7 params): per-frame uniforms.

The two new systems are registered in `PixelWorldWaterGpuPlugin`, ordered around the existing system in `PixelWorldViewSet::Layers`. `mod.rs` is untouched. `WaterSheetBound` (road/ford clearance) is now visible = step and reach = 2·step; the `layers::road_over_water_tests` pass.

## Tests
`cargo test -p proc_A_dine01 --lib --features fast_dev,perf_spans -- water_gpu layers:: road_over_water`: all pass.
A full `pixel_world water` filter run showed 2 failures, neither in my files:
- `close_v1b_no_naga_oil` (heat_shimmer, known; since renamed by the parent).
- `zooming_out_drops_plants_one_by_one…` (vegetation): failed once in the parallel run, passed when re-run on its own.

## Not done / open
- **Breach flood wave not captured.**
  - Default `--test dam` run: stuck at `S5Strike` with `s5_impact_err_m` 999 (the missile never hit; strike entered at tick 10274, no collapse by tick 42848).
  - `--scenario dam_flood_df1`: stayed at `S1Build` through tick 5078.
  - The new sheet rule for cascades is covered by unit tests only, not seen live.
  - This is scenario/sim, not render. Was a game-window interaction (fire-control panel opened) involved?
- **Below the dam the channel centre draws as flat sand with water only at the edges**, in both before and after, while `outlet_flow_m3s` ≈ 70. Either the sim has those centre cells dry (graded or raised bed; ground_delta shows digs and raises around (296–310, 254–260)), or something sand-coloured is drawn over them. Not resolved. A magenta wet-mask run past the dam-build stage would settle it (shader prepared in my scratchpad).
- ~~The sheet height is still `voxel column + depth`~~ → fixed 2026-12-05 (user approved), see below.
- A coarse terrain LOD block keeps the `wet_min` from build time (`terrain.rs`). A reservoir that rises after a coarse chunk was built could be hidden under far blocks. Not observed, not mine.

## 2026-12-05: water drawn at its true level
- **Problem.** The sheet drew at `voxel column top + depth`. The column is the 8 m terrace, so a reservoir stepped by up to ±4 m with the terraces instead of lying flat. On lab cell maps the |error| was p50 ≈ 2.4 m and p95 ≈ 4.4 m.
- **Fix.**
  - `field.rs` keeps `ground_exact` (unterraced display ground: set in `build`, in `follow_ground_deform`, and in the class bootstrap).
  - `water[i] = drawn_water_surface(column, exact, depth) = max(exact + depth, column + WATER_FILM_M)`. `WATER_FILM_M` is 0.3 m, so shallow water over a terrace that rounded up is never hidden under its column.
  - Roads and fords keep clearing `water[]` + `WaterSheetBound`, so they follow the new level automatically.
  - Bed texture: RG holds the exact ground, BA the column (16-bit each, encode range padded by half a terrace).
  - Shader: `texel_y = max(exact + d²·hs, column + FILM_FRAC·hs) + lift`; the corner rule is unchanged.
  - The CPU mirrors (`SheetTexel{bed, exact}`, `texel_surface`) and `probe_water_sheet` match.
- **Chart** `water_visual_stills/6_true_level_sheet_check.png` (`sheet_check.py`, lab cells, steady + 2 breaches):
  - Holes stay at 0.0 %.
  - |drawn − true| p50 is 0.69 m, which is exactly the 0.04 u `LIFT`. p95 is about 3.3–3.5 m; that tail is the film over columns that poke above the true water. That is terrain look, not water.
- **Tests:**
  - `shallow_water_over_terraces_never_dips_under_its_columns` now asserts the lake is flat at its stage (within 1 m).
  - New: `shallow_water_rides_a_film_over_a_rounded_up_column`.
  - Shader-string test checks `texel_y` and `FILM_FRAC`.
  - wm5 field test updated.

## 2026-12-05: flowing / breach look (lab GIFs)
Checked in motion on the water lab (`--test waterlab`, seed 77, voxel view, ~6 fps bursts), old shader left vs new right:
`charts/water_visual/lab_steady_flow_old_left_new_right.gif`, `lab_reservoir_filling_old_left_new_right.gif`, `lab_breach_old_left_new_right.gif`; close-up motion from the numpy prototype `look_zoom.gif`, `look_breach.gif`, `strip_zoom.png`; stills `h_compare.png`, `v3_compare.png`.

| Problem | Cause | Fix |
|:---|:---|:---|
| Ripples strobe / jump at fast-forward | Shader read `SimVisualTime`, which runs up to 20× | `WaterAnimClock` (water_gpu.rs): water animation follows sim time but capped at 3× wall speed, stops on pause, wraps at 720 s |
| White blotches on calm rivers | Foam came from the old field alpha (speed only), so every river at 1–2 m/s foamed | `water_foam`: Froude number `v/√(g·h)`, foam from Fr 0.8–1.8 plus very fast water (3–6 m/s); breach fronts and spillways foam, calm rivers stay clear; foam drawn as flecks on the streaks |
| Round noise blobs, no sense of current | Single advected noise sample | Colour ripple averaged over 5 taps along the flow (2.6 tiles) → streak lanes downstream; slow broad "slicks" vary the body; ripple fades when zoomed out (`ripple_aa`, no moiré) |
| Rivers grey/olive in the voxel view | No sky reflection, so a warm low sun greys a blue albedo; shallow water at ~30 % alpha let the bed show through (linear blending makes that read as ~60 %) | Hue keep after PBR lighting (keeps lit brightness, pulls 85 % of hue back to the water colour); deeper, bluer palette; near-opaque from ~1.4 m, only films under ~0.5 m show the bed |

- Frame-to-frame differences in the GIFs are smooth; the one large step in the filling window is sunset (mean brightness 125 → 41), not water.
- Flat and voxel shaders share the same look block verbatim (string test).
- Tests: `water_anim_clock_caps_fast_forward_and_stops_on_pause` plus the existing 17 (`water_gpu`, `road_over_water`, `wm5`) pass. Committed in `3f261bb0`.
- **Open:** the flat map view's ripple time comes from `src/render/fx_spine/water_surface_visual.rs` (not in this lane), so the flat view can still strobe at fast-forward. No in-game close-up capture (window zoom by message is ignored); the breach window has only 15 frames.
