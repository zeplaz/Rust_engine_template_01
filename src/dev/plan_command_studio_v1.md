# PLAN-COMMAND-STUDIO-v1 — third path: Command Studio, live packages, trade and gameplay needs

| Field | Value |
|:---|:---|
| **Id** | **PLAN-COMMAND-STUDIO-v1** |
| **Status** | **PROPOSED** 2026-12-17 · every slice waits for operator adoption; build slices also wait for **PAR-READY** |
| **Readiness gate** | [PLAN-ENGINE-STUDIO-PARITY-v1](plan_engine_studio_parity_v1.md): loop map, one schema and limits, revisions and hash, shared numbers |
| **Path** | [Third path](plan_program_sequence_v1.md#third-path--player-features-and-gameplay-needs) beside the primary waves and side lanes |
| **Board** | [Waves 29–32](coder_todos_v1.md#wave-29) · CSP-* and GN-* cards (CSP-NAME wave 7; PAR-* in waves 4–15) |
| **Brief** | [`prompts/designer_questions/command_stduio_dplomfeed.md`](../../prompts/designer_questions/command_stduio_dplomfeed.md) (corrections C1–C15, questions Q1–Q8) |
| **Keywords** | [keyword index](keyword_index_v1.md#command-studio-and-packages) |
| **Owners** | render/pixel_world (package load), construction (catalog, funnel, blueprints), economy (derived cost), io/save (overlay), strategic/relations (transfer classes), combat/air_defense (jamming), tools/mcp (Studio) |

## Product stance (operator)

Players author buildings and later units in a public **Command Studio**. They see them enter their own build menu without a restart, share or trade them with other factions, and ask allies to make what they lack. Start single-player and file-based. Every multiplayer step waits for deterministic simulation and a net-layer decision. Nothing a package carries may write simulation state. Only engine-validated catalog fields reach the sim (SEI-0, APS-TAG-SIM).

## Prerequisites already on the board

| Needed for | Ticket / program | State |
|:---|:---|:---|
| Package load and promote | SEI-0 (adopted), SEI-1 (wave 2) | In progress |
| Tags as catalog multipliers | APS-TAG-SIM (wave 2) | Adopted, in code |
| Deterministic stepping | PH-1 (wave 8), PH plan | Open |
| Crate boundaries | CS-1…CS-5 (waves 19–23) | Proposed |
| Transfer permissions, tariffs | Faction relations R1–R5 (`FEAT-16` card, wave 16) | Open; `FactionRelationBook` holds posture only today |
| Unit packages | #44 U-1, U-6 | Proposed |

## Slices

The loop map (former CSP-0) and the manifest/hash contract (former CSP-HASH) moved to the [parity plan](plan_engine_studio_parity_v1.md) as PAR-0 and PAR-REV.

| Slice | Track | Wave | Depends on | What done looks like |
|:---|:---|:---|:---|:---|
| **CSP-NAME** Command Studio public scope | A | 7 | None | Command Studio. Keep schema names. Ship standalone grammar and voxel export. Offer “Add Blender integration (recommended for custom geometry and materials)” with Skip and later setup. Run Blender separately after licence review. Missing add-on disables only Blender actions. Existing rust_engine_studio supports geometry jobs, handoffs and material import. Tabs and lore await operator selection. |
| **GN-JAM** Jammer state for the SEAD loop | A | 29 | None | Contract for a simulated jammer (owner, effect on `publish_air_coverage_system`, confirmed vs unknown status) so REV-FRONT can show saturation → recon → hunter → advance. |
| **CSP-PRICE** Derived cost | A | 30 | PAR-READY | A published formula from footprint, storeys, bays and tags to build cost and time. The Studio shows the same number before export (PAR-NUM fixture extended). |
| **CSP-LIVE** Revision-aware reload | B | 30 | PAR-READY | `refresh_packages` verifies the PAR-REV hash and reloads when a revision changes while the game runs. A bad hash or invalid package logs once and keeps engine geometry. |
| **CSP-SAVE** Package overlay in saves | B | 30 | PAR-READY | `overlays/studio_packages.ron` records id, SHA-256 and rights beside the pinned revision, and owns pruning. Revision pinning and recall on load were carved out as CSP-SAVE-REV (wave 9, [catalog plan](plan_building_catalog_v1.md#slices)) so refit does not wait for PAR-READY. Load with a missing package keeps the sim catalog snapshot and flags the info card. |
| **CSP-RIGHTS** Blueprint provenance | B | 30 | PAR-READY | `BlueprintPresetEntryR8` gains optional author, parent hash and rights `{use, source, trade}` (`#[serde(default)]`; old presets load). |
| **CSP-MENU** Live build-menu entry | A | 31 | CSP-LIVE, CSP-PRICE | Contract for a catalog revision added at runtime: one catalog writer, validation off-screen, entry shown as validating → available or rejected with a reason, placement only through the funnel. |
| **CSP-TRADE** Blueprint transfer class | A | 31 | CSP-RIGHTS, FEAT-16 | Blueprints become a transfer class under R1 transfer permissions. `Licensed { price_mul }` is the tariff. AI factions receive catalog items, never author them. |
| **CSP-REQ** In-match request | A | 32 | CSP-TRADE | A player asks a faction for a building or unit. States: asked → accepted → in production → delivered or refused with a reason. AI answers through `src/ai/faction/` orders. |
| **CSP-NET** Net layer and package sync | A | 32 | PH-1, CS-4, CSP-MENU | Decision only: lockstep vs server-authoritative, crate choice, chunked package transfer with hashes, server-held grants. Encryption only for unreleased content (brief C8). Parked until PH-1 and CS-4 close. |

## Design review

- **Player agency:** the player chooses what enters the menu and can inspect footprint, cost and tags first. Requests and trades can be refused. Nothing is auto-added.
- **Room in the world:** authored buildings take catalog plots, frontage and the 12-storey cap. Trade travels on real routes under access rights.
- **Simulation readability:** package state, request state and the derived cost are visible. A placed authored building reads power and load through lights and smoke.

**Play check (CSP-LIVE → CSP-MENU):** export a workshop while the game runs. It appears as *validating*, then *available* with its derived cost. Place, power, save and reload: same revision and look. Delete the package: engine geometry plus a notice.

## Risks

- **Second catalog writer** if CSP-MENU lets the Studio write rows at runtime. Keep promote as the writer and the engine as the reader.
- **Cost exploits** if CSP-PRICE trusts authored values.
- **Running ahead of the network:** CSP-NET and any streaming code stay parked until determinism exists.
- **Scope creep into five crates** (brief C1). One module first, then a leaf crate after CS-1.
