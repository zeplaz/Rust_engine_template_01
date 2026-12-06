# Development plan index

Single map of **planning → proof → implementation** for this repo.

## Current status (2026-11-29) — start here

**Open work board:** [`coder_todos_v1.md`](coder_todos_v1.md) — the one list of open / partial / parked work (finished rows → [`done log`](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)). W7 programs #40–#46 and their agent lanes: board §3.0.
Bevy 0.20, Bevy UI only.

| Program | State | What is left |
|:---|:---|:---|
| **Crate split** · [`plan_crate_split_v1.md`](plan_crate_split_v1.md) | **PROPOSED** 12-03 | CS-0 measure → CS-1 core types → CS-2 terrain → CS-3 cut sim→render/gui back-edges → CS-4 `engine_sim` → CS-5 `engine_client` → CS-6 tests/tools → CS-7 re-measure |
| **Network junctions** · [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) | **ADOPTED** 12-01 | J-0…J-2/J-4/J-5 shipped (#38); J-3 → #37 PG-1; J-6 later |
| **Power grid v2** · [`plan_power_grid_v2.md`](plan_power_grid_v2.md) | **IN PROGRESS** 12-01 | PG-0…PG-2 done; PG-3…PG-7 open (#37) |
| **Military presentation** · [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) | **PROPOSED** 11-30 | MP-0..MP-7: combat events, territory tint, front look, fight feedback, units as vehicles (#39) |
| **Voxel damage v2** · [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) | **IN PROGRESS** 12-01 | VD-0 + VD-D1 DONE; next VD-1…8, VD-D2/D3 (#36.*) |
| **#40** Destruction / render extras · [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md) | **PROPOSED** 12-01 | DX-1 **DONE** → DX-5 heat shimmer (priority) → DX-2 cull → DX-3 GPU trees; DX-4 collapse debris; (DX-6 → #44 U-1…U-4); mesh shaders / Hi-Z / unit volumes parked |
| **#42** Physics at scale · [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) | **PROPOSED** 12-01 | ≈ 400 km² base, 2–5k movers: PH-0 **DONE** → PH-8a fire scale → PH-1 one clock → PH-2 mover grid → PH-3 sleep-aware → PH-4 water islands (conservative seams) → (#43 WS-1 / WS-2 chunked storage) → PH-6 attention; rigid-body crate parked |
| **#43** World scale · [`plan_world_scale_v2.md`](plan_world_scale_v2.md) | **PROPOSED** 12-01 | 400 / 3,000 / 10,000 km² max (revised 12-02): WS-0 **DONE** → WS-1 chunk-only terrain → WS-2 residency + paging → WS-3 lazy gen → WS-4 overview → WS-5 saves / WS-7 pathfinding → WS-6 paged render → WS-8 atmosphere → WS-9 stretch |
| **#44** 3D units · [`plan_3d_units_v1.md`](plan_3d_units_v1.md) | **PROPOSED** 12-01 (decisions locked) | `vehicle_grammar_v1` → voxel mesher (U-1) → instancing for thousands (U-2) → member bodies (U-3) → socket states (U-4); targeted 2D bakes (U-5); Blender `module_vehicle` from the same grammar (U-6) |
| **#45** Air defence · [`plan_air_defense_v1.md`](plan_air_defense_v1.md) | **PROPOSED** 12-01 | AD-0 3D flights → AD-1 attacker + `dam_flood_ad` → AD-2 radars → AD-3 sites → AD-4 engagement / PN → AD-5 hard threats → AD-9 scoring; AD-1b AI salvos; AD-6/7/8/11 presentation, placement preview, site card, Air UI |
| **#46** Drone & munition families · [`plan_drone_families_v1.md`](plan_drone_families_v1.md) | **PROPOSED** 12-01 | DR-0 unified air-vehicle catalog → DR-2 research v2 → DR-1 drones as flights → DR-3 retooling → DR-4 variants → DR-7 counters → DR-5 EW → DR-8 bodies → DR-6 glide + aircraft → DR-9 arms race |
| **#41** Play UI polish · [`plan_play_ui_polish_v1.md`](plan_play_ui_polish_v1.md) | **PROPOSED** 12-01 | UI-0 Fire Control frame done; UI-1 tokens → UI-2 strip → UI-3 tray → UI-4 rail / UI-5 map text → UI-6 one window chrome → UI-7 eye pass |
| **Faction relations** · [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) | **PROPOSED** 11-30 | R0–R5: fuzzy political web replaces Ally/Enemy/Neutral stance book |
| **Corridor link intent** · [`plan_corridor_link_intent_v1.md`](plan_corridor_link_intent_v1.md) | **ADOPTED L0–L4** | Live dam gravel+rail `connected` (11-30); residual rides DF-10 long playcheck |
| Artist Studio · vehicles + refine · [`plan_artist_studio_vehicle_refine_v1.md`](plan_artist_studio_vehicle_refine_v1.md) | **OPEN** (after link L0–L1) | V1 Studio specs → V2 bind → S1–S2 Studio refine |
| Roads + rail · [`plan_roads_v1.md`](plan_roads_v1.md) | **OPEN** | **P0 = link intent**; then operator line-tool; congestion dump; interchange look |
| Rail v2 · [`plan_rail_v2.md`](plan_rail_v2.md) | **PROPOSED** 12-05 | RL-1…RL-10: block signals, double track, loops, junction interlocking, yard capacity, train dynamics, electrification, look, AI, time–distance chart |
| Fire mission control · [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) | **SHIPPED 0–7 A–F** | residual: F7/F8 playcheck; D-7 labour; interchange look |
| Cursor-wave cleanup · [`plan_cleanup_cursor_wave_v1.md`](plan_cleanup_cursor_wave_v1.md) | **CLOSED** 11-24 (70/70) | — |
| Ref-books residual · [`plan_ref_books_defer_unlock_v1.md`](plan_ref_books_defer_unlock_v1.md) | **OPEN** (residual) | RND-02, RND-12 PARTIAL; 9 DEFER on triggers |
| Voxel occupation · [`plan_voxel_occupation_v1.md`](plan_voxel_occupation_v1.md) | **OPEN** | default-on decision (OCC-P4/P5) |
| Dam-flood benchmark · [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md) | **BASELINE v1** 11-30 | DF-10 locked; S9 skip residual |
| DamFlood promote · [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) | **P1–P4 ACCEPT** · DF-10 locked | promote complete for board W1 |
| Program sequence · [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) | **OPEN** | Waves W0–W6 for operator list #1–#39 (parked items decided 11-30; #33 relations, #34 smoke, #35 street furniture); board §1 |
| Final GPU presentation · [`plan_final_gpu_presentation_v1.md`](plan_final_gpu_presentation_v1.md) | **ACTIVE** | smoke columns from the fire field (ES-4, #34) |
| City grammar · [`plan_city_grammar_upgrade_v1.md`](plan_city_grammar_upgrade_v1.md) | **OPEN** (C6) | street furniture via ECS (#35); BSN charter dropped 11-30 |
| CI test triage · [`plan_ci_test_triage_v1.md`](plan_ci_test_triage_v1.md) | **CLOSED** 11-24 | — |
| GPU stubs kill · [`plan_gpu_stubs_kill_v1.md`](plan_gpu_stubs_kill_v1.md) | **CLOSED** 11-24 | residual in ref-books ledger |
| Ref-books v3 · [`plan_ref_books_upgrade_v3.md`](plan_ref_books_upgrade_v3.md) | **CLOSED** (review resolved 11-24) | ledger `adoption.tsv`: 125 / 3 / 9 |
| Bevy 0.20 migration · [`plan_bevy_020_migration_v1.md`](plan_bevy_020_migration_v1.md) | **CLOSED** | — |
| Production iso tiles · [`plan_procedural_building_tiles_production_v1.md`](plan_procedural_building_tiles_production_v1.md) | **OPEN** (engine done) | warehouse burn frames 5–8; PT-6 playtest (shopfront/bunker dropped 11-30) |
| Render production cleanup · [`plan_render_production_cleanup_v1.md`](plan_render_production_cleanup_v1.md) | **OPEN** (1 item) | split `tile_world_fallback.rs` (RPC-3-003 Standard rename DONE) |
| APS grammar evolution · [`plan_aps_grammar_evolution_v1.md`](plan_aps_grammar_evolution_v1.md) | **NEARLY DONE** (tier G4) | `placement_rule_id` per module (APS-GRAM-P3-002) |
| VFX · spectator · scale · [`plan_vfx_spectator_scale_program_v1.md`](plan_vfx_spectator_scale_program_v1.md) | **CLOSED** 11-24 | T5 agent-process tooling retired |
| Artist Studio expansion · [`plan_artist_studio_expansion_v1.md`](plan_artist_studio_expansion_v1.md) | **CLOSED** 11-24 | vehicle reopen → vehicle_refine child |
| Town growth · [`plan_town_growth_v1.md`](plan_town_growth_v1.md) | **CLOSED** 11-24 | stance-writer question answered by faction relations R0 (#33) |

Trust a plan's own status line over this table.

**History:** the program-by-program index up to 2026-11-29 lives in [`development_plan_history.md`](../../docs/archive/2026-11-repo-cleanup/development_plan_history.md) (archived with the 2026-11-30 cleanup).
