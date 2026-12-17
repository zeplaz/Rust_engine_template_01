# PLAN-PHYSICS-SCALE-v1 — what "physics" means for this game, and how it scales to huge maps

| Field | Value |
|:---|:---|
| **Id** | **PLAN-PHYSICS-SCALE-v1** |
| **Status** | **PROPOSED** 2026-12-01 — operator decisions + review notes folded in 12-01 (§2, §3, §5, §6); replaces scattered PHYS-* intent |
| **Couples** | ref-books PHYS-01…11 ([`ref_books_index/adoption.tsv`](ref_books_index/adoption.tsv), [`plan_ref_books_upgrade_v3.md`](plan_ref_books_upgrade_v3.md) §PHYS) · [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md) DX-1 / DX-4 · water ([`plan_water_depth_truth_v1.md`](plan_water_depth_truth_v1.md)) · fire / atmosphere ([`plan_shared_atmosphere_weather_fire_v1.md`](plan_shared_atmosphere_weather_fire_v1.md)) · world scale (`world_map_scale_v1.md`, archived) |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §3c — program **#42** (ids **PH-***); lanes / pickup order in board §3.0 · sequence wave **W7** ([`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)) |

## 0. Decision (recommended)

**Fields first, one sim clock, sleep everywhere, no general rigid-body engine.**

This is a strategy war sim on huge maps: the physics that matters is **fields** (water, fire, heat, wind, ground) and
**many cheap movers** (trucks, formations, projectiles), not stacks of colliding bodies. The current direction — a map-sized
shallow-water solver, cellular fire, kinematic ballistics with swept DDA, event-driven blast / collapse, ground deltas — is
right for that. A rigid-body crate (avian / rapier) would add a second world, a second clock and a determinism risk, and
buy features the game does not use. It stays parked with a trigger (§4).

What is wrong today is not the choice of physics but **how it scales**: several systems walk the whole map every frame,
mover avoidance is O(n²), three systems run on frame time (not deterministic), and storage is whole-map dense. This plan
fixes those, in order of payoff.

## 1. Inventory (survey 2026-12-01)

| System | Model | Clock | Active region / sleep | Scale problem |
|:---|:---|:---|:---|:---|
| Water `SurfaceWaterField` (`systems/water/surface_water.rs`) | 2D virtual pipes, 1 cell = 1 tile (16 m); `LevelPool` + `VirtualPipes` | own 200 ms water clock, CFL sub-steps 1..256 | **yes** — 16×16 tile sleep/wake islands | CFL sub-steps set by the deepest active cell for **all** awake tiles; hitch-dependent step cap (wall clock); single-threaded; whole-map dense arrays; seeds only after every chunk exists |
| Rain / infiltration / sediment | per cell | 30 s slow pass / per call | partial | sediment `wash_moves` loops full w×h |
| Fire cell spread (`systems/fire/cell_spread.rs`, `chunk_fire_overlay.rs`) | 8-neighbour anisotropic on 32² chunk matrices | **frame `Time::delta_secs`** | quiet-chunk short path + wake | iterates **all chunks ×3** every frame; serial; not deterministic; `ChunkSimLod` only scales dt |
| Embers (`ember_physics.rs`) | closed-form kinematics | pure fns | — | `FIRE_TILE_METERS = TILE_METRES_GAMEPLAY` (16 m; PH-8a) |
| Atmosphere clipmap (`substrate/atmosphere`) | semi-Lagrangian, L0 128² (1 texel = 1 chunk) | **frame time** | GPU upload budget only | fixed origin, 4096-tile cap; whole L0 every frame |
| Weather field | 1 km cells, 2–8 pressure systems | sim clock | coarse by design | fine |
| Ballistics (`combat/ballistics.rs`) | kinematic + swept DDA | sim clock (1 s steps) | — | fine (O(flights × cells)) |
| Blast / damage / collapse / cascade / rubble | event-driven, local disk / footprint | events | local | fine |
| Ground deltas (`GroundDeltaBook`) | whole-map `Vec<f32>` + journal | events | — | dense storage |
| Potential-field steering (`navigation/potental_feild_nav.rs`) | seek + separation + avoidance | **every frame** with step dt | none | **O(n²)** neighbour scan; `find_tile_at_position` scans every `Tile` entity (and finds nothing under chunk-authoritative storage) |
| Road vehicles / truck order sim | kinematic filter / leg fraction | sim clock (orders: attention tier) | attention tier + plan budget | fine |
| Formations | tile stepping | combat clock | — | O(formations), fine |
| Off-road speed field | whole map | terrain change / 5 sim-min | none | full rebuild |
| Collision (`systems/collision`) | **empty** (CQ-55 deleted the O(n²) pipeline) | — | — | PH-2 mover grid: `systems/navigation/mover_grid.rs` (`MoverSpatialGrid`, 12-05) |
| Particles / dust | GPU, visual only | — | caps | fine |

No physics crate in `Cargo.toml` / `Cargo.lock`. No measured ms numbers are recorded for any of these.

## 2. Scale targets (decided 2026-12-01, raised same day)

Map sizes are owned by [`plan_world_scale_v2.md`](plan_world_scale_v2.md): **base ≈ 400 km² (1248²)**, **large ≈ 3,000 km²
(3424²)**, **max ≈ 10,000 km² (6240²)** at 16 m tiles (revised 12-02; earlier 300 / 500 / 10,000 / 25,000 targets superseded).

- **Baseline is a ≈ 400 km² theatre with several fronts active at once**; 80–90 % of it is unvisited / dormant / far from the
  camera at any time — active-region work (PH-3 / PH-4 / PH-6) carries the baseline, and **chunked / paged storage is required** (now WS-1 / WS-2 in the world-scale plan).
- **Movers: 2,000–5,000+ active** (trucks, formation members, shells, missiles, interceptors) across the theatre.
- **Frame**: release p95 < 33 ms in the stress scene with fire, flood, convoys and missile / air-defence salvos all active.
- **Determinism: required, early** — same seed + same inputs ⇒ same dump, and 1× vs 10× give the same state at the same sim
  time. Needed now for air-defence / strike balance (AD-9) and regression debugging; lockstep multiplayer later rides on it.
- **Body contact: none in v1** — convoy spacing, formation spacing, queues, blast and light intercept debris use spatial
  queries + speed / clearance rules + ballistic / blast events; the rigid-body crate stays parked.

## 3. Slices (in order of payoff)

| Id | Slice | Size | Deps | Accept |
|:---|:---|:---|:---|:---|
| **PH-0** | **Measure**: per-system ms in the dump (water solver + sub-steps + awake tiles, fire tick + awake chunks, steering + movers, atmosphere, sediment, off-road rebuild) — shares DX-1; a **large-map stress scene** (`--test bigmap`: **≈ 400 km² base, 1248²** — with several fronts at once: a river + dam flood, a fire front, 500+ trucks, formations, and missile / air-defence salvos, 2,000–5,000 movers total) for playcheck | S–M | — | **DONE** 12-01 — `system_ms` dump + `--test bigmap` entry; multi-front content residual |
| **PH-1** | **One clock**: fire tick, atmosphere advection and steering advance on `SimStepClock` / `SimTimeMicros` (fixed sub-steps), not frame `Time`; water step folding stops using the wall-clock hitch cap | M | PH-0 | two runs, same seed, same dump (fire burnt cells, water volumes, mover tiles); speed 1× vs 10× give the same sim state at the same sim time | **PARTIAL** 12-04 — `FixedSimSteps` / `SimSubStepClock`; fire on whole steps, advect + steering per 0.2 s sub-step, water per tick with backlog carry; exact up to 4 sub-steps per frame, folded beyond (cost); unit tests prove frame-slicing independence; playcheck 1×/10× dump compare left |
| **PH-2** | **Mover spatial grid**: one uniform hash grid (cell ≈ 2 tiles, rebuilt per step, sole writer) for neighbour queries — steering separation / avoidance, blast casualty queries, later debris; `find_tile_at_position` → direct field index | M | PH-0 | **DONE** 12-05 — steering ~linear (5k movers 129 → 3 ms per pass, bit-identical output); chunk-authoritative storage still open |
| **PH-3** | **Visit only what is awake**: fire keeps an active-chunk set (awake + ring), sleeping chunks not iterated; sediment over wet active tiles only; off-road field rebuilt per dirty chunk; rain slow pass budgeted per frame | M | PH-1 | idle-map frame cost flat as map size grows (stress scene at 512² vs 2048²) |
| **PH-4** | **Water per-island stepping**: CFL sub-steps per awake island (a deep reservoir no longer forces 256 sub-steps on the whole river); optional deterministic parallel island stepping (fixed partition, double buffer). **Seams (risk §6.1)**: islands step at different rates, so faces between them are **flux-conservative** — the finer island accumulates its face flux over its sub-steps and the coarser neighbour applies the sum once per its step (multi-rate, mass in = mass out), with the stable dt bounded by both sides of a face; no level / volume oscillation or leak at seams | M–L | PH-0, PH-1 | same DF-10 matrix; solver ms down on `--scene dam` with the reservoir full; **seam test**: deep reservoir island beside a shallow channel island conserves total volume to < 1e-4 over 1 h sim and shows no face oscillation |
| **PH-5** | *(moved to [`plan_world_scale_v2.md`](plan_world_scale_v2.md) WS-1 / WS-2)* **Big-world storage**: chunk-authoritative terrain as play default (retire `PerTileEntities` in play); water / ground-delta / off-road storage chunked and allocated on demand (unvisited terrain costs ~nothing); water seeds per chunk as chunks load; atmosphere L0 sized to the world or camera-following | L | PH-3 | the 1152² stress scene and a 2048² map load and play within a memory budget; no whole-map dense `Vec` per field |
| **PH-6** | **Attention tiers for fields**: far / dormant regions step water on coarse cells (2×2) and fire at lower cadence; player-focus regions full rate (`SimAttentionFrame`, already used by logistics / AI). **Tier changes (risk §6.2)**: restrict / prolong conservatively (coarse cell = sum of fine volumes; on refine, split by bed height so the water surface is flat, total kept exactly), hysteresis on promote / demote, coarse↔fine faces use the PH-4 conservative seam rule, and an event in a far region (dam breach, river surge, new fire) **promotes it before** the event steps | M | PH-3, PH-4 | stress scene p95 target met with a far flood + near fire; **tier test**: a far flood that enters focus keeps total volume to < 1e-4 and shows no step / ring at the tier edge |
| **PH-7** | **Debris** — DX-4 kinematic collapse chunks (presentation only) use the PH-2 grid only if chunks ever need to avoid each other (they do not today) | — | — | see DX-4 |
| **PH-8a** | **Fire / ember scale reconcile (risk §6.3), early**: `FIRE_TILE_METERS = 4.0` in `ember_physics.rs` vs the 16 m sim tile — one tile-metre constant for fire spread, ember landing offsets, chunk indexing and the atmosphere / fire field mapping; audit every fire / ember / atmosphere conversion; tests that an ember travelling N m lands N / 16 tiles away and that spread rates are per 16 m cell | S | — | **DONE** 12-02 — `FIRE_TILE_METERS = TILE_METRES_GAMEPLAY`; tests pass; DamFlood fire-zone unchanged |
| **PH-8** | **Ledger hygiene** — V4-PHYS11 deferred after CQ-55. CQ-53 steering runs in `NavSets::MotionCalculation`. | S | — | **DONE** 2026-12-16 |

Order: **PH-0** (measure + 400 km² stress scene) → **PH-8a** (fire / ember scale, before anything builds on fire) → **PH-1**
(one clock — mandatory early) → **PH-2** (mover grid, 2,000–5,000 movers) → **PH-3** (sleep-aware) → **PH-4** (water islands,
conservative seams) → **WS-1 / WS-2** (chunked / paged storage, world-scale plan) → **PH-6** (attention tiers, conservative
tier changes). PH-8 closed on 2026-12-16 after the ledger reconciliation.

### PH-1 architecture review · 2026-12-16 · PARTIAL

In `src/systems/sim_control.rs`, `advance_sim_tick` writes gameplay `SimTimeMicros` in
`Update / SimControlSystemSet::AdvanceSimTick`. It explicitly precedes `advance_sim_step_clock`,
the sole whole-step publisher. The sibling `advance_sim_substep_clock` has no equivalent
ordering edge here. Both anchor on their first reading. Whole steps above 30 per frame
are discarded upstream of water's own backlog in `water/solver_tick.rs`. Atmosphere
advection and navigation steering fold five or more 0.2 s steps into one integration.

Fire folds earlier. With an established clock at step 7, two seconds due together give
`FixedSimSteps::whole_steps()` = `(9, 2.0)`. Separate frames give `(8, 1.0)` then
`(9, 1.0)`. In `src/systems/fire/`, `chunk_fire_overlay.rs` uses the final index for
embers and `ember_spot_ignition.rs` hashes it for probability and trajectory. The first
draw disappears. Surface fire and entity exposure also integrate the combined duration.
This is a source trace. The size of any resulting state difference remains unmeasured.

**PH-1 decision (2026-12-17).** Order both publishers after the same time write and
anchor them together. Separate requested elapsed time from the completed simulation
boundary. Bound work per update and retain all excess after the existing wall-time clamp.
Use the oldest outstanding interval first. Advance the completed second only after
its five ordered 0.2 s substeps and associated fire draws complete. Carry the substep
cursor if a frame ends mid-second. Never run independent catch-up loops per domain.

Pause freezes pending time and any partially completed interval. One manual step
advances exactly one gameplay second from the completed boundary, consuming five
substeps in order. Increase requested and completed time equally so prior debt is
unchanged. Ignore paused wall time. On resume continue from the new completed boundary
without repeating an index. Rebase both cursors together on explicit reset.

**CLOCK-DEBT reference.** From an anchored zero, 32.5 s at a whole-step cap of 30
currently gives `due_steps` a new boundary of 32.5 s with only 30 completed steps.
Splitting at 30 s gives 32 steps and a boundary of 32 s. The target whole-step
accounting retains 2.5 s after processing 30 steps, then 0.5 s after catching up.
The integrated substep budget may require more frames. Compare at equal completed
boundaries. No global schedule edits are authorized by this design.

**Gate.** Compare split and grouped updates from the same initial state, including two
fire ticks, five substeps and a cap overflow followed by catch-up. Check indices and
state after pause and resume. Run the board's wrapped `sim_control` tests and retain two
independent DamFlood seed 77 dumps at each of 1× and 10×, setting speed separately.
Record run IDs, actual completed simulation time and outstanding work. Compare burnt
cells, water volumes and mover tiles within and across speeds at the same completed
boundary. Missing fields or unequal boundaries leave the gate open.

## 4. Parked (deferral registry rows)

| DR | Item | Class | Unblock when |
|:---|:---|:---|:---|
| DR-PHYS-RIGIDBODY | Rigid-body crate (avian / rapier): vehicle-vs-vehicle contact, tumbling debris that collides, ragdolls | product_blocked | a gameplay plan needs body–body contact **and** it can run deterministically on `SimStepClock` with sole-writer rules (avian preferred: Bevy-native ECS) |
| DR-PHYS-GPU-WATER | Water solver on the GPU (authority, with readback) | product_blocked | PH-4 + PH-6 still miss the stress-scene target |

## 5. Operator decisions (2026-12-01)

1. **Map size** (revised 12-02): base ≈ 400 km², large ≈ 3,000 km², max ≈ 10,000 km² — see [`plan_world_scale_v2.md`](plan_world_scale_v2.md).
   Chunked / paged storage (WS-1 / WS-2) is required at this scale.
2. **Movers**: 2,000–5,000+ active, validated in `--test bigmap` with 500+ trucks plus fire, water and missile / air-defence
   salvos.
3. **Determinism**: yes — PH-1 is mandatory and early (balance tuning AD-9, regression debugging; lockstep later).
4. **Body contact**: none in v1; the rigid-body crate stays parked (DR-PHYS-RIGIDBODY).

## 6. Risks and how the slices handle them

1. **Per-island CFL seams (PH-4)**: a deep reservoir island (up to 256 sub-steps) beside a shallow channel island (1–2) can
   oscillate or leak at the shared faces → multi-rate **flux-conservative faces** (fine side accumulates, coarse side applies
   the sum), dt bounded by both sides, and a volume-conservation seam test in the acceptance.
2. **Coarse far-field water (PH-6)**: volume drift or edge steps when a far flood enters focus or a dam / river event fires →
   conservative restriction / prolongation, hysteresis, the same seam rule at tier edges, promote-before-event, and a tier
   volume test.
3. **Fire / ember scale mismatch (PH-8a)**: `FIRE_TILE_METERS = 4.0` vs 16 m tiles can hide off-scale spread / ember / indexing
   bugs → **reconciled 12-02** (`FIRE_TILE_METERS = TILE_METRES_GAMEPLAY`); before PH-1 – PH-3 touch fire.
4. **Determinism regressions**: any system that reads frame `Time` reintroduces drift → PH-1 adds a 1× vs 10× same-state test to
   the playcheck matrix so it cannot silently come back.
