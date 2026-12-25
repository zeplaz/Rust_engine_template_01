# PLAN-3D-UNITS-v1 — vehicles and units in 3D from one deterministic vehicle grammar

| Field | Value |
|:---|:---|
| **Id** | **PLAN-3D-UNITS-v1** |
| **Status** | **ADOPTED** 2026-12-01; U-2 done, open: U-3, U-6 — operator decisions locked 12-01 (§5) |
| **Couples** | [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) MP-5/MP-6 · [`plan_studio_editors_v1.md`](plan_studio_editors_v1.md#vehicle-workflow) V1/V3 · [`plan_aps_grammar_evolution_v1.md`](plan_aps_grammar_evolution_v1.md) (building grammar tooling) · [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) VD-8 · [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md) DX-6/DX-7 · [`plan_drone_families_v1.md`](plan_drone_families_v1.md) DR-8 (drone / munition bodies) · [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) (2–5k movers) · MCP production rules (`.claude/skills/mcp-production-rules`) |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §3e — program **#44** (ids **U-***); lanes / pickup order in board §3.0 · sequence wave **W7** ([`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)) |

## 0. Survey of 2026-12-01 (history)

- **No vehicle / unit 3D models anywhere.** 0 of 296 GLBs is a vehicle (`prop_tank_*` is a storage tank; `bus_bay_*` is the shelter).
- **All vehicle art is hand-made 8-facing iso sprite sheets** (512 px cells, no recorded source or seed):
  `assets/textures/vehicles/civ_truck_01` (6 sheets: empty/full × day/night), `ural_01` (empty only), `bus_01` (one sheet reused
  for every state). `vehicle_family_spec_v1.json` pins them by sha256 and lists the gaps.
- **Military kinds have no art**: `mbt_01`, `ifv_01`, `spg_01`, `aa_01`, `recon_01` alias the Ural sheets (MP-6 stand-in).
- **Tooling to build on**: MCP has a **building grammar** (`tools/mcp/schemas/building_grammar_v1.schema.json`, APS grammar
  tooling), a **module contract** with sockets (`module_contract_v1.schema.json`), Blender ops (`module_prop`, `export_glb`),
  the `asset_glb` validator, `iso_rig` + `tile_keyframe_bake`, and `vehicle_family_spec_v1.schema.json`. No vehicle grammar
  or vehicle Blender op. **Headless Blender is ready** (12-01): Blender 4.5.10 LTS, path in git-ignored `tools/mcp/config.local.json`; a smoke geometry job exported a valid GLB.
- **PixelWorld3D**: trucks are one merged greybox box mesh (`render/pixel_world/roads.rs` `sync_pixel_world_trucks`; heading
  from the route, train cars via `trail_along`); military units are flat `UnitSymbol` drapes with an LOD switch at
  `FORMATION_VEHICLE_PX_MIN`; no GLB is loaded there; **no GPU instancing anywhere** (each layer is one rebuilt mesh).
- **Sim model**: one `Formation` (strength 0..1, morale, posture, dug_in) + 2–4 `FormationMember` children (tile + slot,
  no per-member health). Trucks: up to 64 per faction today; trains ~12 wagons.

## 1. Goals

1. Every vehicle in the voxel view reads as what it is (truck, bus, train car, tank, IFV, SP gun, AA, recon; later drones /
   munitions) at play zoom.
2. **One deterministic grammar per family is the single source** for the 3D body, the Blender / Artist Studio asset and any
   2D sheet that needs baking — proportions, sockets and states are defined once.
3. State shows on the body: load, night lights, damaged, burning, wreck — driven by the grammar's sockets and state rules.
4. **Thousands of vehicles on screen** (300+ km² theatres, 2–5k movers): instanced, one draw per family × state.
5. Deterministic, seeded, spec-driven art (MCP production rules: no AI final art, batch, grid-aligned).

## 2. The vehicle grammar (decided 12-01)

**`vehicle_grammar_v1`** — a deterministic grammar spec per family, a sibling of `building_grammar_v1` (same conventions,
schema in `tools/mcp/schemas/vehicle_grammar_v1.schema.json`, data in `assets/configs/vehicles/grammar/<family>.ron`,
validated by `validate-report`):

- **Structure**: proportions (length / width / height classes), chassis, cab, bed / hull, turret (+ pivot), barrel / launcher
  (+ elevation pivot), wheels (count, diameter, axle spacing) or tracks (run length, road wheels), ground-contact plane.
- **Sockets** (module-contract style): `muzzle`, `cargo_bed`, `headlights`, `taillights`, `fire_plume`, `smoke_exhaust`,
  `wreck_pivot`, `antenna`, `hatch` — each a named transform in the vehicle frame.
- **Colour / livery slots**: body, trim, glass, faction tint mask, camo pattern id.
- **State rules**: `empty` / `full` (cargo module on `cargo_bed`), `night` (light sockets lit), `damaged` (parts dropped / bent,
  scorch slots), `burning` (fire attach), `wreck` (pivot collapse, charred palette).
- **Seed**: per family + variant; same seed + grammar ⇒ byte-identical output in every consumer.

**Two deterministic consumers of the same grammar** (no proportions or sockets re-invented by hand):

1. **In-engine voxel mesher (U-1)** — reads the grammar directly, builds crisp voxel-aligned meshes per family × state at
   load; zero external tool dependency, works immediately for all families.
2. **Blender / Artist Studio generator (U-6, `module_vehicle` MCP op)** — reads the same grammar + seed, builds clean
   low-poly / stylized topology with deterministic procedural materials and weathering, validates bounds, ground contact and
   sockets with `asset_glb`, exports instancing-ready GLB meshes (mesh extracted per family, not a scene per vehicle). It is
   the natural second stage of the same grammar, not a vague "later".

Because both consumers share the grammar, hit boxes, wheel / track ground contact, turret pivots and attach points line up
across the 3D mesh, voxel damage (DX / VD-8) and particle effects (fire plumes, muzzle flashes).

## 3. 2D sheets: targeted bakes only (decided 12-01)

- **Keep hand-made sheets that read well** (`civ_truck_01`) — no mass re-bake.
- **Bake only the gaps** listed in `vehicle_family_spec_v1.json`: `ural_01` full / night / damaged states, `bus_01` states,
  and all five military kinds (`mbt_01` … `recon_01`) that borrow Ural stand-ins.
- Bake path: grammar → (Blender `iso_rig` + `tile_keyframe_bake`) **or** an in-engine ortho capture of the U-1 voxel mesh
  (no Blender needed) → 8-facing sheet + recorded seed / source in `vehicle_family_spec_v1.json`.
- A family refined later in Artist Studio may be re-baked from its Blender asset (same `iso_rig` pipeline) — optional per
  family, flagged explicitly.

## 4. Slices

| Id | Slice | Size | Deps | Accept |
|:---|:---|:---|:---|:---|
| **U-1** | **`vehicle_grammar_v1` schema + in-engine voxel mesher**: schema (sibling of `building_grammar_v1`, sockets per `module_contract_v1`), grammars for all 9+ families (`civ_truck_01`, `bus_01`, `ural_01`, `mbt_01`, `ifv_01`, `spg_01`, `aa_01`, `recon_01`, train engine + wagon), mesher → mesh per family × state, built once at load; `validate-report` on the RON; unit tests on sockets, ground contact, determinism (same seed ⇒ same mesh hash) | M | — | every family meshes and validates; mesh hashes stable across runs |
| **U-2** | **Instanced vehicle layer in PixelWorld (thousands)**: one draw per family × state; instance buffer = transform, faction tint, night-light mask, damage / burn flags, cargo flag; replaces the greybox truck boxes; heading from the route, deck height on bridges, train cars via `trail_along`; per-instance updates only for moved vehicles | M | U-1 | 5,000 instances in the `--test bigmap` stress scene within the frame budget (PH-0 numbers); draw calls = families × states |
| **U-3** | **Military bodies, one per `FormationMember`** ("honest"): kind → family; members drop out / damage / burn / wreck as `Formation.strength` falls (which member follows a seeded order), posture (hull-down when dug in), engaged (muzzle socket flash); far zoom falls back to the `UnitSymbol` drape at `FORMATION_VEHICLE_PX_MIN` | M | U-2 | the DamFlood formations show 2–4 bodies of the right kind; losses show on bodies matching strength; no filler vehicles |
| **U-4** | **States from sockets**: cargo module when loaded, headlights / taillights at night (day / night factor), damage parts + scorch, burning (fire attach → existing fire particles), wreck held `WRECK_HOLD_SECS` then cleared (replaces 3D wreck sprites; = VD-8 visual, DX-6) | M | U-3 | blast a convoy and a formation: damaged → burning → wreck → cleared, all at the grammar's sockets |
| **U-5** | **Targeted 2D bakes**: missing `ural_01` / `bus_01` states + five military sheets from the grammar (in-engine ortho capture or Blender `iso_rig` — both available); `vehicle_family_spec_v1.json` gains seed + source per baked family; hand-made sheets kept unless flagged | M | U-1 | military kinds show real sheets on the 2D map; Ural / bus states complete; civ truck sheets unchanged |
| **U-6** | **Artist Studio / Blender grammar pass**: `module_vehicle` MCP op reads the grammar + seed → stylized low-poly GLB, deterministic materials / weathering, `asset_glb` socket + bounds validation, promotion into the engine registry; drop-in replacement of the U-1 mesh per family (same sockets) | L | U-1 (headless Blender ready 12-01) | a promoted family renders from its GLB with identical sockets / ground contact; voxel fallback still works |

Order: U-1 → U-2 → U-3 → U-4; U-5 any time after U-1 (in-engine capture first); U-6 after U-1. Drone / munition bodies (DR-8) reuse U-1 / U-2 (grammar families for airframes). DX-6 → U-4; DX-7 (per-unit damage
volumes) stays parked. Moving parts and part damage: [vehicle parts](plan_vehicle_parts_v1.md).

## 5. Operator decisions (2026-12-01)

1. **Look / source**: one deterministic vehicle grammar; in-engine voxel mesher now (U-1), Blender / Artist Studio GLBs from
   the same grammar as stage two (U-6).
2. **Bodies per formation**: one per `FormationMember` (2–4, honest) — visual attrition matches combat math.
3. **2D sheets**: keep good hand-made sheets; bake only the documented gaps (U-5).
4. **Scale**: thousands on screen — per-family instancing, `UnitSymbol` drape beyond the LOD threshold.

## 6. Rules

Presentation never writes sim. One grammar → all consumers (no per-consumer proportion tables). Instancing, not a scene per
vehicle. MCP production rules for any Blender output (deterministic, seeded, validated, batch).
