# Handoff: 3D road mesh v2 (board §5.1 "Audit 12-06")

## State
Committed on master together with this note (see `git log -- src/render/pixel_world/road_mesh.rs`).
Files:
- `src/render/pixel_world/road_mesh.rs` (new): cross-section builder for the 3D path layer. It covers mitred joins at two-stretch nodes, junction pads (nodes with 3+ stretches, hairpins, and tees where a road ends mid-way along another stretch), and raised rail (sloped ballast bed, sleepers, rails). Each layer sits at its own small height offset.
- `src/construction/road_look.rs`: `road_cross_section(tier, lanes)` (bands in metres spanning `tier_width`) and `road_band_color` (shoulder, kerb, median and markings shaded from the state-tinted surface colour). Also the `RAIL_*` 3D constants. The road base line now carries `look.road`.
- `src/construction/visual_authority.rs`: `PathLook.road: Option<RoadProfile>`.
- `src/render/pixel_world/layers.rs`: `sync_pixel_world_paths` draws committed lines through `road_mesh`. Overlay detail lines are skipped in 3D because the section draws them. Previews keep the old flat ribbon.
- `src/render/pixel_world/roads.rs`: the published surface half width now uses `road_mesh::drawn_half_width` (the real tier width).
- `src/render/world_map_network_mesh.rs`: committed path ribbons use that same half width (×2) instead of the flat 0.22-tile stamp. Previews, power cables and order lines still go through `world_ribbon_width`.
- `src/render/pixel_world/mod.rs`: module registration.
- `src/dev/diagnostics/roads_capture.rs` (+ `mod.rs`, `plugin.rs`): env-gated `ROADS_CAPTURE=1` stills. The camera zooms onto the widest junction, a bend and a rail stretch, and waits for daylight.
- `charts/roads_look/`: before stills, plus one before/after junction zoom from the first after-run (taken before the tee-pad fix).

## Results
- Tests: `cargo test -p proc_A_dine01 --lib -- road_mesh road_look roads_capture pixel_world world_map_network_mesh construction::` gives 486 passed, 0 failed.
- Release DamFlood frame time, the same scene before and after:

  | Run | avg ms | p95 ms | hitches |
  |---|---|---|---|
  | Before (HEAD road code) | 32.9 | 59.6 | 745 |
  | After (final code) | 33.0 | 59.1 | 762 |

  There is no regression. Both runs sit right at the 30 fps floor. The p95 and hitch counts fail with or without this change, so the cause is elsewhere.
- Stills: the final after-run's screenshots came out 1×1 black (the game window was not visible), so after stills of the final code are missing.

## Left to do
1. Retake the after stills with the game window visible. Copy `debug_runs/captures/roads_{junction,bend,overview}.png` to `charts/roads_look/after_*.png` and make side-by-side composites with `before_*.png`. Check the tee pad: it should take the paved through road's colour, not the dirt side road's.
2. Rail was not seen live because DamFlood has no committed rail, so `roads_rail.png` was skipped. Check it on a procedural world with rail (`--seed`, no `--scene`).
3. Optional: add stop lines at pads, and give level crossings (rail over road) their own pad (`road_mesh.rs::joins` keeps the two networks apart).
4. Update the board row in `src/dev/coder_todos_v1.md` §5.1 ("3D road mesh v2"): DONE apart from steps 1–2.

## Commands (always through heavy.ps1, one at a time)
```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- road_mesh road_look roads_capture pixel_world world_map_network_mesh construction::
$env:ROADS_CAPTURE="1"; powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --release --scene dam --view voxel
$env:ROADS_CAPTURE="1"; powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --release --view voxel --seed 1234
```
Frame time is in the playcheck summary (`perf.release.avg_ms`, `p95_ms`).
