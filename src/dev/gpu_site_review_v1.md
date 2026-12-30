# GPU site rendering and field review

29 December 2026. Keep full architectural detail inside the camera. Players can still inspect windows, equipment, access lanes and outages during a pan. No geometry or power decision moves out of simulation. The trade-off is extra resident GPU memory for fewer CPU copies and uploads.

## Site path

| Ticket | Owner and contract | Verification |

| --- | --- | --- |

| GPU-SITE-LIGHT | layers.rs publishes one daylight vector and section-indexed masks. pixel_world_site.wgsl applies warm glass and equipment dimming. Mesh lights retain the same power rules. | Day to night, provisioning, outage and restore must agree with adjacent mesh lights. No row copies for a daylight change. |

| GPU-SITE-RESIDENT | PixelWorldSiteGpuFrame holds immutable unlit rows. Geometry edits repack the CPU vector. GPUBufferRegistry compares 4 KiB pages, coalesces adjacent writes and fully initializes a new allocation. | Pan, remove, insert and exceed capacity. No stale tail, no geometry publication during ordinary panning. |

| GPU-SITE-CULL | site_visibility.rs and site_visibility.wgsl test padded world bounds against the actual render view. Reuse the list until projection, pose, allocation or rows change. | Check negative quad edges, camera crossings, tall stacks, behind-eye rejection and empty input. |

| GPU-SITE-INDIRECT | gpu_pixel_world_sites.rs resets the draw arguments before compaction. Each survivor atomically reserves one index. The same count drives the draw without CPU readback. | Check empty views, repeated camera switches and recovery from an empty book. The CPU mesh remains the fallback until both pipelines are ready. |

The instance counters in the CPU dump measure candidates and CPU omissions. They cannot be compared with the old post-frustum instance count. Mesh chunk counters remain CPU counts. The site upload counter records geometry publication, not bytes written to the device. A first insertion can shift later rows and cause a large upload. The explicit diagnostic occlusion override also repacks rows during a pan.

## Integrated evidence

Wrapped Cargo fast_dev library filters gpu_pixel_world_sites, pixel_world::site_gpu, pixel_world::site_submit, site_dirty_pages and site_diag passed 15/15 including Naga parsing and validation of both shaders. Studio voxel playcheck used frame 300, 1000 ticks and a 40 second minimum on the 1024 m roofed fixture. These are debug observations during parallel CPU development, with no isolated GPU speedup claim.

| Run under debug_runs/studio_game_test | Samples | Mean ms | Median ms | P95 ms |

| --- | ---: | ---: | ---: | ---: |

| Previous CPU cache baseline | 997 | 39.36 | 30.60 | 81.13 |

| scale_limit_1024_roofed_diag at 18:03 | 997 | 26.61 | 21.28 | 54.32 |

| gpu_site_1024_resident | 1249 | 20.82 | 15.73 | 35.58 |
| scale_limit_1024_roofed_diag repeat at 18:38 | 1321 | 20.71 | 15.65 | 34.70 |

The second capture had no reported warnings, errors or panics. 207 of 392 mesh chunks were submitted, with 30,690 pre-compaction candidates. The final frame had zero geometry copies, publications or rebuilt chunks. The CPU submit system was absent from the top 60 (last reported mean 0.0951 ms). Frame targets of 16.67 ms average and 25 ms P95 remain open. Green roofing at the left and empty pads were visible. The capture does not resolve individual windows. Dusk, camera crossings, partial occlusion and empty-view visual checks remain open.

## P1 evaluations

### GPU-VEH-ANIM

Civilian trucks in pixel_world/roads.rs stamp vertices into look buckets after road surface publication. A resident mesh per look and damage state could use a per-truck transform, distance, turn, deck gradient and per-wheel pivot and radius. Preserve signed wheel rotation including the pivot offset on turns. Keep deck selection, depot resets and culling on CPU. Slope tilt is the current suspension approximation. Military vehicles in military.rs already transform axle groups and select cached belt frames per side. Preserve broken-track hiding. Proposed trigger for a civilian prototype is 1 ms/frame or more of truck sync in moving RoadLab. Compare reverse, turns, pause, ramps, bounds, depot re-entry and independent tracks. Historical RoadLab run3 and run4 recorded 0.313 and 0.163 ms/frame for sync_pixel_world_trucks over 9,067 and 9,097 frames. Both had 32 moving truck records, but predate wheel spin. The records do not establish simultaneous visibility.

Current RoadLab voxel capture (debug_runs/road_lab/gpu_vehicle_audit, frame 450, 1000 ticks, 35 second minimum) recorded 29 moving tracks of 32 and up to 28 driving. Truck sync averaged 1.379 ms over 1061 span frames, above the proposed prototype threshold. Separate vertex stamping from ground sampling and asset updates first. Overall mean 45.83 ms, P95 87.08 ms over 888 samples.

The bigger RoadLab cost is publish_corridor_works_caps_system at 20.733 ms/frame. On works book or directory changes, corridor_works.rs rebuilds caps. Each unsupplied section lookup in corridor_transport.rs searches by_edge linearly. Inspect writer churn and test an endpoint-pair index for reverse directions, duplicate links, completion and deletion.

### GPU-CONTROL-FIELD

Keep StrategicFieldPipeline::ZoneAndReadModel, combat/relax.rs halo updates and strategic/frontline.rs dirty slabs authoritative. Combat and theater readers need the results synchronously. Inspect site/overlays.rs emitter lookup by chunk first. If territory tint generation alone exceeds 2 ms P95 on two warmed dense maps, trial a dirty GPU tint in place of that portion of world_map_front_mesh.rs. Consume published FrontlineState ownership. Compare owner, rival, contest, 1/32 tint steps, boundary seams, diplomacy and reload. No simulation readback. Two CPU invalidation risks were identified by inspection of strategic/frontline.rs. Before a backend migration, test moving a 4 by 2 slab from chunk (1,0) to (2,0) without changing chunk count. The next derive must remove old x=4-7 cells and contested keys. Also test changing contest_band from 0.1 to 0.3 at fixed 0.6/0.4 control. A clean-slab return can bypass reclassification. Tile size is compile-time constant.

### GPU-ENV-FIELDS

| Data | Writer and consumer | Recommendation |

| --- | --- | --- |

| Dense heat | compute/dense_heat_gpu_dispatch.rs owns horizontal and vertical shader buffers. Readback updates navigation through the heat owner. | Keep the CPU fallback and simulation timing. |

| Chunk heat mirror | compute/heat_diffusion.rs prepares gpu_cells and writes registry ID 2 in PrepareResources. A reference search found no direct buffer reader beyond format and API declarations. | The city capture measured 0.125 ms/frame in prepare_heat_diffusion_gpu_buffer. No Rust reader found via HEAT_DIFFUSION_FIELD_BUFFER, BufferId(2), heat_diffusion_cell_format or ALL_PACKED_FORMATS. The generic format list is used for validation. Keep the public ID reserved. Remove extraction and upload together only after checking external API users, or guard writes by field change and allocation identity. |

| Weather and visual fire | gpu_weather_fire_field.rs owns RGBA32F ping-pong textures. atmosphere_partial_gpu.rs updates both sides from the same bridge. | Retain dirty rectangles and full reconciliation. These visual values cannot replace gameplay heat. |

| Fire and shimmer | Registry ID 1 provides fire instances to weather and heat_shimmer.rs. Shimmer adds blast cores in a half-resolution screen mask. Particle expansion and culling use separate rows and counters. | Share the existing input. Keep screen, world and simulation coordinates separate. |

## GPU-OCCLUSION

Deferred. The city voxel playcheck with RUST_ENGINE_SITE_OCCLUSION=1 (debug_runs/city_gpu_occlusion_audit, frame 300, 600 ticks, 20 second minimum) recorded 517 samples, four mesh chunks and zero eligible site instances. It cannot measure rejection. The diagnostic uses a centre ray against section boxes and can hide a partially visible object. The roofed diagnostic had the occlusion switch off. Its zero counter provides no dense urban evidence. Before adding a depth pyramid, compare identical street-level and overhead city camera paths with high occluder density. Require a repeatable net frame-time gain including pyramid construction, with no missing windows on disocclusion, camera cuts or demolition. Never use distance alone to drop detail.


## Follow-up runs, 29 December

Single debug captures, mean and P95 in milliseconds. These comparisons include scheduling noise and changes outside the measured systems.

| RoadLab, frame 450, 1000 ticks, 35 s minimum | Samples | Mean | P95 | Corridor per frame | Truck sync per frame |
| --- | ---: | ---: | ---: | ---: | ---: |
| gpu_vehicle_audit | 1061 span frames | 45.83 | 87.08 | 20.733 | 1.379 |
| caps_cpu | 1366 | 19.31 | 30.09 | 0.127 | 1.284 |
| caps_gpu | 1654 | 16.59 | 22.15 | 0.125 | 0.091 |

29 of 32 trucks moved in all three captures. Corridor publication now indexes network sections and rebuilds the lookup on topology or directory changes. The GPU prototype uses RUST_ENGINE_GPU_TRUCKS=1 for civilian road vehicles. The default remains CPU. The prototype skips shadows and depth prepass. Check wheels and contact on bends up close before wider rollout. The RoadLab camera was too far out to judge contact.

The 1024 m roofed diagnostic recorded 21.72 / 36.69 over 1249 samples. Both 16.67 / 25 targets remain open. This was a combined run, with no isolated attribution to GPU work.

Run tools/sim_review/urban_gpu.py --view close --run with and without --occlusion. The paired 6 to 12 storey blocks had 81000 candidate rows in 23 chunks. Baseline 11.19 / 22.06 (1003 samples), probe 10.69 / 21.68 (1086). The centre-ray probe rejected 13202 rows and visibly stripped windows from near-facing walls. Keep it disabled. It measures neither conservative depth rejection nor the cost of generating a depth pyramid.

Focused verification via tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- construction::corridor_works construction::corridor_network strategic::frontline combat::front pixel_world::roads gpu_pixel_world_sites --test-threads=1 passed 75 tests including equal-count replacement and contest-band changes.

## Damage regression

The burn figures below predate the 2026-12-29 spill rework, where each fuel spreads and burns at its own rate. Current figures: [fuel audit](fuel_audit_v1.md) and FUEL-SORT on the board.

Via tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- studio_equipment_blast:: vehicle_blast:: vehicle_fire:: refinery_operation:: fuel_tanker restored_site_reclaims --nocapture --test-threads=1 passed 34 tests. The published twin-hydrocracker successor is a representative design. Both eq009 impacts left 242/1000 health, nine healthy siblings and 40 crude. Full diesel released 200, burned 12 and left 188 on the first step. Empty released zero. Loaded freight released 20 and left 8 after ignition. Reserved freight still at the depot released zero. Both vehicles were destroyed once. The tests isolate spill heat and check expiry. Vehicle fuel here means cargo.
