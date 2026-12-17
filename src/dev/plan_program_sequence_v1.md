# PLAN-PROGRAM-SEQUENCE-v1 — how we get through the open list

| Field | Value |
|:---|:---|
| **Id** | **PLAN-PROGRAM-SEQUENCE-v1** |
| **Status** | **OPEN** 2026-11-30 · updated 11-30 with the parked-item decisions (#32) and new rows #33–#35 · 12-01: W7 programs #40–#46 |
| **Board** | [Execution waves](coder_todos_v1.md#wave-directory) govern pickup. W0–W7 below identify the original programs. |
| **Rule** | One primary lane at a time on `master`. Parallel only when owners/files do not collide. Prefer S rule-breaks before L features. |

Numbered rows match the operator list (1–32) plus #33–#35 added when the parked items were decided and #36–#39 (voxel damage, power grid, junctions, military presentation) added 11-30. **Do not** pick a Later row while a Now/Next gate is open unless the operator says so.

---

## Design review

Apply the [player-facing design questions](../../AGENTS.md#player-facing-design-decisions) when choosing a design, before implementation and during play review. Include world generation, AI growth and automation. Each can consume space or remove a choice before the player encounters it.

| Decision | Compare in play |
|---|---|
| Leave a choice | Can the player keep the current layout, make a small adjustment, or try a different arrangement? What makes each choice worthwhile? |
| Shape the world | Where can the player draw, trim, align, resize or redirect? Show the area affected and which entrances, routes or future options change. |
| Read the result | Can the player locate the cause in the world, inspect its extent and see whether the change helped over time? |

**Example.** A depot needs more bays. Extending the yard uses adjacent land and can close a route to the river. A separate lot preserves the opening but needs access of its own. Waiting preserves land while the queue may grow. Preview the alternatives against the same terrain. Compare access and service after several deliveries. Let the player decide which cost matters.

**Review record.** Name the choice, the space gained or lost, the tool and its visible feedback, and the outcome observed after use. Flag an absent tool or missing simulation data as a gap. Keep proposals distinct from shipped behavior. See [urban rooms](plan_town_growth_v1.md#urban-rooms) and [placement tools](design_build_place_feel_v1.md#shaping-a-site).

### Small actions and large flows

Use [representative activity](plan_slice_c_sensory_v1.md#the-terrarium-effect) to follow one order from working building to loading bay, truck and receiving stock. Zoom out to see simultaneous movements across the district. Let the player return to the same bottleneck, change the layout and compare actual deliveries. A busy-looking street and a productive economy are separate observations.

## Player feedback across time

**Design proposal · 2026-12-16.** Apply these checks to the existing play UI, production, logistics and front presentation plans. The player should be able to answer three questions at any zoom. What can I do? What changed? Is my intervention working?

### Control versus entropy

Give the player control through meaningful choices and visible consequences. Let pressure develop through simulated delays, consumption, queues, damage and recovery. Avoid a hidden difficulty timer or an invented entropy score. For example, a busy factory can look healthy while its outbound yard fills. A full yard matters when the queue persists, deliveries slow or output backs up. Show which of those events actually occurred.

Treat saturation as a capacity limit. Show demand, capacity, waiting work and trend when the domain publishes them. Distinguish a brief peak from sustained overload. Acknowledge an order immediately, then let the simulation confirm whether it helped. Keep the cause visible while blocked and clear the warning on observed recovery. Missing measurements are unknown.

### Increasing feedback cycles

| Cycle | Player question | Factory and haul example | Evidence |
|---|---|---|---|
| Input, next UI update | Did my input register? | The selected yard gains focus. A route preview shows its valid endpoint or a reason it cannot connect. | Keyboard and pointer agree. Cancel leaves the world unchanged. |
| Next simulation update | Was the request accepted? | The order becomes queued, active or rejected with a reason. | The UI never infers completion from a click. |
| One production or delivery cycle | Did work happen? | A working stack emits a light plume, a truck loads, and the receiving stock changes on delivery. | Each cue follows its own published state. |
| Several cycles | Is pressure easing? | Compare queue length, throughput and completed deliveries before and after a route change. | A falling queue caused by shutdown cannot be labelled recovery. |
| Shift or longer planning interval | Did the system become more resilient? | Review recurring bottlenecks, service interruptions and time to recover across comparable intervals. | Show the observation window and gaps. Avoid claiming a trend from a single sample. |

Input feedback remains responsive while paused. World progress uses simulation time. At higher speeds, summarize repeated events without losing the first cause, latest state or recovery. Show the same result after saving and loading. These are event windows, not fixed real-time gameplay delays.

**Review exercise.** Observe a working plant, a saturated yard, a blocked delivery, an intervention and eventual recovery or continued failure. Record one observation per cycle at 1× and accelerated speed. Repeat with motion reduced and sound muted. A reviewer must be able to distinguish selection, acceptance, activity and outcome without opening a debug panel.

Follow [UI-7](plan_play_ui_polish_v1.md#affordances-and-signifiers), [factory feedback](plan_slice_c_sensory_v1.md#factory-activity), [front presentation](plan_military_presentation_v1.md#reading-a-contested-front) and board cards FB-1, FB-2, FEAT-11, FEAT-13 and REV-SENSORY.

## Wave map (primary path)

```text
W0 hygiene ──▶ W1 DamFlood promote close ──▶ W2 no-fake-data
                                                    │
                    ┌───────────────────────────────┼────────────────┐
                    ▼                               ▼                ▼
              W3 play integrity              W4 map editor     W5 domain depth
     (place, relations R0, growth, save)   (needs W1.P2)  (fog, rad, power, relations R1–R5,
                                                            smoke, street furniture…)

W6 look + build-feel lane (parallel to W3–W5; mostly render/ + construction tools, different files):
   #38 junctions · #37 power grid · #39 military presentation · #36 voxel damage

W7 (after / beside #36, added 12-01) — measure once, then six lanes in parallel:
   M measure (#40 DX-1 + #42 PH-0 + #43 WS-0)
     ├─ A scale core: #42 physics → #43 world scale (400 / 3,000 / 10,000 km² max)
     ├─ B render look: #40 extras (DX-5 heat shimmer first)
     ├─ C play UI: #41 polish (before the AD Air tab)
     ├─ D units: #44 3D units (vehicle grammar → instancing → bodies)
     ├─ E air defence: #45 (3D flights → radars → interceptors)
     └─ F drones / research: #46 (research v2 first; flights after AD-0)
```

Parallel **side lanes** (operator / art / roads) may run beside W1–W2 when desktop/Blender is free — they never block W1 accept.

---

## W0 — Hygiene (S)

| # | Item | Size | State | Exit |
|:---|:---|:---|:---|:---|
| **23** | Lib tests + leftover warnings | S | **Tests DONE** 11-30 (`SaveFlushRequested` Option); warnings still open | `cargo test -p proc_A_dine01 --lib` 0 failed; CI `-D warnings` or known allowlist |
| **24** | Push `master` (ahead of origin) | S | Operator call | `git push` when ready — not a code gate |
| **36.0** | Voxel damage **VD-0** mask lifecycle bug: destruction mask never cleared (rebuilt sites invisible in PixelWorld, ground stays dropped) | S | **CODE DONE** 11-30 | [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) VD-0 tests + dam playcheck rebuilt site visible |

---

## W1 — DamFlood promote + baseline (primary)

Plan: [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) · benchmark [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md).

| # | Item | Size | State | Exit |
|:---|:---|:---|:---|:---|
| **1** | P1 playcheck score lock | S | **ACCEPT** 11-30 (S0/S2–S5/S7/S8; strike-serial fix) | `playcheck.py --scene dam` scores == last green run |
| **2** | P2 terrain stamp (`TerrainStampRequest` + `TerrainEdited`) | M | **CODE DONE** (Accept run used stamp) | Valley tests unchanged; dam S0–S7 pass; editor brush can call the same API |
| **3** | P3 `ScenarioMapV1` + `--scenario`; harness out of `test_harness`; drop fixture roads | M | **ACCEPT** 11-30 | DamFlood runs from files; `is_dam_flood()` only as alias. Map section reserves a `relations` seed (filled by #33 R0) next to `faction_start` |
| **4** | P4 cooling intakes / `StandCensus` / gauge surge / dump split | S–M | **ACCEPT** 11-30 | Player nuclear draws cooling; book reads generic surfaces only |
| **5** | DF-3 capture Accept → DF-10 baseline lock | S | **LOCKED** 11-30 — `baseline_dam_v1.json` + multi N=3; fire_zone green | `expected/baseline_dam_v1.json` |

**Order hard rule:** 1 → 2 → 3 → 4 → 5. Do not lock DF-10 before P1–P3 scores are unchanged.

---

## W2 — No fake production data (S, rule)

| # | Item | Size | Exit |
|:---|:---|:---|:---|
| **6** | Delete `seed_stage7_behavioral_sim_session` fake beliefs | S | **DONE** — retired from OnEnter; no PLACEHOLDER play seed |
| **7** | Delete or replace 8×8 FoW/jamming seed | S | **DONE** — retired from OnEnter/harness; empty until real writers (#12) |

Do these right after W1 (or between P1 playcheck and P2 if playcheck is blocked on wall-time).

---

## W3 — Play integrity (M–L)

Depends on honest surfaces; save benefits from P3 map file later but can start after W2.

| # | Item | Size | Notes |
|:---|:---|:---|:---|
| **10** | Placement: real slope + road-access checks | M | **ADOPTED** 11-30 — live gates + ghost/AI callers (`validation.rs`, `build_interaction.rs`, `ai/construction`) |
| **33** | Faction relations **R0** — model + seed + save ([`plan_faction_relations_v1.md`](plan_faction_relations_v1.md)) | M | **ADOPTED** 11-30 — `FactionRelationBook`; Hostility from Contest+; stance/legacy_pair gone; seed + save overlay |
| **9** | Town growth reacts to player (metrics, auto-build policy, approve/reject) | M | **ADOPTED** 12-01 — overlay metrics + `apply_auto_build_policy_system` + Build-tray panel; residual pressure-overlay toggles |
| **8** | Save/Load from play (pause Save, Load screen, sites/buffers/factions) | L | **ADOPTED** 12-01 — play flush + load pending + sites/buffers overlays; relations via #33; residual cold-load spawn |

---

## W4 — Map editor (M)

**Depends on W1.P2** (stamp = brush). Benefits from W1.P3 (`--scenario` / map section).

| # | Item | Size | Exit |
|:---|:---|:---|:---|
| **11** | Wire brush; map save/load buttons; scenario panel Load/Run/Stop | M | Editor can stamp terrain and run a scenario file |

---

## W5 — Domain depth (pick after W3/W4 pressure eases)

| # | Item | Size | Couples with |
|:---|:---|:---|:---|
| **12** | FoW / recon / jamming + real unit markers | M–L | After #7 removed fake seed |
| **18** | Show blocked haul route | S–M | Logistics UI |
| **20** | Event-log filters + click-to-pan | S | HUD |
| **15** | Blueprint presets in play UI | S–M | Construction |
| **16** | Building colour / palette load | S–M | Render |
| **19** | Flood damage from water speed | M | DamFlood / disaster |
| **21** | Tree species → fire + seed bug | M (+ bug S) | Ecology |
| **14** | Transformer/substation strikes + SCRAM | M | Power |
| **13** | Radiation consequences | M–L | After #14 breach path is real |
| **17** | Large worlds: chunk terrain in play | M–L | Perf / world-gen |
| **22** | Water utility network | L | After P4 cooling; first non-power utility |
| **33b** | Faction relations **R1** transfer + access gates | M | Logistics (#18); cargo transfer-class tags |
| **33c** | Faction relations **R2** events + red lines, **R3** engagement rules | M–L | R2 airspace/incursion events pair with #12 recon; R3 target limits gate #14 strikes and fire missions |
| **33d** | Faction relations **R4** AI diplomacy, **R5** player diplomacy card + minimap zones | M–L | After R3; R5 is play UI |
| **34** | Smoke columns from the GPU fire field (ES-4) | M | Fire look; [`plan_final_gpu_presentation_v1.md`](plan_final_gpu_presentation_v1.md); pairs with #21 |
| **35** | Street furniture along block edges | M | City look; [`plan_city_grammar_upgrade_v1.md`](plan_city_grammar_upgrade_v1.md) C6; pairs with #16 |

---

## W6 — Look + build feel (parallel lane, added 11-30)

Runs beside W3–W5 when owners/files do not collide (render/ + construction tool code vs sim domains). **Operator lock 12-01:** finish **#38 → #37 → #39** before taking **#36** VD to completion (optional early **VD-D1** only).

| # | Item | Size | Plan | First slice | Couples with |
|:---|:---|:---|:---|:---|:---|
| **38** | Auto junctions for roads, rail, power lines + ghost markers | M | [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) | **ADOPTED** 12-01 (J-0…J-2/J-4/J-5) | #37 PG-1 uses the kernel (J-3 power tees) |
| **37** | Power grid: one grid, easy placement, pylons/cables, plant + substation looks, roster, targeting | M–L | [`plan_power_grid_v2.md`](plan_power_grid_v2.md) | **ADOPTED** 12-01 (PG-0…PG-7) | PG-6 = #14 transformer strikes + SCRAM; PG-4 art residual MCP |
| **39** | Military presentation: territory/ZoC tint, front line look, fight feedback, units as vehicles | M–L | [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) | **ADOPTED** 12-01 (MP-0…MP-7; MP-6 = ural stand-in families until MCP bake) | #33 relations (hostility colours), #12 FoW residual, #36 VD-8 wrecks couple |
| **36** | Voxel damage: full VD queue on board §3 | M–L | [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) | **VD-D1 DONE** → VD-1 → VD-2 → OCC-P5 → VD-3 → VD-4 → VD-D2 → VD-D3 → VD-5…8 | VD-0 = #36.0 DONE; VD-2 rides #8; VD-4 = board §6 #12; VD-8 → #39 wrecks; DF-10 re-capture after VD-D3 |

Board §5c rows now owned by these plans: #7 transformer strikes → PG-6 · #12 flood force → VD-4 · #5 force markers → MP-7.

## W7 — Scale, air war and polish (added 2026-12-01)

Runs after / beside #36 (voxel damage). Lanes, owners, entry slices and file ownership are on the board §3.0; the plans hold
the slices and operator decisions.

| # | Program | Size | Plan | Entry slice | Lane |
|:---|:---|:---|:---|:---|:---|
| **40** | Destruction / render extras (heat shimmer, culling, GPU trees, collapse debris) | M | [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md) | DX-1 (with PH-0 / WS-0) → DX-5 | M, B |
| **41** | Play UI polish (strip, tray, rail, one window chrome) | M | [`plan_play_ui_polish_v1.md`](plan_play_ui_polish_v1.md) | UI-1 (UI-0 done) | C |
| **42** | Physics at scale (one clock, mover grid, sleep, water islands, attention) | L | [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) | PH-0 → PH-8a | M, A |
| **43** | World scale 400 / 3,000 / 10,000 km² max (residency, lazy gen, paging, overview) | L–XL | [`plan_world_scale_v2.md`](plan_world_scale_v2.md) | WS-0 → WS-1 | M, A |
| **44** | 3D units from one vehicle grammar (voxel mesher + Blender GLB) | L | [`plan_3d_units_v1.md`](plan_3d_units_v1.md) | U-1 | D |
| **45** | Air defence (physical missiles, radars, interceptors; `dam_flood_ad`) | L | [`plan_air_defense_v1.md`](plan_air_defense_v1.md) | AD-0 | E |
| **46** | Drone & munition families + research v2 | L | [`plan_drone_families_v1.md`](plan_drone_families_v1.md) | DR-2 | F |

## Side lanes (parallel, non-blocking)

| # | Item | Owner | Gate |
|:---|:---|:---|:---|
| **25** | Fire F7/F8 live eye + panel/tray polish + interchange look | operator / designer | Clear desktop |
| **26** | Artist Studio: ural full + bus load/night; S1–S2 refine | designer-mcp | Blender |
| **27** | Roads: line-tool hands-on; congestion/grading in dam dump | operator / coder | Can share a dam playcheck with #1 |
| **28** | Warehouse burn frames + 3 engine/tool bugs | Blender + coder-mcp | Spec already green. Shopfront/bunker tile art dropped 11-30 — reopen only after this pipeline works |
| **29** | Voxel occupation: one env-on play → Default-on | operator then coder | After W1 smoke if possible |
| **30** | Fold/re-grade: close voxel water, drone envelopes, burnt-stand save, 60s perf | coder | Board §5a rows |
| **31** | Archive comment-named dead docs when touching that code | any | Opportunistic |

## Third path — player features and gameplay needs

**Added 2026-12-17 (operator).** The primary waves fix and prove the simulation. The side lanes polish art, roads and look. The third path builds the player features ahead: authored content, trade and play between factions. It runs beside the others only where files do not collide. It never overtakes the Studio ingest top priority, and every slice is **PROPOSED** until the operator adopts it. #47 parity was adopted on 2026-12-17.

| # | Program | Size | Plan | Entry slice | Gate |
|:---|:---|:---|:---|:---|:---|
| **47** | Engine ↔ Studio parity (readiness) · **adopted 12-17** | M | [`plan_engine_studio_parity_v1.md`](plan_engine_studio_parity_v1.md) | PAR-0, PAR-NUM (open now, read-only/tests) | PAR-READY closes it; follows SEI waves 1–4; PAR-CRATE waits on CS-0 |
| **48** | Command Studio, live packages, blueprint rights | L | [`plan_command_studio_v1.md`](plan_command_studio_v1.md) | CSP-NAME (decision) | Build slices need PAR-READY |
| **49** | Requests and blueprint trade between factions | M–L | [`plan_command_studio_v1.md`](plan_command_studio_v1.md#slices) | CSP-TRADE | Faction relations R1 (`FEAT-16` card) |
| **50** | Multiplayer package sync | XL | [`plan_command_studio_v1.md`](plan_command_studio_v1.md#slices) | CSP-NET (decision only) | PH-1 determinism and CS-4 `engine_sim` |
| **51** | Gameplay needs: simulated jamming for the SEAD loop | M | [REV-FRONT](plan_military_presentation_v1.md#reading-a-contested-front) | GN-JAM | Independent; reuses air-defence coverage |

Order inside the path: **#47 → #48 → #49 → #50**, while #51 runs whenever combat files are free. Board waves 29–34 hold the cards. Parity also builds the first leaf crate (`studio_package`, PAR-PKG) as a pilot for the [crate split](plan_crate_split_v1.md), and its limits rule (one source, same verdict at every layer) applies to every later CSP slice. The source brief with corrections C1–C15 and open questions Q1–Q8 is [`command_stduio_dplomfeed.md`](../../prompts/designer_questions/command_stduio_dplomfeed.md). Look up subjects in the [keyword index](keyword_index_v1.md) instead of reading these plans whole.

---

## Parked items — decided 2026-11-30 (#32)

| Item | Decision | Now |
|:---|:---|:---|
| Faction alliances writer in play | **Unparked as a new program** — fuzzy political web, not a stance switch | #33 (R0 in W3, R1–R5 in W5) · [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) |
| Shopfront / bunker art | **Dropped** — bunkers ship via fortification modules | reopen after #28 works |
| Fire `smoke_volume` | **Unparked** | #34 (W5) |
| Raster migration (RGR-V2-001) + Material2d VFX port | **Retired** | reopen only as a bug if fire/water misaligns on zoom/pan |
| BQ-Q2 screenshot QC | **Closed** | — |
| DR-CITY-C6-BSN | **Charter dropped**; street furniture kept | #35 (W5) |
| Push origin | still operator | #24 (W0) |

Only "voxel occupation default-on" (#29) remains parked-with-a-trigger.

---

## Immediate next sessions (updated 2026-12-01)

W1 is closed (P1–P4 Accept, DF-10 locked). Next:

1. **#36** — voxel damage: VD-D2 ragged breach → VD-D3 erosion (board §3).
2. **Lane M** — the combined measure slice (#40 DX-1 + #42 PH-0 + #43 WS-0): numbers every W7 lane needs.
3. Then W7 lanes A–F in parallel (board §3.0), one agent per lane; #24 warnings any time.
