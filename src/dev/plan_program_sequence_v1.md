# PLAN-PROGRAM-SEQUENCE-v1 — how we get through the open list

| Field | Value |
|:---|:---|
| **Id** | **PLAN-PROGRAM-SEQUENCE-v1** |
| **Status** | **OPEN** 2026-11-30 · updated 11-30 with the parked-item decisions (#32) and new rows #33–#35 |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §NOW |
| **Rule** | One primary lane at a time on `master`. Parallel only when owners/files do not collide. Prefer S rule-breaks before L features. |

Numbered rows match the operator list (1–32) plus #33–#35 added when the parked items were decided. **Do not** pick a Later row while a Now/Next gate is open unless the operator says so.

---

## Wave map (primary path)

```text
W0 hygiene ──▶ W1 DamFlood promote close ──▶ W2 no-fake-data
                                                    │
                    ┌───────────────────────────────┼────────────────┐
                    ▼                               ▼                ▼
              W3 play integrity              W4 map editor     W5 domain depth
     (place, relations R0, growth, save)   (needs W1.P2)  (fog, rad, power, relations R1–R5,
                                                            smoke, street furniture…)
```

Parallel **side lanes** (operator / art / roads) may run beside W1–W2 when desktop/Blender is free — they never block W1 accept.

---

## W0 — Hygiene (S)

| # | Item | Size | State | Exit |
|:---|:---|:---|:---|:---|
| **23** | Lib tests + leftover warnings | S | **Tests DONE** 11-30 (`SaveFlushRequested` Option); warnings still open | `cargo test -p proc_A_dine01 --lib` 0 failed; CI `-D warnings` or known allowlist |
| **24** | Push `master` (ahead of origin) | S | Operator call | `git push` when ready — not a code gate |

---

## W1 — DamFlood promote + baseline (primary)

Plan: [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) · benchmark [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md).

| # | Item | Size | State | Exit |
|:---|:---|:---|:---|:---|
| **1** | P1 playcheck score lock | S | Code in; matrix **not** re-run | `playcheck.py --scene dam` scores == last green run |
| **2** | P2 terrain stamp (`TerrainStampRequest` + `TerrainEdited`) | M | OPEN | Valley tests unchanged; dam S0–S7 pass; editor brush can call the same API |
| **3** | P3 `ScenarioMapV1` + `--scenario`; harness out of `test_harness`; drop fixture roads | M | OPEN | DamFlood runs from files; `is_dam_flood()` only as alias. Map section reserves a `relations` seed (filled by #33 R0) next to `faction_start` |
| **4** | P4 cooling intakes / `StandCensus` / gauge surge / dump split | S–M | OPEN | Player nuclear draws cooling; book reads generic surfaces only |
| **5** | DF-3 capture Accept → DF-10 baseline lock | S | After P1–P3 matrix stable | Eye + stills; then `baseline_dam_v1.json` |

**Order hard rule:** 1 → 2 → 3 → 4 → 5. Do not lock DF-10 before P1–P3 scores are unchanged.

---

## W2 — No fake production data (S, rule)

| # | Item | Size | Exit |
|:---|:---|:---|:---|
| **6** | Delete `seed_stage7_behavioral_sim_session` fake beliefs | S | No PLACEHOLDER beliefs on Simulation enter |
| **7** | Delete or replace 8×8 FoW/jamming seed | S | Minimap FoW/EW empty until real writers exist (ties to #12) |

Do these right after W1 (or between P1 playcheck and P2 if playcheck is blocked on wall-time).

---

## W3 — Play integrity (M–L)

Depends on honest surfaces; save benefits from P3 map file later but can start after W2.

| # | Item | Size | Notes |
|:---|:---|:---|:---|
| **10** | Placement: real slope + road-access checks | M | Unblocks honest AI + player build; do before growth polish |
| **33** | Faction relations **R0** — model + seed + save ([`plan_faction_relations_v1.md`](plan_faction_relations_v1.md)) | M | Deletes `FactionStanceBook` + "slots 0/1 at war"; `Hostility` derived from the relation web; seeded from faction start config / scenario map. Before #9 (growth "help ally / defend" reads it) and before #8's faction slice (relation book saves itself) |
| **9** | Town growth reacts to player (metrics, auto-build policy, approve/reject) | M | After #10 so growth does not place on fake-pass terrain; ally/enemy reads come from #33 |
| **8** | Save/Load from play (pause Save, Load screen, sites/buffers/factions) | L | Slice: stub → sites → economy buffers → factions (relation book from #33); reuse overlays |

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

## Immediate next three sessions

1. **#1** — re-run `python tools/sim_review/playcheck.py --scene dam` (long enough for S0–S7); compare matrix to last green; mark P1 Accept or fix score drift.
2. **#2** — P2 terrain stamp API (valley = one stamp).
3. **#6** (or #23 warnings) — delete Stage-7 fake beliefs if playcheck is wall-clock blocked.

Then continue W1 through #5 before starting W3 L-items.
