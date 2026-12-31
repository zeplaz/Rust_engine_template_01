# STU-PASS-RECON: authoring pass plan against the board

Review only. No test or playcheck was run. "Done" means the code was found in this review, and the evidence is what [the plan](../plan_studio_authoring_pass_v1.md) records plus the named test. Python paths are under `tools/mcp/`.

## Name clash to fix first

The plan's **STU-REVIEW** (make export and Test in game agree) is not the board's **STU-REVIEW** (review new vehicle sheets, `sheet_review.py`). The board's STU-FLOW (steps and speed per tab) and STU-EXPORT (export to game load) are also narrower than the plan rows. So "taken over by STU-REVIEW" is not valid for any plan row.

## The four IDs

| ID | Result | Evidence | What is still open |
|---|---|---|---|
| STU-PERF | **Open** | `art_pipeline_suite/studio_timing.py` `measure` records cold open, warm selection and ghost p50/p95, full preview and stale frames, with `--out`. `python/tests/test_studio_shell.py` `test_interaction_cost_harness_records_numbers`. STU-FLOW records open and edit times per tab (2026-12-28) | No timing of generate, texture build, switch/reopen, export or game start. No 8 x 8 / 12 x 12 / 24 x 24 sweep, animation on/off, peak memory or queued work. No budgets set |
| STU-GEN | **Partly done, rest open** | `python/rust_engine_mcp/study_variants.py` `generate_design`, `candidate_diff`; `art_pipeline_suite/design_lab.py` `generate_design` (seed entry, diff, Apply, one undo). Tests `test_generator_keeps_doors_tags_yard_openings_and_locks`, `test_generated_candidate_cancel_then_apply_is_one_undo` | One candidate per seed, no list to select from. The design seed is only `DesignLab.design_seed`; it is not saved with the draft. No recorded house or shop review (the plan's sweep covers refinery, oil well, coal plant, cement kiln, steel mill, warehouse) |
| STU-WORKFLOW | **Taken over by STU-FLOW** (operator pass per tab) | Bay locate (`studio_shell.py` `focus_bay`), unique run folders (`game_test.py` `prepare(isolated=True)`), "Draft changed since this run" (`game_test_panel.py` `GameTestSection.fill`) | No recorded walk from reopen to export for the refinery, the Foundry courtyard and a vehicle. Add those three walks to STU-FLOW's player check |
| STU-FAST | **Partly done; rest moves into STU-PERF** | STU-FAST-PLACEMENT and STU-FAST-EXPORT below. STU-FLOW batched vehicle drawing and cached meshes | Budgets and comparable before/after traces need STU-PERF first |

## Follow-up rows

| Row | Result | Evidence |
|---|---|---|
| STU-REVIEW-BAYS | Done | `game_test.py` `coverage` rows carry `bay`; `read_run` writes "Rejected bay x, y". `test_equipment_review_jumps_to_refused_bay_without_editing` |
| STU-REVIEW-LOADED | Done | `game_test.py` `read_run` "Process equipment": exported, rejected, loaded, skipped. `test_isolated_game_review_reports_refused_equipment_and_rejects_changed_package` |
| STU-REVIEW-PARTIAL | Done | `game_test_panel.py` completion status counts "partly". `test_design_lab_walk.py` asserts "1 partly" |
| STU-REVIEW-COMPLETE | Done | `study_plan.py` passes exported rows to `study_equipment.summary(rows=...)`. Same test as LOADED asserts nothing is "present" |
| STU-REVIEW-IDENTITY | Done | `game_test.py` `prepare` stores `package_hash`; `read_run` reports "Run mismatch" on a changed package or a wrong scene. Same test |
| STU-WORKFLOW-LOCATE | Done | `game_test_panel.py` `show_bay` to `studio_shell.py` `focus_bay`. `test_equipment_review_jumps_to_refused_bay_without_editing` |
| STU-WORKFLOW-EVIDENCE | Done | `game_test.py` `run_dir` plus `tempfile.mkdtemp` in `prepare`. Same test as LOADED asserts two different folders |
| STU-FAST-EXPORT | Done | `study_plan.py` calls `study_equipment.review` once and passes `problems=` to `export_rows` and `export_outlets` |
| STU-FAST-PLACEMENT | Done | `study_equipment.py` `PlacementLayout`, used by `study_variants.py` `_place_units`. Plan records median 260 to 4.7 ms at 8 x 8 (not re-measured) |
| STU-GEN-COMPACT | Done | `generate_design` retries largest first, adds a yard row, then `_fit_required`. Plan records 6 to 0 incomplete of 20 seeds (not re-run) |

Batch evidence files exist: `debug_runs/rounds/20261217_210117_debug_*.json` and `..._211213_debug_*.json` (contents not rescored).

`LOG-HUD-TOGGLE` and `LOG-HUD-LAYOUT` are not Studio IDs. The board already carries them as transferred checks.

## Proposed cards

**STU-PERF** (track B): time the Studio and set budgets; includes the rest of STU-FAST.
Extend `studio_timing.measure` with generate, texture, switch/reopen, export and game start at 8 x 8, 12 x 12, 24 x 24, animation on and off, with peak memory. Save one report, set budgets, then fix only what misses them, with a before/after pair. Smallest test: `measure` returns every named field on a small run.

**STU-GEN** (track B): selectable candidates and saved provenance.
Show at least three seeds side by side with the diff text; accept one as one undo step; save the design seed in the draft; record a house and a shop review. Smallest test: apply a candidate, save, reopen, the seed is the same and generation repeats it.

## Edits for the integrator

1. Add cards STU-PERF and STU-GEN to the board (Wave 99).
2. STU-FLOW: add "Also checks (from STU-WORKFLOW): reopen to export for the refinery, Foundry courtyard and one vehicle".
3. `keyword_index_v1.md`, the row "Studio authoring pass IDs without cards": remove it.
4. `keyword_index_v1.md`, the row "Studio authoring, generators, workflow and editor performance": tickets become `STU-PERF, STU-GEN, STU-FLOW`.
5. `plan_studio_authoring_pass_v1.md`: rename the plan's STU-REVIEW to STU-TEST-REVIEW, or mark it done by the STU-REVIEW-* rows; mark STU-WORKFLOW as moved to STU-FLOW and STU-FAST as moved to STU-PERF.
6. The board's pickup notes: a search of `coder_todos_v1.md` finds these four IDs only on the STU-PASS-RECON card, so no pickup edit is needed.

## Not covered

The plan's parent STU-REVIEW acceptance (seed, fixture and captured views in one record) was not checked line by line; it is outside the four IDs. Its PK-3 to PK-9 row was not reviewed.
