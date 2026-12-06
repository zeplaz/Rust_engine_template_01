# Handoff — power grids built in play (chain review 12-06 item 1)

## Goal

Power should limit production in real games. Today no world has power lines, so `PowerFlowBook` never gates a plant.

- **Fresh map (default):** no grid at generation. The player and the AI factions build lines as they build.
- **Maps with existing towns:** the grid is an opt-in layer.
  - Today that means a scenario `map:` block with `prebuilt_power_grid: true` (DamFlood sets it).
  - A world-gen "prebuilt towns" option is a separate proposal and is not started.
- **Same funnel for everything:** every line goes through the power-line commit, and every substation or plant through the site-commit funnel.
- **Grid-fed latch:** a building is power-limited once a grid has energised it. After that, a strike on its substation starves it.

## Done (merged to master 12-06, WIP)

The roads lane and this lane both wrote the power-line commit. Resolved: building service drops (`commit_power_line_for_owner`) and AI / request lines (`apply_power_line_requests_system`) both call `commit_power_segments`. Lib tests passed apart from the one failure below.

| Piece | File |
|---|---|
| Units fix: node **keys** are metres (sim truth); `UtilityGraphNode::position` is map **tiles** (tools, overlays, renderers). The player tool's tile clicks are keyed in metres at commit. Before this, player-drawn lines never attached to buildings. | `src/construction/power_lines/commit.rs` |
| `commit_power_segments(.., owner)`: the one line commit (tool, requests, prebuilt) | `commit.rs` |
| `PowerLineRequest` message + `apply_power_line_requests_system` (sole drainer) + `PowerGridBuildLog` | `power_lines/request.rs` |
| `plan_power_hookup` (pure): plant ─HV─ substation ─LV/MV─ each load; one substation per cluster in `lv_reach_m`; every untied plant HV-tied to the nearest substation; `place_site_beside` | `power_lines/hookup.rs` |
| `PowerHookupInputs` (site → plant / yard / load view, metres), `hookup_commands`, `PrebuiltInfrastructure` + `lay_prebuilt_power_grid_system` (default off) | `power_lines/grid_builders.rs` |
| AI power step, one per 120 sim steps per faction: plant for its first power-drawing building (`utilities_coal_plant`), then substation → HV → LV drops; billed works, built by its trucks | `src/ai/faction/power.rs` (registered in `ai/faction/mod.rs`) |
| Plant dispatch: Standby → StartingUp → Operational when its island has demand, using the plant definition's `transition_hints`. Before this, nothing ever started a plant (0 MW forever). | `src/entities/production/power/dispatch.rs`, `systems.rs` |
| `FacilityInputs::grid_fed` latch; off-grid buildings are not limited (one faction's lines no longer darken everyone) | `src/economy/facility_inputs.rs` |
| Scenario field `prebuilt_power_grid`; DamFlood map adds a coal plant + 2 oil wells and turns it on | `src/scenario/scenario_map.rs`, `assets/scenarios/tests/dam_flood_df1.scenario.ron` |
| Dump: `power.build` (links by source, metres by voltage), `plants_starting/started_total`; economy rows `grid_fed`; chain rows `plants_on_grid`, `plants_grid_powered` | `src/dev/sim_run_dump_power.rs`, `sim_run_dump_reporters.rs`, `sim_run_dump_chain.rs` |
| Tests: e2e seeded layouts (prebuilt powers all loads on one island; substation strike starves its town only), fresh map lays nothing, AI grows plant + yard + 3 lines; unit tests for planner / request / dispatch / latch / AI step | `power_lines/grid_e2e_tests.rs` + module tests |

## Left (in order)

1. **Make it green.** Last run (`-- power building_attach facility_inputs scenario_map`): **132 passed, 1 failed**.
   - Failing: `construction::power_lines::grid_e2e_tests::prebuilt_grid_powers_map_start_industry_on_seeded_layouts`.
   - It fails at `grid_e2e_tests.rs:152`: fewer prebuilt links than loads + 1. Rerun it alone to read the `PowerGridBuildLog` it prints.
   - Likely causes:
     - Two drops land on the same 1 m cells, so the commit skips the duplicate.
     - The second prebuilt pass runs before the first pass's lines are drained.
     - A town's loads fall outside `lv_reach_m` of the planned yard.
   - Check the seeds one at a time (1, 1234, 14046650793). Loosen the assertion only if the grid is still fully served.
   - Not yet run: `ai::faction::power` tests (they are in the WIP commit and compile).
2. **Dam playcheck** (one release run), charts into `charts/power/`. Check `power.build.links_prebuilt > 0`, `power_flow.served_mw > 0`, and that `chain_history` `plants_grid_powered` rises.
   - Copy the PNGs from `debug_runs/.../charts/power` and `.../chain` into `charts/power/dam_prebuilt/`.
3. **Procedural seed playcheck** (seed 1234, `--charts chain,power`). Check that AI factions lay lines: `power.build.links_ai > 0` and `ai::power` log lines.
   - AI lines carry works bills. If AI construction is starved (board: 22 unserved demands), lines stay at Poles/Cable and the grid never energises. That is expected, not a bug in this slice.
4. **Board:** update the `Chain review 12-06` row in `src/dev/coder_todos_v1.md` with item (1) and the numbers from steps 2–3, and add a PG-11 row to `src/dev/plan_power_grid_v2.md`.
5. **Hover-card units:** `src/gui/hud/power_node_hover.rs::footprint_center_world` still mixes tiles and metres. The fix is to key the hover lookup with `building_node_key` on the site transform (metres).
6. **Player plant/substation auto-connect** (PG-1 residual) can now reuse `plan_power_hookup` for the ghost's "auto-connect" offer.

## Commands (always through the heavy lock, one at a time)

```powershell
$env:CARGO_TARGET_DIR="C:\dev_world\gitstuff\Rust_engine_template_01\target"
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- power building_attach facility_inputs ai::faction::power
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --release --scene dam --charts chain,power
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --release --seed 1234 --charts chain,power
```

## Risks

- **Units change:** node positions are now tiles everywhere they were hash or metre values. Watch the flat-map and PixelWorld power drawing, the cut tool (`cut_input.rs` uses `CUT_PICK_RADIUS_M` against tile positions) and `shot_pulse.rs`.
  - Old saves with metre-era player lines will attach differently.
- **Grid-fed latch:** a building that never sees a grid runs off-grid at full power. That is deliberate (fresh maps and other factions), but a player can avoid power limits by never wiring a plant.
- **DamFlood sites:** the coal plant at (368,292) and the oil wells at (384,280/288) are unverified on terrain. Wet sites are rejected at commit (check the log). The oil wells may also add hauls to the DamFlood truck pool.
- **Loads are tiny:** catalog loads are `power_consumption / 100` MW (0.1–2 MW) against 650 MW plants, so "MW served" charts will be small. Overload trips will not show without much larger loads.
- **Prebuilt pass timing:** it waits 10 frames after the last map-start site, then re-runs once its own substations land. The second pass must find nothing left (covered by the test).
