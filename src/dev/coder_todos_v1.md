# Open work board

**Updated:** 2026-11-29 · **Branch:** `master` · **Bevy 0.20**.

This is the one list of open work. Each item links the plan that owns it; the plan has the detail.
How to check a run: [`AGENTS.md`](../../AGENTS.md) "Review path" (`sim_run_dump.json` → `tools/sim_review/score_dump.py`).
The old board (Bevy 0.19, witness JSONs, `cargo orchestrate`) is archived at
[`archive/closed_programs/coder_todos_v1_2026-07.md`](archive/closed_programs/coder_todos_v1_2026-07.md); its open rows were
either closed below or retired with the witness system.

---

**Parallel packets (2026-11-27):** [`parallel_board_packets_v1.md`](parallel_board_packets_v1.md) — F7/F8 · roads · dam DF-3/10 · RND-02/12 · small open · OCC Phased.

## Open

### 0a. Corridor link intent — [`plan_corridor_link_intent_v1.md`](plan_corridor_link_intent_v1.md) (**ADOPTED** · residual on §4 DF-10)

Stop silent partial roads. Grade **Blocked** stays hard; own **link intent → gap report → retry assist → rebuild on loss** so players/AI/scenarios get continuous links after build, blast, and flood — not hand-nudged RON waypoints.

| Phase | Who | Note |
|:---|:---|:---|
| **L0** Gap dump + unit (partial commit → gaps[]) | coder | **DONE** — `corridor_link` + dump `corridor_links` |
| **L1** `CorridorLinkBook` + retry loop; AI `PaveLeg`/`RailLink` via intent | coder | **DONE** — AI writes `CorridorLinkRequest` |
| **L2** Player sheet/tray: gap reason + retry | designer + coder | **DONE** — Link gaps row + Retry link |
| **L3** Re-arm intent on segment/bridge/rubble loss | coder | **DONE** — `rearm_corridor_links_on_loss_system` |
| **L4** Scenario `LinkCorridor` for DamFlood HQ→dam | coder | **DONE** — DF uses LinkCorridor gravel/rail |
| Live dam playcheck proof (`corridor_links.connected`) | coder / operator | **DONE** 11-30 — tip = closest-to-goal inside HQ→dam band (east terrace no longer steals); dump tick≈4478: gravel+rail **connected** (open=0 failed=0), `leg_road_share`≈0.14 mid-run. Full DF S2–S8 still needs longer `--scene dam` for DF-10 |

### 0. Fire mission control — [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) (Phase 0–7 A–F SHIPPED · residual)

| Item | Who | Note |
|:---|:---|:---|
| Operator F7/F8 playcheck (storm / override / all domains) | operator | Headless **PASS** (`combat::fire_mission::acceptance::tests::storm_hold_override_and_ron_resume` 11-30); live eye **BLOCKED** (desktop in use / Meet) — rerun `cargo run -p proc_A_dine01 -- --test sandbox --stay-open` on a clear desktop |
| Play UI P1 (strip overflow, fold OBJ into tray, other window drag) | designer / coder | **DONE** 11-28 — drag on logistics/AI/front; Esc closes Fire Control; strip scroll_x; left stack folded; OpsStripOrdersPendingText retired |
| D-7 bridge labour/materials gate (shared with roads B-3) | coder | **DONE** 11-28 — `apply_bridge_repairs_system` waits on open works `delivered_ratio` |
| Fire tray craft + sheet grid ([`plan_fire_tray_style_card_v1.md`](plan_fire_tray_style_card_v1.md)) | designer / coder | **LANDED** 11-29 — hybrid palette, jewels, drag/resize FC, target sheet columns+rules; live F7/F8 craft pass + tray Peek polish still open |
| DamFlood Fire path + logistics visibility | coder | **LANDED** 11-29 — StrikeOrder→FC queue; StandingHaul yard rail; slower build pace; HQ→dam gravel; finish: full `--scene dam` to DF-10 / mid-build dump proof |
| Interchange look polish | designer / coder | Overpass deck shipped; visual refine open |

### 0b. Artist Studio · vehicles + refine — [`plan_artist_studio_vehicle_refine_v1.md`](plan_artist_studio_vehicle_refine_v1.md) (**OPEN** — after §0a L0–L1)

Reuse on-disk fleet art (`civ_truck_01`, `ural_01`, `bus_01`) through Studio → promote → bind logistics trucks; full Studio UX refine.

| Phase | Who | Note |
|:---|:---|:---|
| **V1** Studio vehicle family from existing tilemaps | designer-mcp / coder-mcp | **SPEC-DONE, ART-PARTIAL** 11-30 — `atlas_meta.json` ×3 now carry one lookup set per catalog sheet (civ 4×8, ural 2×8, bus 1×8; per-row `png`), `validate-report atlas_meta_v2` green ×3, all 8 facing cells have real alpha (regen: `python tools/mcp/scripts/gen_vehicle_atlas_meta.py`). **Not done (needs new keyframe art, no Blender here):** ural `full_*` sheets (catalog reuses empty), bus load/night axes (one alpha sheet reused ×4). Do not close V1 until those are rendered or the plan accepts the stand-ins. **Spec pin 11-30:** [`vehicle_family_spec_v1.json`](../../assets/configs/vehicles/vehicle_family_spec_v1.json) (schema `tools/mcp/schemas/vehicle_family_spec_v1.schema.json`) sha256-pins all 9 sheets (no render seed exists for the legacy sheets) and declares every engine reuse stand-in; `tools/mcp/python/tests/test_vehicle_family_spec.py` checks spec ⇄ catalog RON ⇄ atlas_meta ⇄ PNG size/alpha (6/6 pass, run without pytest). civ `night_e16` sheets are on disk but off-catalog. |
| **V2** Bind `truck_view` + vehicle runtime to promoted atlases | coder | **DONE** 11-28 — night lighting from sim day cycle; ural/bus family pick; sheets reuse on-disk |
| **V3** Optional voxel massing proxies for trucks | designer + coder | **DONE** 11-28 — pixel_world skips greybox road trucks when atlas ready (billboards own road fleet) |
| **S1–S2** Artist Studio full refine (vehicle tab, promote gates, dashboards) | designer / designer-mcp | **ROUTE** — Studio vehicle tab / APS UI → @designer-mcp (engine registry polish only) |

### 1. Roads and rail — [`plan_roads_v1.md`](plan_roads_v1.md) (OPEN)

In code: road tiers, congestion (BPR), bridges (type pick, flood scour/collapse, fire, blast), works bills hauled by trucks, grading, line tool, ghosts, merged line panel, panel drag.

**P0 pick:** link intent / gap reconnect → §0a [`plan_corridor_link_intent_v1.md`](plan_corridor_link_intent_v1.md) (not more scenario bend nudges).

| Item | Who | Note |
|:---|:---|:---|
| Hands-on check of the line tool | operator | RMB click vs pan, curves, G assist, T bridge type, ghosts along the line, cursor alignment, merged type list, panel drag, 2D bridge marks, materials row |
| Capture congestion and grading | coder | `road_flow.peak_vc` and grading volume in a dam-scene dump; a narrow road with many trucks |
| Roads: see RD-8 / RD-9 / RD-10 in a real run (AI faction, storm, blasts); overpass deck model; repair with D-7 | coder | RD-2, RD-5, RD-7, RD-9, RD-8, RD-10 done in code (11-25) |
| B-3 bridge repair (with D-7), overpass deck model | coder | **DONE** labour/materials gate on repair drain; overpass deck prior; full rubble D-7 residual deferred |

### 2. Ref-books residual — [`plan_ref_books_defer_unlock_v1.md`](plan_ref_books_defer_unlock_v1.md)

Ledger [`ref_books_index/adoption.tsv`](ref_books_index/adoption.tsv): **126 ADOPTED · 2 PARTIAL · 9 DEFER** (RND-02 ADOPTED 11-30).

| Row | State | Gap |
|:---|:---|:---|
| RND-02 | **ADOPTED** 11-30 | GPU-C.2 veg instance buffer + Core2d draw (`veg_instance_draw.wgsl`, BufferId 18); frustum filter kept; PVS/portals DEFER; eye playcheck residual |
| RND-12 | ADOPTED | full LOD upload → GPU cull compact → expand on culled + `dispatch_workgroups_indirect` (2026-11-28) |
| EXEC-05 | PARTIAL (locked) | attention scaffold is enough; more consumers are their own slices |
| DEFER ×9 | waiting on triggers | LEARN-02, TAC-10, RND-06, RND-07, TAC-14, ANIM-03, PHYS-11, DEC-09, DES-03 |

### 3. Voxel occupation — [`plan_voxel_occupation_v1.md`](plan_voxel_occupation_v1.md)

Review fixes done (save/load, deterministic site pick, witness code removed: CQ-07/20/30). **OCC-P4 = Phased** (2026-11-30): Default stays **off**; opt-in via `RUST_ENGINE_VOXEL_OCCUPATION_COMMIT=1` / `_MIRROR=1`. Flip Default-on (OCC-P5) after one env-on play session is green.

### 4. Dam-flood benchmark — [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md)

DF-1…9 in code. Scenario now: FC strike path, StandingHaul rail shuttle, visible build speed, HQ→dam corridor. **DF-10** (lock baseline v1) blocked on a baseline capture; DF-3 capture Accept open. **Promote before lock:** [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) — hold DF-10 until P1–P3 land with unchanged playcheck scores.

| Item | Who | Note |
|:---|:---|:---|
| Full dam playcheck to S4+ (ticks≥1200, min-secs≥180) | coder | **LANDED** 11-30 long playcheck (~184s, tick≈5258): dam S0/S2–S5/S7/S8 **pass**; stage `S7Collapse`; gravel+rail `connected=2`; residual `trucks_on_road=0`, S9 skip, DF-3 Accept + DF-10 baseline lock |
| DF-3 Accept + DF-10 baseline lock | operator / coder | Capture Accept then freeze baseline v1 — **after** promote P1–P3 |
| Forest fire realism dial (3 moisture plots) | coder | **LANDED** 11-30 — production `moisture_spread_mul` + DamFlood SW plots (dry 0.14 / mod 0.38 / moist 0.55, same Forest, firebreaks). Scenario only lights them; **retune constants after live dam eye**, not RON. Target: dry can run, moderate crawls/starves, moist gutters |
| World-gen shore cliffs / river holes | coder | **LANDED** 11-30 — `apply_water_grid` local incision + bank ramp (was global water-line shelf → cliffs); DamFlood terrace soft ramp. Eye-check generated + dam maps |

### 4a. DamFlood promote — [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) (**OPEN** · P1 next)

Peel gameplay + editor APIs out of `scenario/dam_flood/` (smell test 1). Accept per phase: lib tests + `playcheck.py --scene dam` matrix unchanged.

| Phase | Who | Note |
|:---|:---|:---|
| **P1** authority leaks | coder | `LocalPlayerOwner`; delete `DamControlIntent` → `DamControlRequest`; span placement; catalog archetype; `nearest_dry_tile` → water; `MarkStage` + RON |
| **P2** terrain stamp | coder | `TerrainStampRequest` + `TerrainEdited`; valley becomes a stamp |
| **P3** scenario map file | coder | `ScenarioMapV1`; `--scenario`; harness seeding out of `test_harness` |
| **P4** domain surfaces | coder | cooling intakes from defs; `StandCensus`; gauge surge flag |

### 5. Smaller open items

| Item | Plan | Note |
|:---|:---|:---|
| Snapshots record `placement_rule_id` per module (APS-GRAM-P3-002) | [`plan_aps_grammar_evolution_v1.md`](plan_aps_grammar_evolution_v1.md) | **DONE** 11-28 — MCP + Rust `AssemblyModulePlacement.placement_rule_id` |
| Split `tile_world_fallback.rs` (RPC-3-001) | [`plan_render_production_cleanup_v1.md`](plan_render_production_cleanup_v1.md) | **DONE** 11-28 — atlas + minimap modules split out; residual raster core stays |
| Warehouse v2 burn frames 5–8; PT-6 playtest | [`plan_procedural_building_tiles_production_v1.md`](plan_procedural_building_tiles_production_v1.md) | **BLOCKED (spec landed 11-30)** — disk truth: v2 atlas has **no** `burning_*` lookups (staging holds only `burning_00` at 4 facings) and its batch is `rejected_headless_procedural`, yet `_tile_atlas_index.ron` row `warehouse_industrial_west_v2` is `ship_allowed: true`. Compliant spec: [`tile_batch_warehouse_industrial_west_v2_full_v1.json`](../../tools/mcp/schemas/examples/tile_batch_warehouse_industrial_west_v2_full_v1.json) (128 stills, waves W0/W1/W2, `validate-report tile_batch` green). Needs: Blender + operator keyframe stills, coder-mcp fixes (bake matrix over-expands 576→128; packer is 24-cell only), operator call on the index row. **More blockers found 11-30 (route @coder / @coder-mcp):** (1) engine: `VisualState::from_resolved` sets `frame = animation_frame`, but atlases key burn frames as `burning_NN` @ frame 0 → `resolve_visual_state_uv` misses for frames ≥1 and the stamp is skipped (affects rowhouse + warehouse; fix = look up frame 0 for fire keys); (2) `expand_bake_matrix` overwrites `fire_frame` with the loop frame, so burn keys do not differ in the bake; (3) `_required_lookup_keys` stays in 24-cell mode while visual_config has `minimum_g4_*`, so the 128-cell gate is not enforced; (4) `utils/keyframe_render.py` is 0 bytes since `88fc0420` (5654 B at `a01c9dbf`) — the manual `keyframe_manual` G4 path has no exporter; (5) headless `blender_exe` unset (`config.defaults.json`), `node` absent so `driver.mjs` cannot run. Guard: `test_warehouse_v2_full_spec.py` (7/7). Board "frames 5–8" = `burning_04..07`, but all 8 keys are needed or the resolver clamps to `clean_day`. |

### 6. Parked (needs a decision or an outside trigger)

| Item | Waiting on |
|:---|:---|
| Voxel occupation Default-on (OCC-P5) | Phased decided; one env-on playcheck then flip Default |
| Who sets faction alliances in play (`FactionStanceBook`) — live pairs stay Neutral | operator decision; town growth plan leaves it open |
| Shopfront / bunker production tile art (only archived greybox exists) | operator: build or drop from scope |
| Fire `smoke_volume` | ES-4 (GPU stubs plan deferred it honestly) |
| RGR-V2-001 raster migration, Material2d VFX port | operator call on view-projection raster migration |
| BQ-Q2 screenshot QC | operator |
| DR-CITY-C6-BSN | BSN charter after C6 visual |

---

## Closed recently (do not re-pick)

| What | Where |
|:---|:---|
| CI green: `-D warnings` clean, lib tests 18 → 0 failed, Python steps fixed (jsonschema, `repo_root()` fallback) | [`plan_ci_test_triage_v1.md`](plan_ci_test_triage_v1.md) · `476ac36d`, `5d0263f2`, `cad07f75`, `d11695fe` |
| Cursor-wave cleanup 70/70 (CQ-78/79/84 on 11-24) | [`plan_cleanup_cursor_wave_v1.md`](plan_cleanup_cursor_wave_v1.md) |
| Bevy 0.20 migration incl. the M0 lib-test defer log | [`plan_bevy_020_migration_v1.md`](plan_bevy_020_migration_v1.md) · [`mig_bevy_020_m0_test_defer.md`](mig_bevy_020_m0_test_defer.md) |
| GPU stubs kill A–D, mips, array, cull | [`plan_gpu_stubs_kill_v1.md`](plan_gpu_stubs_kill_v1.md) |
| VSS-001, Artist Studio expansion (P0–P4), town growth — checked against code, closed | the three plans' status lines |
| Fire mission Phase 7 lanes A–F (weather, runtime, airbase, UX, roads enqueue, acceptance) | [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) · `b2dab8dc`…`20b1339e` |
| Nov 16 review re-grades: TAC-03 dense heat GPU, MOVE-05 formation members, MOVE-10 wildlife, TAC-05 fort, PCG-07 settlement roads, NAV-13 route cost | cleanup CQ-50/51/52/53/54/57g/58 · `adoption.tsv` |

## Retired with the witness system

RTT-C-001..003, DR-RTT-VR16 and PERF-INSTR-VFX-002 were "refresh a live JSON" tasks. There are no witness gates now; a
display check is a normal playcheck (`python tools/sim_review/playcheck.py`).
