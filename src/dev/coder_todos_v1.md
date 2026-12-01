# Open work board

**Updated:** 2026-11-30 (program sequence) · **Branch:** `master` · **Bevy 0.20**.

This is the one list of open work. Each item links the plan that owns it; the plan has the detail.
How to check a run: [`AGENTS.md`](../../AGENTS.md) "Review path" (`sim_run_dump.json` → `tools/sim_review/score_dump.py`).
The old board (Bevy 0.19, witness JSONs, `cargo orchestrate`) is archived at
[`archive/closed_programs/coder_todos_v1_2026-07.md`](../../docs/archive/2026-11-repo-cleanup/src-dev-archive/closed_programs/coder_todos_v1_2026-07.md); its open rows were
either closed below or retired with the witness system.

---

**How to sequence everything:** [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) — waves W0–W6 + side lanes (operator #1–#39). **Primary:** DamFlood P# (#1–#5). **W6 look+feel** (parallel to W3–W5): #38 junctions → #37 power → #39 military → #36 voxel; VD-0 (#36.0) is a W0 bug. Archive remaps: transformer strikes → PG-6 · flood force → VD-4 · minimap force markers → MP-7.
**Parallel packets (legacy):** [`parallel_board_packets_v1.md`](parallel_board_packets_v1.md).

## NOW (primary — do in order)

| # | Item | Plan | Note |
|:---|:---|:---|:---|
| 1 | DamFlood P1 playcheck score lock | [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) | **ACCEPT** 11-30 — S0/S2–S5/S7/S8; fire residual cleared later for DF-10 |
| 2 | DamFlood P2 terrain stamp | same | **CODE DONE** — `TerrainStampRequest` + `TerrainEdited`; valley stamp live on Accept run |
| 3 | DamFlood P3 scenario map + `--scenario` | same | **ACCEPT** 11-30 — formations×4; S0/S2–S5/S7/S8 pass (`s7=6.125`); `--scenario` + roads peeled |
| 4 | DamFlood P4 domain surfaces | same | **ACCEPT** 11-30 — same playcheck green; cooling/`StandCensus`/surge/dump live |
| 5 | DF-3 Accept → DF-10 baseline | [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md) | **LOCKED** 11-30 — `baseline_dam_v1.json` + multi N=3; `fire_zone_burnt` pass (mean≈2324); S9 skip honest |
| 6 | Delete fake Stage-7 belief seed | sequence W2 | **DONE** — retired from `OnEnter(Simulation)`; lib proofs keep explicit seed |
| 7 | Delete/replace fake 8×8 FoW/jamming seed | sequence W2 | **DONE** — retired from OnEnter + harness; lib may still call deprecated seed |

**Just closed:** #1 P1 Accept · #6 Stage-7 fake seed · #23 lib tests (`04116736`). Warnings + push (#24) still open.

## NEXT (after W1/W2)

| # | Item | Wave |
|:---|:---|:---|
| 10 | Placement slope + road-access real checks | W3 · **ADOPTED** 11-30 — live grade + road Chebyshev gates; ghost+AI callers |
| 33 | Faction relations R0 — model + seed + save (deletes stance book + "slots 0/1 at war") | W3 · **ADOPTED** 11-30 — `FactionRelationBook` + Hostility from Contest+; stance/legacy_pair deleted; save overlay + seed RON |
| 36.0 | Voxel damage VD-0: destruction mask never cleared (bug) | W0 · [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) · **DONE** 11-30 — clear on commit; cancel skips DESTROYED |
| 38 | Auto junctions (roads/rail/power) + ghost markers + junction look | W6 · **ADOPTED** 12-01 — J-0…J-2/J-4/J-5 live (`plan_joins` + pads + `junction_mul`); J-3 → #37 · J-6 later · [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) |
| 37 | Power grid: one grid, easy placement, pylons/cables, building looks | W6 · **ADOPTED** 12-01 — PG-0…PG-7 · callers: `power_night.rs` publish + `sync_world_map_night_district_marks` + PixelWorld sites · [`plan_power_grid_v2.md`](plan_power_grid_v2.md) |
| 39 | Military presentation: tint, front look, fight feedback, units as vehicles | W6 · **ADOPTED** 12-01 — MP-0…MP-7 · `formation_view` + symbology + combat present · MP-6 ural stand-in until MCP · [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) |
| 36 | Voxel damage — full VD queue (see §3a) | W6 · **IN PROGRESS** 12-01 · VD-0+VD-D1+VD-2 DONE · VD-1 PARKED · next OCC-P5 · [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) |
| 9 | Town growth reacts to player | W3 · **ADOPTED** 12-01 — live overlay metrics + `AutoBuildPolicyBook` drain + Build-tray Approve/Reject/Policy panel; residual: district pressure overlay toggles |
| 8 | Save/Load from play | W3 · **ADOPTED** 12-01 — pause Save flush + Load→`PlayLoadPending` + sites/buffers overlays; factions via existing relations overlay; residual: cold-load chunk spawn when no world yet |
| 11 | Map editor brush + scenario Load/Run/Stop | W4 (needs P2) |

## LATER / SIDE LANES

See sequence plan W5 + side-lane table (#12–#22, #33b–d faction relations R1–R5, #34 smoke columns, #35 street furniture, #25–#31). Do not start L items while NOW #1–#5 are open unless the operator says so.

## Open (detail by program)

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

Review fixes done (save/load, deterministic site pick, witness code removed: CQ-07/20/30). **OCC-P4 = Phased** (2026-11-30): Default stays **off**; opt-in via `RUST_ENGINE_VOXEL_OCCUPATION_COMMIT=1` / `_MIRROR=1`. Flip Default-on (OCC-P5) after one env-on play session is green. **OCC-P5 before VD-3.**

### 3a. Voxel damage queue — [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) (**#36**)

**IN PROGRESS** 12-01. **VD-D1 + VD-2 DONE**; **VD-1 PARKED**; next **OCC-P5 → VD-3**. Blast writer stays `construction/blast.rs`; demolish stays the terminal funnel.

**W6 preferred lane (do this first)**

```text
#38 junctions  →  #37 power grid  →  #39 military presentation
        └─────────── then #36 VD to completion ───────────┘
```

**VD pick order (after the gate; VD-D1 optional anytime)**

```text
[optional VD-D1] → VD-1 eye → VD-2 save (#8 ready)
  → OCC-P5 (#29) → VD-3 partial collapse
  → VD-4 flood force → VD-D2 breach shape → VD-D3 erosion (needs VD-4)
  → VD-5 repair → VD-6 ground read → VD-7 upload budget → VD-8 units/wrecks (#39 couple)
```

| Id | Phase | Size | Deps / gate | Status |
|:---|:---|:---|:---|:---|
| **36.0** | **VD-0** mask lifecycle | S | — | **DONE** 11-30 |
| **36.D1** | **VD-D1** dam/site damage read on cards + event log | S | none (early OK) | **DONE** 12-01 — `damage_read.rs` + dam/site cards + event log |
| **36.1** | **VD-1** eye pass — light every damage path; stills in `debug_runs/` | M | operator eye | **PARKED** |
| **36.2** | **VD-2** save destruction overlays (craters, rubble, integrity, stages, mask) | M | **#8** play save **ADOPTED** | **DONE** 12-01 — `destruction_overlay.rs` |
| **36.3** | **VD-3** physical partial collapse (fire/flood per-column + cascade by span) | M | **OCC-P5 (#29)** first | **QUEUED** |
| **36.4** | **VD-4** flood flow force ½ρv² (= board §5c #12) | M | DamFlood path | **QUEUED** |
| **36.D2** | **VD-D2** dam breach shape (ragged voxel notch, not straight columns) | M | after VD-1 eye preferred | **QUEUED** |
| **36.D3** | **VD-D3** breach erosion under flow (widen notch; re-score DF-10 after) | M | **after VD-4** | **QUEUED** |
| **36.5** | **VD-5** repair + clear-rubble + rebuild | M | logistics trucks | **QUEUED** |
| **36.6** | **VD-6** ground read (crater/rubble tint + movement cost) | S–M | after VD-1 | **QUEUED** |
| **36.7** | **VD-7** destruction-mask upload budget (dirty-rect / Tier 1–3) | M | perf | **QUEUED** |
| **36.8** | **VD-8** units in damage model (cover + wreck shells → #39) | M | couples **#39** | **QUEUED** |

Out of queue (still deferred): PVS/portals, mesh shaders, rigid-body debris, unit SDF shells, screen-space heat distortion.

### 4. Dam-flood benchmark — [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md)

DF-1…9 in code. **DF-10 BASELINE v1 LOCKED** 11-30 (`tools/sim_review/expected/baseline_dam_v1.json`, multi N=3). Promote P1–P4 Accept. S9 skip remains honest (third water×fire zone).

| Item | Who | Note |
|:---|:---|:---|
| Full dam playcheck to S4+ (ticks≥1200, min-secs≥180) | coder | **LANDED** 11-30 long playcheck (~184s, tick≈5258): dam S0/S2–S5/S7/S8 **pass**; stage `S7Collapse`; gravel+rail `connected=2`; residual `trucks_on_road=0`, S9 skip, DF-3 Accept + DF-10 baseline lock |
| DF-3 Accept + DF-10 baseline lock | operator / coder | **LOCKED** 11-30 — `baseline_dam_v1.json` + multi; fire_zone pass |
| Forest fire realism dial (3 moisture plots) | coder | **LANDED** 11-30 — production `moisture_spread_mul` + DamFlood SW plots (dry 0.14 / mod 0.38 / moist 0.55, same Forest, firebreaks). Scenario only lights them; **retune constants after live dam eye**, not RON. Target: dry can run, moderate crawls/starves, moist gutters |
| World-gen shore cliffs / river holes | coder | **LANDED** 11-30 — `apply_water_grid` local incision + bank ramp (was global water-line shelf → cliffs); DamFlood terrace soft ramp. Eye-check generated + dam maps |

### 4a. DamFlood promote — [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) (**P1–P4 ACCEPT** · DF-10 locked)

Peel gameplay + editor APIs out of `scenario/dam_flood/` (smell test 1). Sequence: [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) W1. Accept per phase: lib tests + `playcheck.py --scene dam` matrix unchanged.

| Phase | Who | Note |
|:---|:---|:---|
| **P1** authority leaks | coder | **ACCEPT** 11-30 — S0/S2–S5/S7/S8; strike-serial + mag 8; fire_zone cleared for DF-10 |
| **P2** terrain stamp | coder | **CODE DONE** — `src/terrain/stamp.rs`; valley = stamp; Accept run green on hydro path |
| **P3** scenario map file | coder | `ScenarioMapV1`; `--scenario`; harness seeding out of `test_harness` |
| **P4** domain surfaces | coder | cooling intakes from defs; `StandCensus`; gauge surge flag |

### 5. Smaller open items

| Item | Plan | Note |
|:---|:---|:---|
| Snapshots record `placement_rule_id` per module (APS-GRAM-P3-002) | [`plan_aps_grammar_evolution_v1.md`](plan_aps_grammar_evolution_v1.md) | **DONE** 11-28 — MCP + Rust `AssemblyModulePlacement.placement_rule_id` |
| Split `tile_world_fallback.rs` (RPC-3-001) | [`plan_render_production_cleanup_v1.md`](plan_render_production_cleanup_v1.md) | **DONE** 11-28 — atlas + minimap modules split out; residual raster core stays |
| Warehouse v2 burn frames 5–8; PT-6 playtest | [`plan_procedural_building_tiles_production_v1.md`](plan_procedural_building_tiles_production_v1.md) | **BLOCKED (spec landed 11-30)** — disk truth: v2 atlas has **no** `burning_*` lookups (staging holds only `burning_00` at 4 facings) and its batch is `rejected_headless_procedural`, yet `_tile_atlas_index.ron` row `warehouse_industrial_west_v2` is `ship_allowed: true`. Compliant spec: [`tile_batch_warehouse_industrial_west_v2_full_v1.json`](../../tools/mcp/schemas/examples/tile_batch_warehouse_industrial_west_v2_full_v1.json) (128 stills, waves W0/W1/W2, `validate-report tile_batch` green). Needs: Blender + operator keyframe stills, coder-mcp fixes (bake matrix over-expands 576→128; packer is 24-cell only), operator call on the index row. **More blockers found 11-30 (route @coder / @coder-mcp):** (1) engine: `VisualState::from_resolved` sets `frame = animation_frame`, but atlases key burn frames as `burning_NN` @ frame 0 → `resolve_visual_state_uv` misses for frames ≥1 and the stamp is skipped (affects rowhouse + warehouse; fix = look up frame 0 for fire keys); (2) `expand_bake_matrix` overwrites `fire_frame` with the loop frame, so burn keys do not differ in the bake; (3) `_required_lookup_keys` stays in 24-cell mode while visual_config has `minimum_g4_*`, so the 128-cell gate is not enforced; (4) `utils/keyframe_render.py` is 0 bytes since `88fc0420` (5654 B at `a01c9dbf`) — the manual `keyframe_manual` G4 path has no exporter; (5) headless `blender_exe` unset (`config.defaults.json`), `node` absent so `driver.mjs` cannot run. Guard: `test_warehouse_v2_full_spec.py` (7/7). Board "frames 5–8" = `burning_04..07`, but all 8 keys are needed or the resolver clamps to `clean_day`. |

### 5a. Off-board plans still in `src/dev` — triage (2026-11-30 review)

These say OPEN/ACTIVE/READY but were not on this board. Verdict from the plan text + a code check; **re-grade** = update the plan's status line, then either board a real item or archive it.

| Plan | Verdict | Real open work, if any |
|:---|:---|:---|
| [`plan_close_voxel_water_v1.md`](plan_close_voxel_water_v1.md) | **OPEN — board it** | W3 "one water system" (static river vs live solver look different); T1 live trees not drawn. D1 "dam missing" is stale (dam now built by `CommitSite`) |
| [`plan_drone_subsystem_fit_v1.md`](plan_drone_subsystem_fit_v1.md) + [`plan_weather_wind_v1.md`](plan_weather_wind_v1.md) §4e | **OPEN — one item** | D0 drone Link/Sensor/Flight envelopes on air ops; also `ChunkCellStand` not saved (reload resurrects burnt stands) |
| [`plan_slice_c_sensory_v1.md`](plan_slice_c_sensory_v1.md) | **re-grade** | `src/audio/playback.rs` exists; check what of "bind audio / `VisualActionState` / ballistic FX" is still missing |
| [`plan_front_combat_v1.md`](plan_front_combat_v1.md) | **re-grade → likely CLOSED** | `src/combat/resolve.rs`, `front.rs`, `formation*.rs` exist; status line predates them |
| [`plan_production_restock_spine_v1.md`](plan_production_restock_spine_v1.md), [`plan_water_depth_truth_v1.md`](plan_water_depth_truth_v1.md) | **CLOSED with DEFERs** | only DEFER rows left (nuclear depth, W5 salinity) — move to §6 Parked |
| [`interaction_bug_ledger_v1.md`](interaction_bug_ledger_v1.md) | **CLOSED** | 0 rows `open` |
| [`plan_destruction_presentation_v1.md`](plan_destruction_presentation_v1.md), [`plan_final_gpu_presentation_v1.md`](plan_final_gpu_presentation_v1.md) | **ADOPTED core** | residual is a live eye check only; fold into a dam/sandbox playcheck |
| [`plan_pt5_burning_atlas_followon_v1.md`](plan_pt5_burning_atlas_followon_v1.md) | **fold** | same work as §5 warehouse burn frames |
| [`plan_io_notation_upgrade_v1.md`](plan_io_notation_upgrade_v1.md) | **operator call** | agent-notation tooling; "OPEN (need your call)" list near the end of the plan |
| [`plan_wss_hydro_runtime_exec_001_v1.md`](plan_wss_hydro_runtime_exec_001_v1.md), [`plan_wss_active_chunk_001_v1.md`](plan_wss_active_chunk_001_v1.md) | **likely OBSOLETE** | blocked on the WSS chunk-slab path; the map-sized water field replaced it (HY-005/006 already superseded by DF-2) |
| [`plan_gpu_terrain_production_exec_001_v1.md`](plan_gpu_terrain_production_exec_001_v1.md) | **parked** | blocked on `bevy_ecs_tilemap` upstream; P0-C′ fallback is the live path |
| [`plan_visual_perf_production_exec_001_v1.md`](plan_visual_perf_production_exec_001_v1.md) | **re-grade** | P1-B GPU minimap default + 60 s p95 < 33 ms release run — still worth one measured run |
| June/Sept art-pipeline execs: [`plan_art_pipeline_suite_exec_v1.md`](plan_art_pipeline_suite_exec_v1.md), [`plan_designer_mcp_art_toolchain_exec_001_v1.md`](plan_designer_mcp_art_toolchain_exec_001_v1.md), [`plan_artist_vfx_toolchain_v1.md`](plan_artist_vfx_toolchain_v1.md), [`plan_building_tile_spine_001_v1.md`](plan_building_tile_spine_001_v1.md), [`plan_infrastructure_world_layers_exec_001_v1.md`](plan_infrastructure_world_layers_exec_001_v1.md) | **re-grade** | status lines from June–Sept; kept only because code cites them. Route to @designer-mcp / @coder for one pass each |
| [`design_gpu_rtt_bake_water_displace_v1.md`](design_gpu_rtt_bake_water_displace_v1.md) | **reference** | an authority doc, not a plan — no work item |

### 5b. Archived with open tails

Archived 2026-11-30 (no live links, no code refs) while their status still read open. Pull one back only if you mean to do it.

| Plan (archived) | Open tail |
|:---|:---|
| [`plan_ai_fleet_v1.md`](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_ai_fleet_v1.md) | FAI-0 → FAI-9 (AI faction fleet) |
| [`plan_macro_ai_fit_v1.md`](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_macro_ai_fit_v1.md) → [`plan_actualize_v1.md`](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_actualize_v1.md) | MAI-1 → MAI-3, then actualize |
| [`plan_attrition_systems_fit_v1.md`](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_attrition_systems_fit_v1.md) | ATR-1 → ATR-3 |
| [`plan_ecs_ai_schedule_fit_v1.md`](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_ecs_ai_schedule_fit_v1.md) | ECS-1, ECS-2 |
| [`plan_effects_system_architecture_v1.md`](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_effects_system_architecture_v1.md) | effects architecture router (no code deliverable) |
| [`plan_production_sim_hud_native_v1.md`](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_production_sim_hud_native_v1.md) | native sim HUD drain |
| [`plan_fire_extract_bounded_p2d_v1.md`](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_fire_extract_bounded_p2d_v1.md) | P2d fire extract slices |
| ~90 June 2026 "READY / ACTIVE" exec plans | fleet-era; list in [`MOVED_LOG.json`](../../docs/archive/2026-11-repo-cleanup/MOVED_LOG.json) |

Archive review 11-30 found MAI-1..3, ATR-1..3 and ECS-1/2 **built and wired** despite those plans' status lines; FAI was not checked.

### 5c. Features worth reviving from archived docs (2026-11-30 archive review)

Four reviewers read all 702 archived docs and checked each feature against `src/`. Most are built. These are designed, still fit the game, and are **missing or unwired**. Confirmed by hand: rows marked ✔. Size S/M/L.

**Rule breaks to fix first (test-shaped production code, AGENTS.md):**

| Item | Where | Size |
|:---|:---|:---|
| ✔ `seed_stage7_behavioral_sim_session` injects fake beliefs (`Entity::PLACEHOLDER`, "Corridor pressure rising") on every Simulation enter | **DONE** 11-30 — retired from OnEnter | — |
| `seed_minimap_m3_fow_ew_witness` fills FoW/EW with a fixed 8×8 lattice; it is the only writer of `chunk_samples` | `src/render/extraction/visual_domain_snapshots.rs:155`, called from `gui/hud/simulation_session.rs:171` | S (delete or replace with real data, below) |

**Ranked by value to the playable game:**

| # | Feature | In code now | Missing | Size | Archived source |
|:---|:---|:---|:---|:---|:---|
| 1 | ✔ **Save / Load from play** | **ADOPTED** 12-01 — pause Save→`arm_play_save_flush`; Load→`PlayLoadPending`+chunk apply; sites + facility buffer overlays; relations overlay (#33) | residual: cold main-menu load with zero chunk entities still needs spawn-from-manifest | — | `ui_oh_p5_001_plan_v1.md`, `wave_s_open.md` |
| 2 | ✔ **District growth reacts to the player** | **ADOPTED** 12-01 — overlay-sampled metrics (all towns); `apply_auto_build_policy_system` + Manual Build tray (`growth_approve_panel`); defaults AutoAll until Policy cycled | residual: Pr/Pc/Pi pressure overlay toggles from design UX | — | `plan_organic_growth_exec_001_v1.md`, `design_organic_growth_ux_v1.md` |
| 3 | ✔ **Placement checks: slope + road access** | **ADOPTED** 11-30 — `PlacementWorldContext` + dense elev grade (`MAX_SITE_GRADE`) + corridor road Chebyshev (`ROAD_ACCESS_TILES`); ghost `evaluate_ghost_site_placement_live` + AI `evaluate_site_placement_in_world`; soft-pass when no roads / no elev | — | M | `construction_product_roadmap_phases_2_10_v1.md` |
| 4 | **Map editor + scenario tooling** (ties to the scenario editor goal and DamFlood promote P2/P3) | ✔ brush fns, map save/load readers exist | `emit_editor_tile_commit_for_brush` has no callers; nothing sends map save/load requests; `scenario_script_panel.rs` body is empty egui-retired stubs (no Load/Save/Run/Stop) | M | `todo_and_review_20261022_v1.md` |
| 5 | **Fog of war / recon / EW + real force markers on the minimap** | compositor FoW/EW buffers; `ChunkStrategicOverlay.ew_denial`; `recon_confidence` field; formations | no visible/explored field; units layer plots freight mass, not formations; recon + logistics-stress tray flags have no renderer | M–L | `plan_m3_depth_exec_001_v1.md`, `minimap_unit_marker_visual_spec_v1.md`, `stage7_behavioral_implementation_plan_v1.md` |
| 6 | ✔ **Contamination / radiation has consequences** | 5-channel `ContaminationState`; breach writes `radiation` | nothing reads it: no health/growth/habitability effect, no spread/decay, no overlay, no meltdown VFX; soil/water/bio channels never written | M–L | `plan_nuclear_power_failure_meltdown_v1.md`, `wss_contamination_visual_language_v1.md` |
| 7 | **Transformer / substation knockout** (+ nuclear manual SCRAM, direct-hit SCRAM, transformer-loss LOOP) | line cuts + island preview only | no damage path for transformer/substation; `NuclearScramReason` has only LOOP | M | `design_power_targeting_v1.md`, `design_nuclear_containment_failure_v1.md` |
| 8 | **Blueprint presets in play UI** | `construction/blueprint_preset.rs`, `ApplyImportedPreset` intent, RON load | only a unit test sends the intent; no capture/browse/apply UI | S–M | `bq128_editor_path_design_note_v1.md`, `post_stage6_design_plan.md` |
| 9 | **Streetscape palette variety** | `PaletteCatalogRegistry`, `resolve_tile_variant_with_palette`, 3 palette RONs | registry never loaded; stamp path never applies `__pal_` → every building one look | S–M | `design_city_palette_variation_v1.md` |
| 10 | **Large worlds: chunk-authoritative terrain in play** | `ChunkCellMatrixAuthoritative` works (harness only) | play/world-gen defaults to `PerTileEntities` (breaks past ~100k tiles) | M–L | `world_map_scale_v1.md` |
| 11 | **Show where a haul is blocked** | `RouteProof.blocked_at`, `bottleneck_capacity` | no UI reads them; `reroute_recommended` test-only | S–M | `plan_attrition_systems_fit_v1.md` |
| 12 | **Flood damage from water speed** (DamFlood-relevant) | `disaster_proxy.rs` uses depth only | ½ρv² flow force | M | `plan_disaster_proxy_v1.md` |
| 13 | **Event log filters + click-to-pan** | `player_event_log.rs`, Events tab as one text block | category chips; row → pan to `target_ref` | S | `design_event_log_ui_v1.md` |
| 14 | **Tree species matter to fire** + seed bug | species render-only (`VegSpeciesTable`) | species → fuel/succession; **bug:** species noise ignores world seed (`vegetation_species.rs:294`) | M (bug S) | `veg_shape_cascade_v1.md` |
| 15 | **Water utility network** (first non-power utility; feeds DamFlood P4 cooling) | `UtilityNetworkKind::Water`, `water_pipes` field | no tool, solver, gate or overlay | L | `world_layer_infrastructure_model_v1.md` |

**Lower / only if in scope:** ES-4 haze, heat shimmer and ashfall (shaders parked in `assets/shaders/experiments/atmosphere/`) · stage-ring Tier 1–3 upload budgets (if hitches) · replay scrub (or drop the toggle) · wind ripples / storm spray on water · industrial adjacency placement hints + aluminum site templates (data) · minimap intel pins · HQ command range / order loss · keyboard focus navigation · rail gauge/electrification · GIS import · mesh-face building massing · occupation/heritage metrics. **Eye check:** map zoom ghosting fix (`SMOOTH_LAMBDA`, `defer_zoom_dirty`).

### 5d. Unparked 2026-11-30

| Item | Plan | Note |
|:---|:---|:---|
| **Faction relations — fuzzy political web** (replaces Ally/Enemy/Neutral) | [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) | Directed per-pair relations: engagement posture + target limits, red lines with tolerance counters and an escalation ladder, per-class transfer permissions (chips, military non-lethal, munitions…), transit/overflight rights, tension/trust/dependency. R0 model+seed+save → R1 transfer/access gates → R2 events + red lines → R3 engagement rules → R4 AI diplomacy → R5 player diplomacy card. Deletes `FactionStanceBook` and the "slots 0/1 at war" fallback at R0 |
| **Smoke columns from the GPU fire field** (ES-4) | [`plan_final_gpu_presentation_v1.md`](plan_final_gpu_presentation_v1.md) | `smoke_volume.wgsl` (7 lines) and `experiments/atmosphere/smoke_column.wgsl` (9 lines) are placeholders; fires show particles only and the far-zoom `SmokeOnly` band draws no smoke. Real column/volume pass reading the fire field so fires and strikes read from far away. M |
| **Street furniture along block edges** | [`plan_city_grammar_upgrade_v1.md`](plan_city_grammar_upgrade_v1.md) C6 | Fences, trees, lamps, path stones as recipe `edge()` placements along block edges / corridor splines, on the shipped `block_street_visual.rs` pilot. The BSN scene-format charter is dropped. Pairs with §5c #9 palette variety. M |

### 6. Parked (needs a decision or an outside trigger)

| Item | Waiting on |
|:---|:---|
| Voxel occupation Default-on (OCC-P5) | Phased decided; one env-on playcheck then flip Default |

---

## Closed recently (do not re-pick)

| What | Where |
|:---|:---|
| Parked review 11-30: shopfront/bunker tile art **dropped** (bunkers ship via fortification modules; reopen after warehouse v2 burn pipeline works) · RGR-V2-001 raster migration + Material2d VFX port **retired** (reopen only as a bug if fire/water misaligns on zoom/pan) · BQ-Q2 screenshot QC **closed** · DR-CITY-C6-BSN charter **dropped** (street furniture kept, §5d) | this board |
| Lib tests green again: Fire Mission save flush optional (`SaveFlushRequested`); 2448 passed / 0 failed | `04116736` · formation + strategic_bundle harnesses |
| DamFlood promote P1 Accept + P2 stamp + Stage-7 seed retire | [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) · P1 Accept; P2+Stage-7 uncommitted; next P3 |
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
