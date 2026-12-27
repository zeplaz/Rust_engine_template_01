# Grown-pad plant verification and next pickup (2026-12-26)

## Running / queued
- First: aluminum smelter `s1_aluminum_smelter1_grown_pad`, 54 x 29 tiles, predicted 128 x 128 pad, five construction states and one massing reference; fresh debug build started at 17:15:03.
- Sequential remainder: industrial fuel refinery, steel mill, alumina refinery, coal plant, gas turbine, nuclear plant, cement kiln. Prepared from current `plant_plans` and scored individually with fresh isolated artifacts, reusing the build. No production edits until queue completes. Initial build failure blocks the remaining captures.
- Runner: `debug_runs/studio_game_test/grown_pad_queue.py`; results `debug_runs/studio_game_test/grown_pad_queue_results.json`. Inspect placement mismatch, fallback, equipment exported/loaded/rejected, power state and capture for each. Exit 0 alone is not acceptance. Preserve evidence under each run folder.

## Priority quality investigation (QUALITY-COVERAGE-AUDIT)
Baseline from `debug_runs/quality/sweep/index.json` and source inventory, not a coverage percentage:
- 1,361 inventoried Rust files; 1,356 are eligible by source path, 5 outside scope.
- 1,353 lack dedicated registered fuzz harnesses; 3 registered targets passed (`bays.rs`, `supply_chain_role.rs`, `finish_response.rs`). 931 of the missing files had local `#[test]` or `#[cfg(test)]` markers; 422 did not. This is a lexical signal, not execution or line coverage, and misses integration/shared tests.
- 1,356 full-file mutation checkpoints pending; no full-file result yet. The six existing isolated role mutations are a separate probe. 74 prompt-only preparations; no LLVM coverage supplied.
- Largest missing registration groups: GUI 210, render 181, construction 168, systems 144, strategic 92, economy 79, terrain 73, combat 63, IO 59, entities 56. Prioritize corruption/authority risks over group size.
- `sweep.mjs` determines eligibility by path and cache key by source + registered harness; files with no registry entry are missing even with ordinary tests. `QUALITY_COVERAGE` is optional. This is why the numbers cannot be used as uncovered-line or failed-test metrics.

### Risk-ranked pickup
1. Save/import and untrusted package boundaries (`src/io/save`, `crates/studio_package`): round-trip, malformed/truncated input, dimension and bounds, duplicate identities, rejected data without partial mutation.
2. Construction and Studio parity: mask/rotation, pad growth, feed clearance, placement identity, reservation conflicts, failed placement atomicity.
3. Power grid/transport: conservation, disconnected service, route continuity, reservation/assignment identity and recovery.
4. Economy: resource balance, production input/output and capacity, non-negative stock, clock partition invariance.
5. Presentation adapters: only where meaningful invariants exist; don't invent per-file fuzz tests for declarative or wiring-only code.

## Order after captures
1. PG-20 recovery owner remains first engine-contract priority; do not bypass its evidence gate.
2. QUALITY-COVERAGE-AUDIT: reconcile first ten contracts against real assertions/coverage. QUALITY-HARNESS-PILOT then QUALITY-MUTATION-PILOT are dependency-gated; run one small mutation file only after baseline harness evidence.
3. SCALE-KITS and STUDIO-LOOK: use the eight isolated plot findings; fix actual fallback, equipment and appearance gaps, then re-evaluate SCALE-PLANTS and SCALE-BATCH gates. Do not repeat identical captures.
4. ROADLAB-ROUTE-PERF / ROADLAB-ALLOC-PERF: review evidence read-only; ROAD-GAME-LAB fixes only when a reproducible failure exists.
5. KIT-FAMILIES and MACH-ART are independent scoped C tickets when owners are clear. KIT-NUMBERS and ALU-CHAIN remain Astra decisions, not delegated implementation.

The post-plot queue records the quality tooling test, bounded prompt preparation and validator shortlist. Subsequent semantic harness/engine edits need review of those results; no automatic generated Rust execution.

### Initial live results
- Smelter and fuel refinery: each 5/5 placement identities matched; 23/23 and 32/32 equipment loaded; served copy powered. Both report tallest engine column 1 vs expected 2 and 3 floors respectively. Brownout reports unpowered; refinery feed initialization warning (1200 steps); missing pre-existing refinery variant manifest/thumbnail warnings. Keep STUDIO-LOOK / SCALE-PLANTS open pending remaining captures and height/parity diagnosis.
- Post-plot runner: debug_runs/studio_game_test/after_grown_pad_quality.ps1 (waits for all eight result rows; quality tooling tests, three bounded IO prompt preparations, shortlist; no heavy work if queue incomplete).

### Completed initial batch and repair follow-up
- Eight runs returned exit 0, 40/40 slot identities and 134/134 equipment loaded. Five consumer served copies powered; steel alone showed a short/brownout. Three generators reported no consumer lamp. Four consumers shed/unpowered in the brownout slot. Feed-start timeout warnings remain on multiple plants; trace with PLOT-FEED-STATUS, not a forced visual state.
- Height false failure diagnosed: `voxel_massing::massing_floors_for_zoom` deliberately collapses to one below 24 px/tile; smelter capture is 5.3 px/tile. Existing report is rescored separately in `debug_runs/studio_game_test/grown_pad_rescored.json`: height missing pre-LOD evidence, not a pass or failure. Added source counters and corrected scoring; focused Python 31 passed. A wrapped Rust test and fresh representative capture are running via `plot_lod_followup.py`; results `plot_lod_followup_result.json` when finished. Actual rendered package height remains unmeasured.
- Incomplete twin hydrocracker variant: `rev_1` contains only `sim_profile.json`, no manifest, thumbnail missing. PLOT-VARIANT-ASSETS requires proper Studio republish/recovery (not a fabricated manifest).
- PQI tooling `tools/quality/pqi.mjs`, `pqi.test.mjs`: 3/3 tests pass; existing quality tests 15/15; three IO prompts prepared. Report `debug_runs/quality/pqi.json`. Current registered harnesses 3/1356 (0.22%), all three passing, isolated role mutation probe 6/6, no full-file mutation or LLVM coverage evidence. Zero new blocking duplicates, five Python parse skips. `cargo llvm-cov` and `cargo mutants` absent; install them once heavy work is idle, then run scoped measurements. Full PQI remains unrated; no invented composite.
