# Open work board

**Updated:** 2026-12-09 · **Branch:** `master` · **Bevy 0.20**.

Only **OPEN** / **PARTIAL** / **BLOCKED** / **PARKED** work lives here.
Finished rows go to [`docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md`](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

- Sequence: [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)
- Review path: [`AGENTS.md`](../../AGENTS.md) (`sim_run_dump` → `tools/sim_review/`)
- **Closing partials + the round loop:** [`plan_close_partials_v1.md`](plan_close_partials_v1.md) — ≤5 changes → 1 playcheck → score → decide; **3 rounds max per row**, then PARK

Status: **OPEN** not started · **PARTIAL** some shipped (left column says what’s left) · **BLOCKED** needs outside input · **PARKED** waiting on a decision.

---

## 0. Top priority — power grid to feature completion

Plan: [`plan_power_grid_v2.md`](plan_power_grid_v2.md) §2b (PG-11…PG-20).
Scenario: `assets/scenarios/tests/dam_valley_power_town.scenario.ron`.
Charts: `charts/power/power_town/` (`*_network.png` overview + `*_grids.png` detail + primary zoom).
**Close rule:** town playcheck numbers close a phase — not a lib test alone.

**2-agent rule (12-09):** **one** chat owns §0 power (`entities/production/power/**`, attach/trips, town scenario, R6/R7 batch). The **other** stays on §1 parallel only — no shared files with power.

### Loop (every round) — full rules in [`plan_close_partials_v1.md`](plan_close_partials_v1.md) §1

```text
code (1–5 changes, lib test each) → ONE playcheck → score + only the charts the checks need
  → fill batch table (pass/fail+number) → per row: DONE | FIX (next round) | CHART GAP (re-render same dump) | PARK
```

No code change → no playtest. Max **3 rounds** per row, then PARK with the number. Eye-only parts → operator list, never looped.

### Open / partial phases

| Phase | Status | Still open |
|:---|:---|:---|
| **PG-11** test town | **PARTIAL** | Orphan plant island (~3600) keeps live≥2; overload stage → PG-18 |
| **PG-13** switching | **PARTIAL** | Same orphan-island proof; switch glyphs already on chart |
| **PG-14** owners | **PARTIAL** | Owner ring on plant/load markers in `power_network_chart` (slot 0 blue / 1 orange). Confirm on next playcheck pack |
| **PG-16** fuel gates MW | **PARTIAL → close next run** | Dam runs `20261210_051344` / `_055355` pass (dry coal 0 MW offered, served holds 101 MW; scorer now matches board "gas rises / coal available drops"). Plants now reach full rating (start-up on sim time) so gas need not rise |
| **PG-17** lights / ops | **PARTIAL** | Lights + ops strip read flow served/shed; need night town eye |
| **PG-18** ratings + overload | **PARTIAL → close next run** | fcd022e6: reclose backoff (30 s doubling to 16 min, reset after 10 min quiet) cut a 783-trip storm to ~90; AI recloses ≤2 per feeder. Passes in `20261210_055355` |
| **PG-20** AI grid keeping | **PARTIAL** | Share 0.76. Cause: AI town transformer wired 29.5 MW on 10 MVA (17.5 MW import terminal + 5 MW mine + houses; terminal likely attached by the 1 m snap to a passing drop). fcd022e6 adds planner LV-load accounting + AI shed of the biggest load on an over-wired transformer — **unverified in game** (machine crash 12-10, playtest on hold). Next: AI rewires the shed load via its own transformer; stop pass-by snap attach |
| **PG-19** strike regression | **REOPENED** | `20261210_055355`: P2/P3 share flat 0.76 because the AI town was already dark from the over-wired transformer before the strikes. Should clear with the shed step; confirm next run |

*(PG-12 + **PG-19 / R4** + **PG-15 / R5 DONE** 12-08 → done log.)*

*12-10 loose ends, fixed in code (game-wide, not scenario; **unverified in game**, playtests on hold): (1) AI infra re-asked the same `PaveLeg` ~419× — `enqueue_link_request` re-opens a failed/connected link with fresh attempts, so the AI now skips links it already asked for; (2) AI coal plant "no route" — the site sits across a land wall from AI HQ (leg disconnected, never re-tried); the AI now asks once for a road to any own site trucks cannot reach; (3) bridge segment 12 "repaired" every ~3 s — every network revision queued a free instant repair of flood-dropped spans; repair now waits until the bridge is no longer overtopped (fallen spans count toward overtopping). Residual: bridge repair is still free when no works bill exists (D-7). 12-10 laptop crash = Windows 0x133 after GPU swap-chain timeouts (driver, not sim).*

### Next rounds (do in order)

| Round | Focus | Exit |
|:---|:---|:---|
| **R6** | PG-16 → PG-17 → PG-18 | **IN CODE** — sim-dt trips + yard trip dump/events; `SetPlantFuel` + `P1cCutCoal`; playtest every **5** code iters |
| **R7** | PG-20 + final town playcheck + chart pack | **PARTIAL** — AI code in; fold into same batch if R6 green |

### Playtest batch (every 5 code changes, not each tweak)

One `playcheck --scene dam --scenario …/dam_valley_full.scenario.ron --charts power,dam_flood` (towns + hydro dam + flood + strikes), then `python tools/sim_review/power_town_table.py <dump>`. Round history: [`plan_close_partials_v1.md`](plan_close_partials_v1.md) Phase B.

| Check | Pass if |
|:---|:---|
| **PG-18** `P1bOverload` | `trips_total > 0` / trip events; xfmr `rating_mw=10` |
| **PG-19** (regression) | `fire_strike.completed ≥ 2`; P2/P3 served drop; strip has `strike` |
| **PG-16** `P1cCutCoal` | coal `fuel_cover→0`; gas dispatch rises / coal available drops |
| **PG-17** | night/ops still eye — optional same run dump `power_lights` if present |
| **PG-20** | after strikes, AI repair/reclose evidence or honest residual |

*(**R4 / PG-19** + **R5 / PG-15 DONE** 12-08 → done log.)*

---

## 1. Parallel next slices (no shared files)

**Parallel agent picks one row; power agent does not touch these files.**

| Lane | Next slice | Status | Owner files |
|:---|:---|:---|:---|
| **P0 — play UI** | **UI-7** eye pass (1280/1920/2560, day+night) | **OPEN** | `gui/hud`, `gui/style` |
| **A — scale** | **PH-1** finish (1x vs 10x dump compare; fire fold above speed=fps) | **PARTIAL** | fire / water / nav / atmosphere |
| **A — scale** | **PH-3** awake-only fire/sediment/off-road | **OPEN** | same |
| **B — render** | **DX-3** GPU trees (U-2 cull shared) **or** **DX-4** debris | **OPEN** | `render/pixel_world` |
| **D — units** | **U-3** military bodies per `FormationMember` **or** **U-5** targeted 2D bakes | **OPEN** | `presentation/`, combat |
| **E — air** | AD-9/11 CODE READY (batch eye) | **CODE READY** | `render/pixel_world/ballistics`, sim_review |
| **F — drones** | **DR-7** interceptor drones via AD kernel (DR-3/DR-4 CODE READY) | **OPEN** | `combat/drone_missions`, AD kernel |
| **APS** | **S1/S2** promote gates + Studio vehicle refine (V2 engine bind already in `vehicle_atlas` / `truck_view`) | **PARTIAL** | APS Studio; `presentation/truck_view` |
| **Ops** | Dam `perf.debug.*` baseline compare; bridge/powerhouse eye | **OPEN** | playcheck (read-only vs power charts) |
| **H — flood aftermath** | **FA-1…FA-7** washed-out roads, flood-damaged houses, dam remains, scour + slump + bank erosion, water-layer rasters + charts, colour seam, water-clock regression fix, fill pacing; pause fix for scripted scenes ([`plan_flood_aftermath_v1.md`](plan_flood_aftermath_v1.md), pickup [`handoff/flood_aftermath.md`](handoff/flood_aftermath.md)) | **IN CODE** — last changes uncompiled; run lib tests, then one dam run; light-blue bar unidentified | `systems/water/sediment.rs`, `construction/{disaster_proxy,rubble}.rs`, `render/pixel_world/{dam_look,rubble,measure}.rs`, `economy/logistics/road_condition.rs` |
| **G — logistics** | **TY-1…TY-5** truck yards, lot paint tool, yard growth, lot capacity, works pads ([`plan_truck_yards_v1.md`](plan_truck_yards_v1.md)); left: lot materials bill, freehand lots | **PARTIAL** — in code, eye check on dam playcheck | `construction/` (lots, site_staging), `render/pixel_world/yards.rs`, `presentation/truck_view` |

**Do not start yet:** WS-1 (after PH-1) · U-6 Blender (after U-5).

**Parallel code order:** see **§5.0** (AD → DR-3 → RL-10 → chain → DX/U…).

### Parallel playtest batch (5) — one dam run, then review

Not power’s town batch. Run when a parallel code slice asks for eye proof (or weekly):

`playcheck --scene dam` (or seed 1234 chain scene) → score dump → check **all five**:

| # | Check | Pass if |
|:---|:---|:---|
| 1 | **AD-9** bands | `capture_ad_bands.py` / playcheck `--scenario dam_flood_ad_{good,bad} --seeds 3` → score in band |
| 2 | **AD-11** coverage | PixelWorld coverage rings + edge pills readable when AIR lens on |
| 3 | **RD-8/9/10** | AI / storm / blast road behaviour in dump or stills |
| 4 | **Congestion + grading** | dam dump shows congestion/grading fields non-empty or gap logged |
| 5 | **Chain supply** | front deliveries move / `front_mean_supply` rises vs stall baseline ([handoff/chain_supply.md](handoff/chain_supply.md)) |

Rule: **≤1 playcheck per parallel review**; always fill the table of five (pass / fail / skipped+why). Power agent uses §0 batch separately.

---

## 2. Open / partial bugs & play residuals

| Item | Where | Status / what’s left |
|:---|:---|:---|
| Debug perf rows on `--scene dam` | playcheck | **OPEN** — release r28 ~41 ms avg still under 30 fps target; per-system dump kept under `debug_runs/rounds/` |
| Air stills: intercept before/during | `dev/diagnostics/air_event_capture.rs` | **PARTIAL** — missile + pre-impact good; re-run for intercept stills |
| DamFlood river fill / breach / drain verify | water solver + scene | **PARTIAL** — model fixes landed; confirm release run |
| DamFlood AD flood stays in channel | `dam_flood_ad*` | **OPEN** — judge reservoir vs floodplain before tuning |
| Power sample grid not playable in-world | `power_grid_sample_v1.ron` | **PARTIAL** — flow+strike tests green; need playable scene + repair |
| Eye-check paved bridge + powerhouse at dam toe; 3D power-line sag/fin in PixelWorld | `--test dam` | **OPEN** |
| Forest fire dial retune | `systems/fire/cell_spread.rs` | **OPEN** — after live dam eye |
| World-gen shore ramp eye-check | — | **OPEN** |
| Water lab: lake fill + moat cells | `scenario/water_lab/` | **PARTIAL** — confirm lake fill; moats beside procedural rivers; `compacted_m` not in saves |
| Plant LOD / selection halo eye-check | vegetation mesh; `selection_halo.rs` | **OPEN** — code landed 12-04; confirm in play |

---

## 3. Program queues — open slices only

Pickup: one slice per agent; mark **IN PROGRESS**, then **DONE** → move to done log.
Lanes must not share files. Filtered lib test + dam playcheck for sim changes.

### 3a. #40 Render extras — [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| DX-3 | GPU tree instances + shared frustum-cull kernel | **OPEN** |
| DX-4 | Kinematic collapse debris | **OPEN** |
| — | PVS/portals · mesh shaders · Hi-Z · per-unit damage volumes | **PARKED** |

### 3b. #41 Play UI — [`plan_play_ui_polish_v1.md`](plan_play_ui_polish_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| UI-7 | Eye pass stills 1280 / 1920 / 2560, day + night | **OPEN** |

### 3c. #42 Physics scale — [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| PH-1 | One clock finish: 1x vs 10x dump compare; fire fold above speed=fps | **PARTIAL** |
| PH-3 | Awake-only fire / sediment / off-road / rain | **OPEN** |
| PH-4 | Water CFL per awake island | **OPEN** |
| PH-6 | Attention tiers for water / fire | **OPEN** |
| PH-8 | Ledger hygiene | **OPEN** |

### 3d. #43 World scale — [`plan_world_scale_v2.md`](plan_world_scale_v2.md)

| Id | Slice | Status |
|:---|:---|:---|
| WS-1 | Chunk-authoritative terrain (retire `PerTileEntities`) | **OPEN** |
| WS-2 | Chunk residency + paged field storage | **OPEN** |
| WS-3 | Lazy deterministic world gen | **OPEN** |
| WS-4 | Overview layer | **OPEN** |
| WS-5 | Chunked delta saves | **OPEN** |
| WS-6 | Virtual-textured bake / paged GPU | **OPEN** |
| WS-7 | Hierarchical pathfinding | **OPEN** |
| WS-8 | World-sized atmosphere (max size) | **OPEN** |
| WS-9 | Max-size 6240² validation | **OPEN** |

### 3e. #44 3D units — [`plan_3d_units_v1.md`](plan_3d_units_v1.md)

| Id | Slice | Status |
|:---|:---|:---|
| U-3 | Military bodies per `FormationMember` | **OPEN** |
| U-4 | Socket states (cargo/lights/damage/wreck) | **OPEN** |
| U-5 | Targeted 2D bakes | **OPEN** |
| U-6 | Blender `module_vehicle` | **OPEN** |

### 3f. #45 Air defence — [`plan_air_defense_v1.md`](plan_air_defense_v1.md)

Core AD-0…AD-11 landed. **Code / capture queue (priority order):**

| Pri | Id | Work | Status |
|:---|:---|:---|:---|
| 1 | AD-9 | 3-seed good/bad scenario capture → `ad_bands` | **CODE READY** — playcheck auto-scores; `capture_ad_bands.py`; batch verify in §1 table |
| 2 | AD-11 | PixelWorld coverage paint + off-screen edge pills | **CODE READY** — PW rings via AirLensState; edge pills re-anchor; batch eye in §1 |
| 3 | AD-6/8 | Click-to-pan on air bodies; priority-asset picker | **CODE READY** 12-09 — picker cycles dams → 6 nearest power plants → none; track pan ships via AD-11 edge pills; leak-row pan folds into feature #13. Feel → operator |

### 3g. #46 Drones — [`plan_drone_families_v1.md`](plan_drone_families_v1.md)

**Code queue (plan order):** DR-3 → DR-4 → DR-7 → DR-5 → DR-8 → DR-6 → DR-9.

| Pri | Id | Slice | Status |
|:---|:---|:---|:---|
| 1 | DR-3 | Production lines + retooling by catalog id | **CODE READY** 12-09 — sorties spend the newest stocked generation (`take_newest_catalog`), fly it as the faction variant; `owa_prop_g2` generation 2. Close on next dam dump |
| 2 | DR-4 | Faction variants + catalogs | **CODE READY** 12-09 — sortie launches fly `preferred_drone_id(faction, role)`; test `dr4_sortie_launch_uses_faction_preferred_variant`. Close on X-1 batch dump |
| 3 | DR-7 | Interceptor drones via AD kernel | **OPEN** |
| 4 | DR-5 | EW (GNSS drift, link loss) | **OPEN** |
| 5 | DR-8 | Bodies + FC picker | **OPEN** |
| 6 | DR-6 | Glide munitions + aircraft release | **OPEN** |
| 7 | DR-9 | AI arms race scoring | **OPEN** |

### 3h. Voxel damage — [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md)

| Id | Status | Route |
|:---|:---|:---|
| VD-1 eye pass | **PARKED** | Operator stills — not a code slice |
| Full rubble D-7 repair | **DEFER** | Needs plan addendum before coding |

---

## 4. Residuals of adopted programs

| Item | Plan | What’s left |
|:---|:---|:---|
| Save/Load (#8) | — | cold main-menu load with zero chunk entities |
| Town growth (#9) | `plan_organic_growth_exec_001_v1.md` | Pr/Pc/Pi district pressure overlay toggles |
| Junctions (#38) | [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) | J-3 (→ power), J-6 later |
| Military presentation (#39) | [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) | MP-6 ural stand-in → #44 U-3 / U-5 |
| Fake FoW/EW seed (#7) | — | replace `seed_minimap_m3_fow_ew_witness` with real data |
| Fire mission | [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) | F7/F8 live eye; tray craft + Peek polish |
| Power PG-6 | [`plan_power_grid_v2.md`](plan_power_grid_v2.md) | transformer fire DoT + district name in knockout preview |
| DamFlood | [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md) | S9 skip; `trucks_on_road=0` in long run |
| Warnings (#24) | [`plan_compile_warnings_v4.md`](plan_compile_warnings_v4.md) | Round 3 **CLOSED** (no 15+ arity; TMA 302→259). Residual ≤14 arity deferred to a possible v5 |

---

## 5. Other open programs

### 5.0 Parallel code priority (non-power) — pick in order

Has a plan → code. No plan / PROPOSED only → §5.0b planning.

| Pri | Slice | Plan | Next code step | Files |
|:---|:---|:---|:---|:---|
| 1 | **AD-9** capture | [`plan_air_defense_v1.md`](plan_air_defense_v1.md) | 3-seed good/bad → `score_ad_bands` (batch) | `tools/sim_review/capture_ad_bands.py` |
| 2 | **AD-11** coverage | same | PixelWorld paint + edge pills | `render/pixel_world/ballistics.rs`, HUD pills |
| 3 | **DR-3** retooling | [`plan_drone_families_v1.md`](plan_drone_families_v1.md) | Production lines by catalog id | `combat/`, economy plants |
| 4 | **RL-10** rail dump | [`plan_rail_v2.md`](plan_rail_v2.md) / [handoff/rail_v2.md](handoff/rail_v2.md) | Dump section → then RL-2 blocks | `systems/navigation/`, dump |
| 5 | **Chain supply** stall | [handoff/chain_supply.md](handoff/chain_supply.md) | Eye front deliveries; finish stall/road residuals | `economy/logistics/`, `front_roads` |
| 6 | **DX-3** / **DX-4** | [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md) | GPU trees or debris | `render/pixel_world` |
| 7 | **U-3** / **U-5** | [`plan_3d_units_v1.md`](plan_3d_units_v1.md) | Military bodies or 2D bakes | `presentation/` |
| 8 | **Road mesh v2** | [`plan_roads_v1.md`](plan_roads_v1.md) | Bends / markings / shoulders | `render/pixel_world/road*` |
| 9 | **AD-6/8** UI | plan_air_defense | Click-to-pan + priority picker | `gui/`, AD |
| 10 | **APS S1/S2** | [`plan_artist_studio_vehicle_refine_v1.md`](plan_artist_studio_vehicle_refine_v1.md) | Promote gates + Studio tab; U-5 for sheets | APS / `presentation/` |

### 5.0b Planning stage (do not code until adopted)

| Item | Why | Next |
|:---|:---|:---|
| Shipping / barges / ports | [`plan_shipping_v1.md`](plan_shipping_v1.md) is **PROPOSED** — adopt + first slice card | `@planner` adopt → then code |
| Auto LV service drop + full-width grading | Scattered residual; needs one roads slice card | Attach to `plan_roads_v1` or new short plan |
| Full rubble D-7 repair | Deferred in voxel plan | Plan addendum |
| Hands-on line tool check | Operator-only | Park until human session |
| VD-1 eye pass | Operator stills | Parked |
| PC freeze watch | Ops WATCH | Keep log; not a feature slice |

### 5.1 Roads / rail / chain — status map

| Item | Route | Status |
|:---|:---|:---|
| Congestion + grading in dam dump | **Playtest batch** | **OPEN** |
| RD-8/9/10 in a real run | **Playtest batch** (code done) | **OPEN** |
| Rail v2 RL-10 → RL-2 | **Code pri 4** | **OPEN** |
| 3D road mesh v2 | **Code pri 8** | **PARTIAL** |
| Chain supply stall / front roads | **Code pri 5** + batch eye | **OPEN** — handoff; mild-heat fix landed |
| Hands-on line tool | **Planning / operator** | **OPEN** |
| Shipping | **Planning 5.0b** | PROPOSED plan exists |
| Auto LV + grading slopes | **Planning 5.0b** | **OPEN** |

### 5.2 Artist Studio vehicles

| Phase | Route | Status |
|:---|:---|:---|
| V1 family sheets | → **U-5** (code pri 7) | **PARTIAL** — ural/bus in; civ `night_e16` off-catalog |
| S1–S2 refine | **Code pri 10** | **PARTIAL** — promote gates + Studio polish |

### 5.3 Ref-books — [`plan_ref_books_defer_unlock_v1.md`](plan_ref_books_defer_unlock_v1.md)

| Row | Status |
|:---|:---|
| EXEC-05 | **PARTIAL** (locked) |
| RND-02 | eye playcheck residual |
| DEFER ×9 | **PARKED** |

### 5.4 Warehouse v2 burn frames — [`plan_procedural_building_tiles_production_v1.md`](plan_procedural_building_tiles_production_v1.md)

**BLOCKED** — needs Blender keyframes + lookup/stamp fixes (see plan). `node` still absent.

---

## 6. Features to build (still missing / unwired)

| # | Feature | Missing | Size |
|:---|:---|:---|:---|
| 5 | Fog of war / recon / EW | visible/explored field; tray flag renderer | M–L |
| 6 | Contamination / radiation consequences | health/growth readers, spread/decay, overlay | M–L |
| 8 | Blueprint presets in play UI | capture / browse / apply UI | S–M |
| 9 | Streetscape palette variety | load registry; apply `__pal_` | S–M |
| 11 | Show where a haul is blocked | UI; `reroute_recommended` | S–M |
| 13 | Event log filters + click-to-pan | category chips; row → pan | S |
| 14 | Tree species → fire + seed bug | species→fuel; seed bug in `vegetation_species.rs` | M |
| 15 | Water utility network | tool, solver, gate, overlay | L |
| 16 | Faction relations R1–R5 | [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) | L |
| 17 | Smoke columns from GPU fire (ES-4) | real column pass | M |
| 18 | Street furniture along block edges | fences / trees / lamps via `edge()` | M |

---

## 7. Plans to re-grade

| Plan | Open work |
|:---|:---|
| [`plan_close_voxel_water_v1.md`](plan_close_voxel_water_v1.md) | W3 one water look; T1 live trees |
| [`plan_drone_subsystem_fit_v1.md`](plan_drone_subsystem_fit_v1.md) | `ChunkCellStand` not saved |
| [`plan_slice_c_sensory_v1.md`](plan_slice_c_sensory_v1.md) | audio / VisualActionState / ballistic FX gaps |
| [`plan_front_combat_v1.md`](plan_front_combat_v1.md) | likely closed — re-grade |
| [`plan_destruction_presentation_v1.md`](plan_destruction_presentation_v1.md) / GPU presentation | live eye only |
| [`plan_io_notation_upgrade_v1.md`](plan_io_notation_upgrade_v1.md) | operator call list |
| WSS hydro / active-chunk plans | likely obsolete |
| [`plan_visual_perf_production_exec_001_v1.md`](plan_visual_perf_production_exec_001_v1.md) | one 60 s release run p95 < 33 ms |
| June–Sept art-pipeline execs | one pass each |

---

## 8. Parked

| Item | Waiting on |
|:---|:---|
| VD-1 eye pass | operator |
| Ref-books DEFER ×9 | triggers (§5.3) |
| [`plan_production_restock_spine_v1.md`](plan_production_restock_spine_v1.md), [`plan_water_depth_truth_v1.md`](plan_water_depth_truth_v1.md) | DEFER rows |
| [`plan_gpu_terrain_production_exec_001_v1.md`](plan_gpu_terrain_production_exec_001_v1.md) | upstream `bevy_ecs_tilemap` |

Archived plan tails: see [`2026-11-repo-cleanup/MOVED_LOG.json`](../../docs/archive/2026-11-repo-cleanup/MOVED_LOG.json).
