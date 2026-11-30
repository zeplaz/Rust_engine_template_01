# Development plan index

Single map of **planning → proof → implementation** for this repo.

## Current status (2026-11-29) — start here

**Open work board:** [`coder_todos_v1.md`](coder_todos_v1.md) — the one list of what is open, closed recently, and parked.
Bevy 0.20, Bevy UI only.

| Program | State | What is left |
|:---|:---|:---|
| **Network junctions** · [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) | **PROPOSED** 11-30 | J-0..J-6: one join kernel for roads/rail/power; ghost markers; junction look (#38) |
| **Power grid v2** · [`plan_power_grid_v2.md`](plan_power_grid_v2.md) | **PROPOSED** 11-30 | PG-0..PG-7: one grid, easy placement, pylons/cables, building looks, roster, targeting (#37) |
| **Military presentation** · [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) | **PROPOSED** 11-30 | MP-0..MP-7: combat events, territory tint, front look, fight feedback, units as vehicles (#39) |
| **Voxel damage v2** · [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) | **PROPOSED** 11-30 | VD-0 mask bug, VD-1..8 eye pass, save, partial collapse, flood force, repair (#36) |
| **Faction relations** · [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) | **PROPOSED** 11-30 | R0–R5: fuzzy political web replaces Ally/Enemy/Neutral stance book |
| **Corridor link intent** · [`plan_corridor_link_intent_v1.md`](plan_corridor_link_intent_v1.md) | **ADOPTED L0–L4** | Live dam gravel+rail `connected` (11-30); residual rides DF-10 long playcheck |
| Artist Studio · vehicles + refine · [`plan_artist_studio_vehicle_refine_v1.md`](plan_artist_studio_vehicle_refine_v1.md) | **OPEN** (after link L0–L1) | V1 Studio specs → V2 bind → S1–S2 Studio refine |
| Roads + rail · [`plan_roads_v1.md`](plan_roads_v1.md) | **OPEN** | **P0 = link intent**; then operator line-tool; congestion dump; interchange look |
| Fire mission control · [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) | **SHIPPED 0–7 A–F** | residual: F7/F8 playcheck; D-7 labour; interchange look |
| Cursor-wave cleanup · [`plan_cleanup_cursor_wave_v1.md`](plan_cleanup_cursor_wave_v1.md) | **CLOSED** 11-24 (70/70) | — |
| Ref-books residual · [`plan_ref_books_defer_unlock_v1.md`](plan_ref_books_defer_unlock_v1.md) | **OPEN** (residual) | RND-02, RND-12 PARTIAL; 9 DEFER on triggers |
| Voxel occupation · [`plan_voxel_occupation_v1.md`](plan_voxel_occupation_v1.md) | **OPEN** | default-on decision (OCC-P4/P5) |
| Dam-flood benchmark · [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md) | **OPEN** | DF-10 baseline (blocked), DF-3 capture |
| DamFlood promote · [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) | **OPEN** (P3 in progress) | P1 Accept · P2 stamp · P3 map slice1–2; DF-10 after P1–P3 |
| Program sequence · [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) | **OPEN** | Waves W0–W6 for operator list #1–#39 (parked items decided 11-30; #33 relations, #34 smoke, #35 street furniture); board §NOW |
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
