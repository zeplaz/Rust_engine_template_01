# Handoff: auto LV service drop + full-width road grading

Merged to master (12-06) with the worldgen power-grid lane. Both building service drops and AI-built lines go through `commit_power_segments`. Board row:
`Audit 12-06 (roads / connections / power)` in `src/dev/coder_todos_v1.md` (§5.1).

## Goal

1. **Auto LV service drop.** When a building is committed, it gets a low-voltage line from the
   nearest compatible LV source to its footprint edge, through the power-line commit funnel.
   Voltage changes only at a substation or transformer.
2. **Full-width grading with side slopes.** A graded road or rail line cuts and fills its whole
   formation (road width + shoulders), with cut (1V:1.5H) and fill (1V:2H) side slopes back
   to natural ground, instead of a centre strip. Record grading volume and `road_flow.peak_vc`
   in a DamFlood dump.

## Done

- `f431816a`: service drop. `src/construction/power_lines/service_drop.rs` (plan, queue
  system, drain system, 6 tests); `commit.rs` gains `commit_power_line_for_owner` +
  `PowerCommitOwner` (owner faction + point unit); systems registered in
  `src/construction/mod.rs` after `execute_construction_plans_system`.
  Sources: `xfmr_` yards, `pwr_` poles whose lines are all LV, mid-span LV tees, within 500 m.
- `67854361`: grading (tests pass). Files: `src/construction/corridor_grading.rs` (`GradeProfile`,
  `grade_corridor`, `grading_volume_m3`, 5 tests on volume and slope),
  `src/dev/sim_run_dump_roads.rs` (`grading.formation_tiles`, `grading.slope_tiles`; volumes are
  now m³ = |Δh| × 256 m² per 16 m tile).

## Left

1. Run one DamFlood playcheck (below). From `debug_runs/sim_review/` dump read
   `road_flow.peak_vc` and `corridor` → `grading` (`cut_m3`, `fill_m3`, `formation_tiles`,
   `slope_tiles`). Record them in the board row.
2. Eye-check still: copy the playcheck capture of a graded road into `charts/roads_look/`
   (create the folder; name e.g. `dam_grading_full_width.png`).
3. Update the board row in `src/dev/coder_todos_v1.md`: strike "auto LV service drop" and
   "full-width grading with side slopes" with commit ids and the dump numbers.
   Already on master. `road_look.rs`, `visual_authority.rs` and `render/pixel_world/road_mesh.rs`
   belong to the 3D road mesh v2 work: do not edit them; `corridor_grading.rs` only *reads*
   `road_look::tier_width`.

## Commands (one heavy job at a time on this 16 GB PC; run in the background)

```powershell
$env:CARGO_TARGET_DIR="C:\dev_world\gitstuff\Rust_engine_template_01\target"
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib --features fast_dev -- service_drop power_lines driveway building_attach corridor_grading
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

Never poll or kill `proc_A_dine01.exe`. `playcheck.py --help` needs `PYTHONIOENCODING=utf-8`.

## Known risks

- **Unit mismatch (pre-existing, not fixed).** The player power-line tool commits points in map
  tiles (`cursor_world_on_map`), while the attach book, power lights and the sample grid read
  node keys as metres. Service drops use metres (what decides "powered"), so drops will not join
  lines a player draws until the tool is moved to metres. The works bill took tile points; drops
  convert to tiles via `PowerCommitOwner::metres_per_unit`.
- Fresh maps still start with no grid. AI factions build their own lines (worldgen lane); a drop
  stays pending until an LV source exists. Prebuilt grids are opt-in (DamFlood).
- Grading resolution is the 16 m terrain tile: slopes are stepped per tile. Two segments that
  share a junction and are graded in the same frame can both grade the slope tiles near it
  (both read pre-grade ground); deltas there are small because the bed meets the node ground.
- Wider grading moves much more earth than before (cut/fill m³ now uses the real tile area),
  so the dump numbers are not comparable with older runs; check DamFlood's dam embankment is
  not notched (Corridor ops only cut loose cover on engineered fill).
