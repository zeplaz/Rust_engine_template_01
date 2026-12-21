# Studio verification follow-ups

Integrator review of 1f1bb1ec, 2026-12-19. The table preserves the supplied audit. Its run counts and historical claims remain attributed to that audit. Source inspection confirmed the stale assertion, the three independent limits and the missing scene early exit. Refit stock policy needs tracing through delivery before any change.

## Evidence ledger

For every parent below record revision and dirty scope, exact command and filter, named assertions, pass/fail/skip or ignored counts, reasons and log path. Count overlapping names once. Separate human checks from automated results. Reconcile 3273 passed against the reported 3310 collected using matching revisions and feature sets. Never subtract totals to infer failures.

PK-2 live check blocked before collection. Windows denied access to the Store Python 3.13 executable for `py -3 -m pytest tools/mcp/python/tests/test_studio_live.py -q -rs -p no:cacheprovider`. No skip confirmed. Repeat with an accessible project interpreter. Rust suite not rerun in this planning pass.

## Gap list (one line per gap)

| **Parent** | **Kind** | **Location** | **Gap (expected → actual) · smallest repro** |
| ----------------- | ------------------------------ | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| ART-TILE-LIMIT | **reproduced-defect (run)** | `building_definitions.rs:1749` | test expects `"outside 1..=6"` → panics on `None` · run the focused test |
| ART-TILE-LIMIT | **reproduced-defect** | `studio_estimate.rs:42` | >24 bays accepted → rejected "within 24x24" · load a 28×12 variant |
| ART-TILE-LIMIT | **reproduced-defect** | `design_study.py:158,167,177` | authoring >24 → ValueError · `Study(width=28)` |
| ART-TILE-LIMIT | **reproduced-defect** | `studio_plot.rs:161` | >64 bays (within 4096 budget) → rejected · 65×1 package |
| ART-TILE-LIMIT | missing-evidence | — | ">24 bays, occupied far corner + empty interior, rotate/place/reload" → no named test |
| ART-TILE-LIMIT | missing-evidence | — | "over-budget fails visibly without truncation" → only headless verdict id / ValueError, no UI assertion |
| ART-KIT-EDITOR | missing-evidence | `equipment_variants.py` | "in-place overwrite disabled" → no test (only `publish_problems` invalid-shrink) |
| ART-KIT-EDITOR | missing-evidence | `equipment_variants.py:263` | reopen / `expected_source` guard → no test |
| ART-KIT-EDITOR | missing-evidence | `equipment_variants.py:271` | failed write leaves original intact → no fault injection (success-path only) |
| ACCESS-PROX | count-discrepancy | `build_interaction.rs` | "5 tie-to-network tests" → 5 INPUT-02/centering, 0 authored |
| ACCESS-PROX | count-discrepancy | `checked_site_commit.rs` | "4 tie-to-network tests" → 4 ART-PLACE mask tests, 0 authored |
| ACCESS-PROX | count-discrepancy | `validation.rs` | "10 ACCESS-PROX" → only 4; carries 5 other cards' tests |
| ACCESS-PROX | missing-evidence | — | "preview and commit agree" → structural only, no named test |
| ACCESS-PROX | missing-evidence | — | "after rotation" → no authored tie-to-network rotation test |
| GLB-SPAWN | missing-evidence | `studio_facade.rs:1033` | scale `Vec3::splat(upm)` → never asserted |
| GLB-SPAWN | missing-evidence | `studio_facade.rs:920-992` | single instance after reload (key cache) → never exercised |
| GLB-SPAWN | **reproduced-defect (traced)** | `studio_facade.rs:1024+470` | resolved module + missing GLB → piece vanishes |
| ACCESS-ROAD-WRITE | missing-evidence | `roads/input.rs` | rejection leaves topology unchanged → only preview `Blocked` asserted |
| ACCESS-ROAD-WRITE | missing-evidence | `roads/input.rs` | rejection leaves costs unchanged → no queue/bill assertion |
| ACCESS-ROAD-WRITE | count-discrepancy | `road 142` | card metric → substring spans \~40 modules, double-counts ACCESS-PROX/AI-MASK-PLACE |
| PK-1 | count-discrepancy | `test_study_plan.py` | "process_kits + study_plan 20" → actually 12+20=32; "20"=study_plan alone |
| PK-2 | count-discrepancy | `test_study_equipment.py` | "12 tests" → 21 at HEAD; history 14→15→21, never 12 |
| PK-2 | missing-evidence | `test_studio_live.py:8` | "1 skipped" → candidate `test_workspace_to_cycles` `skipif(APS_TEST_BLENDER!=1)`, unconfirmed (needs `pytest -rs`) |
| PK-3 | missing-evidence | `design_study.py:1060` | reimport (`load_study`) round-trip → only Python mirror, not real save/load |
| PK-3 | missing-evidence | `design_study.py:142-154` | connector `__post_init__` validation branches → untested |
| AI-MASK-PLACE | missing-evidence | `build_commit.rs` | player path → present but outside the 187 filters (count understates) |
| AI-MASK-PLACE | missing-evidence | — | mirrored sparse plan for AI/settlement → only player exercises mirror |
| AI-MASK-PLACE | missing-evidence | `settlement/execute.rs` | rotated courtyard reservation → only turn 0 |
| CAT-9-SIBLING | **feature-absent** | `site_upgrade.rs` | "cancel leaves no charge" → no cancel path, no stock gate on open |
| CAT-9-SIBLING | **feature-absent** | `site_upgrade.rs:563` | "insufficient stock rejected" → works order opens unconditionally |
| CAT-9-SIBLING | missing-evidence | `site_upgrade.rs` | single debit → only `works_runs_skip_what_is_already_asked_for` dedup |
| CAT-9-SIBLING | missing-evidence | `site_upgrade.rs:1057` | retained identity on *successful* refit → only rejection asserts it |
| CAT-9-SIBLING | count-discrepancy | done-log:1050 | "16=13+3" → 12/16 pre-existing CAT-9; no run log |
| ART-SIGN | count-discrepancy | `test_study_wall_finish.py` | "34 passed" → file has 7 `def test_` |
| ART-SIGN | missing-evidence | `studio_facade.rs` | near/far zoom sign behavior → no named test |
| ART-SIGN | missing-evidence | `studio_facade.rs` | mirrored-text readability → placement under mirror tested, orientation not |
| ART-SIGN | overlap | `studio_facade` | "30 tests" also claimed by GLB-SPAWN |
| ART-AUTHOR | missing-evidence (human) | — | 15-destination visual acceptance, DPI/contrast, 1280×720\@150%, far-zoom LOD → no observer/revision/captures (headless Tk 51+282 recorded, deferred) |

## Count reconciliation — the systemic finding

The reported counts are **module/filter totals, not per-card assertions**, and they overlap heavily:

- `studio_facade 30` is claimed by both GLB-SPAWN and ART-SIGN; `studio_package 20` (ART-SIGN) vs `19` (PAR-PKG, at its own commit).
- ACCESS-PROX "19" = `10+5+4` is arithmetically right but only **4** of those tests are actually ACCESS-PROX.
- `road 142` spans \~40 modules and double-counts ACCESS-PROX/AI-MASK-PLACE tests.
- CAT-9-SIBLING "16" = 13+3, but 12/16 are pre-existing CAT-9/powerhouse tests.
- PK-1 "20" and PK-2 "12" are **not reproducible at any committed revision**.
- ART-SIGN "34 passed" vs a 7-test file.

Per the plan's rule ("do not infer visual acceptance from shared playcheck evidence"), none of these counts support per-card acceptance on their own.
