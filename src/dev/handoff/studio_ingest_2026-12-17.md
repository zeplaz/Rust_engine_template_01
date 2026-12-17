# Studio ingest handoff · 2026-12-17

Stay on master. Mixed working tree still holds unrelated street-lamp, GUI and other edits. Preserve that other work. Read [plan](../plan_studio_engine_ingest_v1.md#implementation-review-2026-12-17) and [Studio workflow](../../../docs/artist_studio_workflow.md). Board remains open. APS-PROMO-DOOR, FB-4 and FB-5 are in code and wait on the next Studio comparison play check.

## Afternoon update (committed)

The 14:19 comparison is done and superseded. Landed and tested since (board cards in wave 3 and the plan):

- **Blue slab in courtyards:** faction territory wash draped ~3 storeys up (`layers.rs` `GROUND_WASH_LIFT`); the Studio plot turns territory and ZOC off.
- **SEI-TWILIGHT:** continuous sunset/sunrise in `voxel_day_pose`. Dusk shot and End cycle moved to 17:00 (12/17/22).
- **SEI-CLOCK:** `day_clock` dump section; Clock row in *Test in game*; feed startup re-applies the hour on every exit.
- **SEI-YARD:** Studio Courtyard fill (Ground/Grass/Paved/Trees/Pool), `yard` key, drawn by `studio_facade.rs`.
- **SEI-6P:** roof props from `prop_hint` (registry colour, proxy shapes; module 3D models still need a scene-spawn card).
- **SEI-PLOT-STRIKE:** optional `strike` in `studio_plot.json`, one `BlastIntent` after build and feeds; Studio Strike picker.
- Preview arrow `facing_delta` now matches the commit transform; frontage tests at four facings; promotion keeps a `primary` door flag.

Evidence: full `cargo test --lib` 3059 passed; full MCP pytest 602 passed. Last game capture (`sei_yard_*`, before 6P/strike/17:00) showed a green Trees courtyard and Clock 12:04/18:04/22:04. **Next:** one Studio comparison with a strike and props to play-check SEI-6P, SEI-PLOT-STRIKE and the 17:00 dusk, then close cards with that run ID. APS-PROMO-DOOR frontage gaps are closed in the plan; the same round checks the painted door and driveway.

## Evening update (committed)

- **APS-TAG-SIM adopted** (operator, all four tags) and built: `studio_promote.py` writes `studio_tags` into the catalog row; `building_definitions.rs` converts; `resource_flow.rs` per-node output cap.
- **SEI-8:** Reinforced per-strike column floor in `blast.rs`; half-Reinforced rows skip the hit-fraction wipe.
- **SEI-2:** four-rotation 12-storey test, `Facade::pick_boxes`.
- Lib tests 3070 passed on that evening batch. The later door-reroute compiles: `painted_approaches` is wired through `driveway.rs` and `site_staging.rs`. After approach reservation and preview reject, `construction::` 453 passed and focused frontage tests 7 passed.
- Next: one Studio comparison with a Reinforced strike, props and 17:00 dusk closes most SEI cards.

## First pickup

The operator wants day, dusk and night shots plus easy debug controls. A real three-shot run started at 14:19 Toronto time through the Studio comparison runner. Check the last lines of `debug_runs/heavy_jobs.log` and each `debug_runs/studio_game_test/sei_courtyard_{day,dusk,night}_100_2_1/` for game_capture.png, report.md and sim_run_dump.json. Do not start a duplicate while the sequence is active. Inspect each shot and share the three paths. Each run has its own files. The common capture and dump are overwritten. Compare lighting, not just loader flags. Confirm the clock returned to the requested hour after plant startup.

Reproduce from repo root in PowerShell with the following Python input and `$env:PYTHONPATH="tools/mcp/python;tools/mcp"`. Use the installed `$env:LOCALAPPDATA/Programs/Python/Python313/python.exe`. The runner invokes tools/heavy.ps1 for each game. Use False instead of True for build if the latest debug executable is confirmed.

```python
from art_pipeline_suite.game_test_panel import run_lighting_checks
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_preview import default_light
from rust_engine_mcp.game_test import LIGHT_TIMES
s=Study(shape="Open U",width=20,depth=16,wing=5,floors=8,sky="Night",door="Warehouse",catalog_id="aluminum_alumina_refinery",lights=(default_light(2,3,"Floodlight"),default_light(4,4,"Beacon"),default_light(16,13,"Roof lamp"),default_light(3,12,"Roof lamp")),features=((2,15,"Door"),(17,15,"Door")))
shots=run_lighting_checks(s,"SEI courtyard",tuple(LIGHT_TIMES),100,2,True,close=True)
for shot in shots:
 print(shot['folder'],shot['run']['capture'],[(f['name'],f['status']) for f in shot['run']['findings']])
```

## Landed in working tree

- SEI-PLOT-POWER and SEI-NIGHT in src/scenario/studio_plot.rs, scenario_steps.rs, script_host.rs and src/systems/sim_control.rs. Two rows, real gas and wind islands, temporary acceleration with speed restoration. Clock request stays with sim control. End cycles 12/17/22 (dusk moved to 17:00). Page Up/Down change sun and ambient by 10 percentage points, 0–200%, only on this plot. See src/render/pixel_world/camera.rs.
- SEI-ROT in src/io/save/construction_sites_overlay.rs and src/strategic/site/components.rs. Legacy missing placement reads zero. Follow parametric_commit.rs rotation for authored geometry. The legacy facing_delta preview arrow uses opposite turns.
- SEI-1/2/3/4 in src/render/pixel_world/{mod,studio_package,studio_facade,layers,power_lights}.rs and src/dev/sim_run_dump.rs. Catalog revision and Studio-scene activation trigger package refresh. 4 m bays, 12 storeys, pick boxes, albedo atlas, emission masks, lamp behavior and 24 lights including up to four spots. Running follows powered supply, not manufacturing throughput. Idle uses off map. No normal or roughness maps yet.
- Doors in src/construction/{studio_entrance,building_definitions,driveway,corridor_link,demolish,build_interaction}.rs and src/strategic/site/systems.rs. Promotion writes frontage.json, including `primary` when the Plan page marks one. Commit attaches spans and reserves approach tiles in DoorApproachBook. Preview rejects a footprint on a reserved approach. A blocked primary retries the other painted doors only. Demolish releases the reservation. Verify a promoted package in normal play, blocked approach reroutes, and all four facings. Test plot preview loads render data directly and does not prove normal-play frontage. No permanent package installed.
- tools/mcp/python/rust_engine_mcp/{game_test,studio_promote,study_plan}.py and tools/mcp/art_pipeline_suite/design_lab.py. Review & export → Test in game has time, light, facing, close view, comparison, selectable captures. Existing destination refused by promotion. Use tags, smoke/steam and emitter anchors are in code; pad clearing still needs SEI-CLEAR. Play checks remain.

## Evidence

- Wrapped `cargo test -p proc_A_dine01 --lib -- studio_ power_lights:: setting_22_00 placement_roundtrips_all_rotations` passed 28 tests in debug_runs/sei_tests_final.log. Initial check and test errors fixed. Use powershell -NoProfile -ExecutionPolicy Bypass -File tools/heavy.ps1 outside the sandbox with approval. Sandboxed CIM memory checks wait ten minutes then fail.
- Python 3.13 pytest passed 17 tests across test_game_test.py, test_study_plan.py and test_design_lab_walk.py::test_review_page_tests_the_design_in_game_and_redraws_only_its_section. Hidden Tk test needs desktop permission. Use a fresh --basetemp under debug_runs and -p no:cacheprovider.
- First plot had empty package cache, fixed scene activation invalidation. Night refinery run then confirmed powered 1, short 1, unpowered 2. Latest pre-comparison close-up at debug_runs/studio_game_test/sei_frontage/game_capture.png shows distinct emissive windows. See debug_runs/sei_final.log. General score reports six missing AI/combat checks on this intentionally empty plot. No runtime errors or panics in the successful refinery checks.
- `node tools/validators/ticket_board.mjs` reported 207 tickets, 34 waves, zero errors. Do not close cards without their remaining evidence.
