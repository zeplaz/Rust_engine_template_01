# Big test round · 2026-12-18

Nothing below has been compiled or run. This round is the first check of all uncommitted work. Order: compile, focused Rust tests, Python tests, scenario and playcheck, save and reload, board validation. Record each failure against the named ticket. Do not mark anything DONE without the evidence listed here.

All commands run from the repository root through the heavy wrapper. Run one heavy job at a time.

## 1 · Inventory of uncommitted work

`git status --short` lists 231 paths: 49 modified building configs and about 182 other modified or untracked paths. Areas below cover every path. Areas with no dated source in the handoff or commit log are marked "earlier, unverified". Ticket column says "TBD" where no ticket was named. Confirm tickets on the board.

### A · PK-7 refinery and equipment

| Paths | Ticket | Check |
|---|---|---|
| `src/economy/refinery_forecast.rs`, `refinery_operation.rs`, `petroleum_inventory.rs` (new) | PK-7 | Focused tests in section 3 |
| `src/gui/hud/refinery_ops_card.rs` (new) | PK-7 | `gui::hud::refinery_ops_card` |
| `tools/mcp/python/rust_engine_mcp/refinery_model.py` (new) | PK-7 | `test_refinery_acceptance.py` |
| `tools/mcp/art_pipeline_suite/refinery_planner.py` (new) | PK-7 | `test_study_operations_refinery.py` |
| `tools/mcp/python/tests/test_refinery_acceptance.py` (new) | PK-7 | pytest, section 4 |
| `tools/mcp/python/tests/fixtures/refinery_forecast_cases.json`, `par0_refinery_v1.json` (new) | PK-7 | pytest, section 4 |
| `assets/configs/refinery_scenarios.ron` (new) | PK-7 | Scenario in section 5 |
| `assets/scenarios/tests/refinery_outage.scenario.ron` (new) | PK-7 | Scenario in section 5 |
| `assets/configs/buildings/industrial_fuel_refinery.json` (modified) | PK-7 | Variant load, section 5 |
| `src/dev/handoff/studio_engine_refinery_v1.md` (new) | PK-7 | Read against the code, section 7 |

### B · Fuel to Diesel, Gasoline and JetFuel migration

| Paths | Ticket | Check |
|---|---|---|
| `src/entities/types/p_enumz.rs` | PK-7 | Full `--lib` (exhaustive matches) |
| `src/economy/resource_flow.rs`, `supply_chain.rs`, `facility_inputs.rs`, `facility_report.rs`, `game_loop_e2e.rs` | PK-7 | `economy::resource_flow`, full `--lib` |
| `src/io/serialization/resource_deserializer.rs` | PK-7 | `io::save`, old save with `Fuel` |
| `assets/configs/industrial_supply_chains.json`, `assets/configs/economy/cargo_kinds_v1.ron`, `assets/configs/production/production_configs.data` | PK-7 | Full `--lib`, section 5 |
| `tools/sim_review/expected/baseline_dam_v1.json` (not in git status, still records `Fuel`) | PK-7 | Re-baseline after the run |

### C · Studio authoring in the engine

| Paths | Ticket | Check |
|---|---|---|
| `src/construction/studio_entrance.rs` (M) | TBD | `construction::` (full `--lib`) |
| `src/render/pixel_world/studio_facade.rs`, `studio_package.rs` (M) | TBD | `render::pixel_world::studio_facade`, `render::pixel_world::studio_package` |
| `src/scenario/studio_plot.rs` (M) | TBD | `scenario::` |
| `assets/staging/assemblies/victorian_4x2_s42_0570.json` (new) | TBD | Staging validator, section 4 |
| `assets/buildings/` (new directory, not inspected here) | TBD | Check contents before the run |
| `.studio_tcl/` (new directory, not inspected here) | TBD | Check contents, decide keep or ignore |

### D · Studio equipment in construction and scenario

| Paths | Ticket | Check |
|---|---|---|
| `src/construction/studio_equipment_state.rs`, `studio_equipment_blast.rs`, `studio_equipment_repair.rs`, `studio_estimate.rs` (new) | TBD | `construction::studio_equipment_state`, `construction::studio_equipment_blast`, `construction::studio_equipment_repair`, `construction::studio_estimate` |
| `src/scenario/equipment_step.rs` (new) | PK-7 | `scenario::equipment_step` |
| `src/dev/sim_run_dump.rs` (M), `src/dev/sim_run_dump_operations.rs` (new) | TBD | Full `--lib`, dump in section 5 |

### E · APS and Studio tools (Python)

| Paths | Ticket | Check |
|---|---|---|
| `tools/mcp/art_pipeline_suite/`: `aps_tooltips.py`, `design_lab.py`, `game_buildings.py`, `plan_canvas.py` (M) | TBD | pytest, section 4 |
| `tools/mcp/art_pipeline_suite/`: `equipment_library.py`, `operations_panel.py`, `refinery_planner.py`, `role_workspace.py`, `studio_landing.py`, `studio_shell.py`, `studio_timing.py`, `study_material_editor.py` (new) | TBD | pytest, section 4 |
| `tools/mcp/python/rust_engine_mcp/`: `design_study.py`, `game_catalog.py`, `game_test.py`, `grammar_facility_brief.py`, `mcp_pwr_nuclear.py`, `mcp_pwr_utility.py`, `process_kits.py`, `studio_promote.py`, `study_equipment.py`, `study_geometry.py`, `study_plan.py` (M) | TBD | pytest, `process_kits` check, section 4 |
| `tools/mcp/python/rust_engine_mcp/`: `equipment_variants.py`, `legacy_plans.py`, `study_equipment_browser.py`, `study_export_extent.py`, `study_instances.py`, `study_materials.py`, `study_operations.py`, `study_role.py`, `study_role_link.py`, `study_wall_finish.py`, `study_wall_pick.py` (new) | TBD | pytest, section 4 |
| `tools/mcp/capture_studio_scaling.py` (new) | TBD | Run only if the capture is needed |

### F · Python tests and fixtures

| Paths | Ticket | Check |
|---|---|---|
| `tools/mcp/python/tests/`: `test_game_buildings.py`, `test_game_test.py` (M) | TBD | pytest |
| `tools/mcp/python/tests/`: `test_design_lab_authoring.py`, `test_kit_studio_metadata.py`, `test_refinery_acceptance.py`, `test_role_workspace_tk.py`, `test_sign_stroke.py`, `test_studio_export_extent.py`, `test_studio_landing.py`, `test_studio_navigation.py`, `test_studio_promote_ui.py`, `test_studio_promotion_gate.py`, `test_studio_shell.py`, `test_study_authoring.py`, `test_study_equipment_browser.py`, `test_study_instances.py`, `test_study_materials.py`, `test_study_operations.py`, `test_study_operations_refinery.py`, `test_study_role.py`, `test_study_role_link.py`, `test_study_wall_finish.py`, `test_study_wall_pick.py`, `test_unit_numbers.py` (new) | TBD | pytest, section 4 |

### G · Construction, sites, ruins and rubble

| Paths | Ticket | Check |
|---|---|---|
| `src/construction/`: `blast.rs`, `build_commit.rs`, `build_interaction.rs`, `build_readability_harness.rs`, `build_toolbox.rs`, `building_catalog.rs`, `building_definitions.rs`, `corridor_tool.rs`, `demolish.rs`, `history.rs`, `mod.rs`, `preview_commit_guard.rs`, `site_stage_tick.rs`, `site_upgrade.rs` (M) | TBD | `construction::` |
| `src/construction/procedural/tests.rs`, `power_lines/grid_builders.rs`, `power_lines/grid_e2e_tests.rs` (M) | TBD | `construction::procedural`, `construction::power_lines` |
| `src/ai/construction/mod.rs` (M) | TBD | Full `--lib` |
| `src/construction/ruin.rs`, `src/render/pixel_world/ruin.rs`, `src/gui/hud/ruin_card.rs` (new) | TBD (earlier, unverified) | `construction::ruin`, full `--lib` |

### H · Strategic sites, settlements and roads (earlier, unverified)

| Paths | Ticket | Check |
|---|---|---|
| `src/strategic/site/components.rs`, `events.rs`, `mod.rs`, `systems.rs` (M) | TBD | Full `--lib` |
| `src/strategic/settlement/execute.rs` (M) | TBD | Full `--lib` |
| `src/infrastructure/road_tier.rs` (M), `assets/config/infrastructure/road_tiers.ron` (M) | TBD | Full `--lib` |

### I · Save overlays

| Paths | Ticket | Check |
|---|---|---|
| `src/io/save/construction_sites_overlay.rs` (M) | TBD | `io::save` |

### J · Logistics and economy

| Paths | Ticket | Check |
|---|---|---|
| `src/economy/logistics/intent_draw.rs`, `orders/cargo_registry.rs`, `orders/construction_demand.rs`, `orders/dam_supply_tests.rs`, `orders/model.rs`, `orders/plant_demand.rs`, `orders/tests.rs` (M) | TBD | `economy::logistics::orders` |
| `src/economy/activation/bridge.rs`, `concrete_batch.rs`, `mod.rs` (M), `src/economy/production_metrics.rs` (new) | TBD | `economy::` (full `--lib`) |
| `src/gui/logistics_orders_panel.rs` (M) | TBD | `gui::` (full `--lib`) |
| Market draw, `MARKET_DRAW_PER_MIN` (placeholder 30) | PK-7 | Tune in section 5 |

### K · Combat and fire control

| Paths | Ticket | Check |
|---|---|---|
| `src/combat/balance.rs`, `personnel_supply.rs`, `supply.rs` (M) | TBD | `combat::supply` |
| `src/combat/drone_missions.rs` (M) | TBD | `combat::drone_missions` |
| `src/combat/fire_mission/book.rs`, `types.rs` (M) | TBD | `combat::fire_mission` |
| `src/gui/fire_control/panel.rs`, `targeting.rs` (M) | TBD | `gui::fire_control` |
| `assets/configs/combat/front_balance_v1.ron` (M) | TBD | Full `--lib`, section 5 |

### L · Production, power and AI faction

| Paths | Ticket | Check |
|---|---|---|
| `src/entities/production/concrete/systems.rs`, `core/manufacturing.rs`, `core/manufacturing_plugin.rs`, `core/mod.rs`, `core/production_utils.rs`, `power/systems.rs` (M) | TBD | Full `--lib` |
| `src/ai/faction/infrastructure.rs`, `mod.rs`, `power.rs` (M) | TBD | Full `--lib` |
| `assets/configs/scenario/faction_start_v1.ron`, `faction_start_dam_valley_v1.ron`, `faction_start_dam_valley_full_v1.ron` (M) | TBD | Scenario load, section 5 |

### M · HUD and GUI

| Paths | Ticket | Check |
|---|---|---|
| `src/gui/hud/mod.rs`, `validation_feedback.rs` (M), `src/gui/in_game_hud.rs` (M) | TBD | `gui::hud::refinery_ops_card`, full `--lib` |

### N · Scenarios, engine harness and dev dump

| Paths | Ticket | Check |
|---|---|---|
| `src/scenario/mod.rs`, `scenario_map.rs`, `scenario_runner.rs`, `scenario_steps.rs`, `script_host.rs` (M) | TBD | `scenario::` |
| `src/engine/test_harness.rs`, `src/dev/mod.rs` (M) | TBD | Full `--lib` |

### O · Render pixel_world (other)

| Paths | Ticket | Check |
|---|---|---|
| `src/render/pixel_world/yards.rs` (M) | TBD | `render::pixel_world` |

### P · Ecology (earlier, unverified)

| Paths | Ticket | Check |
|---|---|---|
| `src/systems/ecology/landscape_grammar_lg2.rs` (M) | TBD | Full `--lib` |

### Q · Building config JSON

| Paths | Ticket | Check |
|---|---|---|
| `assets/configs/buildings/*.json` (49 files, modified) | TBD | `process_kits` check, section 4; scenario load, section 5 |
| `assets/configs/buildings/_legacy_plans.json` (new) | TBD | `legacy_plans.py` pytest |

### R · Sim review charts (earlier, unverified)

| Paths | Ticket | Check |
|---|---|---|
| `tools/sim_review/chain_charts.py`, `construction_chart.py` (M) | TBD | Optional chart run |
| `tools/sim_review/artist_chart_study.py`, `src/dev/artist_chart_study.png` (new) | TBD | Optional chart run |

### S · Docs and plans

| Paths | Ticket | Check |
|---|---|---|
| `src/dev/codebase_index_v1.md`, `coder_todos_v1.md`, `keyword_index_v1.md`, `plan_studio_process_kits_v1.md`, `src/dev/handoff/README.md` (M) | TBD | Board validation, section 7 |
| `src/dev/plan_artist_charts_v2.md`, `plan_artist_parity_v2.md`, `plan_artist_review_v2.md`, `plan_artist_workflow_v2.md` (new, earlier, unverified) | TBD | Read only |
| `src/dev/handoff/artist_v2_coverage.md`, `artist_v2_handoff.md` (new, earlier, unverified) | TBD | Read only |

## 2 · Compile

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01
```

Expected first-run breakages to look for:

- Exhaustive matches on `ResourceType` and `OperatingState` after the Fuel split.
- `AddTarget` constructors.
- `EquipmentRow` and `PlacedPiece` struct literals.
- `estimate()` callers.
- System parameter counts over 8 (see the narrow systems rule in AGENTS.md).
- `Message` derive and registration.

Read the structured validation report first. Open raw output only if the report is not enough.

## 3 · Focused Rust tests

Run one filter per command. Each line below is one job.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::studio_equipment_state
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::studio_equipment_blast
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::studio_equipment_repair
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::studio_estimate
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib economy::refinery_forecast
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib economy::refinery_operation
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib economy::resource_flow
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib economy::logistics::orders
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::supply
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::drone_missions
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib scenario::equipment_step
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib gui::hud::refinery_ops_card
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib gui::fire_control
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib render::pixel_world::studio_package
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib render::pixel_world::studio_facade
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib io::save
```

Then the full library run:

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib
```

## 4 · Python

Full suite:

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests -q
```

New or changed files to watch in the output:

- `test_study_instances.py`
- `test_refinery_acceptance.py`
- `test_study_operations_refinery.py`
- `test_study_role_link.py`
- `test_unit_numbers.py`
- `fixtures/refinery_forecast_cases.json`

Process kit check. Without `--write` the command only reports problems (expect `0 problems`).

```powershell
Set-Location tools/mcp/python
powershell -NoProfile -File ../../heavy.ps1 python -m rust_engine_mcp.process_kits
```

Return to the repository root after this step.

## 5 · Play checks (PK-7 reference)

Scenario: `assets/scenarios/tests/refinery_outage.scenario.ron`. Variant: `industrial_fuel_refinery.pk7_twin_hc` in `assets/buildings/studio/`. `playcheck.py --scenario <path>` passes the scenario through to the engine.

Steps and what to observe:

1. Variant loads. One "no thumbnail" warning is expected (the test variant ships no PNG); any other loader error is a failure.
2. Take eq006 offline. Hydrocracking stays live through eq007. Shares do not change. Capacity drops.
3. Take eq007 offline. Diesel and JetFuel shares drop.
4. Repair both. Capacity and shares are restored.
5. Plant card: feed selector, isolate and restore, repair job lines, offline preview, Isolated label. Foreign sites are read-only.
6. Fire control: aim snaps to a foreign unit, never to own sites. "Aim at area" clears the snap.
7. Depot market draw keeps the refinery from idling at the 200 cap. `MARKET_DRAW_PER_MIN = 30` is a placeholder. Tune it and record the value.
8. Recon fronts draw JetFuel. A drone sortie consumes 1.
9. A repair job publishes Steel and Machinery demand. Confirm the delivered stock reaches the site's `ResourceFlowNode`.
10. Old save containing `Fuel` loads as Diesel.
11. Save and reload keep equipment health, isolation and refinery feed. Repair jobs are dropped by design.

Playcheck, reference scenario first, then the Studio scene:

```powershell
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scenario assets/scenarios/tests/refinery_outage.scenario.ron
```

```powershell
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

Then score the dump only if the playcheck did not do it:

```powershell
python tools/sim_review/score_dump.py
```

Keep dumps and charts out of routine context. Do not poll or kill `proc_A_dine01.exe`.

## 6 · Known gaps to confirm or ticket

- Blast bay mapping assumes rear pad 0. Verify on rotated and mirrored sites.
- No viewer-scoped visibility. Aim snap works on any foreign site.
- Sites without `LogisticsOrderSiteId` never request repair materials.
- `tools/sim_review/expected/baseline_dam_v1.json` still records `Fuel`. Re-baseline after the run.
- Sorties are not gated on JetFuel yet. Gasoline has only the market sink.
- Repair jobs are not saved.
- Construction calibration (handoff section 6) is not started.

## 7 · Close-out

```powershell
node tools/validators/ticket_board.mjs
```

Update PK-7 and related cards with the evidence from sections 2 to 5. Move nothing to DONE without that evidence. Record each failure against its ticket. Leave incomplete work on the board.

## Results (2026-12-18)

- `cargo check`: clean. `cargo test --lib`: 3207 passed, 1 intermittent failure (`combat::formation::tests::fortify_order_digs_in_over_time_and_queues_construction_rows`: the Fortify order is dropped in about half of the parallel runs and passes alone; cause not found, combat order code unchanged in this round; adding `execute_deployment_orders_system.after(derive_theaters_system)` makes 108 Update cycles, so it was reverted).
- Python: 834 passed, 3 skipped. `process_kits` check: 0 problems.
- Refinery outage now runs on the Studio test plot, not the big world: `python tools/sim_review/refinery_outage_plot.py --run`. The study is the artist's Fuel-refinery project (`game_test.refinery_outage_study`) widened east by a 9-bay yard strip with hydrocrackers eq011 and eq012. Per-stage shares (`operations_stages` in the dump), in permille Diesel/Gasoline/JetFuel/Residue: baseline 349/316/169/166; eq011 offline 349/316/169/166; eq011 and eq012 offline 250/300/120/330; repaired 349/316/169/166. No panics.
- Fixed during the round: Update cycle manufacturing → freight → facility inputs (manufacturing reads last tick's input factor); `--scenario` loads non-dam files on the Visual world and on the Studio plot (`load_launch_scenario_once`, one-shot latch); scenario steps match pinned profile ids (`scenario_catalog_matches`); plot drafts register their equipment for the linked row (`register_plot_draft_equipment_system`); equipment steps prefer an Operational site that owns the unit; per-stage `operations_stages` dump; facades of designs whose edge tiles are open yard measured by the committed rectangle (`studio_facade.rs`), which had drawn them as plain boxes.
- `--scene studio` without a plot request places nothing; use `game_test.prepare` (the Studio's path) or the runner above.
- Open: building lamps (`power_lights.rs`) still use the tile-extent fit, so open-yard-edge designs miss package lamps. `industrial_fuel_refinery.pk7_twin_hc` is hand-built and fails to load ("incorrect roof row"); re-export it from the Studio. The big-map `refinery_outage.scenario.ron` reaches no power island. Save/reload and old-Fuel-save checks not run yet.
