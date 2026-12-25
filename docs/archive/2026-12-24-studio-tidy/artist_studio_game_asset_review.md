# Artist Studio · game asset review

**Scope · 16 December 2026.** Static trace of the registered assets and their consumers on master. A Studio recipe can drive an editable Blender study. No Rust reader for `artist_study_v1` was found. The first integration gap is the conversion from a saved design to a validated game assembly and site footprint.

> **Promote to game (standing).** When this work turns up an idea that would improve how the game renders, or how it shows a simulation need or outcome, promote it: open a board card with an engine owner, the contract it attaches to and one play check. When the game needs something that the studio or grammar cannot show or control, such as demand, supply, damage or circulation, bubble it up here. Weigh both directions and record the decision in [task reviews §7](../../artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game).

## What the game can use

| Workflow step | Evidence and implication |
|---|---|
| Footprint and storeys | [Module dimensions](../../../src/construction/procedural/module_contract.rs) specify 4 m bays and 3 m storeys. A [gameplay tile](../../../src/terrain/world_scale_contract.rs) spans 16 m. An aligned 4 × 4 group of bays fits one tile. The [site](../../../src/strategic/site/components.rs) owns tiles and may carry sparse weights. Show both scales and retain local coordinates, origin and rotation. |
| Doors, facades and roofs | [Grammar evaluation](../../../src/construction/procedural/building_grammar/grammar_evaluation.rs) resolves slots and door rhythm. [Mesh extraction](../../../src/render/extraction/procedural_build_extract.rs) starts from footprint tokens and resolves style slots. A missing opening may turn into a solid wall. [Industrial West](../../../assets/configs/buildings/style_packs/style_industrial_west.ron) maps both door slots to `door_warehouse`. Check resolved modules, spans and exposed ground edges before promising a different entrance. |
| Features and damage | [Structural roles](../../../src/construction/structural_role.rs) follow footprint tile order. Ordinary buildings derive roles from adjacency. [Structural cascade](../../../src/construction/structural_cascade.rs) consumes these roles. [Voxel site rendering](../../../src/render/pixel_world/layers.rs) reads per-column integrity or a damage-stage fallback. A painted stack, vent, tank or transformer is an attachment candidate. It has no automatic simulation function. |
| Power, lamps and windows | [Voxel daylight](../../../src/render/pixel_world/camera.rs) follows simulation time. [Window glow](../../../src/render/pipelines/power_night.rs) requires night factor ≥ 0.45, power and an operational or provisioning site. [Voxel layers](../../../src/render/pixel_world/layers.rs) now read entity-specific supply first and use district proximity only when no building lamp state exists. Up to six strips appear on surviving exterior walls. The strips do not sample author-painted window masks. |
| Review and delivery | [Module extraction](../../../src/render/extraction/procedural_module_extract.rs) loads visible GLB scenes by job ID. [Site spawning](../../../src/construction/procedural_build_spawn.rs) requires the procedural mesh policy, an operational site and a procedural specification. [Assembly preview](../../../src/preview/assembly_worker.rs) is a separate job. The [rail warehouse atlas](../../../assets/configs/buildings/_tile_atlas_index.ron) has its own assembly, batch, image and metadata references. A staged render alone satisfies none of these registration paths. |

## Asset inspection

Read the JSON chunks of all 58 distinct GLBs linked by the [module index mirror](../../../assets/configs/buildings/_module_index.json). The set contains 17 props, 12 roofs, 10 walls, 9 windows, 8 doors and 2 kits. Zero materials reference a glTF `emissiveTexture`. Six door files use greybox material names. The shop and warehouse doors use named wood and steel materials. This check concerns texture bindings, not every possible source of light.

The index includes one-bay service doors, two-bay shop and garage doors, a four-bay industrial gate, `stack_chimney_1u`, `prop_vent`, `prop_ac`, `prop_tank` and transformer variants. Treat a painted marker as an anchor. Reserve the full production span and resolve the actual job before export. The [rail warehouse definition](../../../assets/configs/buildings/logistics_rail_warehouse.json) separately declares dimensions and power consumption. A model name cannot establish a utility load.

## Power checks for an artist

[Power lamps](../../../src/render/pixel_world/power_lights.rs) run in `PostUpdate` under `PixelWorldViewSet::Layers`. Building lamps prefer published served or shed power and fall back to utility connection and facility inputs. A served consumer below 95% reads as short. A shed or unserved consumer reads as unpowered. Both have a red warning indication. Road and entrance lighting depends on nearby grid service. Real local illumination uses a camera-near pool of 24 point lights, with shadows on the nearest two.

* Keep sun direction, cast shadows and camera exposure in preview settings. Preserve neutral material maps.
* Preview powered, reduced and off emission at the same time of day and occupancy seed. Off should remove room glow. Keep diagnostic warning lamps separate from architectural lighting.
* Reduced supply scales voxel window RGB to 35%. This authoring choice matches Studio. The RGB change affects the existing wall strips. It does not import the per-room masks or replace the separate warning lamps.

## Priority integration checks

1. **Placement.** Resolve each bay to a module job and a stable footprint cell. Test rotations, partial tiles, through courtyards and multi-bay entrances. Send construction through [the existing execute system](../../../src/construction/construction_pipeline.rs). Keep editor changes isolated.
2. **Lighting.** Bind the staged window and fixture masks to the corresponding game meshes. Verify the same occupied rooms across power loss and restoration, plus darkness on incomplete sites.
3. **Damage and utilities.** Preserve bay-to-tile membership, feature IDs and intended roles through round trips. Validate that removing a damaged column also removes its visual attachments. Let the utility owner approve functional endpoints and demand.
4. **Delivery.** Compare the Studio image, Blender study, resolved production assembly and actual game representation at matched scale. Record missing slots, job IDs, atlas variants and profile coverage before promotion. This asset inventory was static. No project was promoted.
