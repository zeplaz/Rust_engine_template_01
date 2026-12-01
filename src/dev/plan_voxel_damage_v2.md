# PLAN-VOXEL-DAMAGE-v2 — keep building out voxel damage and destruction

| Field | Value |
|:---|:---|
| **Id** | **PLAN-VOXEL-DAMAGE-v2** |
| **Status** | **PROPOSED** 2026-11-30 — **VD-0 coded** (mask clear on commit; cancel skips DESTROYED) |
| **Builds on** | [`plan_destruction_presentation_v1.md`](plan_destruction_presentation_v1.md) (ADOPTED core) · [`plan_voxel_occupation_v1.md`](plan_voxel_occupation_v1.md) · archived charters in `docs/archive/2026-11-repo-cleanup/src-dev/` (`plan_destroy_t2_mask_v1`, `plan_struct_cascade_v1`, `plan_struct_role_v1`, `plan_debris_fx_v1`, `plan_disaster_proxy_v1`, `plan_stage_ring_v1`) |
| **Sequence** | [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) **#36** (VD-0 in W0 as a bug; VD-1… in W6) |

## 0. What exists (survey 2026-11-30)

```
strike → ballistics impact → BlastIntent ──► construction/blast.rs (sole writer, BlastProfile RON)
   ├─ BlastCraterBook (MASK_DAMAGED soot) ─► blast_ground_deform → GroundDeltaBook (crater bowl + rim)
   ├─ SiteColumnIntegrity / DamBody columns ─► MASK_DESTROYED / MASK_DAMAGED
   ├─ DestructibleDamage stages → CollapsePending (1.5 s) ─► demolish.rs execute_demolish_at_tile (only terminal path:
   │     blast, fire FireCollapseQueue, flood StructuralCollapseQueue, player demolish, undo) → SiteDestroyed
   ├─ structural_role (corner Foundation / perimeter Column / interior Facade) → structural_cascade
   └─ casualties (blast_casualties, vehicle_blast), ground ignition
DestructionMaskBook (u8) ─► full-image upload ("Tier 0") ─► ground_mask.wesl (DESTROYED drops ground to skirt, DAMAGED soot)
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
| 7 | Flood damage uses depth only (no ½ρv² flow force) — DamFlood breach wave hits like standing water | `disaster_proxy.rs` (board §5c #12) |
| 8 | Units/vehicles: no damage shells, no cover from rubble/fortifications for casualties, craters don't slow movement | D-6, D-9 |
| 9 | **Damaged dam still reads "operational".** After a strike blows out a large section, the site card says operational (status comes from construction phase only, `economy/facility_report.rs:98`) and the dam ops card reads `DamBody` only for crest height — no integrity, broken-column count, breach state or breach flow shown | operator playcheck 2026-11-30; `dam_ops_card.rs` |
| 10 | **Breach looks like straight columns pulled out.** `carve_dam_columns` (`construction/blast.rs`) keeps one integrity value per footprint tile, so a hit removes whole vertical columns with clean vertical faces; a blown concrete dam should show a ragged V/U notch, crumbling edges, spalled faces and rebar stubs, and the notch should **erode wider and deeper while water pours through** (voxels wearing away), not stay a fixed slot | operator playcheck 2026-11-30 |

## 2. Phases

| Phase | Scope | Accept |
|:---|:---|:---|
| **VD-0 mask lifecycle (bug, S)** | Mask cell owner rule: demolish marks DESTROYED; **site commit on a tile clears it to INTACT** (or to DAMAGED if rubble remains and is not cleared); undo/cancel of an unbuilt site does not mark DESTROYED; rubble heap ground stays visible | unit: destroy → rebuild → column drawn; undo leaves INTACT; dam playcheck: rebuilt site visible in PixelWorld |
| **VD-D1 dam damage read (S)** | site card + dam ops card show damage: status Operational → Damaged → Breached → Failed from `DamBody` integrity / broken columns / breach flow; integrity % and broken-column count; breach flow m³/s; gates/turbines disabled where their columns are gone; event-log entry on breach. Same status rule for any damaged site (`DestructibleDamage` stage), not just dams | after the dam strike the card says "Breached — 38% integrity, 3/12 columns down, 2,400 m³/s through breach" |
| **VD-D2 breach shape (M)** | damage per **voxel cell (column × height band)**, not per column: blast removes a rough crater-shaped volume with a noisy edge (seeded), cells around it go cracked/spalled; unsupported cells above a gap fall (overhang rule); voxel layer draws ragged faces, exposed rebar/aggregate tint and rubble at the toe | eye: a mid-dam hit leaves a ragged notch with crumbling edges, not straight slots |
| **VD-D3 breach erosion (M)** | while water flows through the notch, erosion wears away edge cells over time from local flow speed (reuse water field velocity + VD-4 force; concrete erodes slowly, embankment fill fast); notch widens/deepens, breach flow area grows with it (feeds `BarrierBreachSpec`), debris washes downstream into the sediment path | DamFlood: notch measurably widens during S7; breach flow rises with notch area; still matches the S7 wave-arrival score band |
| **VD-1 eye pass** | One sandbox/dam playcheck that lights every path: blast partial columns, collapse, cascade, flood proxy, fire collapse, rubble, dust. Fix what looks wrong; stills into `debug_runs/` | stills reviewed by operator; dump counts per path |
| **VD-2 save destruction** | save overlays for `GroundDeltaBook`, `BlastCraterBook`, column integrity, damage stages, mask (derive mask on load where possible) | save → load round-trip keeps craters, rubble, half-broken buildings |
| **VD-3 physical partial collapse** | fire and flood write per-column integrity like blast does (heat per column, flood per wet column); cascade walks roles column by column (lose a column → neighbours over span limit fall) instead of all-at-once | test: one burnt corner drops that corner + span, not the whole block |
| **VD-4 flood flow force** | ½ρv² from the water field's velocity on Foundation/Column tiles; dam breach wave damages more than still water | DamFlood: buildings in the breach path take more damage than equally deep still water |
| **VD-5 repair + rebuild** | repair order on a damaged site (works bill hauled by trucks, like bridge D-7); clear-rubble job then rebuild on the footprint; repair visuals (scaffold stage reuse) | play: damaged plant repaired by trucks; rubble cleared and rebuilt |
| **VD-6 ground read** | crater + rubble surface colour on the ground bake (scorch/soil/rubble tint); craters raise movement cost for formations and off-road vehicles | eye; formation path avoids crater field when a road exists |
| **VD-7 upload budget** | dirty-rect mask upload; Tier 1–3 per-frame byte/chunk budgets, on-screen chunks first | perf: battle-heavy tick stays under frame budget |
| **VD-8 units in the damage model** | rubble/fortification cover in casualties; vehicle/unit damage shells (feeds the military presentation plan's wreck visuals) | test: infantry in rubble take fewer blast casualties |

Out of scope (still deferred): PVS/portals, mesh shaders, rigid-body debris, unit SDF shells, screen-space heat distortion.

## 3. Rules

- `construction/blast.rs` stays the only blast writer; `demolish.rs` stays the only terminal funnel. New damage sources send requests/queues to them.
- Mask is presentation state derived from sim truth; it never decides gameplay.
- Voxel occupation (OCC-P5) default-on flip should land before VD-3 so column loss and occupation agree.
- Dam phases VD-D1..D3 keep `DamBody` the dam's damage truth (construction owns it); the water solver reads breach geometry from it and never writes back. VD-D3 erosion is a request from water (flow at notch cells) drained by construction.
- Order: VD-D1 can go any time (S); VD-D2 before VD-D3; VD-D3 after VD-4 (shares the flow-force term). DamFlood DF-10 baseline should be re-captured after VD-D3 since breach flow changes.
