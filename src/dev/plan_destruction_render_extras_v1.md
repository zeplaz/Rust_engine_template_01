# PLAN-DEST-EXTRAS-v1 — the five "out of queue" render / damage extras, re-judged

| Field | Value |
|:---|:---|
| **Id** | **PLAN-DEST-EXTRAS-v1** |
| **Status** | **PROPOSED** 2026-12-01 |
| **Replaces** | the "Explicit DEFER" rows in [`plan_destruction_presentation_v1.md`](plan_destruction_presentation_v1.md) §DEFER and the "Out of queue" line in [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) |
| **Couples** | [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) (VD-3 collapse, VD-7 upload budget, VD-8 wrecks) · [`plan_final_gpu_presentation_v1.md`](plan_final_gpu_presentation_v1.md) ES-4 smoke · [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) MP-6 · ref-books RND-02 / RND-12 residuals |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §3a — program **#40** (ids **DX-***); lanes / pickup order in board §3.0 · sequence wave **W7** ([`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)) |

## 0. Why re-judge

Five items were parked together on 2026-11 as "out of queue": PVS/portals, mesh shaders, rigid-body debris, unit SDF shells,
screen-space heat distortion. Parked as a list, none of them can ever be picked. Looked at one by one against the code
(survey 2026-12-01), two are the wrong tool for this game, one is the right goal under the wrong name, and two are real
features with a cheap path. This plan keeps what helps the game, says how, and parks the rest with a concrete trigger
(each parked item has a **DR-*** row in [`plan_deferral_registry_v1.md`](plan_deferral_registry_v1.md)).

The game: an open heightfield seen from above (PixelWorld3D orbit cam, pitch 25–85° below the horizon; no interiors), plus
the flat 2D map. Debug `--scene dam` frame time today: avg **71 ms**, p95 **191 ms** (playcheck 2026-12-01), and the dump's
`frame_ms` is often 0.0 — there is no draw-count / cull data.

## 1. Verdicts

| Item | What exists (file) | Verdict | Why |
|:---|:---|:---|:---|
| **PVS / portals** | No occlusion of any kind. `gpu_frustum_cull.rs` culls fire particles only; PixelWorld culling `PixelWorldCulling` (`render/pixel_world/mod.rs:57`) is **off by default** (`PIXEL_WORLD_CULL=1`); tree chunks all stay live | **Drop as named → do "culling ladder" (DX-1…3)** | Portals/PVS need enclosed cells; an open heightfield seen from above has none. The real need — draw less — is met by default-on chunk culling, GPU tree instances and measurement first |
| **Mesh shaders / meshlets** | wgpu 30 has `EXPERIMENTAL_MESH_SHADER` (native, driver-dependent); Bevy 0.20 only a raw `create_mesh_pipeline` (no `PipelineCache` / materials); `bevy_pbr` `meshlet` feature off | **Park (DR-DEST-MESHSHADER)** | The cost is CPU remesh into `Assets<Mesh>` (terrain 64² chunks, per-chunk tree meshes, site massing), not vertex throughput. Experimental API + mandatory fallback path. Revisit only if DX-2 shows the GPU vertex-bound after DX-3 |
| **Rigid-body debris** | No physics crate (PHYS-09 / PHYS-11 chose none). Collapse = `CollapsePending` 1.5 s → broken column heights → rubble heap `GroundDeformOp` (`construction/rubble.rs`) + dust puffs (`fire_vfx/blast_dust.rs`) | **Do the cheap version (DX-4)** | Collapses read as "column drops, heap appears". Short-lived **kinematic chunks** (gravity + bounce on the heightfield, no collisions between chunks, seeded) give the tumble without a physics world, determinism risk or a second collision writer |
| **Unit SDF shells** | No 3D unit geometry at all: PixelWorld shows `UnitSymbol` drapes; 2D sprites + wreck sprites (`presentation/formation_view.rs`); MP-6 uses `ural_01` stand-ins | **Re-scope (DX-6 → DX-7), shells parked (DR-DEST-UNITSHELL)** | A damage shell needs a 3D unit to wrap. First give units a voxel body and a damaged / wreck state (rides VD-8); per-unit damage volumes only if combat starts reading them |
| **Heat distortion** | 9-line no-op stub `assets/shaders/experiments/atmosphere/heat_distortion.wgsl`; no custom post pass; no depth prepass on the PixelWorld camera; heat sources exist (GPU fire field textures, `FireVisualFrame.chunk_heat`, atmosphere clipmap `heat_distortion` channel) | **Do early (DX-5) — operator priority 12-01** | Wanted in as soon as possible. DX-5 builds the one fire-field → screen heat mask; ES-4 smoke columns then reuse it (no second extraction) |

## 2. Slices (in order)

| Id | Slice | Size | Deps | Accept |
|:---|:---|:---|:---|:---|
| **DX-1** | **Measure the frame**: real `frame_ms` in the dump (fix 0.0), per-layer draw / instance / triangle counts for PixelWorld (terrain, trees, sites, water, particles), remesh ms per frame; playcheck matrix rows (counts, no verdicts in the binary) | S | — | **DONE** 12-01 — `perf.frame_ms` + `pixel_world` remesh/live counts in dump (per-layer draw/tri residual) |
| **DX-2** | **Default-on PixelWorld culling**: `PixelWorldCulling` on by default (env forces off); cull tree + site chunks against the camera ground footprint with a margin for tall props; check the known NoCpuCulling invisibility gotcha (`matrix.md:90`) on fire / clouds | S | DX-1 | **DONE** 12-02 — default on; `PIXEL_WORLD_CULL=0` off (eye stills residual) |
| **DX-3** | **GPU tree instances in PixelWorld**: replace per-chunk CPU tree meshes with an instance buffer (position, species, LOD, burn state) culled by the existing `gpu_frustum_cull.rs` kernel (shared kernel, no clone); CPU remesh only on stand changes | M | DX-2 | tree remesh ms ≈ 0 on camera moves; same look (stills); RND-02 "veg GPU instance" residual closed |
| **DX-4** | **Kinematic collapse debris**: on `CollapsePending` / blast `SiteDestroyed`, spawn N voxel chunks (size and colour from site material, count from footprint, seeded by site id); gravity + damped bounce on `PixelWorldTerrainField`; settle ≤ 4 s then fade into the existing rubble heap (rubble stays the sim truth). Presentation only — never writes sim; cap live chunks (e.g. 256); one system per step | S–M | — (VD-3 nicer) | a blast collapse and a fire collapse each show chunks tumbling into the heap (stills / short capture); no change in `sim_run_dump` counts; cap respected under a multi-strike |
| **DX-5** | **Heat shimmer** (priority): (a) heat mask — render hot fire instances + fresh blast cores from `FireVisualFrame` / `BlastDustBook` into a small offscreen mask (half-res, R8) with the PixelWorld camera, depth-tested against terrain; this is the shared fire → screen read ES-4 will reuse; (b) Core3d post-tonemap `ViewNode` (template: `bevy_post_process` effect stack) offsetting screen UVs by animated noise × mask, rising with height; (c) flat 2D map variant on Core2d from the same mask source; off at far zoom / low visual budget | M | DX-1 (cost numbers) | **DONE** 12-02 — GPU splat + Core3d/Core2d post; soft height+NDC depth (true depth-prepass parked) |
| **DX-6** | *(moved to [`plan_3d_units_v1.md`](plan_3d_units_v1.md) U-1…U-4)* **Voxel unit bodies**: formations and trucks get small voxel bodies in PixelWorld (the truck box path in `render/pixel_world/roads.rs` generalised: hull + turret / bed by kind), facing from the route (as trucks now); damaged tint + missing parts by strength; wreck shell held `WRECK_HOLD_SECS` then rubble — this is the VD-8 / MP-6 visual | M | VD-8, MP-6 | units read as vehicles in the voxel view; a destroyed unit leaves a wreck that clears; no change to combat numbers |
| **DX-7** | *(parked)* per-unit damage volume (small voxel grid per vehicle) read by combat for hit location | L | DX-6 + a combat need | only when a combat plan asks for hit locations (DR-DEST-UNITSHELL) |

Parked, not sliced: mesh shaders / meshlets (DR-DEST-MESHSHADER) · Hi-Z / occlusion culling (DR-DEST-HIZ) · PVS / portals as
named (DR-DEST-PVS, closed_wont_adopt).

## 3. Order and why

```text
DX-1 measure ─► DX-2 default cull ─► DX-3 GPU trees        (perf: the debug p95 is 191 ms; measure before changing)
DX-4 collapse debris (any time; nicer after VD-3)          (feel: biggest visible gain for the destruction work)
DX-5 heat shimmer ─► ES-4 smoke columns                   (operator priority; ES-4 reuses the DX-5 heat mask)
VD-8 / MP-6 ─► DX-6 voxel unit bodies ─► (DX-7 parked)     (units)
```

DX-1 first because nothing here has numbers yet (and DX-5 needs its cost recorded); DX-2/3 are the honest replacement for
"PVS". DX-5 is the operator's priority (12-01) and goes right after DX-1; it owns the fire → screen mask so ES-4 reuses it.
DX-4 is independent and the best value per effort for how destruction looks. DX-6 belongs to the
unit program and only follows VD-8.

## 4. Rules that apply

- Presentation never writes sim (debris, shimmer, unit bodies read snapshots only).
- No parallel extraction: DX-3 reuses `gpu_frustum_cull.rs`; ES-4 reuses the DX-5 heat mask; DX-6 reuses the truck body path.
- Narrow systems (≤ 8 params, one domain); counts in the dump, verdicts in `tools/sim_review/`.
- No physics crate for DX-4 (PHYS-09/11 stance stands).

## 5. Parked rows (also in the deferral registry)

| DR | Item | Class | Unblock when |
|:---|:---|:---|:---|
| DR-DEST-PVS | PVS / portals | closed_wont_adopt | never — no enclosed cells; culling need covered by DX-2/3 |
| DR-DEST-HIZ | Hi-Z / occlusion culling | product_blocked | DX-1 shows overdraw-bound frames on hills after DX-2/3 |
| DR-DEST-MESHSHADER | Mesh shaders / meshlets | ecosystem_blocked | Bevy exposes mesh pipelines through `PipelineCache` / materials **and** DX-1 shows the GPU vertex-bound after DX-3 |
| DR-DEST-UNITSHELL | Per-unit damage volumes (DX-7) | product_blocked | DX-6 shipped **and** a combat plan needs hit locations |

## DX-3A shared GPU culling contract (2026-12-16)

Architecture review complete. DX-3 needs exclusive ownership of `src/render` within its assigned paths plus **both** shader paths below. Reconcile wave conflicts and amend the card before implementation. No schedule, simulation clock, extraction or persistence changes.

- **Dispatch.** In `src/render/pipelines/gpu_frustum_cull.rs` factor one encoder taking the prepared typed binding, pipeline pair and count. Keep fire registration and its existing prepare/pass ordering. Prepare tree bindings after tree upload in `RenderSystems::PrepareBindGroups`, encode in the existing render graph before tree draw. Specialize `assets/shaders/cull/frustum_instance_cull.wgsl` by shader definition. Share the bounds guard, visibility predicate call, atomic slot allocation, compact store and finalization call. Dispatch ceil(N/64) groups then one finalizer. Each adapter owns its layout, predicate and argument writer.
- **Fire ABI.** Preserve bindings 0–5 (planes/count, particle rows, compact particles, draw, counter, expand dispatch), six-plane sphere with radius floor 0.5, draw (6V,1,0,0) and expand (ceil(V/64),1,1) for V survivors. Preserve both consumers and readiness independently of trees.
- **Tree ABI.** Bind 0 padded tile bounds/count/bypass/zoom, 1 read-only tree rows (world base, species, stable sampling rank, LOD, burn/stage, source chunk tile AABB), 2 compact tree rows, 3 draw, 4 counter. Match Rust/WGSL offsets and strides with aligned vec4 lanes. New `assets/shaders/cull/pixel_world_tree.wgsl` draws a fixed non-indexed template per survivor (template vertex count,V,0,0), using instance index and species/stage for silhouette, colour and fallen forms. No particle expansion. Mirror `instance_cull.rs::overlaps_aabb` on both axes, including touching edges with the camera footprint expanded once by two tiles. Disabled tree culling (`PIXEL_WORLD_CULL=0`) bypasses footprint rejection only.
- **Ownership and lifetime.** `layers.rs::sync_pixel_world_trees` consumes existing vegetation and camera frames. Keep stable candidates across pan and zoom. Apply quantised keep, fade and crown scale at draw/selection time. Refresh changed stands and species, patch ground heights on ground revision and burn attributes at the existing active frame/3 cadence. Ignore water-only revisions. Evict removed rows. Maintain distinct buffers per domain and view, reset counters and arguments before use even for empty input, grow to fit all candidates and rebind on version changes. Invalidate on missing frames, exit or device loss. Select exactly one tree path per frame. Retain the CPU chunk path until GPU support, pipelines and current bindings are ready and fall back on failure. Never submit stale draws.
- **Evidence after adoption.** In `pixel_world/measure.rs` reset tree rebuild count and elapsed CPU milliseconds every frame, timing tree geometry generation alone. Record instance updates separately. Existing remesh timing covers terrain. Run the card’s wrapped layers tests (nonzero count), fire cull tests and DamFlood playcheck serially. Cover touching/outside margins, bypass, zero and 64/65 counts, resize and fallback. Compare matched warm runs with culling on/off against CPU stills at fixed camera poses and simulation ticks. Record run IDs, tree rebuild counts and p95 ms for pan/zoom (zero rebuilds, near-zero ms), active burns and edited stands separately. Inspect edge crowns, density transitions, fallen trees and unchanged fire visibility. Players can zoom to inspect clearings without losing edge trees. The extra resident candidate memory buys stable sightlines and leaves usable land unchanged. Missing scenario coverage stays open.
