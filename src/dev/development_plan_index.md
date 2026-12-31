# Development plan index

Single map of **planning → proof → implementation** for this repo.

## Program status and remaining tickets

**Damage and fire** · [Stored contents, vehicles and secondary fires](plan_damage_contents_v1.md). [Ownership adopted](plan_damage_contents_v1.md#adopted-ownership-contract). [Parent](coder_todos_v1.md#wave-133) awaits a live storage-incident play check. HAZ-SITE, HAZ-MAG and HAZ-HUD closed 2026-12-28.

**Game UI redesign** · [Plot editor pilot, bottom bar, left build rail and ticket inventory](plan_game_ui_redesign_v1.md). In progress. [Ranked pickup](handoff/README.md#current-pickup). Wave 132 refinements closed 2026-12-28; UI-7 and PLAY-UI-FLOW stay open.

See the [ten architecture decisions and worker checks](plan_astra_handoffs_v1.md) for Wave 26.

**Find a subject first in the [keyword index](keyword_index_v1.md)**: one row gives the plan anchor, code owner and tickets, so you can skip reading whole plans.

**Open work board:** [`coder_todos_v1.md`](coder_todos_v1.md) — the one list of open / partial / parked work (finished rows → [`done log`](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)). Use the [wave directory](coder_todos_v1.md#wave-directory) for execution order. The program numbers below remain stable.
Bevy 0.20, Bevy UI only.

| Program | State | What is left |
|:---|:---|:---|
| **Crate split** · [`plan_crate_split_v1.md`](plan_crate_split_v1.md) | **PROPOSED** 12-03 · CS-0 **OPEN** 12-17 | CS-0 measure → CS-1 core types → CS-2 terrain → CS-3 cut sim→render/gui back-edges → CS-4 `engine_sim` → CS-5 `engine_client` → CS-6 tests/tools → CS-7 re-measure |
| **Network junctions** · [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) | **ADOPTED** 12-01 | J-0…J-2/J-4/J-5 shipped (#38); J-3 → #37 PG-1; J-6 later |
| **Power grid v2** · [`plan_power_grid_v2.md`](plan_power_grid_v2.md) | **ADOPTED** | PG-0…7 shipped. PG-6 follow-up and PG-11/13/14/16–20 remain on the board. |
| **Grid dynamics** · [`plan_grid_dynamics_v1.md`](plan_grid_dynamics_v1.md) | **PLANNED** 12-31 | Frequency, voltage, restart, phases and DC: GRID-FREQ first. |
| **Military presentation** · [`plan_military_presentation_v1.md`](plan_military_presentation_v1.md) | **ADOPTED** | MP-0…7 shipped. MP-6 artwork continues in U-3 and U-5. |
| **Voxel damage v2** · [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) | **DONE** | VD-1 operator review parked. D-7 repair needs a separate proposal. |
| **#40** Destruction / render extras · [`plan_destruction_render_extras_v1.md`](plan_destruction_render_extras_v1.md) | **PARTIAL** | DX-1, DX-2 and DX-5 shipped. DX-3 trees and DX-4 debris remain. DX-6 follows #44. |
| **#42** Physics at scale · [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) | **PARTIAL** | PH-0, PH-2, PH-8a and PH-8 landed. Finish PH-1 before PH-3/4 and WS-1. PH-6 remains. |
| **#43** World scale · [`plan_world_scale_v2.md`](plan_world_scale_v2.md) | **PROPOSED** 12-01 | 400 / 3,000 / 10,000 km² max (revised 12-02): WS-0 **DONE** → WS-1 chunk-only terrain → WS-2 residency + paging → WS-3 lazy gen → WS-4 overview → WS-5 saves / WS-7 pathfinding → WS-6 paged render → WS-8 atmosphere → WS-9 stretch |
| **#44** 3D units · [`plan_3d_units_v1.md`](plan_3d_units_v1.md) | **PROPOSED** 12-01 (decisions locked) | `vehicle_grammar_v1` → voxel mesher (U-1) → instancing for thousands (U-2) → member bodies (U-3) → socket states (U-4); targeted 2D bakes (U-5); Blender `module_vehicle` from the same grammar (U-6) |
| Vehicle parts · [`plan_vehicle_parts_v1.md`](plan_vehicle_parts_v1.md) | **ADOPTED** 12-22 | Damaged parts change play. Moving parts and aim come first, then turrets on screen, part hits, effects and repair. |
| **#45** Air defence · [`plan_air_defense_v1.md`](plan_air_defense_v1.md) | **CODE READY** | AD-9, AD-11 and AD-6/8 await capture and operator review. |
| **#46** Drone & munition families · [`plan_drone_families_v1.md`](plan_drone_families_v1.md) | **PARTIAL** | DR-3 and DR-4 await evidence. Remaining planning order is DR-7, DR-5, DR-8, DR-6, DR-9. |
| **#41** Play UI polish · [`plan_play_ui_polish_v1.md`](plan_play_ui_polish_v1.md) | **PARTIAL** | UI-7 day and night review at three widths. |
| **Faction relations** · [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) | **PROPOSED** 11-30 | R0–R5: fuzzy political web replaces Ally/Enemy/Neutral stance book |
| **Corridor link intent** · [`plan_corridor_link_intent_v1.md`](plan_corridor_link_intent_v1.md) | **ADOPTED L0–L4** | Live dam gravel+rail `connected` (11-30); residual rides DF-10 long playcheck |
| Artist Studio · [vehicles and refinement](plan_studio_editors_v1.md#vehicle-workflow) | **PARTIAL** | December 16 Plan page, import and QC landed. APS-V1 sheets, APS-S1/S2 review and FB-8 activity preview remain. |
| Roads + rail · [`plan_roads_v1.md`](plan_roads_v1.md) | **OPEN** | **P0 = link intent**; then operator line-tool; congestion dump; interchange look |
| Rail v2 · [`plan_rail_v2.md`](plan_rail_v2.md) | **PROPOSED** 12-05 | RL-1…RL-10: block signals, double track, loops, junction interlocking, yard capacity, train dynamics, electrification, look, AI, time–distance chart |
| Fire mission control · [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) | **SHIPPED 0–7 A–F** | residual: F7/F8 playcheck; D-7 labour; interchange look |
| Cursor-wave cleanup · [`plan_cleanup_cursor_wave_v1.md`](plan_cleanup_cursor_wave_v1.md) | **CLOSED** 11-24 (70/70) | — |
| Ref-books residual · [`plan_ref_books_defer_unlock_v1.md`](plan_ref_books_defer_unlock_v1.md) | **OPEN** | EXEC-05 locked, RND-02 visual follow-up only, RND-12 adopted. Nine trigger-based deferrals. |
| Voxel occupation · [`plan_voxel_occupation_v1.md`](plan_voxel_occupation_v1.md) | **DONE** | OCC-P5 enabled by default. Save overlay shipped. |
| Dam-flood benchmark · [`plan_dam_flood_benchmark_v1.md`](plan_dam_flood_benchmark_v1.md) | **BASELINE v1** 11-30 | DF-10 locked; S9 skip residual |
| DamFlood promote · [`plan_dam_flood_promote_v1.md`](plan_dam_flood_promote_v1.md) | **P1–P4 ACCEPT** · DF-10 locked | promote complete for board W1 |
| Program sequence · [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) | **OPEN** | Waves W0–W6 for operator list #1–#39 (parked items decided 11-30; #33 relations, #34 smoke, #35 street furniture); see the wave directory |
| [Player feedback](plan_program_sequence_v1.md#player-feedback-across-time) · [urban rooms](plan_town_growth_v1.md#urban-rooms) | **PROPOSED** | UI-7 signifiers, ROOM-1 usable space, FEAT-11/13 saturation and recovery, REV-FRONT and REV-SENSORY feedback cycles |
| [Living buildings and actors](plan_slice_c_sensory_v1.md#the-terrarium-effect) · [truck continuity](plan_roads_v1.md#truck-continuity-and-surface-contact) | **PROPOSED** | FB-1…5 operating cues, FB-6…10 representative activity and machine cycles, TRK-1…4 queues, surface contact and effects |
| [Tree species and fire fuel](plan_tree_species_seed_v1.md) | **PARTIAL** | FEAT-14 reproduced a visual seed collision. Compare fresh and reloaded worlds before choosing a shared species and fuel mapping. |
| Final GPU presentation · [`plan_final_gpu_presentation_v1.md`](plan_final_gpu_presentation_v1.md) | **ACTIVE** | ES-4 fire columns (#34) and separate industrial exhaust cues through FB-3/4/5 |
| City grammar · [`plan_city_grammar_upgrade_v1.md`](plan_city_grammar_upgrade_v1.md) | **OPEN** (C6) | street furniture via ECS (#35); BSN charter dropped 11-30 |
| CI test triage · [`plan_ci_test_triage_v1.md`](plan_ci_test_triage_v1.md) | **CLOSED** 11-24 | — |
| GPU stubs kill · [`plan_gpu_stubs_kill_v1.md`](plan_gpu_stubs_kill_v1.md) | **CLOSED** 11-24 | residual in ref-books ledger |
| Ref-books v3 · [`plan_ref_books_upgrade_v3.md`](plan_ref_books_upgrade_v3.md) | **CLOSED** (review resolved 11-24) | ledger `adoption.tsv`: 125 / 3 / 9 |
| Bevy 0.20 migration · [`plan_bevy_020_migration_v1.md`](plan_bevy_020_migration_v1.md) | **CLOSED** | — |
| Production iso tiles · [`plan_procedural_building_tiles_production_v1.md`](plan_procedural_building_tiles_production_v1.md) | **OPEN** (engine done) | warehouse burn frames 5–8; PT-6 playtest (shopfront/bunker dropped 11-30) |
| Render production cleanup · [`plan_render_production_cleanup_v1.md`](plan_render_production_cleanup_v1.md) | **OPEN** (1 item) | split `tile_world_fallback.rs` (RPC-3-003 Standard rename DONE) |
| APS grammar evolution · [`plan_aps_grammar_evolution_v1.md`](plan_aps_grammar_evolution_v1.md) | **G4** | APS-GRAM-P3-002 landed. Review example snapshots and Studio copy. |
| VFX · spectator · scale · [`plan_vfx_spectator_scale_program_v1.md`](plan_vfx_spectator_scale_program_v1.md) | **CLOSED** 11-24 | T5 agent-process tooling retired |
| Artist Studio expansion · [`plan_studio_editors_v1.md`](plan_studio_editors_v1.md#direction) | **CLOSED** 11-24 | vehicle reopen → vehicle_refine child |
| Studio → engine ingest · [`plan_studio_engine_ingest_v1.md`](plan_studio_engine_ingest_v1.md) | **TOP PRIORITY** 12-17 | [Priority todo](plan_studio_engine_ingest_v1.md#priority-todo) spans waves 1–4. SEI-0 adopted. APS-PROMO-MASK and FB-3 decisions adopted. FB-4 and FB-5 are in code and share the next Studio comparison round. APS-PROMO-DOOR is in code and shares the next Studio comparison round. SEI-CLEAR needs a decision. Verify in Studio *Test in game* (`--test studio`) |
| Artist parity follow-ups - [adopted P1-P8](plan_artist_parity_followups_v1.md) | **ADOPTED** 12-19 | [Priority lane](plan_artist_parity_followups_v1.md#priority-and-dispatch): P0 FIRST ART-TILE-LIMIT/PAR-PKG (remove 6-tile and 24-bay limits and clipping); then kit editor, access, GLB, PK-3, shared placement, refits, signs and ART-AUTHOR acceptance. Three owner-prep cards for shared extensions. PK-7 sign-off preserved. |
| Artist Studio authoring · [`plan_studio_authoring_pass_v1.md`](plan_studio_authoring_pass_v1.md) | **SELECTED** 12-17 | Start with refinery review parity and interaction timings. Follow with deterministic candidates, the editing-to-publish workflow and measured performance fixes. The game Logistics toggle and layout have separate cards in the same pass. |
| Studio editors · [`plan_studio_editors_v1.md`](plan_studio_editors_v1.md) | **PARTIAL** 12-24 | Kit, material and vehicle editors are in the Studio. Next: vehicle roles, moving parts, layers and tabs in one workflow. |
| Street lamps and Studio art requests · [`plan_street_lamps_art_requests_v1.md`](plan_street_lamps_art_requests_v1.md) | **IN CODE** 12-17 | Engine reads washout, flood, paint and burnt-out residue. Road card strokes and save overlay keep player paint. Studio Library lists art requests with handoff at any status. Night playcheck remains. |
| **Third path** · [Engine ↔ Studio parity](plan_engine_studio_parity_v1.md) | **ADOPTED** 12-17 | #47 readiness gate: PAR-0 loop map and PAR-NUM fixture open now; PAR-SCHEMA and PAR-REV decisions; limits bubble up together; PAR-CRATE → PAR-PKG builds the `studio_package` leaf crate (crate split pilot); PAR-READY gates Command Studio |
| **Third path** · [Command Studio](plan_command_studio_v1.md) | **PROPOSED** 12-17 | #48–#51 (waves 29–34): CSP-NAME and GN-JAM decisions; CSP-PRICE/LIVE/SAVE/RIGHTS after PAR-READY; CSP-MENU, CSP-TRADE (after FEAT-16), CSP-REQ; CSP-NET parked on PH-1 and CS-4. Brief: [`command_stduio_dplomfeed.md`](../../prompts/designer_questions/command_stduio_dplomfeed.md) |
| Town growth · [`plan_town_growth_v1.md`](plan_town_growth_v1.md) | **CLOSED** 11-24 | stance-writer question answered by faction relations R0 (#33) |
| Construction machines · [`plan_construction_machines_v1.md`](plan_construction_machines_v1.md) | **ADOPTED** 12-24 (outline) | Say what blocks a work site, plan a way in, and let bulldozers, diggers, loaders and graders open it |
| AI town growth · [`plan_ai_town_growth_v1.md`](plan_ai_town_growth_v1.md) | **PARTIAL** 12-22 | Steps 1-2 (free land, pace, block lots) in code; steps 3-9 proposed |
| Trade and deals · [`plan_trade_deals_v1.md`](plan_trade_deals_v1.md) | **PROPOSED** 12-22 | Alliance levels, gifts, barter, credit and loans |
| Currencies · [`plan_currencies_v1.md`](plan_currencies_v1.md) | **LATER** 12-23 | A currency for each country, after barter works |
| AI settlement · [`plan_ai_settlement_v1.md`](plan_ai_settlement_v1.md) | **PROPOSED** 12-22 | Build order by need: road, depot, materials, power (own, bought or built), industry, growth |

Trust a plan's own status line over this table.

**History:** the program-by-program index up to 2026-11-29 lives in [`development_plan_history.md`](../../docs/archive/2026-11-repo-cleanup/development_plan_history.md) (archived with the 2026-11-30 cleanup).
