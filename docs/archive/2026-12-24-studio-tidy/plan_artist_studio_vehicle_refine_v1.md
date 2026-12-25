# PLAN-ARTIST-STUDIO-VEHICLE-REFINE-v1 — reuse fleet art + Studio full pass

| Field | Value |
|:---|:---|
| **Id** | **PLAN-ARTIST-STUDIO-VEHICLE-REFINE-v1** |
| **Status** | **PARTIAL** · V0 inventored · **S1 shell** (Vehicles lane Families+Workspace) · V1/V2 still open |
| **Owners** | `@designer-mcp` (specs/bake), `@coder-mcp` (schemas/CLI), `@coder` (engine truck presentation), `@designer` (Studio UX) |
| **Parents** | [`plan_artist_studio_expansion_v1.md`](plan_artist_studio_expansion_v1.md) (**CLOSED** — reopen only via this child) · [`design_tile_bake_spine_convergence_v1.md`](../../../src/dev/design_tile_bake_spine_convergence_v1.md) · [`plan_procedural_building_tiles_production_v1.md`](../../../src/dev/plan_procedural_building_tiles_production_v1.md) |

> **Promote to game (standing).** When this work turns up an idea that would improve how the game renders, or how it shows a simulation need or outcome, promote it: open a board card with an engine owner, the contract it attaches to and one play check. When the game needs something that the studio or grammar cannot show or control, such as demand, supply, damage or circulation, bubble it up here. Weigh both directions and record the decision in [task reviews §7](../../artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game).

## December 16 handoff

Commit `68c0172e` added vehicle QC, artist tags, history and promotion checks alongside the Plan page and linked catalog import. Keep the APS-V1 sheet inspection, APS-S1 designer sign-off and APS-S2 operator walkthrough open. Check the engine's existing truck presentation and supply-scaled lighting before proposing new bindings.

The next [representative activity review](../../artist_studio_task_reviews.md#representative-activity) uses one loading bay. FB-6 owns the presentation contract, FB-7 the first game scene, FB-8 the Studio preview and FB-9 the comparison with real quantities. FB-3/4/5 retain ownership of building emissions. No additional fleet simulation is required.

## Why

We already have shippable vehicle tilemaps and a logistics truck presentation path, but they are not wired through Artist Studio as a first-class parametric family. Goal: **reuse on-disk art** → StudioTask / AssetSpec → promote → **update in-game trucks** (iso/pixel + optional voxel massing proxies), and run a **full Artist Studio refine pass** while doing it.

## Inventory (disk truth)

| Family | Path | Notes |
|:---|:---|:---|
| Civilian truck 8-view | `assets/textures/vehicles/civ_truck_01/` | empty/full × midday/night — **spine reference** in design_tile_bake |
| Ural military truck | `assets/textures/vehicles/ural_01/` | empty midday + night |
| Bus tilemap | `assets/textures/vehicles/bus_01/tilemap_bus_01_alpha.png` | large alpha sheet |
| Legacy trucks.dat | `assets/data/trucks.dat` | old texture paths (`data/textures/truck*.png`) — stale vs civ_truck_01 |
| Config templates | `assets/configs/vehicles/*.json` | `civ_truck_template.json` typed as Bus (needs cleanup) |
| Bus bay GLB (building) | `assets/staging/bus_bay_simplified_production_v1` / `…run001/model.glb` | shelter, not the bus body |
| Blender source | `utils/Light_keysshotsetup.blend` (~97 MB) | legacy civ-truck lighting/scene — extract-only, not a clean ship GLB ([inventory](b52c2ce1-fead-4734-9f95-fcadce27b7b6)) |

## Runtime gap

| Surface | Today | Target |
|:---|:---|:---|
| `presentation/truck_view.rs` | Transform proxies from order-sim; no atlas bind | Bind promoted vehicle atlas / facing / empty-full |
| `entities/vehicles/runtime.rs` | Visual state enum (Full/Empty/Night/Midday) | Drive from Studio-promoted `visual_config` |
| Pixel world | Sites/roads; trucks often generic proxies | Register truck/bus as tile/voxel stamp family |
| APS / Studio | Buildings + massing strong; **no vehicle lane tab** | Vehicle family in StudioTask + Variants |

## Locked decisions

- **Reuse first** — promote `civ_truck_01` / `ural_01` / `bus_01` before new AI art.
- Studio remains DCC; Blender only if keyframe re-export needed (`Light_keysshotsetup.blend` is extract-only recovery, not ship mesh).
- No AI-generated final vehicle art; deterministic seed + keyframe_pack spine.
- Engine presentation reads promoted registry only (no write-back from UI).

## Phases

| Phase | Work | Exit |
|:---|:---|:---|
| **V0** | Inventory + stale path audit (`trucks.dat`, configs) | this plan + board row |
| **V1** | Studio vehicle family: AssetSpec + atlas_meta for civ_truck / ural / bus; APS Variants picker | validate-report tile/atlas green |
| **V2** | Promote atlases into engine registry; bind `truck_view` + logistics trucks to facing/load states | playcheck: trucks show civ_truck sheets |
| **V3** | Optional voxel massing proxies for trucks (presentation-only) | ghost/voxel tab preview |
| **S1** | Artist Studio full refine: vehicle tab, job status clarity, massing QC, dashboard vehicle row | designer sign-off checklist |
| **S2** | Studio UX pass: tag vocabulary, generation trace, promote gates visible for vehicles | APS-UX rubric |

## Non-goals

- Replacing logistics sim authority
- Full skeletal truck animation
- Bus-bay building art program (already staged separately)

## Session picks

1. **V1** Studio specs from existing PNGs (no bake if keyframe_pack already on disk)
2. **V2** engine bind (biggest player-visible win)
3. **S1** Studio refine in parallel once V1 schema exists
