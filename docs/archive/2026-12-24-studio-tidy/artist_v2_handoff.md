# Artist v2 handoff | 18 December 2026

Code work for [review](../../../src/dev/plan_artist_review_v2.md), [workflow](../../../src/dev/plan_artist_workflow_v2.md) and [parity](../../../src/dev/plan_artist_parity_v2.md). Point-by-point coverage: [artist_v2_coverage.md](artist_v2_coverage.md). Nothing committed. No playcheck run.

## Landed (uncommitted)
- **A Studio geometry/targeting:** separate Resize/Generate commands, buffered dimensions, `lot_clips`/`crop_lot`, `Study.locks`, generator added/removed/blocked review, Shift paint-through, `yard_contours`, `orphaned_walls`. Tests `test_study_authoring.py`, `test_design_lab_authoring.py`.
- **B1 shell:** `studio_shell.py` (layout regions, inspector, status line, collapse, contrast), `studio_timing.py` (selection p95 4.0 ms, ghost p95 8.3 ms, preview p95 75 ms, 0 stale frames). Tests `test_studio_shell.py`.
- **B2 workspaces:** `role_workspace.py`, `operations_panel.py`, `equipment_library.py`, `study_material_editor.py`; model `study_role_link.py`, `study_equipment_browser.py`, `study_instances.py`, `study_materials.py`, `study_operations.py`. 34 new tests.
- **B3 destinations:** `studio_landing.py` + `land`/`landing_value`/`end_landing` on the 15 tools panels. `test_studio_landing.py` 19 passed. Light theme `COLOR_WARN` darkened to #865800 (4.5:1).
- **C export:** `study_export_extent.py` (canonical extent padded at rear, limits with stable ids, Studio-only gate, `compatible_copy`), `game_test.par0_refinery_study`, fixture `tools/mcp/python/tests/fixtures/par0_refinery_v1.json`.
- **G/D Rust:** shared `placement_tiles` + `resolve_commit_footprint` for player/AI/scenario; mismatch rejects with coordinates; exact occupy/release; hollow save/reload with pinned revision; studio_plot uses the variant mask; undo keeps revision; equipment rows checked in `studio_entrance.rs` (bad row skipped with preview warning per PK-0); rear padding in `local_point`; plant card affected-area line. Last wrapped run 281 passed, 0 failed; `cargo check` clean.

## Remaining (next session)
1. Done 12-18: `DesignLab.accept_landing` (apply-to-copy makes a new draft; payload on `lab.landing_copy`), button `highlightbackground=CONTROL_EDGE`, status padx 16. Test in `test_role_workspace_tk.py` (6 passed).
2. Integration hooks: persistent `PlanCanvas.highlight_cells(cells)` used by `role_workspace.show_in_plan`; wall pick in Materials plan/draft → `study_materials.wall_at` → `open_editor(..., face=key)`; promote button honours `lab.export_gate`.
3. Pass S: automated refinery acceptance scenario ([steps 1–6](../../../src/dev/plan_artist_review_v2.md#one-acceptance-scenario)) as tests.
4. One combined round: `python -m pytest tests -q -p no:cacheprovider` in `tools/mcp/python` (APS style tests included after the warn colour change) and wrapped `cargo test -p proc_A_dine01 --lib -- studio footprint placement_tiles building_definitions preview_commit_guard pixel_world:: demolish studio_plot plant_info site::validation`, then the studio playcheck from the cards.
5. Known not done: kit clearance/keep-out data, capacity and attachments in kit data, far-zoom LOD collapse, fire/flood damage cause, freehand sign drawing, 125%/150% scaling captures.
6. Board: add evidence to ART-AUTHOR/ART-PLACE/PK-5/PAR-0, module map rows for the new modules, keyword index row. Decision cards added: ART-CELL-ROUND, ART-WALL-READ, ART-DMG-TIER, ART-OPS-LIMIT, ART-TILE-LIMIT; refit note on CAT-9; charts stay deferred in the review plan.
