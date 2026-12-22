# DamFlood performance, Studio placement and grid recovery

Dispatch from master, 2026-12-21. Send each worker the common rules and one assignment. Labels below are proposed work packages. Fetch the parent with `node tools/validators/ticket_board.mjs <ID> --brief`. Check current diffs before claiming paths. Existing scene, scoring and construction edits overlap this work. Preserve them.

## Common rules

Start A, B and C concurrently as read-only investigations. PG-20 gets first grid pickup. Prioritize performance for the first instrumentation batch. Integrator alone owns shared schemas, src/dev/sim_run_dump.rs, tools/sim_review/{score_dump.py,playcheck.py,expected/matrix_v1.json}, dashboard, board and module map. Issue bounded B implementation cards after agreeing fields and checking conflicts. PERF-DAM is review only and PG-20 retains architecture ownership. Never change simulation to satisfy the fixture.

Return run ID, revision and dirty paths, command, first divergent frame/tick or site, expected vs actual, writer/set and reader, smallest failing test, proposed fix and remaining uncertainty. Cap initial traces at 120 words. Keep raw logs local.

## A · PERF-DAM and OPS-WATCH · first priority

Use debug_runs/rounds/20261219_171513_debug_dump.json, run 1797718509-s77-t11138. Debug voxel, seed 77, 1501 s, 10,998 measured frames. Mean 135.1 ms, median 129.4, p95 240.6, p99 381.6, maximum 1131.0. Eleven frames over 500 ms, two over 1 s. The median alone exceeds the average budget by nearly six times. Investigate sustained cost separately from spikes.

1. Trace src/render/probes/{frame_perf,frame_hitch}.rs through SimDumpSet and the scorer. Check frame alignment, warm-up, cooldown, clock domains and dropped samples. Frames 1496–1497 spent 1039.3 and 1122.8 ms in main. Named vegetation scopes explain little. Do not attribute residual time to GPU or vegetation without measurements.
2. Proposed probe worker adds debug-only bounded aggregates per stage and fixed 300-frame window. Record sample count, wall p50/p95/p99/max, main and outside-main, fixed steps, active entities or dirty chunks where already available. Correlate render extraction, simulation, deferred work and present waits only at existing measurable boundaries. Mark unavailable timers. Never subtract overlapping parallel spans as serial time.
3. Retain existing worst 12. Add a bounded history of the preceding 30 frames for the worst stall, with frame, tick, stage, scope coverage and work counts. No per-frame disk writes. Test adjacent stalls, wraparound, zero samples, threshold boundaries and reset. Compare probe on/off overhead on matched windows.
4. Rank by total window cost and spike cost separately. Fix one measured owner at a time. Compare same build options, scene, seed, camera, resolution, warm-up and tick range. Report coverage and simulation progress alongside timings. Reject gains from skipped work, reduced scene extent or lost fire/combat activity. Existing summary also failed dam.extent, burnt cells and three combat rows. Check scenario expectations before using those as controls.

## B · Studio placement · follow S1 in ../plan_scene_verification_v1.md

Trace tools/mcp/python/rust_engine_mcp/game_test.py, src/scenario/studio_plot.rs and dump_studio_package. The Python matcher accepts any matching copy. The dump can omit sites with neither report nor entrances. Reproduce with one valid control and one missing or wrong required copy. Keep single-copy behavior for legacy requests.

1. Python worker owns game_test.py and tools/mcp/python/tests/test_game_test_diagnostics.py. Compare explicit expected slots against actual site IDs one-to-one. Distinguish missing evidence, rejected commit, fallback, duplicate and mismatch. Emit expected/actual revision, variant, pose and first differing local tile plus missing/extra counts. Test stale revision, swapped slots, absent rows and a valid sibling masking a bad copy.
2. Plot worker owns studio_plot.rs. Record requested slot before ingest, outcome and resulting site ID after commit, including failure reason when no site exists. Join existing studio_package, studio_placements and studio_operations. Keep default plot small. No second placement algorithm.
3. Use a disposable asymmetric courtyard and dense control at four turns. Include far bay beyond 24 and dimension above six. Verify preview, cancel without mutation, commit, reopen, door approach, road connection, GLB and sign orientation. Player must see blocked frontage and revise before spending. Check courtyard stays usable at play zoom. Report manual checks separately. Keep staged idle and brownout distinct from real dispatch.

## C · PG-20 · grid owner review

Same dump reports 9/9 MW served at all five samples, yet materials_import_terminal at (3384, 3312) has zero attachment nodes and connected=false. Samples are S1Build, S5Strike, S2Impound, S4Operate, S5Strike in tick order. Preserve repeated stages. Check clock and scenario transitions before interpreting this sequence. No P4AiRecover sample exists here.

1. Trace src/infrastructure/utility/building_attach.rs, src/construction/power_lines/hookup.rs and src/ai/faction/power.rs. Verify terminal ownership, eligibility, demand, nearest node, voltage, margin, 1 m pass-by and pending construction. Establish whether this fixture expects service before classifying a fault.
2. Proposed debug worker owns src/dev/sim_run_dump_power.rs. Join candidate buildings to loads by stable identity at each sampled tick. Show eligible, attached, energized, shed, unserved and unknown counts, requested/served MW, node, island, switch owner, pending age and rejection reason where available. Separate disconnected eligible demand from the existing dispatch denominator. Test full dispatch with an omitted eligible terminal, intentional idle and a temporary trip.
3. Keep publish_power_attach_book_system sole writer. Apply adopted MV route for the 17.5 MW terminal only where verified, respecting the 8 MW yard allowance. Preserve shared feeders, player opens and reservations. One pending request until fresh service and load evidence. No global snap relaxation. Check that a player-open feeder stays open during AI recovery.
4. Use assets/scenarios/tests/dam_valley_power_town.scenario.ron for R6 then R7. Require P4AiRecover served share strictly above 0.8 before PG-19. Missing stage remains open. SEI-PLOT-POWER checks only the Studio comparison copies.

## Integration and verification

Add compact dashboard rows for worst sustained window, worst stall, first mismatched slot and first disconnected eligible site. Link each to run, tick and source section. Missing legacy fields show unavailable. Test old dumps, missing data and deliberate failures. Preserve existing debug limits of mean ≤22 ms, p95 ≤32 ms, ≤6 hitches/min and ≤1 stall. Report improvement separately from passing.

OPS-WATCH retains a live capture hold pending documented clearance after the Windows freeze. Check memory and swap-chain logs first. Planning needs no game run. After code changes run focused checks from root, one heavy job at a time in background, waiting for completion.

~~~powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- frame_perf:: frame_hitch:: studio_plot:: building_attach:: hookup::
python -m pytest tools/mcp/python/tests/test_game_test_diagnostics.py -q -rs
node tools/validators/ticket_board.mjs
~~~

After clearance use the following smoke commands. Recover original duration and capture flags from the run log before the matched 25-minute comparison. A smoke run cannot close the benchmark.

~~~powershell
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
~~~

One capture per changed batch, maximum three rounds per row. Record DONE, FIX, CHART GAP or PARK with evidence. Revert only the isolated change if it regresses correctness or adds unexplained overhead. Keep unresolved work on the board.

See also [Road Lab expansion](road_lab_scale_v1.md) for traffic load, route disruption and recovery experiments.

## Execution pass - 2026-12-21

Six bounded low-cost workers used the shared master worktree; no commit or push. Integrator owns dump/scorer wiring and the board. Existing unrelated dirty files were not reverted.

| Track | Result | Remaining gate |
|---|---|---|
| a-perf | Last detector → sampler → SimDumpSet trace; debug-only 300-frame windows, 12 retained + worst, partial current window, and 30 preceding samples for worst stall. Total measured wall time remains aligned to hitch counts after 50k retained samples. Dashboard supports old dumps. | Matched live overhead, named owner attribution, renderer/OS logs; no GPU duration inferred. |
| b-python | Explicit expected five slots joined to actual committed site IDs; duplicate, reject, fallback, missing and geometry/revision mismatch separated. Legacy single copy retained; 13 focused tests passed. | Live dump integration; bare linked catalog expects revision 1 if no authored pin is declared. |
| b-plot | Scenario snapshots requested slot, origin, pose, identity and observed site ID; dump emits `studio_plot_placements`. Dense and asymmetric courtyard four-turn tests plus occupied-slot rejection. | Exact funnel rejection reason unavailable; no-site generic outcome. Preview/cancel and far-bay live visual parity outstanding. |
| c-grid | Site 5 owner 1, operational 17.5 MW terminal; no attached node/island, served zero across all five samples. Nearest isolated hydro 2479.05 m, nearest coal-grid HV 2747.09 m. 9/9 MW dispatch omitted it; no 1 m pass-by. | PG-20-EVIDENCE, pending hookup status unknown and no P4 sample. Adopted MV contract unchanged, no grid production edit. |

OPS memory segment: 735 samples, 14.98–16.16 GB free, mean 15.16 GB, final game working set 1.64 GB/private 2.89 GB. No timeout/0x133 lines in that segment; absence does not establish zero renderer timeouts. CIM denied, heavy job log free=0 unreliable. Live holds persist. Python dashboard legacy/new window smoke passed; Road Lab reporter Node tests 11/11. See board PERF-WINDOWS, PG-20-EVIDENCE, STU-SLOT-PY, STU-SLOT-PLOT for pickup.

Combined wrapped Rust test confirmed 37 passed, zero failed, eight opt-in ignored (2.22 s after build); all 3 frame-performance tests and all 24 Studio plot tests passed, including the real-funnel dense/sparse rotations, rejected slot, and road preview/cancel. See road handoff for command. No actual interactive visual acceptance or matched live probe-overhead result.

## Follow-up — disconnected load evidence (2026-12-21)

PG-20-EVIDENCE reads `PowerFlowBook.buildings` (non-source states), not a second eligibility algorithm. The flow resource already holds disconnected demand, while island dispatch totals omit it. Snapshot now includes all eligible MW/served MW/disconnected MW before row truncation, row completeness, site identity, owner entity, catalog, construction phase, node IDs and known service status. Pending request and intentional idle are unknown: no authoritative surface was found. `PowerProtectionReads` groups only the three protection-domain read resources, reducing both reporters from nine to seven parameters. No grid-planner writer or topology changed.

The Python town table keeps repeated stage names in tick order and shows both denominators. PG-20 recovery now requires eligible served share > 0.8, not island-only dispatch; old P4 without eligible evidence skips. Six Python tests passed, including legacy, 9/9 dispatch vs 9/26.5 eligible (FAIL), full eligible service and missing-row/intent controls. Previous five-stage legacy capture still reads. Rust test fixture added for the actual dump system with the 17.5 MW disconnected terminal; no live capture or repair claim.

Rust verification: actual dump-system disconnected terminal (9/9 dispatch, 9/26.5 eligible), service-status classifier and existing footprint attachment end-to-end fixture all passed; broad regression also passed those three tests. No live capture, no actual terminal hookup or P4 stage.
