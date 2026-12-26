# PLAN-VOXEL-DAMAGE-v2 — keep building out voxel damage and destruction

| Field | Value |
|:---|:---|
| **Id** | **PLAN-VOXEL-DAMAGE-v2** |
| **Status** | **DONE** 2026-12-01 — **VD-0…VD-8 + VD-D2/D3**; **OCC-P5 DONE**; VD-1 eye **PARKED**; vehicle shells residual → #39 |
| **Builds on** | [`plan_destruction_presentation_v1.md`](plan_destruction_presentation_v1.md) (ADOPTED core) · [`plan_voxel_occupation_v1.md`](plan_voxel_occupation_v1.md) · archived charters in `docs/archive/2026-11-repo-cleanup/src-dev/` (`plan_destroy_t2_mask_v1`, `plan_struct_cascade_v1`, `plan_struct_role_v1`, `plan_debris_fx_v1`, `plan_disaster_proxy_v1`, `plan_stage_ring_v1`) |
| **Sequence** | [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) **#36** (VD-0 in W0 as a bug; remainder in W6). Board ids: **36.D1**, **36.1…36.8**, **36.D2**, **36.D3** |

## 0. What exists (survey 2026-11-30)

```
strike → ballistics impact → BlastIntent ──► construction/blast.rs (sole writer, BlastProfile RON)
   ├─ BlastCraterBook (MASK_DAMAGED soot) ─► blast_ground_deform → GroundDeltaBook (crater bowl + rim)
   ├─ SiteColumnIntegrity / DamBody columns ─► MASK_DESTROYED / MASK_DAMAGED
   ├─ DestructibleDamage stages → CollapsePending (1.5 s) ─► demolish.rs execute_demolish_at_tile (only terminal path:
   │     blast, fire FireCollapseQueue, flood StructuralCollapseQueue, player demolish, undo) → SiteDestroyed
   ├─ structural_role (corner Foundation / perimeter Column / interior Facade) → structural_cascade
   └─ casualties (blast_casualties, vehicle_blast), ground ignition
DestructionMaskBook (u8) ─► full-image upload ("Tier 0") ─► ground_mask.wesl (DESTROYED rubble tint, DAMAGED soot; no vertex moves)
                       └─► remesh_priority chunks (T2b) ; layers.rs skips DESTROYED columns, draws integrity / stage fracs
aftermath: rubble.rs heaps → GroundDeltaBook (roads blocked, ecology, sediment) ; blast_dust 12 s / collapse dust 6 s
```

Status: almost all of this is **unit-tested but not seen live** (only lit voxel ground and blast craters have a capture).

## 1. Problems found

| # | Problem | Evidence |
|:---|:---|:---|
| 1 | **Mask is never cleared.** Nothing outside tests writes `MASK_INTACT`. Ground under every demolished footprint stays dropped to the skirt (may hide the rubble heap); a new building on a once-destroyed tile is skipped by `layers.rs:675` (invisible in PixelWorld); undo/cancel marks DESTROYED too | grep `MASK_INTACT` (2026-11-30) |
| 2 | Nothing destruction-related is saved: craters, rubble, column integrity, damage stages, mask | no `src/io` reference to `GroundDeltaBook`, `BlastCraterBook`, `SiteColumnIntegrity`, `DestructibleDamage`, `DestructionMaskBook` |
| 3 | No building repair / rebuild-on-rubble (only bridges and power lines repair) | D-7 deferred |
| 4 | Fire and flood damage are stage patterns, not physical columns; flood cascade jumps Foundation → all load-bearing | `disaster_proxy.rs`, `structural_cascade.rs` |
| 5 | Craters have height but no colour beyond soot; rubble has no surface colour | D-9 "not taken" |
| 6 | Mask upload copies the whole image on any change; Tier 1–3 budgets never implemented (`tier2_budget_exhausted` never set) | `destruction_mask.rs` |
| 7 | Flood damage uses depth only (no ½ρv² flow force) — DamFlood breach wave hits like standing water | `disaster_proxy.rs` (board §6 #12) |
| 8 | Units/vehicles: no damage shells, no cover from rubble/fortifications for casualties, craters don't slow movement | D-6, D-9 |
| 9 | **Damaged dam still reads "operational".** After a strike blows out a large section, the site card says operational (status comes from construction phase only, `economy/facility_report.rs:98`) and the dam ops card reads `DamBody` only for crest height — no integrity, broken-column count, breach state or breach flow shown | operator playcheck 2026-11-30; `dam_ops_card.rs` |
| 10 | **Breach looks like straight columns pulled out.** `carve_dam_columns` (`construction/blast.rs`) keeps one integrity value per footprint tile, so a hit removes whole vertical columns with clean vertical faces; a blown concrete dam should show a ragged V/U notch, crumbling edges, spalled faces and rebar stubs, and the notch should **erode wider and deeper while water pours through** (voxels wearing away), not stay a fixed slot | operator playcheck 2026-11-30 |

## 2. Phases (board queue)

Live board: [`coder_todos_v1.md`](coder_todos_v1.md) §3a. Pick order: **VD-D1 → VD-1 → VD-2 → OCC-P5 → VD-3 → VD-4 → VD-D2 → VD-D3 → VD-5 → VD-6 → VD-7 → VD-8**.

| Board id | Phase | Scope | Accept | Queue |
|:---|:---|:---|:---|:---|
| **36.0** | **VD-0** mask lifecycle (S) | Demolish marks DESTROYED; **site commit clears to INTACT** (or DAMAGED if rubble remains); undo/cancel of unbuilt site does not mark DESTROYED | destroy → rebuild → column drawn; dam playcheck rebuilt site visible | **DONE** 11-30 |
| **36.D1** | **VD-D1** dam damage read (S) | Site/dam cards: Operational → Damaged → Breached → Failed from `DamBody` / `DestructibleDamage`; integrity %; broken columns; breach m³/s; event log | **DONE** — `construction/damage_read.rs`; dam ops + site card; escalate log to `PlayerEventLog` |
| **36.1** | **VD-1** eye pass (M) | One sandbox/dam playcheck lights blast, collapse, cascade, flood proxy, fire collapse, rubble, dust; stills in `debug_runs/` | operator stills + dump counts | **PARKED** (dump/scenario gaps; revisit after OCC-P5/VD-3) |
| **36.2** | **VD-2** save destruction (M) | Overlays for `GroundDeltaBook`, `BlastCraterBook`, column integrity, damage stages, mask | **DONE** — `io/save/destruction_overlay.rs` + hydrate chain; 7 unit tests green |
| **36.3** | **VD-3** physical partial collapse (M) | Fire/flood write per-column integrity; cascade by span, not all-at-once | **DONE** — span-local cascade; flood/fire carve `SiteColumnIntegrity`; corner flood does not demolish whole pad |
| **36.4** | **VD-4** flood flow force (M) | ½ρv² from water velocity on Foundation/Column | **DONE** — `flood_effective_depth_m` / `flood_column_integrity(depth, speed)` via `WaterTileProbe::flow` |
| **36.D2** | **VD-D2** breach shape (M) | Damage per voxel cell (column × height band); ragged notch, spall, overhang fall | **DONE** — `carve_dam_columns` bowl + ragged lip + spall ring + overhang settle |
| **36.D3** | **VD-D3** breach erosion (M) | Flow erodes notch edges; breach area grows; debris to sediment | **DONE** — `widen_breach_notch_along_span` undercuts notch lips (neighbours along the span, any river direction); failed columns → existing rubble path; DF-10 re-capture residual |
| **36.5** | **VD-5** repair + rebuild (M) | Repair order + clear-rubble + rebuild; scaffold visuals | **DONE** — `site_repair.rs` + HUD `DamAction::RepairStructure` (`dam_ops_card.rs`); scaffold/trucks residual |
| **36.6** | **VD-6** ground read (S–M) | Crater/rubble tint on ground bake; crater movement cost | **DONE** — `ground_scar.rs` + shader RUBBLE/SCORCH; `ground_scar_speed_mul` offroad cost |
| **36.7** | **VD-7** upload budget (M) | Dirty-rect mask upload; Tier 1–3 budgets | **DONE** — dirty-rect Tier 0 fill + `PresentationUploadRing` Tier-2 soft budget gates scar |
| **36.8** | **VD-8** units in damage model (M) | Rubble cover; vehicle damage shells → #39 wrecks | **DONE** — `rubble_blast_cover01` in blast casualties; vehicle shells residual → #39 |

Out of scope here: PVS/portals, mesh shaders, rigid-body debris, unit SDF shells, heat distortion — re-judged and sliced in [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md) (DX-1…6; mesh shaders / Hi-Z / per-unit volumes parked).

## D-7 clearance and repair proposal (deferred)

Keep the destroyed site and its rubble footprint until construction accepts a clearance job. Preview the occupied tiles, access route, labour, material bill and remaining usable frontage before commitment. The player can leave the rubble, clear it for open ground or commission a later rebuild. Do not reserve a replacement building automatically.

1. Use a durable job identity tied to the damage episode, target and operation. Construction reserves crews and records delivered work once. Retry and reload resume the ledger. Cancel releases outstanding reservations and retains consumed work. Repeated completion must be a no-op.
2. Clearance removes only the recorded debris contribution through the existing terrain owner. Preserve subsequent grading. Release the obstructed footprint after acknowledgement. Rebuild requires a new placement check and its own bill through the construction funnel.
3. In `src/construction/bridges.rs`, `apply_bridge_repairs_system` currently lets a missing works book or entry fall through to repair after flood checks. Require an explicit world-funded exemption or a settled repair bill before calling `repair_bridge_record`. Keep missing paid records pending. Recheck flood safety after delivery without charging twice.

Acceptance after adoption covers repeated enqueue, partial delivery, cancel, save/load, duplicate completion, missing bill, exempt bridge and renewed flooding. Compare labour and material deltas per job ID. Inspect an opening between two buildings before clearance, after clearance and after an optional rebuild. A player must be able to keep that opening.

## 3. Rules

- `construction/blast.rs` stays the only blast writer; `demolish.rs` stays the only terminal funnel. New damage sources send requests/queues to them.
- Mask is presentation state derived from sim truth; it never decides gameplay.
- Voxel occupation (OCC-P5) default-on flip should land before VD-3 so column loss and occupation agree.
- Dam phases VD-D1..D3 keep `DamBody` the dam's damage truth (construction owns it); the water solver reads breach geometry from it and never writes back. VD-D3 erosion is a request from water (flow at notch cells) drained by construction.
- Order: VD-D1 can go any time (S); VD-D2 before VD-D3; VD-D3 after VD-4 (shares the flow-force term). DamFlood DF-10 baseline should be re-captured after VD-D3 since breach flow changes.
