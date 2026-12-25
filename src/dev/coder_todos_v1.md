# Open work board

**First Studio dispatch (2026-12-19): feature repairs complete.** ART-TILE-LIMIT, GLB-SPAWN-FIX, ACCESS-PROX-ROT, ACCESS-ROAD-ATOMIC, ART-KIT-SAFE, AI-MASK-ROT, PK-ROUNDTRIP and ART-GAP-VERIFY are [DONE] (see [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)). CAT-9-REFIT awaits adoption of the reject-vs-wait decision (recorded on card). Residuals to file: pre-existing `studio_package_limits_v1` taxonomy failure (PAR-PKG limits file mis-placed in `assets/configs/buildings/`), GLB-SPAWN `Assets<WorldAsset>` readiness gap, AI-MASK live enqueue hardcodes mirror/rotation. Final human acceptance stays with ART-AUTHOR. [Gap list](handoff/studio_gap_audit_v2.md)

**2026-12-16 · master · Rust + Bevy 0.20** · [Rules](../../AGENTS.md) · [Index](codebase_index_v1.md) · [Programs](development_plan_index.md) · [Testing](../../docs/TESTING.md) · [Done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)

**Priority order (reviewed 2026-12-24).** Set by the integrator at the operator's request: what a player notices first comes first. It replaces the order of 12-23. Work down the list; independent rows may run side by side.

| # | Work | Tickets |
|:--|:--|:--|
| 1 | Repair and flood: broken dams, buildings, bridges and roads come back; trucks survive | REPAIR-BILL, DAM-REPAIR, ROAD-REPAIR, TRUCK-FLOOD, TRUCK-STRANDED |
| 1b | Work sites that trucks cannot reach: say why, then machines open the way | MACH-WAY, MACH-ART, MACH-MESH, MACH-FLEET, MACH-JOB, MACH-LOOK, MACH-CARD |
| 1c | Studio: vehicle roles, parts, paint, tabs and layers in one workflow | STU-ROLE-GAME, STU-ROLE-EDIT, STU-LAYERS, STU-NAV, STU-VEH-CHECKS, STU-VEH-PARTS, STU-PLAN-LAYERS, STU-PAINT, STU-EXPORT, STU-FLOW, STU-LINKS, STU-CATALOG |
| 1d | Studio: one shared look in the game closes several | STUDIO-LOOK, STU-KIT-WORKSPACE, STU-VEH-EDITOR, ART-AUTHOR, APS-S1, APS-S2, APS-V1 |
| 2 | Clicks and the first minute of a game | CLICK-OFFSET, FIRST-YARD, BASE-TIDY |
| 3 | Frame rate | PERF-DAM, PERF-WINDOWS |
| 4 | Small faults a player meets | FA-PAUSE, AD-6-8, PG-6, MINIMAP-FLOOD, MOTION-REST, WATER-FRAMES |
| 5 | Yard tiers and the last truck faults | TY-TIERS, TY-LOTS, ROAD-GAME-LAB, ROADLAB-R3, VPART-TRUCKS |
| 6 | Power recovery after an outage | PG-20, PG-19 |
| 7 | Saves: menu load and tree burn ages | SAVE-8, SAVE-BURN-AGE |
| 8 | In code, one shared play check closes several | AD-11, FEAT-11, FEAT-13, LOG-PRIO, CLEAR-AREA, RUIN-1, CAT-2, RAIL-SHOPS, RPC-3-001, APS-PROMO-SCALE, FA-3, FA-6 |
| 9 | Gaps found by the plan sweep | AD-MASK-VIEW, EDIT-ROADS |
| 10 | Bridges and trees by eye | BRIDGE-REWORK, VEG-SMOOTH |
| 11 | AI projects, then trade | SETTLE-PROJECT, TRADE-GATE, TRADE-LEVELS |
| 12 | Trains carry nothing (the test map's rail link must build first) | RL-10, RL-2 |
| 13 | Same result at every game speed (schedule patch still needs the operator's approval) | PH-1 |
| 14 | Large maps and the building library | WS-1, LIB-2 |
| 15 | Studio leftovers | STUDIO-GAPS, U-6, PK-6, PK-8, FB-8 |
| 16 | Towns that grow by need, once the operator approves steps 3 to 9 | GROW-COUNT, GROW-NEED, GROW-PLACE, GROW-WAR, GROW-CONTROL, GROW-CATALOG, GROW-STREETS |

**The live-run hold is lifted.** Where an older card says *OPS-WATCH clears*, that condition is met.

**After the list (operator 2026-12-17):** [engine ↔ Studio parity](plan_engine_studio_parity_v1.md) (**adopted** 12-17) then [Command Studio](plan_command_studio_v1.md), waves 29–34. Parity also builds the first leaf crate (PAR-PKG) for the crate split. Except the operator-elevated P0 ART-TILE-LIMIT/PAR-PKG extent repair, it never overtakes the list above. Find subjects in the [keyword index](keyword_index_v1.md) before opening plans.

Print one complete ticket with `node tools/validators/ticket_board.mjs PG-20`. Check the whole board with `node tools/validators/ticket_board.mjs`. IDs preserve program numbers. SAVE-8, TOWN-9, MAP-7 and WARN-24 refer to the old residual list. FEAT-* refers to the separate missing-feature list. AD-6-8 combines AD-6/8. DX-7 also covers DR-DEST-UNITSHELL.

## Dispatch and completion

Run `node tools/validators/ticket_board.mjs --next` for up to three candidates per lane. The first column assigns the work. The letter after the wave identifies the parent track. Check `--queue` for all waves, active edits separately and `AGENTS.md` for handoff rules. Use `<ID> --brief` for one card.

Use `node tools/validators/ticket_board.mjs --astra` for ready decisions. Use `--audit-a` for all architecture cards, including holds and downstream design decisions. Decisions guide implementation after dependencies and approval clear. For player-facing choices, record the trade-off, space gained or lost, shaping tool and one observed outcome under [design review](plan_program_sequence_v1.md#design-review).

- **A** reserves shared decisions for GPT-6.3 Astra. Lower-cost agents handle read-only preparation and verification. Split approved work into independent B/C tickets. **B** is bounded to one subsystem behind an existing interface. **C** covers evidence, tests, UI, configuration or scripts. A new writer, schema, shared lifecycle or schedule change returns to A.
- Waves order pickup. Finish dependencies before starting dependents. Skip gated rows until their trigger clears. A hold on one branch does not block independent branches. PROPOSED, PLANNING, PARKED, LOCKED, WATCH, BLOCKED, DEFERRED and OPERATOR grant no implementation authority. CODE READY and IN CODE still require evidence.
- Each B/C edit scope is exclusive in its wave. Entry files outside that scope are read-only. Run A reviews separately and serialize shared board/index changes through one integrator. No parallel heavy jobs. A read-only ticket can produce evidence or request a follow-up. It cannot expand its scope.
- Start a fresh session for each pickup with AGENTS.md and the selected card. A signature is a current anchor, including private helpers and test fixtures. It does not declare a missing interface implemented. Gates are future commands, run from the repository root as separate background jobs. Verify nonzero test counts. A smoke run cannot establish a missing scenario, operator judgement or a numerical threshold.
- Follow the [bounded loop](plan_close_partials_v1.md). No code change means no playtest. Reuse one compatible capture across 1–5 changes. Score the dump and record the run ID, actual measurements and PASS, FIX, CHART GAP or PARK per row. Missing evidence stays open. After three rounds park with the last number. Move verified [DONE] rows to the done log and update the module index in the same integration step.

## Track A contract pass

These are design gates. Define the producer, consumers, ownership, message or resource lifetime, set ordering, failure behavior and tests. Reuse existing types first. If new Rust contracts are needed after adoption, compile them with `powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01` before handing off B/C slices. Keep unfinished paths out of scheduled gameplay. No production `todo!()` bodies.

| Contract needed before delegation | Track A tickets |
|---|---|
| Power attachment, service, repair and construction intents | PG-20, PG-6, PG-SAMPLE, LV-GRADE, D-7 |
| Factory activity, damage priority, operating effects and representative actors | FB-1, FB-3, FB-6 |
| Road position, queue continuity, bay transitions and visibility | TRK-1 |
| Artist Studio package, rotation, pad clearing, masks and door spans, civic growth and the shared day clock | SEI-0, SEI-CLEAR, APS-PROMO-MASK, APS-PROMO-DOOR, APS-TAG-SIM, TOWN-CIVIC, TIME-DAY |
| Clock, active sets, conservation and deterministic stepping | PH-1, PH-3, PH-4, PH-6, PH-RIGID |
| Chunk lifetime, residency, generation, overview, saves, GPU pages, routing and atmosphere | WS-1, WS-2, WS-3, WS-4, WS-5, WS-6, WS-7, WS-8, GPU-TERRAIN |
| Rail reservations, network loads, shipping transfers and production ownership | RL-4, RL-7, SHIP, DEFER-RESTOCK |
| Shared visibility, contamination, species, utility, relation and salinity state | FEAT-5, FEAT-6, FEAT-14, FEAT-15, FEAT-16, W5 |
| Review simulation boundaries and allowed presentation data before any new interface | DR-7, DR-5, DR-6, DR-9, DX-7 |
| Crate graph, public re-exports, plugin registration and test consumers | CS-1, CS-2, CS-3, CS-4, CS-5, CS-6 |
| Audit only until a concrete ownership change is proposed | WARN-24 |

## Evidence shared across waves

**Power** follows [the power plan](plan_power_grid_v2.md). R6 checks PG-16, PG-17 and PG-18. R7 checks PG-20 and PG-19 after the R6 evidence. Score PG-11/13/14 from the same full-town dump. Review `charts/power/dam_77/` for seed 77. The isolated town fixture is `assets/scenarios/tests/dam_valley_power_town.scenario.ron`. Record a missing stage explicitly. A library test alone cannot close a town phase.

**Parallel review** uses a separate dam batch. Record all five results, including skipped checks with reasons. Reuse captures wherever possible. Three-seed pairs and the seed 1234 chain run need distinct evidence.

| Check | Evidence to record | Result |
|---|---|---|
| AD-9 | Both existing fixture scores and seed counts | Pending |
| AD-11 | Overlay and edge-label still | Pending |
| RD-8/9/10 | AI, storm and damage observations | Pending |
| RD-FLOW | Congestion and grading measurements | Pending |
| CHAIN | Deliveries and mean supply against the stalled run | Pending |

The December 10 fixes still need runtime evidence. RD-8 covers repeated PaveLeg requests (~419) and requesting a route to the isolated plant. RD-10 covers bridge segment 12 being repaired about every three seconds while overtopped. D-7 retains the missing works bill.

**Status reconciliation.** [DamFlood](plan_dam_flood_benchmark_v1.md) DF-0…10 and promotion P1–P4 stay locked. Check the S9 skip in DF-LONG. Compare same-seed CPU counts and whole-run mass error ≤0.5%. Separate release targets are solver p95 ≤2 ms per 256² step, water upload p95 ≤0.5 ms, S7 p95 ≤16.7 ms at 1× and ≤5 minutes per time-skipped variant. Use [the testing catalog](../../docs/TESTING.md) for current options.

The [voxel plan](plan_voxel_damage_v2.md) and [occupation plan](plan_voxel_occupation_v1.md) close VD implementation and OCC-P5. VD-1 still needs operator review. [MP-6](plan_military_presentation_v1.md) continues through U-3/U-5. PH-2 and PH-8a shipped. PH-5 maps to WS-1/2 and PH-7 to DX-4. DX-2 and DX-5 shipped. RND-02 and RND-12 are adopted in [the ledger](ref_books_index/adoption.tsv). The remaining RND-02 visual check is separate. See [the archive manifest](../../docs/archive/2026-11-repo-cleanup/MOVED_LOG.json) for historical material.

## Wave directory

**Studio access follow-up (operator 12-18):** ART-ACCESS-CONTRACT (W1 decision) and ART-DOOR-REPRO / ART-PARITY-REPORT (W2 independent evidence), ART-DOOR-UX (done), ART-ACCESS-STUDIO (W5), ART-ACCESS-READ (W6), ART-ACCESS-ROADS (W7), ART-ACCESS-RESERVE (W7), ART-ACCESS-COMPARE (W9). See [access design and dispatch](plan_artist_parity_v2.md#multi-sided-access-and-truck-service-space). Serialize shared scopes with ART-AUTHOR, SEI-1, SEI-YARD, PK-2, LIB-3 and ART-PLACE. No broad parent edits while a child owns its files. ART-UX-PAGES (W4) and ART-UX-PLAN (W9) handle the designer polish pass.

- [Studio authoring pass](plan_studio_authoring_pass_v1.md#ordered-work) · Start STU-REVIEW and STU-PERF in Wave 1. Follow with STU-GEN, STU-WORKFLOW and STU-FAST. Pick up LOG-HUD-TOGGLE before LOG-HUD-LAYOUT.

- [Wave 1](#wave-1) · Power ownership and independent checks · STUDIO-LOOK, SEI-0, SEI-CLEAR, SEI-ROT, APS-PROMO-MASK, FB-3, PG-20, PG-11, UI-7, FA-PAUSE, RL-10
- [Wave 2](#wave-2) · Grid baseline, feedback and truck contracts · SEI-1, APS-TAG-SIM, PG-13, PG-14, TRK-1, ROOM-1, AD-9, AD-11, DR-3, PERF-DAM, DAM-LOOK, AIR-STILLS
- [Wave 3](#wave-3) · Fuel evidence and truck queues · SEI-YARD, SEI-2, SEI-3, TRK-2
- [Wave 4](#wave-4) · Overload, lights, recovery and road contact · STUDIO-GAPS, SEI-6P, PG-17, PG-18, PG-19, TRK-3, PK-0, PAR-REVDIR
- [Wave 5](#wave-5) · Factory cues, flood, supply and road evidence · FB-2, FA-1, FA-2, FA-3, FA-4, FA-7, DF-CHANNEL, CHAIN, RD-FLOW, RD-8, RD-9, DR-4, AD-6-8, TY-2, PK-7, PK-CHEM, LIB-0, PILOT-RES, PAR-0
- [Wave 6](#wave-6) · Operating effects and long-run checks · FB-6, TRK-4, FA-6, DF-LONG, RD-10, TY-3, PK-5, PK-6, LIB-1, LIB-2, LIB-3, CAT-0, PAR-PIN
- [Wave 7](#wave-7) · Yards, rail blocks and visual checks · FB-7, RL-2, TY-1, TY-4, TY-5, SAVE-8, WATER-LAB, LOD-HALO, SHORE, FB-8, FIRE-DIAL, F7-F8, RND-02, PK-8, CAT-2, PAR-SCHEMA, PAR-CRATE, CSP-NAME
- [Wave 8](#wave-8) · Clock and bounded subsystem work · PH-1, TY-LOTS, RL-1, DX-3, U-3, APS-V1, FEAT-13, CAT-4
- [Wave 9](#wave-9) · Active fields, vehicles and town display · PH-3, RL-3, DX-4, U-4, U-5, GROW-STACK, TOWN-9, CSP-SAVE-REV
- [Wave 10](#wave-10) · Water, junctions and studio tools · FB-9, PH-4, RL-4, ROAD-MESH, APS-S1, FEAT-11, PG-6
- [Wave 11](#wave-11) · Attention, machinery, queues and presets · FB-10, PH-6, RL-5, APS-S2, RPC-3-001, FEAT-8
- [Wave 12](#wave-12) · Terrain, rail and vehicle tooling · WS-1, WG-1, RL-6, RL-8, U-6, FEAT-9, CAT-9, RAIL-SHOPS
- [Wave 13](#wave-13) · Residency, species and street edges · WS-2, RL-7, FEAT-14, FEAT-18, PAR-REVDRAW, CAT-5
- [Wave 14](#wave-14) · Generation and shared fields · WS-3, RL-9, FEAT-5, FEAT-6
- [Wave 15](#wave-15) · Overview, persistence and utilities · WS-4, WS-5, WS-8, MAP-7, FEAT-15, PAR-READY
- [Wave 16](#wave-16) · World consumers and power sample · WS-6, WS-7, FEAT-16, FEAT-17, PG-SAMPLE
- [Wave 17](#wave-17) · Scale gate and plan reviews · WS-9, REV-WATER, REV-STAND, REV-SENSORY, REV-FRONT, REV-DAMAGE, REV-IO, REV-WSS, REV-PERF, REV-ART
- [Wave 18](#wave-18) · Proposals, operator checks and baseline · DR-7, LV-GRADE, SHIP, D-7, APS-PROMO-LIGHT, APS-PROMO-GRAM, APS-PROMO-SCALE, TOWN-CIVIC, APS-VEH-SHEETS, TIME-DAY, APS-BUB-LOAD, RD-LINE, VD-1, PT-6, SAVE-BURN-AGE
- [Wave 19](#wave-19) · Conditional work and deferrals · CIVIC-SCENE, DR-5, CS-1, WH-V2, J-3, WARN-24, EXEC-05, DEFER-BOOKS, DEFER-RESTOCK, W5, GPU-TERRAIN, PH-RIGID, DR-DEST-PVS, DR-DEST-HIZ, DR-DEST-MESHSHADER, DX-7
- [Wave 20](#wave-20) · Interchange and terrain boundaries · J-6, DR-8, CS-2
- [Wave 21](#wave-21) · Presentation boundary review · DR-6, CS-3
- [Wave 22](#wave-22) · Simulation boundary review · DR-9, CS-4
- [Wave 23](#wave-23) · Client boundary review · CS-5
- [Wave 24](#wave-24) · Harness migration review · CS-6
- [Wave 25](#wave-25) · Rebuild comparison · CS-7
- [Wave 26](#wave-26) · [Architecture follow-ups](plan_astra_handoffs_v1.md) · CIVIC-FIT
- [Wave 27](#wave-27) · Grid, clock, vehicle and Studio evidence · APS-STUDIO-PREVIEW
- [Wave 28](#wave-28) · Street lamps, delivery priority and Studio art requests · SL-LAMP, LOG-PRIO
- [Wave 29](#wave-29) · [Third path](plan_program_sequence_v1.md#third-path--player-features-and-gameplay-needs): parity and early decisions · PAR-REV, GN-JAM
- [Wave 30](#wave-30) · Command Studio single-player packages · CSP-PRICE, CSP-LIVE, CSP-SAVE, CSP-RIGHTS
- [Wave 31](#wave-31) · Build menu and trade contracts · CSP-MENU, CSP-TRADE, CAT-7
- [Wave 32](#wave-32) · Requests and network (later) · CSP-REQ, CSP-NET
- [Wave 33](#wave-33) · Ruins and rubble clearing · RUIN-1
- [Wave 34](#wave-34) · Combat test stability (fold into the combat and formation overhaul) · TEST-FORT; ART-PARITY-SPATIAL, ART-KIT-CONTRACT, ART-REFIT-CONTRACT (owner prep)

- Road Lab topology and reporter ROADLAB-R1/R4: [verified done](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)
- [Wave 41](#wave-41) - Road Lab motion follow-up: ROADLAB-R3; ROADLAB-R2 verified in done log
- [Wave 42](#wave-42) - Active truck closure authority and graph scaling: ROADLAB-ACTIVE-ROUTE, ROADLAB-ROUTE-PERF, ROADLAB-ALLOC-PERF


- [Wave 45](#wave-45) - Active plan validation/readers and allocator: ROADLAB-ACTIVE-READ

- [Wave 47](#wave-47) - Sustained performance and disconnected load evidence: PERF-WINDOWS, PG-20-EVIDENCE
- [Wave 48](#wave-48) - Exact-pose route recovery and legacy save ambiguity: ROADLAB-SUFFIX, ROADLAB-LEGACY-MIG
- [Wave 50](#wave-50) - ROADLAB-MIG-UI, ROADLAB-SUFFIX-PROVENANCE
- [Wave 51](#wave-51) - ROADLAB-SUFFIX-PLAN
- [Wave 52](#wave-52) - ROADLAB-SUFFIX-ADOPT
- [Wave 53](#wave-53) - ROADLAB-SUFFIX-READ
- [Wave 54](#wave-54) - ROAD-GAME-LAB, CLEAR-AREA, START-SPREAD
- [Wave 57](#wave-57) - ART-SPATIAL-SERVICE, BRIDGE-REWORK
- [Wave 60](#wave-60) - STU-KIT-WORKSPACE
- [Wave 62](#wave-62) - STU-VEH-EDITOR
- [Wave 63](#wave-63) - STU-OLD-TABS
- [Wave 65](#wave-65) - [Vehicle parts](plan_vehicle_parts_v1.md) on screen and hits: VPART-2D, VPART-3D, VPART-EDITOR
- [Wave 66](#wave-66) - What lost parts do: VPART-EFFECTS, VPART-TRUCKS
- [Wave 67](#wave-67) - Seeing lost parts: VPART-LOOK, VPART-CARD
- [Wave 68](#wave-68) - Trees, first AI town steps, trade permission: VEG-SMOOTH, SETTLE-SPOT, SETTLE-ROAD, TRADE-GATE, TRUCK-START, ROAD-MERGE
- [Wave 69](#wave-69) - SETTLE-PROJECT, TRADE-LEVELS
- [Wave 70](#wave-70) - SETTLE-SOURCE, TRADE-DEALS
- [Wave 71](#wave-71) - SETTLE-SELL
- [Wave 72](#wave-72) - SETTLE-BUY, SETTLE-VIEW, TRADE-AI
- [Wave 73](#wave-73) - TRADE-VIEW
- [Wave 74](#wave-74) - Later, after barter works: TRADE-CURRENCY
- [Wave 75](#wave-75) - CLOUD-1, EVIDENCE-DUMP, BASE-TIDY
- [Wave 76](#wave-76) - Truck yard tiers, road repair: TY-TIERS, ROAD-REPAIR
- [Wave 77](#wave-77) - First yard, then trucks: FIRST-YARD
- [Wave 79](#wave-79) - Faults found on 2026-12-24: CLICK-OFFSET, WATER-FRAMES, START-HITCH, COVER-EDGE, POWER-DMG-SAVE, MOTION-REST, ROUND-ERRORS, FLEET-BAYS, MINIMAP-FLOOD
- [Wave 80](#wave-80) - Dam repair and stranded trucks: TRUCK-STRANDED, DAM-ENDS, REPAIR-BILL, TRUCK-FLOOD, DAM-REPAIR
- [Wave 81](#wave-81) - Gaps found by the plan sweep: GROW-COUNT, AD-MASK-VIEW, EDIT-ROADS
- [Wave 82](#wave-82) - Town growth: choose by need: GROW-NEED
- [Wave 83](#wave-83) - Town growth: land, war, player control: GROW-PLACE, GROW-WAR, GROW-CONTROL
- [Wave 84](#wave-84) - Town growth: real buildings and new streets: GROW-CATALOG, GROW-STREETS
- [Wave 85](#wave-85) - Machines: find the way in, vehicle format, art: MACH-WAY, MACH-ART, MACH-MESH
- [Wave 86](#wave-86) - Machines: buy, park and send: MACH-FLEET
- [Wave 87](#wave-87) - Machines: ground jobs: MACH-JOB
- [Wave 88](#wave-88) - Machines: look and cards: MACH-LOOK, MACH-CARD
- [Wave 89](#wave-89) - Studio: roles, layers, tabs and checks: STU-ROLE-GAME, STU-ROLE-EDIT, STU-LAYERS, STU-NAV, STU-VEH-CHECKS, STU-EXPORT
- [Wave 90](#wave-90) - Studio: vehicle parts and plan layers: STU-VEH-PARTS, STU-PLAN-LAYERS, STU-FLOW
- [Wave 91](#wave-91) - Studio: paint from materials: STU-PAINT
- [Wave 92](#wave-92) - Studio: links and search: STU-LINKS
- [Wave 93](#wave-93) - Studio: old catalogue: STU-CATALOG

## Wave 1

### [STUDIO-LOOK] Leftover looks from the Studio round
- **Track:** C | **Wave:** 1 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs` → `pub fn seed_studio_plot_sites_system(`
- **Hard Constraints (Bevy 0.20):** Review only. File a card for any fault found. No global schedule or FlatBuffers edits.
- **Request (operator, 2026-12-23):** Collected from closed cards so the rest of the round could close.
- **Acceptance & Verification Gate:** See each once in play, by the operator or in a shared run. 1. Diesel smoke at night, when solar gives nothing. 2. A dry diesel tank is reported and stops the plant. 3. Fans turn on a running plant. 4. Lamps are lit on the first frame of a night run. 5. A struck copy matches the Studio damage preview. 6. A struck Reinforced building keeps its frame. 7. A Studio entrance faces its street at the painted door.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 200 --min-secs 20
```

### [ART-AUTHOR] Protect Plan, integrate Roles and Materials, and restore draft navigation
- **Track:** B | **Wave:** 1 | **Status:** [PARTIAL] | **Depends On:** None
- **2026-12-18 implementation pending joint verification.** Role editor and design links, plan-based compatibility, editable equipment variants, capacity and clearance. Door editing records explicit wall faces and supports removal of the automatic entry. Move a blocked door, undo and reopen the draft. Play check: save a 1×1 flare with independent clearance, compare linked roles and return to the same bay. Smaller clearances trade open yard space against equipment separation. User deferred all builds, tests and board validation. Keep partial.
- **2026-12-18 follow-up.** Persistent Plan highlights, plan and draft wall selection, freehand signs and revision-checked promotion. At 1280×720 and 150% the extra action row keeps Undo reachable but reduces the preview height. Check that a role discrepancy returns to the same court and changing a finish leaves its entrance usable. Six scale captures in debug_runs/studio_scaling. [Run notes](handoff/artist_v2_handoff.md#integration-results)
- **Source pass 12-18 (unverified):** Door UX and workspace signifier fixes delegated; access authoring, Plan polish and kit modifier child cards own their files. Full 15-destination visual acceptance remains pending.
- **Headless pass 2026-12-19 (art-author-verify):** all eight workstreams pass headless Tk — 51 passed (gate set) + 282 passed (34-file workstream set), 0 failures. Human-only sign-off remains: DPI polish/contrast, real-display pointer/keyboard feel, plan/draft/in-game visual parity, contrast ratios, 1280×720@150% action-row/preview tradeoff, freehand sign + far-zoom LOD (separate ticket).
- **Adopted policy / priority (2026-12-19):** P0 reuse recorded headless interaction pass; review regressions after child fixes without editing child-owned files. P1 final all-15-destination human/game visual acceptance remains open.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`, `tools/mcp/python/rust_engine_mcp`, `tools/mcp/python/tests`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs` → `pub(super) fn props(`
- **Hard Constraints (Bevy 0.20):** P0. Preserve adopted PK-0, PAR and SEI contracts. Use a copy of the staged project.
- **Acceptance & Verification Gate:** Walk all eight [authoring workstreams](plan_artist_workflow_v2.md#pickup-order). Keep the plan on resize, role changes and return from all 15 destinations. Verify brush persistence, rotated picking, courtyard extent, finish and sign round trips, and facade section identity. Keep PK-2 and PK-9 edits serialized.
- **Child work 12-18:** ART-DOOR-REPRO / ART-DOOR-UX and ART-ACCESS-STUDIO own door and access work. Parent retains review and unrelated work; do not edit child paths concurrently.
- **Design direction 12-18:** Verify the [toolboxes, layout and refresh checks](plan_artist_workflow_v2.md#toolboxes-and-layout) with the refinery. Record timings, scaling captures and all 15 return paths.
- **Design review:** Show conflicts before committing. Preserve usable gaps even where a rectangle would be simpler. Check the [refinery scenario](plan_artist_review_v2.md#one-acceptance-scenario).
- **Verification 12-18:** 161 tests passed with Python 3.14 pytest -q -rs under tools/mcp/python/tests covering study_*, design_lab*, design_study*, material_studio*, game_test*, studio_navigation, studio_windows, studio_promote*, studio_outlets* and plan_canvas*. Tcl runtime copied to ignored debug_runs for widget tests. Named destinations and back navigation checked programmatically. Catalog editors still operate separately. Local wall finishes persist and render in Studio. Game installation refuses unsupported overrides. Full destination-by-destination visual review and runtime wall reader remain open.

- **Code 12-18 (artist v2):** Passes A–D landed uncommitted; see [handoff](handoff/artist_v2_handoff.md) for evidence and the remaining integration, acceptance and combined test round.
- **Evidence 2026-12-23 (batch):** In code: reopening a design returns to its step, brush, bay, zoom and view for the session. Left: a person must judge the pages.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- studio footprint placement_tiles
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [LOG-HUD-TOGGLE] Make the bottom Logistics tab open and close its window
- **Track:** C | **Wave:** 1 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/context_tray.rs` | **Edit Scope:** `src/gui/hud/context_tray.rs`, `src/gui/logistics_orders_panel.rs`
- **Contract / Entry Points:** `src/gui/hud/context_tray.rs` → `fn context_tray_tab_click_system(`
- **Hard Constraints (Bevy 0.20):** Reuse the existing owners and contracts in the [authoring plan](plan_studio_authoring_pass_v1.md). No global schedule or schema changes.
- **Acceptance & Verification Gate:** Visible state drives the toggle and tab indication. Verify two presses, switching tray tabs, shortcut and window close, and a dragged window near the bottom rail. Leave the logistics simulation unchanged.
- **Verification 12-17:** The tab toggles the existing window state and reads it for its underline. The ECS test opens Logistics, switches the tray to Intel and closes with Logistics. The wrapped logistics suite passed 232 tests with one ignored. PlayQuad `20261217_211213_debug` did not establish the complete live interaction. Stop desktop click testing per operator request.
- **Verification 12-17 (unified drawer):** The bottom tab, F6 and Esc now drive one `LogisticsOrdersPanelState`; the separate F6 site picker (`LogisticsTargetsPanelPlugin`) is folded into the drawer's Sites tab, and Esc closes the drawer before collapsing the tray. Wrapped `cargo test --lib -- logistics context_tray blocked_haul sim_hud_esc_cascade …` passed 298 with one ignored. **Remaining:** a person checks two presses, tray-tab switch, F6/Esc close and a dragged drawer near the bottom rail in a live PlayQuad run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib context_tray
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad --view voxel
```

### [SEI-CLEAR] Clear the Studio pad through the stand owner
- **Track:** A | **Wave:** 1 | **Status:** [PROPOSED] | **Depends On:** None
- **Decision (2026-12-19):** StandClearArea already wired by studio_plot. stand_works alone clears stands. SiteStagingArea participates in lots, driveway, site_staging, yards, road_vehicles_motion and stand_works.
- **Resume when:** Verify dedicated_clear_area_is_exact_and_idempotent and inspect pad edges.
- **Subsystem Scope:** `src/systems/ecology/stand_works.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/ecology/stand_works.rs`, `src/scenario/studio_plot.rs` → `pub fn stand_works_clearing_system(`
- **Hard Constraints (Bevy 0.20):** Design gate. No second writer to `ChunkCellStand`. No scenario-specific code in ecology. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator gap 2026-12-17: grass and scrub stay on the pad. Placed buildings clear only their own ground and access track. List the readers of `SiteStagingArea`, choose A or B and name the B slice and its test. Play check: the whole pad reads as bare ground, and the slots' edges stay visible.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stand_works
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [APS-PROMO-MASK] Define the studio bay-mask adapter
- **Track:** A | **Wave:** 1 | **Status:** [PARTIAL] | **Depends On:** None
- **Decision (2026-12-17, adopted):** B slice BAY-MASK. PG-17 no longer blocks. A render asset loader validates artist_bays_v1 and all three maps once per catalog revision. Index by exported cell column and local row 4 × floor + face, with a separate roof row. Convert local +y toward street to footprint depth and rotate geometry once. power_lights selects the map, build_site samples it. Fall back to proxy strips for absent or invalid packages. Test four rotations, all power states and damage priority. Loader is in `StudioPackageBook`. Formal close waits on the SEI-3/SEI-4 night still.
- **Axis check (2026-12-22):** BAY-AXES found Studio and engine masks agree at all four turns, rows `4 × floor + face` and the roof row included. `footprint_grid.rs` has its street side on the opposite edge, so grammar faces must not index a Studio mask. Focused Rust tests 85 passed.
- **Resume when:** The SEI-4 plot still retakes the PG-17 night windows.
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs`, `src/render/pixel_world/power_lights.rs` → `fn build_site(` · `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Design gate. Attach to `RepresentationResult` and the existing site mesh. No parallel extraction and no second light writer. Presentation only.
- **Acceptance & Verification Gate:** Moved to wave 1 at operator priority (2026-12-17); PG-17 is no longer a blocker. Retake the PG-17 night still with the SEI-4 plot still. Studio exports `building_bays.json` (`artist_bays_v1`) with three emission lookups indexed by bay, face and floor. The engine draws proxy strips. Define the loader, the local-to-site rotation, the fallback when no package exists and which system owns the lookup. Name the B slice and its test. Trade-off and play check: lit windows follow the real facade without hiding damage.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FB-3] Define operating state and building emitters
- **Track:** A | **Wave:** 1 | **Status:** [PARTIAL] | **Depends On:** FB-1
- **Decision (2026-12-17, adopted):** Use one FB-1 site snapshot and a presentation-only Exhaust domain on the shared quad backend. Use placed model-local metres, Y up, with the same pivot and quarter-turn transform as the mesh, exactly once. Key by catalog and outlet ID. Missing anchor or rating suppresses emission. Incident smoke wins. Verify rotation, load, pause and shutdown without obscuring roads. FB-1 closed 2026-12-16. Runtime snapshot lives in presentation; FB-4 consumes it. FB-5 exports explicit Studio anchors; packages without that table still use `prop_hint` Smokestack, Vent and AC.
- **Review:** [Operating effects](plan_slice_c_sensory_v1.md#operating-effects) records the adopted source mapping, outlet records and presentation ownership.
- **Verification 2026-12-22:** Architecture implemented by FB-4/FB-5; one SiteOperatingFrame publisher, per-dam flow/rating, dispatched MW and manufacturing throughput mapping, one Exhaust domain, transformed authored anchors and fallback. Reused road_suffix_full_regression_2.log: site_operating and exhaust tests pass, including independent dams, missing rating, incident precedence, quarter-turn, wind and authored anchors. No new code or run needed. Remaining acceptance: paused/shutdown and visual readability in a combined Studio/Dam capture after OPS-WATCH.
- **Resume when:** OPS-WATCH clears; FB-4/FB-5 combined visual playback acceptance (pause/shutdown, roads remain legible). Architecture adopted and implemented; do not repeat design review.
- **Subsystem Scope:** `src/presentation/site_operating.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/site_operating.rs`, `src/render/particle_domains/mod.rs`, `src/render/pixel_world/layers.rs` → `pub fn resolve_site_visual_phase(`
- **Hard Constraints (Bevy 0.20):** Design gate. Presentation only: never feed exhaust into fire, fuel or atmosphere simulation. No second visual writer. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Follow [operating effects](plan_slice_c_sensory_v1.md#operating-effects). Publish one operating level per site from manufacturing throughput, power dispatch and dam turbine flow. Define the per-row emitter table (stack smoke, pipe steam, cooling-tower vapour, vent heat, flare) with local anchors, base rate and colour, scaled by load and bent by wind. Add an exhaust domain to `ParticleDomainId`. Name the B slice (FB-4) and the Studio export (FB-5). Trade-off and play check: plume strength reads as load without hiding the work area.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PG-20] Restore service to the AI town
- **Track:** A | **Wave:** 1 | **Status:** [PARTIAL] | **Depends On:** None
- **Pickup priority:** 0
- **Decision (2026-12-17):** Keep publish_power_attach_book_system as sole attachment writer. Count a shed drop as unavailable only after PowerSwitchBook confirms the AI-owned isolated cut. Preserve shared feeders, player opens and reservations on temporary trips. Route the 17.5 MW terminal to MV, since the 80% yard limit is 8 MW. Issue one pending hookup through construction. Retire it only on fresh service and load evidence.
- **Review 2026-12-21:** Verified site 5, owner 1, operational materials import terminal, demand 17.5 MW, zero served/no island in all five samples of 1797718509-s77-t11138. Nearest node isolated hydro 2479.05 m; nearest coal-grid node HV 2747.09 m; no 1 m pass-by. 9/9 MW excludes disconnected loads. AI owned and eligible; no AI links in dump, pending requests unknown. No P4 sample. Keep adopted MV contract; PG-20-EVIDENCE before claiming restoration.
- **New evidence 2026-12-22 (`dam77_perf`):** The AI town is dark because it never gets a plant. The AI asked for `utilities_coal_plant` at tile (215,205) 401 times and every request was refused with `network_access`. The nearest road node is about 40 tiles from that tile (240,236), beyond the road reach in `src/strategic/site/validation.rs`. `place_site_beside` (`src/construction/power_lines/hookup.rs`) does not look at roads, and `ai_power_grid_system` does not learn from a refusal. The road rule has applied to new AI sites only since `16ee7266` (2026-12-22), which fits the AI having had plants in the December 16 runs. The AI depot yard at tiles (206-211, 203-206) also has no road in (`yards.every_yard_has_a_way_in` fails): same missing road. This comes before the MV contract below: without a plant there is nothing to hook up.
- **Direction 2026-12-22 (operator):** Towns get roads where possible. Lines may run very far. A town short of power buys from a willing ally over its own line, or builds a road to its plant site. Plan and cards: [AI settlement](plan_ai_settlement_v1.md). SETTLE-SPOT and SETTLE-ROAD come before the MV work here.
- **Subsystem Scope:** `src/ai/faction/power.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/ai/faction/power.rs`, `src/infrastructure/utility/building_attach.rs`, `src/construction/power_lines/hookup.rs` → `pub fn plan_power_step(`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Prior share was 0.76. A 10 MVA transformer carried 29.5 MW including a 17.5 MW terminal, 5 MW mine and houses. Check the suspected 1 m pass-by attachment in `src/infrastructure/utility/building_attach.rs` before changing it. Verify `fcd022e6` load accounting and shedding, then route eligible LV loads through dedicated transformers and check the 17.5 MW terminal for MV service via `src/construction/power_lines/hookup.rs`. Require `P4AiRecover` served share >0.8. Record repair or reclose evidence and remaining outages. Confirm the fix before PG-19. Contract first: specify the attachment owner, planner request and restoration feedback. Keep construction execution in its existing funnel.
- **Evidence 2026-12-23:** The AI terminal (17.5 MW) has no nodes and stands 2.8 km from the grid; no plant because no road reaches a plant spot beside the town. The road part is addressed under SETTLE-ROAD. In dam run `20261223_182646` the AI still proposes no plant for lack of a road.
- **Review:** `20261216_215311_debug_dump.json` P4 served 102.75/140.25 MW (73.3%). The planner can count a shed connection as wired. A 10 MVA yard at 80% cannot take the terminal. Attachment remains a hypothesis. See [recovery contract](plan_power_grid_v2.md#pg-20-proposed-recovery-contract-2026-12-16-review-only).
- **Baseline (12-17):** GRID-CUT done. `lv_circuit_nodes` from yard 1: opening branch 23 loses only node 3 (node 4 kept); opening trunk 12 loses nodes 2, 3 and 4. Same with reversed endpoints and an unrelated earlier open (`grid_builders::grid_cut_tests`, 3 tests). Shedding policy is not fixed by the tests.
- **Resume when:** The grid owner must verify the actual terminal node and margin before any snap change. P4 recovery must exceed 80% before PG-19.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::power::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [PG-11] Verify two independent towns at P0
- **Track:** C | **Wave:** 1 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/hookup_grid.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/hookup_grid.rs`, `src/dev/sim_run_dump_power.rs` → `pub fn run_hookup_grid_step_system(mut host: ResMut<EngineScriptHost>, inputs: PowerHookupInputs, slots: Query<&FactionSlot>, mut commits: Option<ResMut<Messages<CommitConstructionSiteEvent>>>, mut lines: Option<ResMut<Messages<PowerLineRequest>>>, mut waited: Local<u32>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Trace the suspected orphan plant near 3600 through `src/scenario/hookup_grid.rs` and the island snapshot in `src/dev/sim_run_dump_power.rs`. Compare island, coordinates and dispatch (plant IDs absent in this dump) before changing attachment. Overload belongs to PG-18. Pass when `P0Separate` has exactly two islands containing both plants and loads, `interconnect_mw < 1`, and no non-gas plant offers >1 MW while dispatching <0.1 MW. Record whether the capture predates PG-20.
- **Evidence 2026-12-23:** Nearest run `20261216_182902`: exactly two serving islands at `P0Separate`, but 120 MW is recorded as interconnect. Left: find whether that is a tie or a feeder inside one town.
- **Review:** Before the proposed PG-20 repair, `20261216_182902_debug_dump.json` P0 showed two qualifying islands (25 and 21 loads), no idle non-gas offer and coal at (3600,3592) on island 1 dispatching 60/86.086 MW. Interconnect measured 120 MW. The dump sums absolute HV flows on multi-owner islands, so this fails the gate without establishing actual tie flow.
- **Resume when:** A new P0Separate capture or a reviewed interconnect measurement is available.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_valley_full_scenario_orders_dam_hydro_and_power_stages
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [UI-7] Review six UI captures
- **Track:** C | **Wave:** 1 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/simulation_session.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/simulation_session.rs`, `src/gui/in_game_hud.rs` → `fn suppress_simulation_visual_debug_chrome(mut focus_debug: ResMut<crate::gui::CameraFocusDebug>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Review `src/gui/hud/simulation_session.rs` and `src/gui/in_game_hud.rs` (`SimulationViewportSyncSet`). Save DamFlood stills under `debug_runs/ui_polish/` at 1280, 1920 and 2560 pixels wide, each day and night. Cover strip, each tray tab, rail and every window. Record readability and clipping in all six conditions. Follow [affordances and signifiers](plan_play_ui_polish_v1.md#affordances-and-signifiers). Check discovery before hover, keyboard and pointer parity, disabled reasons, cancellation and distinct pending and completed states. At the narrowest width, keep handles, affected neighbours and access visible with the tray open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib simulation_session
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FA-PAUSE] Script pause
- **Track:** C | **Wave:** 1 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs`, `src/scenario/script_host.rs` → `fn advance_truck_draw_fraction_system(time: Res<Time>, ctrl: Option<Res<SimControlState>>, sim: Option<Res<LogisticsOrderSimRes>>, mut q: Query<(&mut TruckMotionLeg, &Waypoints, Option<&mut RoadVehicleKinematics>)>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** 12-12 run predates pause change. In src/scenario/script_host.rs confirm SimAdvance waits without queuing steps. Operator pauses during fill, checks clock, lighting and truck glide freeze, then single-steps and resumes.
- **Review:** SimAdvance waits for an absolute step. Truck glide checks `should_tick()` and lighting reads the simulation clock. The clock tests cover pause and stepping. The visual gate remains open.
- **Resume when:** Identify an operator single-step control and obtain post-change observations during fill. Only tests currently call `SimControlState::queue_steps` in `src/systems/sim_control.rs`.
- **Evidence 2026-12-24 (second batch):** In code: key L steps a paused game once (Options, "Step while paused"). Left: the step is used up in `advance_sim_tick`, so systems that ask `should_tick()` later in the frame miss it; then the pause and step check in play.
- **Check 2026-12-24 (read against the code):** `dbg06_single_step_advances_one_sim_second_then_refreezes` tests the clock alone; no test checks that a system reading `should_tick()` later in the frame sees the step.
- **In review 2026-12-24 (patches read, not built):** A patch makes one step visible to the whole frame; a stepping frame is one sim step long at any speed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dbg06_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [RL-10] Verify rail evidence
- **Track:** C | **Wave:** 1 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/dev/sim_run_dump_rail.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/dev/sim_run_dump_rail.rs`, `tools/sim_review/chart_rail.py` → `fn dump_rail_track_section(arm: Res<SimDumpArm>, s: Res<RailTrackSeries>, mut dump: ResMut<SimRunDump>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** 5f11ffca landed sampler and tools/sim_review/chart_rail.py. Synthetic test passed. Save real rail_track string lines, blocks, holds, yard queue and mode share under charts/rail/. Report absent train activity explicitly.
- **Evidence 2026-12-23:** The scenario link (224,192) to (228,280) in `dam_flood_df1.scenario.ron` failed ten times on slope. The route search now accepts cuttings and banks within the rail limits (SETTLE-ROAD). In dam run `20261223_182646` the link still fails: the direct line and the detour are now too tight in the curve, only the switchback is too steep. Open: a curve within the 300 m radius.
- **Resume when:** New evidence shows movement, freight or block use beyond the eight reviewed captures.
- **Evidence · 2026-12-16:** Eight December 12/16 captures reviewed. Train 57 stayed idle throughout 2,400 samples each in 20261212_012806 and 20261212_015546, and 82 samples in 20261216_223033. Zero rail freight, occupied blocks, holds or nonempty yard queues. Mode-share plots show 0% rail. Wait for a new capture with an active rail leg before regrading. Replotting these dumps cannot establish live occupancy.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** Still no train activity: 1 train idle, 0 rail hauls. The scenario rail link fails: curve too tight, or slope too steep by switchback.
- **Check 2026-12-24 (read against the code):** Nothing left to review until the scenario rail link builds (curve radius).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_series_tracks_trains
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

## Wave 2

### [LOG-HUD-LAYOUT] Redesign the Logistics window for orders and supply decisions
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** LOG-HUD-TOGGLE
- **Subsystem Scope:** `src/gui/logistics_orders_panel.rs` | **Edit Scope:** `src/gui/logistics_orders_panel.rs`
- **Contract / Entry Points:** `src/gui/logistics_orders_panel.rs` → `fn spawn_orders_panel(`, `fn sync_logistics_orders_bevy_panel(`
- **Hard Constraints (Bevy 0.20):** Reuse the existing owners and contracts in the [authoring plan](plan_studio_authoring_pass_v1.md). No global schedule or schema changes.
- **Acceptance & Verification Gate:** Maintain a visible header, responsive bounds and a scrollable detail area. Lead with action and cause. Preserve keyboard focus, position and scroll on refresh. Playcheck with blocked demand and priority changes at 1280 × 720 and a larger resolution.
- **Evidence 2026-12-23:** In code: held-up orders and demands lead with what to do and why; the focused button survives a refresh; scroll stops at the end; a refresh waits while the mouse is held. Trade-off: the advice line makes cards taller, so fewer rows fit. Open: play check at 1280 × 720 and larger; no Tab or arrow movement between buttons.
- **Verification 12-17:** Astra 6.3 reviewed the panel. The window title and Close button stay mounted, details scroll independently, and dragged bounds reserve space above the tray. The 1280 × 720 and 1920 × 1080 bounds test passed. Live busy-network and refreshed detail-control focus evidence pending. 12-17 unification: one drawer carries Orders, Standing lines, Demands, Fleet, Sites (site tracking from the old F6 picker) and Priorities; the header uses the subtle border with an accent underline and the blocked-haul notice reads as a Logistics notice. Same 298-test wrapped run passed.
- **Evidence 2026-12-23 (batch):** In code: Tab, Shift+Tab, arrows and Enter work in the window with a visible focus ring that scrolls into view. Left: a look at 1280 x 720.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib logistics_orders_panel
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad --view voxel
```

### [APS-TAG-SIM] Decide what studio use tags drive in the game
- **Track:** A | **Wave:** 2 | **Status:** [IN CODE] | **Depends On:** APS-PROMO-MASK
- **Decision (2026-12-17, operator adopted all four):** Tags reach the game only through the catalog row. Promotion (`studio_promote.py`) writes `studio_tags` `{utility, workshop, storage, reinforced}` (floor-area shares 0..1, zeros omitted) into `assets/configs/buildings/<id>.json`; the simulation never reads the package. `file_to_definition` converts once: Utility room → `power_consumption × (1 + utility)`; Workshop → productive `workers_required = 4 + round(8 × workshop)`; Storage → per-site `output_buffer_cap = OUTPUT_BUFFER_CAP × (1 + 2 × storage)` read by the resource-flow owner; Reinforced → `reinforced_share`, and `carve_dam_columns` keeps each column at or above its pre-strike value × floor for one strike (SEI-8). Invariant: existing owners stay the only writers. Failure: absent or invalid block = old values, warned once. Verify: unit tests per tag, a Storage cap passing 200, and the struck Reinforced copy keeping its frame in `--test studio`.
- **Evidence:** Promotion writes `studio_tags`. `file_to_definition` converts the four shares. Storage uses a per-node output cap. SEI-8 applies the Reinforced floor. Play check still open on the Studio comparison round.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/economy/facility_inputs.rs`, `src/economy/resource_flow.rs` → `fn file_to_definition(`
- **Hard Constraints (Bevy 0.20):** Design gate. Studio writes its package only. No second writer for power demand, labour or buffers: tags adjust catalog inputs the existing owners already read. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Tags reach the game only through the catalog row. Player agency: tags give artists a lever on demand only through the catalog the player already sees. Play check: a Workshop-heavy import asks its town for more workers on the plant card.

| Tag | Studio | Export | Game reads | Drives (owner) | Status |
|---|---|---|---|---|---|
| Utility room | `Study.zones`, plan tint | `cells[].zone`, `usage_tags`, catalog `studio_tags.utility` | `file_to_definition` | `power_consumption` → PowerFlowBook demand (power) | In code |
| Workshop | same | `studio_tags.workshop` | same | `workers_required` → `FacilityInputs.workforce` (economy) | In code |
| Storage | same | `studio_tags.storage` | same | per-node `output_buffer_cap` (economy flow) | In code |
| Reinforced | same | `studio_tags.reinforced` | `reinforced_share` | SEI-8 column floor in `carve_dam_columns` (construction) | In code |

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_preview.py -q -k tag
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib economy::facility_inputs::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PG-13] Verify that closing the tie merges the towns
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** PG-11
- **Subsystem Scope:** `src/entities/production/power/switches.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/entities/production/power/switches.rs`, `src/scenario/operate_switch.rs`, `tools/sim_review/power_network_chart.py` → `pub fn apply_power_switch_requests_system(mut requests: MessageReader<PowerSwitchRequest>, mut book: ResMut<PowerSwitchBook>, mut events: ResMut<super::events::PowerEventBook>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check `tie_link` in `src/scenario/operate_switch.rs` selects the tie and leaves the plant feeder alone. Trace the request into `src/entities/production/power/switches.rs`. Switch glyphs already exist in `tools/sim_review/power_network_chart.py`. Pass when the same dump moves from two serving islands at `P0Separate` with <1 MW tie flow to one at `P1Tie`. Count only islands with both plants and loads. Report any isolated plant separately.
- **Evidence 2026-12-23:** Seen: one serving island at `P1Tie` (`20261216_215311`). Left: `P0Separate` and `P1Tie` in the same dump.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib tie_link_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [PG-14] Confirm ownership rings
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** PG-11
- **Subsystem Scope:** `src/dev/sim_run_dump_power.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/dev/sim_run_dump_power.rs`, `tools/sim_review/power_network_chart.py` → `pub fn power_flow_value(utility: &UtilityGraph, flow: &PowerFlowBook, attach: &PowerAttachBook, switches: Option<&crate::entities::production::power::PowerSwitchBook>, power_events: Option<&crate::entities::production::power::PowerEventBook>, trips: Option<&crate::entities::production::power::PowerTripBook>, works: Option<&PowerLineWorksBook>, places: &Query<PowerDumpPlace>, factions: &Query<&FactionSlot>) -> Value`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Trace edge `owner_slot` through `src/dev/sim_run_dump_power.rs` into `tools/sim_review/power_network_chart.py`. The chart uses the first owner of an island. Use separate P0 islands to verify both colours. A shared island cannot prove individual site ownership. Pass when `P0Separate` includes owners 0 and 1 and a reviewer confirms blue and orange outer rings respectively on plant and load markers in the P0 network chart. Record the chart path.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_fixture_footprint_attach_end_to_end
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [TRK-1] Trace truck jumps from navigation to road contact
- **Track:** A | **Wave:** 2 | **Status:** [PLANNING] | **Depends On:** None
- **Decision (2026-12-17):** Navigation owns position. In truck_view.rs keep space_out cosmetic and on the confirmed route. Permit one missed tick only with unchanged vehicle, leg, route revision and valid surface. Hide on a second miss or invalid identity, retire on removal, and never substitute the site origin. If revision is unavailable skip the hold. Compare adjacent authoritative, spaced and rendered poses before attributing a jump.
- **Evidence 2026-12-22 (TRUCK-SEAM):** No existing capture shows a handoff. The next one needs, for one vehicle on consecutive ticks: route revision, along-route metres, spacing before and after, assigned surface and visibility.
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs`, `src/presentation/truck_view.rs`, `src/render/pixel_world/roads.rs` → `pub fn fraction_nearest_on_polyline(points: &[Vec2], world: Vec2) -> f32` · `fn space_out(placed: &mut [Placed], slots: &mut StandSlots, dry: impl Fn(IVec2) -> bool)`
- **Hard Constraints (Bevy 0.20):** Workers trace the first divergence. Astra resolves ownership conflicts. Maintain authoritative route and delivery timing. No simulation edits or duplicate movement model.
- **Acceptance & Verification Gate:** Follow [truck continuity](plan_roads_v1.md#truck-continuity-and-surface-contact). Capture vehicle ID, leg, pose and visibility before and after queue, reroute, bridge and shed transitions. Test extrapolated starts and standing rows as hypotheses. Identify which layer changes first. Define bounded fallback and removal behavior before releasing TRK-2. Missing frame evidence stays open.
- **Review:** Missing driven pose can fall back to the origin before spacing. The proposed one-tick hold requires the same vehicle, leg, route version and valid surface. No observed jump has been attributed to this path.
- **Route finding (2026-12-17):** [Dam approach](plan_roads_v1.md#truck-continuity-and-surface-contact) shows the diagonal already existed in the route. The planner now favors a connected local entry and exit within four tiles. The bent approach, reverse and disconnected spur regression passed. No changes to spacing, vehicle visibility or actual road geometry.
- **Resume when:** New evidence shows the same approach after replanning, or adjacent frames locate a queue, reroute, bridge or shed discontinuity. Separate true cross-country travel from missing access and presentation jumps.
- **Evidence 2026-12-24 (long dam run):** Fault found and changed in code: a small yard filled with freight trucks and left every tanker waiting outside, so nothing that needs diesel could be finished; the dam stood at 0 percent from tick 902 to 16,218. Waiting trucks now come in by share, so each kind gets a bay. Left: a dam run that builds and breaks the dam.
- **Evidence 2026-12-24 (breach run):** `batch_1224l`, dam seed 77, breach at tick 17,298: the dam was built and broke; no truck is held at the end.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_vehicles_motion::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel --charts logistics
```

### [ROOM-1] Review streets, squares and room to grow
- **Track:** C | **Wave:** 2 | **Status:** [REVIEW] | **Depends On:** None
- **Evidence:** `block_frame_orients_to_nearest_junction` passed on 2026-12-16. This confirms frontage direction only.
- **Review:** `build_block_frame` orients frontage toward a junction. Check actual access with `yard_way_in` in `src/construction/site_staging.rs`. Compact infill strengthens the street edge but can consume the last contiguous building footprint. Resize or cancel the Truck lot before release to keep the entrance and expansion space visible. A gap alone does not reserve access.
- **Resume when:** Matched map and street views show the same yard before and after infill, including frontage, entrance, through route and next usable footprint.
- **Subsystem Scope:** `src/strategic/settlement/block_frame.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/strategic/settlement/block_frame.rs`, `src/construction/lots.rs` → `pub fn build_block_frame(block: &BlockRecord, graph: Option<&TransportGraph>) -> Option<BlockFrame>`
- **Hard Constraints (Bevy 0.20):** Review existing layouts. Keep settlement, access and construction ownership unchanged. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Trace a street into a square or loading yard at two zoom levels. Compare compact infill against preserving an opening. Identify frontage, a usable entrance, a through route and space for the next building. Record which tools let the player reshape or leave the gap. Follow [urban rooms](plan_town_growth_v1.md#urban-rooms). Missing comparisons remain open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib block_frame_orients_to_nearest_junction
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual --seed 77 --view voxel
```

### [AD-9] Review both scenario score bands
- **Track:** C | **Wave:** 2 | **Status:** [CODE READY] | **Depends On:** None
- **Test:** `dam_valley_fixture_loads_or_defaults` passed on 2026-12-16. This validates loading only.
- **Evidence:** CHART GAP on 2026-12-16. Good placement 0/3, bad placement 0/3. The retained seed 77 run had no launches. Empty classes cannot establish a score. For each fixture check seeds `77`, `18321543545874201083` and `15678155310853019688` from `playcheck.py::derive_seeds`. Preserve each batch separately before filenames repeat. Verify fixture identity and per-class sample counts before accepting the per-seed and mean bands.
- **Resume when:** Paired captures are available or OPS-WATCH clears the next authorized scenario batches. Score each isolated directory via `python tools/sim_review/score_ad_bands.py --placement good --multi debug_runs/sim_review/ad_good` and `python tools/sim_review/score_ad_bands.py --placement bad --multi debug_runs/sim_review/ad_bad`.
- **Subsystem Scope:** `src/scenario/dam_flood/fixture.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/dam_flood/fixture.rs`, `tools/sim_review/capture_ad_bands.py`, `assets/scenarios/tests/dam_flood_ad_bad.scenario.ron` → `pub fn load_dam_valley_fixture() -> DamValleyFixture`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the paired fixture list in `tools/sim_review/capture_ad_bands.py`. Check three recorded seeds per variant against the existing score bands. Run the two variants in separate authorized batches. Report missing seeds as a gap.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_valley_fixture_loads_or_defaults
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_flood_ad_good.scenario.ron --seeds 3
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_flood_ad_bad.scenario.ron --seeds 3
```

### [AD-11] Inspect overlay and edge label layout
- **Track:** C | **Wave:** 2 | **Status:** [CODE READY] | **Depends On:** None
- **Test:** Edge classification and ETA tests passed on 2026-12-17. Visual behavior remains unverified.
- **Review (2026-12-17):** The HUD refreshes tracks and removes stale IDs. It uses square zoom bounds and a shared anchor per edge. The east anchor starts at 88% regardless of text width. These create clipping and overlap risks. The existing 1280×720 water still shows no AIR pills.
- **Resume when:** AIR-enabled PixelWorld stills show multiple tracks on the same edge before and after pan and aspect-ratio changes. Record dimensions and confirm labels clear when tracks leave.
- **Subsystem Scope:** `src/gui/hud/air_threat_edge_pills.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/air_threat_edge_pills.rs`, `src/gui/hud/air_defense_hud.rs` → `pub fn classify_offscreen_edge(track_tile: Vec2, camera_tile: Vec2, half_extent: Vec2) -> Option<ScreenEdge>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Verify PixelWorld overlay legibility with the AIR lens enabled. Check marker clipping, edge anchors and stale labels after pan and resize. Save a still and dimensions.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib east_edge_when_far_right
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DR-3] Reconcile catalog inventory evidence
- **Track:** C | **Wave:** 2 | **Status:** [CODE READY] | **Depends On:** None
- **Test (2026-12-17):** Three `dr3_` tests and `toe_bump_stamps_catalog_id` passed. These exercise local accounting and refill stamping without a save round trip.
- **Review (2026-12-17):** Expendable sorties debit the role and newest stocked catalog generation. Refill in `src/combat/drone_supply.rs` stamps the default catalog ID. The retained incremental save lacks a comparable inventory pair. A role total and its catalog breakdown describe the same units.
- **Resume when:** A matched save pair or a persistence owner can supply counts by role and catalog across one known inventory change. Check that the role delta equals the sum of per-generation deltas, including any untracked stock. Record the exact ID credited by refill.
- **Fix 2026-12-22:** A swarm sortie spent an FPV airframe because both share the `fpv` family. `newest_stocked_for_role` now skips airframes bound to another role. `dr3_sortie_then_refill_balances_role_and_catalog_counts` shows role and catalog totals stay equal; refill credits the role's bound id (`owa_prop_g1`), not the generation spent. Full library run: 3426 passed, 17 ignored, 1 failed (`debug_runs/batch4_test.log`). The failure is `faction_colour_survives_on_the_shipped_sheets`, in uncommitted vehicle art work outside this change.
- **Subsystem Scope:** `src/combat/drone_missions.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/combat/drone_missions.rs` → `pub fn count_catalog(&self, catalog_id: &str) -> u32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare saved counts by catalog ID across an existing inventory change. Confirm generation-specific accounting and no double spend. Record missing evidence in the next dam batch.
- **Evidence 2026-12-23:** Left: a matched save pair with counts by role and catalog.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dr3_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PERF-DAM] Compare debug performance against the dam baseline
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** None
- **Review:** Debug voxel `1797478232-s77-t2858` averaged 32.62 ms with 68.54 ms p95 (2,580 samples). DF-10 `1796091787-s77-t3608` averaged 102.82 ms with 175.22 ms p95 (3,393 samples). Same seed, unmatched view and window. Both hitches were predominantly unscoped main-thread time (518.34 and 444.91 ms). Vegetation tick and extraction led named scopes on those frames. No run-wide attribution or speedup claim.
- **Resume when:** Matching view and sample windows are documented or new phase aggregates, baseline hitch scopes or GPU timings become available.
- **Review 2026-12-21:** 25-minute run mean 135.1 ms, p95 240.6 ms; frames 1496/1497 main 1039.29/1122.76 ms, scoped 11.01/59.94 ms. Last-to-Last wall spans a frame boundary; First-to-Last main spans current frame. Outside residual is not GPU timing; overlapping scopes and discarded labels are not additive. Warm-up excludes first 120 frames or 10 s; 50k retained sample cap formerly diverged from hitch counts. PERF-WINDOWS adds bounded timing evidence; matched live comparison still held.
- **Batch 2026-12-22 (large maps):** Whole-map costs no longer land on one frame. Slow fields go round the map in parts (`systems/map_round.rs`); water sub-steps, rain and the off-road map run on all cores; a costly 0.2 s water step is spread over frames and its followers wait for its end; pressure points, flood depths, frontline and overlay passes touch only what they need. Release, seed 77: `--scene bigmap` (1248x1248) 244 -> 21 ms mean, p95 262 -> about 33 ms (`perf_release_bigmap`, `perf_release_bigmap6_plain`); dam 25.1 -> 12.5 ms settled mean (`perf_release_before`, `perf_release_after`). First bigmap run had the span tool on, the last did not (span tool on: 27 ms). One run each. `cargo test --lib`: 3,501 pass. Tried and dropped: letting slow deep water sleep (sleeping tiles reflect waves). Open: matching long debug dam run (`dam77_perf`), large-map generation takes about 8 minutes, `hugemap` not run.
- **Long debug dam run 2026-12-22 (`dam77_perf` against `dam77_flood` and `dam77_roads`, seed 77, voxel, 30 minutes each):** mean 64 ms against 158 and 150, p50 58 against 154 and 140, p95 114 against 280 and 264, p99 149 against 936 and 928. Hitches over 500 ms: 58 against 222 and 234. Frames measured: 27,672 against 11,267 and 11,859, so the new run also got further into the game. Mean over the last tenth: 64 ms against 217 and 212. What is left of the 550-650 ms pauses comes every 300 frames from the debug dump itself (`dump_system_span_section` about 320 ms, `dump_truck_track_section` about 115 ms), not from play. One run per side. Truck behaviour also changed between the runs.
- **Repeat 2026-12-22 (`dam77_home`):** mean 66 ms, p50 57, p95 124, p99 156, 58 hitches over 500 ms, against 64, 58, 114, 149 and 58 in `dam77_perf`. Built before the route planning, recorder and tree changes.
- **After fixes 2026-12-22 (`dam77_turn`):** mean 44 ms, p50 41, p95 82, p99 108, 2 hitches over 500 ms, against 66, 57, 124, 156 and 58 in `dam77_home`. The pauses every 300 frames are gone. Debug build, one run each.
- **Subsystem Scope:** `src/render/probes/frame_perf.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/probes/frame_perf.rs`, `tools/sim_review/score_dump.py` → `pub fn stamped_wall_ms(&self) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare `perf.debug.*` in equivalent runs scored by `tools/sim_review/score_dump.py`. List the dominant phases and missing counters. Keep release r28’s ~41 ms mean separate from the 30 fps target (33.3 ms) and from p95.

- **Recorder pauses 2026-12-22 (in code, tests not run yet):** `system_span_timing.rs` keeps timings by system number instead of by name, and parked trucks keep only the first and latest sample of a stay. Confirm in the next run that the 550-650 ms pause every 300 frames is gone.
- **Measured 2026-12-24:** `batch_1224o`, dam seed 77, 36.0 ms per frame over 27,007 frames. Largest measured costs: `upd_control_relax` 5.6 ms (rebuilds its maps and boxes for settled chunks), `upd_water_solver` 3.7 ms (sorts reservoir beds each finished step), `upd_fire_overlay_tick` 1.5 ms (scans quiet chunks). Named scopes cover about 12 of the 36 ms; the rest is unmeasured, and there is no cost per system for slow frames.
- **Evidence 2026-12-24 (repair batch, trucks and speed):** In code: territory control decides that a chunk is settled before it builds anything, and reuses the presence map until a control zone changes. Saving not measured yet; chunks that still change may be most of the cost.
- **Evidence 2026-12-24 (full dam run):** `batch_1224q` (before the savings): average 41.8 ms, p95 77.9 ms.
- **Check 2026-12-24 (read against the code):** `batch_1224k`, ms per frame: render schedule 7.7, `control_relaxation` 5.1, `deformation_apply_tick` 1.9 (walks and marks every chunk though nothing writes a delta), fire overlay 1.3, `emit_ember_spot_ignition` 1.2, frontline 1.1, surface water 1.0. Later rounds had no cost per system because they were built without `perf_spans`.
- **In review 2026-12-24 (patches read, not built):** Patches: no walk over ground without a change, no ember scan of cold chunks, reservoir beds sorted only when they change. Savings not measured.
- **Evidence 2026-12-24 (second full dam run):** `batch_1224r`: mean 41.1 ms, p95 79.7, longest 319 (`batch_1224q`: 41.8, 77.9, 488). No real change; built before the patches of this evening.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_perf::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DAM-LOOK] Inspect bridge, powerhouse and conductors
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/power_lines/look.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/power_lines/look.rs`, `src/render/pixel_world/dam_look.rs` → `pub fn sag_polyline_3d(a: Vec3, b: Vec3, samples: usize, sag: f32) -> Vec<Vec3>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Capture the paved bridge, toe powerhouse in `src/render/pixel_world/dam_look.rs`, and cable sag and fins. Check ground contact, continuity and silhouette at two zoom levels. Record the frame and view.
- **Review (2026-12-17):** The two seed 77 voxel stills from 20261216_224942_debug show frame 900 at one zoom with HUD toggled. The crossing is clipped. The 2D sag test cannot establish the 3D conductor silhouette or toe contact.
- **Test (2026-12-17):** Bridge, penstock and 2D sag filters passed. The December 17 seed 77 voxel window at frame 1200 shows the river and yards with the crossing outside the frame. Still missing the close view.
- **Construction (2026-12-17):** The old ochre prism used one top across uneven ground. DamWorks now follows the bed through foundation, then builds alternating earth and rock sections from stage progress. Per-tile picking shares the height calculation. The new two-axis test and existing damage tests passed. Cross-check a paused delivery and a resumed one at the same angle. The section pattern illustrates aggregate progress, not a per-bay material ledger.
- **Resume when:** OPS-WATCH clears capture and a wide and close voxel pair can frame both bridge approaches, piers, toe hall, penstocks and an intact conductor span. Log the view and frame for each. Include foundation, mid-fill and completed crest at the same site.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sag_polyline_has_midpoint_bow
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [AIR-STILLS] Check capture timing
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/dev/diagnostics/air_event_capture.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/dev/diagnostics/air_event_capture.rs` → `pub fn air_event_capture_enabled() -> bool`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The previous capture covered only the earlier sequence. Confirm that two distinct stills are written for the missing before/during pair. Record filenames and frame times. Flag absent frames.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib an_engagement_gives_before_and_during_stills
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 3

### [CAT-9-REFIT] P0 Resolve cancellation and stock behavior before charging a sibling refit
- **Track:** A | **Wave:** 3 | **Status:** [OPEN] | **Depends On:** None
- **Pickup priority:** 3
- **Decision needed:** Gate-on-open (reject insufficient stock immediately) vs wait-for-supplies under ART-REFIT-CONTRACT. Recommend **reject** — a refit has no progress cap to bound the wait, and shortage feedback is the missing behavior. Source: `site_upgrade.rs:563`, `corridor_works.rs:336`.
- **Resume when:** Single-debit-on-success and retained-identity-on-success tests are written under the adopted policy.
- **Trace 2026-12-19:** Ordering/completion = `execute_site_upgrade_requests_system` / `complete_site_upgrades_system` (sole `SiteUpgradeBook` writers); delivery = `supply_site_upgrade_works_system` → `supply_works_bill` / `plan_works_runs_for` (`corridor_works.rs`); debit = order-sim `CreateOneOffRun` (`orders/sim.rs`); cancel = `supply_works_bill` auto-cancel + `orders/sim.rs::cancel` only — no player cancel path. Cross-profile refit = paid bill, same-profile = free, rejection atomic. Smallest test: refit vs zero owner stock → no works row + `last_refusal` set.
- **Subsystem Scope:** `src/construction/site_upgrade.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/site_upgrade.rs` → `fn validate_refit(`
- **Hard Constraints (Bevy 0.20):** Preserve existing writers and shared budgets. Serialize overlapping waves. See [gap audit](handoff/studio_gap_audit_v2.md) for repro and evidence requirements.
- **Acceptance & Verification Gate:** Trace order, delivery, debit and cancellation owners. Compare immediate rejection with waiting for supplies under ART-REFIT-CONTRACT. Preserve site space and identity. Issue scoped implementation for missing behavior under adopted policy. Require cancel before commitment without charge, shortage feedback, one debit on success and unchanged identity after completion.
- **Verification:** Integrator runs wrapped checks serially after changes. Python cards require their named pytest runs. Shared smoke totals cannot close a card.
```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_upgrade
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --charts
```

Fuel evidence and truck queues

### [TRK-2] Keep queues on valid approaches and preserve bay positions
- **Track:** B | **Wave:** 3 | **Status:** [PARTIAL] | **Depends On:** TRK-1
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `src/presentation/truck_view.rs`
- **Contract / Entry Points:** `src/presentation/truck_view.rs` → `fn point_on_route(route: &[Vec2], along_m: f32) -> Option<(Vec2, Vec2)>` · `fn space_out(placed: &mut [Placed], slots: &mut StandSlots, dry: impl Fn(IVec2) -> bool)`
- **Hard Constraints (Bevy 0.20):** Use existing truck identities and assigned bay data. Do not fabricate routes, change vehicle phase or hide active vehicles to mask overflow.
- **Acceptance & Verification Gate:** On a short approach beside water, keep every vehicle on a valid route or assigned waiting area. Check merged lanes, arrival and departures. Adding a truck must not shift unrelated parked vehicles. Preserve idle shed accounting. Add tests for insufficient space and reordering. If physical occupancy data is missing, return the gap to TRK-1.
- **Evidence 2026-12-23:** In code: each parked truck keeps its slot when others arrive or reorder, and only idle trucks go into the shed (`arrivals_and_reordering_leave_parked_trucks_in_place`; 3,713 library tests pass). Open: no data says where water or verge begins beside a short approach (back to TRK-1); departures not watched in a game.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: rows and queues beside water stay on dry ground, three abreast. Left: departures in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::truck_view::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel --charts logistics
```

## Wave 4

Overload, lights, recovery and road contact

### [STUDIO-GAPS] Reduced motion and a drawn plume preview
- **Track:** B | **Wave:** 4 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/particle_domains/exhaust.rs` | **Edit Scope:** `src/render/particle_domains/exhaust.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py`
- **Contract / Entry Points:** `src/render/particle_domains/exhaust.rs` → `pub fn tick_exhaust_particles(`
- **Hard Constraints (Bevy 0.20):** The option lives with the player options, never a dev toggle. Studio writes its package only. No global schedule or FlatBuffers edits.
- **Request (operator, 2026-12-23):** Never built parts of FB-4 and FB-5, split off so those cards could close.
- **Acceptance & Verification Gate:** A reduced motion option keeps the static operating mark at every zoom. The Studio Lighting step draws the operating plume at the chosen load instead of describing it in text. Tests cover both.
- **Evidence 2026-12-23:** In code: a Reduced motion option (`src/gui/options_reduced_motion_ui.rs`) keeps the still mark at every zoom, and the Lighting step draws the plume at the chosen load. Tests cover both. Open: voxel fans still turn; not seen on screen.
- **Evidence 2026-12-24 (batch):** In code: fans and flare light hold still under Reduced motion. Flames, rain, water, halos and warning lamps still move.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib exhaust::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 200 --min-secs 20
```

### [PG-17] Verify night lighting and the operations strip
- **Track:** C | **Wave:** 4 | **Status:** [PARTIAL] | **Depends On:** PG-16
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs`, `src/gui/hud/ops_strip_chips.rs`, `src/dev/sim_run_dump_power_lights.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState` · `pub fn power_chip_view(flow: Option<&PowerFlowBook>, wind: f32, solar: f32, offline: u32, trip: Option<&str>) -> PowerChipView`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare served and shed buildings in `src/render/pixel_world/power_lights.rs` with the readout in `src/gui/hud/ops_strip_chips.rs`. Both consume flow state. Inspect the counts published by `src/dev/sim_run_dump_power_lights.rs`. Pass the dump check when `power_lights.counts` is populated. Separately record a night observation of lit served buildings, outage indicators and the matching operations alarm. Leave an unseen night view on the operator list.
- **Evidence 2026-12-23:** Dump half passes: `power_lights.counts` in `20261216_215311` has 18 powered and 7 unpowered buildings. Left: a night look at the lights and the matching alarm.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_chip_is_fixed_width_and_alarms_on_trip_offline_or_short
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [PG-18] Check overload and reclose timing
- **Track:** C | **Wave:** 4 | **Status:** [PARTIAL] | **Depends On:** PG-13, PG-16
- **Subsystem Scope:** `src/entities/production/power/trips.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/entities/production/power/trips.rs` → `pub fn reclose_lockout_s(shot: u32) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** At `P1bOverload`, require `trips_total > 0`, a trip event, and a transformer within 0.01 MW of 10 MW. Check that the trip is from town load. `fcd022e6` introduced a 30 s backoff doubling to 16 min, reset after 10 quiet minutes. AI allows two recloses per feeder. The count fell from 783 to about 90. Run `20261210_055355` passed.
- **Evidence 2026-12-23:** Seen: 8 trips at `P1bOverload` in `20261216_215311`, but its largest transformer load is 7 of 10 MW, so that run does not pass. Left: a run that reaches the 10 MW limit.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib entities::production::power::trips::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [PG-19] Recheck the outage regression after PG-20
- **Track:** C | **Wave:** 4 | **Status:** [REOPENED] | **Depends On:** PG-20, PG-16
- **Subsystem Scope:** `src/entities/production/power/flow.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/entities/production/power/flow.rs`, `tools/sim_review/power_town_table.py` → `pub fn served_share(&self) -> f32`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** `20261210_055355` started with an already dark AI town. P2 and P3 stayed at 0.76. Use `tools/sim_review/power_town_table.py` to compare `P1cCutCoal`, P2 and P3 on a healthy baseline. Require at least two completed scenario events and P3 share below the cut stage. Check the strip for `strike` separately. Record the values even if the baseline is invalid.
- **Evidence 2026-12-23:** PARK. Seed 77: the town is dark from the start (0 of 17.5 MW), so the outage regression cannot be judged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sample_grid_strike_cascade_timeline_drops_then_recovers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

### [TRK-3] Keep the truck on its road through turns and crossings
- **Track:** B | **Wave:** 4 | **Status:** [PARTIAL] | **Depends On:** TRK-2
- **Subsystem Scope:** `src/render/pixel_world/roads.rs` | **Edit Scope:** `src/render/pixel_world/roads.rs`
- **Contract / Entry Points:** `src/render/pixel_world/roads.rs`, `src/render/pixel_world/road_mesh.rs` → `pub fn deck_height_at(&self, p: Vec2) -> Option<f32>`
- **Hard Constraints (Bevy 0.20):** Consume the existing road surface and vehicle pose. No new route search, transform writer or LOD path.
- **Acceptance & Verification Gate:** Trace a turn, stacked crossing, ramp and bridge. Check the assigned surface, heading and tyre contact across adjacent frames and zoom changes. Require zero unexplained disappearances, reversals, deck jumps or overlaps. Include loss of a bridge and transition into an eligible shed. Compare the same vehicle in both views.
- **Evidence 2026-12-24 (batch):** In code: past the foot of a ramp a truck stands on the ground road, not at the ramp's end height. Left: a truck on a fallen bridge is drawn at water height, and a road passing under at less than about 14 degrees can be taken for the deck.
- **Check 2026-12-24 (read against the code):** Share one game trace with TRK-1 and TRK-2. Left: a fallen bridge and a shallow-angle underpass.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::roads::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 5

### [FB-2] Show factory work through animation
- **Track:** B | **Wave:** 5 | **Status:** [BLOCKED] | **Depends On:** FB-1
- **Resume when:** The presentation owner adopts the [FB-1 resolver](plan_slice_c_sensory_v1.md#factory-activity) and FB-3 supplies confirmed site outlets or explicit stackless coverage. Unknown sites must never emit guessed plumes.
- **Subsystem Scope:** `src/presentation/visual_asm.rs` | **Edit Scope:** `src/render`
- **Contract / Entry Points:** `src/presentation/visual_asm.rs`, `src/presentation/mod.rs`, `src/render/extraction/smoke_visual_extract.rs` → `pub fn frame(&self) -> u8` · `pub fn set_phase(&mut self, phase: VisualActionPhase)`
- **Hard Constraints (Bevy 0.20):** Consume the FB-1 presentation contract read-only. Never call set_phase from render. No second extraction, synthetic fire, new shared resource or global schedule change. Escalate any missing producer to FB-1.
- **Acceptance & Verification Gate:** Follow [factory exhaust](plan_final_gpu_presentation_v1.md#factory-exhaust-and-fire-smoke). Compare a working stack, idle stack, non-emitting site and incident at both zoom levels in flat and PixelWorld views. Work stops emitting on interruption and resumes only on confirmed recovery. Check pause, removal, visibility and static fallback. Add focused tests for transitions. Record missing scene coverage if DamFlood lacks a required case.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib phase_change_resets_age
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib smoke_extract_wired_projection_fixture_feeds_stage5_keys
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FA-3] Breach remains and pale bar
- **Track:** C | **Wave:** 5 | **Status:** [IN CODE] | **Depends On:** None
- **Cause and fix 2026-12-22, not seen live yet:** The pale stripe along the flooded river is the river bed. Bed ground is drawn as dry sand, flooded land beside it as dark green, and deep water let up to 18% of the ground through (`water_field_3d.wesl`, alpha times zoom). Water now hides the bottom from 1 m to 4 m depth. Check the stripe in the next dam picture.
- **Picture 2026-12-23 (`dam77_stripe`, frame 17500):** No pale stripe in the river after the break. Taken near night with the reservoir already drained, so the wide flood in daylight, where the stripe was seen, is still to be checked.
- **Subsystem Scope:** `src/render/pixel_world/dam_look.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/dam_look.rs`, `src/construction/rubble.rs`, `src/render/pixel_world/layers.rs` → `fn breach_fall(up_water: f32, down_water: f32, ground: f32, upm: f32) -> Option<(f32, f32)>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check drowned curtain disappears, toe rubble from src/construction/rubble.rs and jagged stumps remain. Compare fallen bridge slabs at y 236.5/260.5 in src/render/pixel_world/layers.rs with the operator still. Bridge attribution remains unconfirmed.
- **Evidence 2026-12-23:** Numbers seen in `20261223_005820`: bridges fallen 7 of 7, 6 of 6 and 2 of 2, dam integrity 0.238. Left: a daylight still of the wide flood.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_look::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [DF-CHANNEL] Compare channel confinement across valley fixtures
- **Track:** C | **Wave:** 5 | **Status:** [OPEN] | **Depends On:** AD-9
- **Subsystem Scope:** `src/scenario/dam_flood/fixture.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/dam_flood/fixture.rs`, `assets/scenarios/tests/dam_flood_ad_bad.scenario.ron`, `assets/scenarios/tests/dam_flood_ad_good.scenario.ron` → `pub fn load_dam_valley_fixture() -> DamValleyFixture`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare reservoir and floodplain extents at the same stage in the good and bad variants under `assets/scenarios/tests/dam_flood_ad_bad.scenario.ron` and its good counterpart. Record the first divergence before any tuning. Reuse existing paired captures.
- **Evidence 2026-12-23:** Left: one paired run of the good and bad valley at the same stage; no saved run has both.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_valley_fixture_loads_or_defaults
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_flood_ad_good.scenario.ron --charts dam_flood
```

### [CHAIN] Investigate delivery stalls and front roads
- **Track:** C | **Wave:** 5 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/front_roads.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/orders/front_roads.rs`, `src/economy/logistics/orders/vehicle_fire.rs` → `fn request_front_roads_system(auto: Res<AutoSupplyPolicy>, snapshot: Res<LogisticsOrdersSnapshotRes>, legs: Option<Res<SiteLegRouteBook>>, links: Option<ResMut<Messages<CorridorLinkRequest>>>, mut asked: Local<BTreeMap<(OwnerId, SiteId), Vec2>>, mut last_tick: Local<Option<u64>>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Seed 1234 had 6/7 below 0.5 supply and trucks pinned at 0.939. Fix landed in src/economy/logistics/orders/vehicle_fire.rs. Check rising front deliveries_completed and front_supply.mean_supply, formations_short, vehicle and demand waits, owner roads for player and AI. Inspect reserve of two and steel limits if stalled.
- **Evidence 2026-12-23:** Cause found and fixed in code: runs waiting at an empty yard counted as on their way, so works never asked another yard that had stock. Such runs are now called off when another of the owner's sites has the cargo (`runs_to_send_elsewhere` in `corridor_works.rs`). The falling delivered total is a dump effect: it adds up live orders only, and finished ones are dropped after 600 ticks. Dam run `20261223_182646`: deliveries reach 1419 by tick 30078, but the player's gravel is used up, so 12 road runs wait at empty yards with nowhere else to load. Nobody makes gravel in that scene. Open: no seed 1234 run.
- **Evidence 2026-12-23 (later):** `20261223_193800` (seed 77, past the breach): 33,940 units delivered in total, counting finished orders. Still no seed 1234 run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib mild_heat_does_not_pin_the_leg
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual --seed 1234 --ticks 20000 --secs 1800 --charts chain,logistics
```

### [RD-FLOW] Verify congestion and grading
- **Track:** C | **Wave:** 5 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/corridor_grading.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/corridor_grading.rs`, `src/economy/logistics/road_flow.rs`, `src/dev/sim_run_dump_roads.rs` → `fn grading_volume_m3(cells: &[GradedCell]) -> (f32, f32)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Record road_flow.peak_vc from src/economy/logistics/road_flow.rs and corridor.grading cut_m3, fill_m3, formation_tiles, slope_tiles via src/dev/sim_run_dump_roads.rs. Save a full-width still in charts/roads_look/. Explain zero values.
- **Evidence 2026-12-23:** CHART GAP. Seed 77: peak volume over capacity 6.846, 7.093 and 6.715; cut 37 274.9 m³, fill 38 435.7 m³, 192 formation and 43 slope tiles.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib corridor_grading::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [RD-9] Road look, code done
- **Track:** C | **Wave:** 5 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/construction/road_look.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/road_look.rs` → `fn road_color(tier: RoadTier, state: RoadState) -> UiRgba`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Capture tier widths, amber congestion above 0.8, mud, blocked and flooded colours, rail sleepers and right-hand traffic. Keep interchange work in J-6.
- **Evidence 2026-12-23:** Left: a person must judge a still showing widths, colours, sleepers and traffic side.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_look::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [DR-4] Check faction variant identity
- **Track:** C | **Wave:** 5 | **Status:** [CODE READY] | **Depends On:** DR-3
- **Verification 2026-12-22:** Every shipped variant and preference resolves, and unknown ids take the documented fallback (`dr4_*`). No missing ids. Full library run: 3426 passed, 17 ignored, 1 failed (`debug_runs/batch4_test.log`). The failure is `faction_colour_survives_on_the_shipped_sheets`, in uncommitted vehicle art work outside this change. Left: the displayed variant in a live batch; "X-1 batch" is not defined anywhere.
- **Subsystem Scope:** `src/combat/air_vehicle_catalog.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/combat/air_vehicle_catalog.rs` → `pub fn get(&self, id: &str) -> Option<&AirVehicleDef>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Confirm displayed faction variants resolve to existing catalog rows in the X-1 batch. Record missing IDs and fallback cases. Preserve the December 9 implementation.
- **Evidence 2026-12-23:** Left: the displayed faction variant is not in the dump.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dr4_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [AD-6-8] Review picker focus and pan interaction
- **Track:** C | **Wave:** 5 | **Status:** [PARTIAL] | **Depends On:** AD-11
- **Subsystem Scope:** `src/gui/hud/air_defense_hud.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/air_defense_hud.rs` → `pub fn open_air_tray(tray: &mut ContextTrayState, lenses: &mut AirLensState)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** AD-6/8 landed December 9. Verify picker cycle, clear selection and edge-pill pan with one input owner. Operator assesses feel. Event-row pan belongs to FEAT-13.
- **Check 2026-12-24 (read against the code):** `selected_track_id` is set when a pill is clicked and never cleared, so a picked track sticks. The test covers opening the lenses only. Review together with AD-11.
- **In review 2026-12-24 (patches read, not built):** A patch clears the picked track on a second click, when the tray closes, the lenses are off or the track is gone.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pill_activates_lenses
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [TY-2] Paint lots
- **Track:** C | **Wave:** 5 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/lots.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/lots.rs`, `src/construction/site_staging.rs` → `pub fn check_lot_ghost_system(`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator drags Roads → Yards boxes. Reject >12 tiles per side, water, verges, roads, footprints, pads and yards. Only release queues a valid plan into src/construction/site_staging.rs. Lots are currently free. Compare extending a yard with preserving a through route. Check that the preview shows access and remaining usable ground.
- **Evidence 2026-12-23:** Left: the operator drags a lot box in play; no saved run contains a lot.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib lot_plans_reject
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [LIB-0] Define the building library taxonomy and variant record
- **Track:** A | **Wave:** 5 | **Status:** [PARTIAL] | **Depends On:** PK-0
- **Decision (2026-12-17, adopted):** Operator adopted the [LIB-0 decision](plan_studio_process_kits_v1.md#lib-0-decision-adopted-by-operator-2026-12-17). A variant is a derived `BuildingDefinition` with id `<base>.<variant>` and a new `base_catalog_id` that every process reader uses; the variant record `library.json` is written only by promote; process numbers are inherited and cost and time scale with area until PK-7; taxonomy lives in `assets/configs/buildings/library_taxonomy.ron`; construction publishes one `BuildingLibrary` snapshot that the UI reads. SEI-0's package key becomes the definition id (equal for catalog rows). Failure: bad records skip and log once, the base stays placeable; a save naming a missing variant loads as its base with its recorded cells. Issued LIB-1, LIB-2, LIB-3.
- **Resume when:** LIB-1 and LIB-2 land with the listed tests and the refinery play check. Then move this card to the done log.
- **Subsystem Scope:** `src/gui/hud/sim_build_picker_sheet.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/hud/sim_build_picker_sheet.rs`, `src/construction/building_definitions.rs` → `pub fn open_for_slot(&mut self, slot: ToolContext)`, `fn file_to_definition(id: String, raw: BuildingDefinitionFile) -> BuildingDefinition`
- **Hard Constraints (Bevy 0.20):** Design gate. Sim → View → UI holds: the UI reads a published library snapshot and never writes construction state. Taxonomy comes from data, not UI code. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Fix the variant record (variant ID, catalog role, category, subcategory, footprint, height, thumbnail, style pack, installed units), its writer (Studio promote tool) and readers (construction placement, build library UI, save). Fix the category and subcategory list per the [building library](plan_studio_process_kits_v1.md#building-library-in-game). Trade-off: more variants against scan time. Play check: find and place a 6×5 refinery in three clicks from the rail.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PK-CHEM] Add a chemical plant catalog and supply step
- **Track:** A | **Wave:** 5 | **Status:** [PROPOSED] | **Depends On:** PK-0
- **Subsystem Scope:** `src/economy/supply_chain.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/supply_chain.rs`, `assets/configs/industrial_supply_chains.json` → `pub fn insert_supply_chain_runtime(commands: &mut Commands, entity: Entity, def: &BuildingDefinition)`
- **Hard Constraints (Bevy 0.20):** Design gate. The economy owner decides inputs and outputs. No scenario-specific fixes. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Decide the chemical plant's place in a chain (inputs, products, power) and its kit recipe: reactor, column, storage and pipe rack required. Footprint comes from library variants. Trade-off and play check per the [design review](plan_studio_process_kits_v1.md#design-review).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib economy::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 6

### [FB-6] Define representative activity around real orders
- **Track:** A | **Wave:** 6 | **Status:** [PLANNING] | **Depends On:** FB-3
- **Decision (2026-12-17):** Keep exact trucks in TruckPresentationIndex. Sample at most one representative per visible active bay and two per site using stable site, order and bay IDs. Pick the lowest stable IDs on ties. Move only along verified local paths. Suppress on blockage, unknown occupancy or lost order. No catch-up after pause. The yard card keeps exact counts. FB-7 checks one receipt and an interruption, FB-8 checks reduced motion and hidden sites.
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/truck_view.rs`, `src/gui/hud/yard_card_section.rs`, `src/presentation/mod.rs` → `fn phase_to_visual(phase: &VehiclePhase) -> VisualActionPhase` · `pub fn truck_yard_lines(snap: &LogisticsOrdersSnapshot, depot: SiteId, fleet: &str) -> String`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Reuse the current vehicle index and yard snapshot. No additional simulated people, traffic or inventory. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Specify a visible site, order identity, work state, safe local anchors, stable sample budget and fallback for absent inputs. Separate exact bay, wait and delivery counts from decorative movement. Trace one load to receipt and one interruption. Check whether the existing state can suppress a figure when a doorway is obstructed. Hand off FB-7 and FB-8 only once the [terrarium contract](plan_slice_c_sensory_v1.md#the-terrarium-effect) is agreed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::truck_view::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel --charts logistics
```

### [TRK-4] Show vehicle motion and surface response
- **Track:** B | **Wave:** 6 | **Status:** [PARTIAL] | **Depends On:** TRK-3
- **Subsystem Scope:** `src/render/pixel_world/roads.rs` | **Edit Scope:** `src/render/pixel_world/roads.rs`
- **Contract / Entry Points:** `src/render/pixel_world/roads.rs`, `src/presentation/truck_view.rs` → `pub fn deck_height_at(&self, p: Vec2) -> Option<f32>`
- **Hard Constraints (Bevy 0.20):** Use confirmed speed, surface and visibility. Reuse existing effects. Report unavailable inputs or backend changes to Astra. No physics or damage writes.
- **Acceptance & Verification Gate:** Start with a single slowing truck and a visible brake cue. Check wheel motion against travel. Compare unpaved dust, wet-road spray and a dry bridge over water. Suppress unsupported cues. Verify no trailing emissions at rest or after removal, freeze on pause and reduce clutter at distance. Record frame cost against the same traffic without effects.
- **Evidence 2026-12-24 (batch):** In code: dust on dry track, dirt and gravel, and a brake light (`particle_domains/truck_response.rs`). Left: spray, since road wetness is not published; frame cost and a look in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stamp_vehicle_voxel_places_ground_contact_on_base
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel --charts perf
```

### [FA-6] Colour seam
- **Track:** C | **Wave:** 6 | **Status:** [IN CODE] | **Depends On:** FA-5
- **Related 2026-12-22:** Water in the voxel view now hides the bottom from 1 m to 4 m depth, which removes one source of colour seams (see FA-3).
- **Subsystem Scope:** `src/render/pixel_world/measure.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/measure.rs`, `assets/shaders/water/water_field_3d.wesl` → `fn publish_pixel_world_measure_system(mode: Option<Res<WorldPresentationMode>>, ground: Query<(), With<PixelWorldTerrainChunk>>, trees: Query<(), With<PixelWorldTreeChunk>>, sites: Query<(), With<PixelWorldSiteLayer>>, mut book: ResMut<PixelWorldMeasure>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After FA-5 compare wet neighbours in assets/shaders/water/water_field_3d.wesl with a fresh still. Two-texel sampling halved the offline step 0.32 → 0.16 at tick 16808. Inspect flow_ripple if visible.
- **Evidence 2026-12-23:** Left: a still after the breach, once FA-5 closes.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_look::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77 --frame 12500 --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,water_layers
```

### [DF-LONG] Check S9 and long-run truck activity
- **Track:** C | **Wave:** 6 | **Status:** [OPEN] | **Depends On:** DF-WATER
- **Subsystem Scope:** `src/scenario/dam_flood/mod.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/dam_flood/mod.rs`, `tools/sim_review/expected/baseline_dam_v1.json` → `fn observe_mark_stage_system(mut marks: MessageReader<crate::scenario::ScenarioStageMarked>, mut book: ResMut<DamFloodBenchmarkBook>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** [Signed benchmark](plan_dam_flood_benchmark_v1.md). Preserve tools/sim_review/expected/baseline_dam_v1.json. Check S9 drying and burn stage evidence before changing skip. Correlate trucks_on_road=0 with route, vehicle and delivery rows over time. Check the L0–L4 corridor connection residual without reopening DF-10.
- **Evidence 2026-12-23:** S8 is reached in five seed 77 runs (see DF-WATER in the done log). S9 is skipped in all of them. The dump has no series for trucks on the road. The newest run stopped short of the breach (DF-WATER).
- **Evidence 2026-12-23 (later):** `20261223_193800` (seed 77, past the breach): the dump now has trucks over time. After the flood every truck is idle: orders supplied, source empty or no route. S9 is still skipped.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_flood
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --release --ticks 30000 --secs 1800 --min-secs 60 --charts dam_flood,logistics
```

### [RD-10] Weather damage, code done
- **Track:** C | **Wave:** 6 | **Status:** [CODE READY] | **Depends On:** FA-1
- **Subsystem Scope:** `src/economy/logistics/road_condition.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/road_condition.rs` → `pub fn publish_road_condition_system(`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare wet unpaved slowdown, flood damage and upgrade reset against route times. FA-1 supersedes the old paved exemption. Leave repair to D-7.
- **Evidence 2026-12-23:** Left: route times before and after weather, damage and upgrade are not in the dump.
- **Evidence 2026-12-24 (breach run):** `batch_1224l`, dam seed 77, breach at tick 17,298: `road_route_times` is in the dump, but none of its six routes was planned again after the flood, so none shows damage. Left: a route that is planned over a damaged road.
- **Evidence 2026-12-24 (evening batch):** In code: every route in `road_route_times` also carries its time on the roads as they are at dump time. Left: the running dam round.
- **Evidence 2026-12-24 (night round):** `batch_1224n`, dam seed 77: every route shows its time now; the dump ends before the flood. Left: the same past the breach.
- **Evidence 2026-12-24 (past the breach):** `batch_1224o`, dam seed 77, dam finished at stage tick 13,279, breach between ticks 22,158 and 22,218: route 2 to 10 now takes 33 s (planned 49 s), route 11 to 1 takes 155 s (planned 129 s). Left: which part of the change is upgrade, damage or wet ground.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_condition::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [TY-3] Extend yards
- **Track:** C | **Wave:** 6 | **Status:** [PARTIAL] | **Depends On:** TY-2
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/site_staging.rs` → `fn grown_box(yard: (IVec2, IVec2), plan: &LotPlan) -> Option<(IVec2, IVec2)>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After TY-2 verify a flush same-span edge relevels the union. Other valid boxes create standalone TruckLot with own Gravel driveway.
- **Evidence 2026-12-23:** Left: the operator extends a yard in play, after TY-2.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_lot_that_squares
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [LIB-2] Replace the flat build sheet with a library window
- **Track:** B | **Wave:** 6 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/sim_build_picker_sheet.rs` | **Edit Scope:** `src/gui/hud/sim_build_picker_sheet.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `src/gui/hud/build_rail.rs`
- **Contract / Entry Points:** `src/gui/hud/sim_build_picker_sheet.rs` → `pub fn open_for_slot(&mut self, slot: ToolContext)`
- **Hard Constraints (Bevy 0.20):** Bevy UI only. Implements the adopted LIB-0 rule 6 window; no new decision. Until CAT-3 publishes `BuildingLibrary`, read `BuildingDefinitionRegistry` and `LibraryTaxonomy` through one adapter function in `sim_build_picker_panel.rs`, which CAT-3 swaps to the snapshot; never hardcode the category list. Placement still goes through the construction funnel. No dev panels. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Category tabs, subcategory list, variant card grid (thumbnail, footprint, cost, power, workers, outputs, units), detail pane, search and filters, recent and pinned. Keyboard navigation and focus across tabs, list and grid; disabled cards say why. The rail opens the library at its category. Tests: a rail slot opens the right tab; a new variant appears under its subcategory. Play check per the [building library](plan_studio_process_kits_v1.md#building-library-in-game).
- **Evidence 2026-12-23:** In code: library window with families, search and keyboard navigation (`src/gui/hud/sim_build_picker_panel.rs`). Open: no "no space" reason or era filter, recent and pinned last one session, Utilities opens the power sheet only, 840 px width on small screens, play check of the look.
- **Evidence 2026-12-23 (batch):** In code: the window fits small screens, recent and pinned buildings are saved per user, and Utilities opens the library. Left: the era filter and a "no space" reason have no data owner; a play check.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_build_picker
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PK-6] Build and promote the first equipment GLBs
- **Track:** B | **Wave:** 6 | **Status:** [PROPOSED] | **Depends On:** PK-1
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `assets/configs/buildings/_module_index.ron`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `assets/configs/buildings/_module_index.ron` → `pub(super) fn resolve_prop_module(`
- **Hard Constraints (Bevy 0.20):** MCP production rules: seeded, deterministic, grid-aligned, no AI art. Promotion goes through `promote_staging_module`. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Geometry jobs, GLB validation and promotion for distillation column, fired heater, floating-roof tank, flare, cooling cells, pipe rack segment, conveyor gallery, pumpjack, rotary kiln, house porch and dormer. Each matches its primitive recipe's game size within 5 %. The engine resolves each new `module_id`.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CAT-0] Define what a building catalog is in the Studio and the game
- **Track:** A | **Wave:** 6 | **Status:** [PARTIAL] | **Depends On:** LIB-0
- **Decision (2026-12-17, adopted):** Operator adopted the [CAT-0 decision](plan_building_catalog_v1.md#cat-0-decision-adopted-by-operator-2026-12-17). One word per thing: role (process), design (Studio working file), export, variant (size and look of a role), Building Library (player menu), parts, kit, style pack, tile state. Role rows gain `library_visibility: player | dev | hidden` and a required `library_subcategory` for `player` rows. Publish bumps `revision`; footprint never changes under a variant id; PAR-REV keeps folder layout, hashing and which revision a placed site draws. `library.json` adds `design_id`, `forked_from`, `published_at`. Studio-proposed roles start `dev`. Invariant: role owns process, variant owns space and look, taxonomy owns menu placement, `BuildingLibrary` is the only menu and AI building-choice source. Issued CAT-1…CAT-8.
- **Resume when:** CAT-2 and CAT-3 land with the play check below. Then move this card to the done log.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `tools/mcp/python/rust_engine_mcp/studio_promote.py` → `fn file_to_definition(id: String, raw: BuildingDefinitionFile) -> BuildingDefinition`
- **Hard Constraints (Bevy 0.20):** Design gate. Extends LIB-0 without changing it. Sim → View → UI holds; taxonomy never lives in UI code. No machine paths in records.
- **Acceptance & Verification Gate:** Per the [plan](plan_building_catalog_v1.md#design-review): Logistics lists the rail warehouse, Defense lists the SAM site, and no `pilot:` or `_copy` row reaches the player menu; two publishes of one refinery design both load with equal footprints. Trade-off recorded in the plan's design review.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 7

### [FB-7] Stage one loading bay around an existing truck
- **Track:** B | **Wave:** 7 | **Status:** [PROPOSED] | **Depends On:** FB-6
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `src/presentation`
- **Contract / Entry Points:** `src/presentation/truck_view.rs`, `src/presentation/visual_asm.rs` → `fn phase_to_visual(phase: &VehiclePhase) -> VisualActionPhase`
- **Hard Constraints (Bevy 0.20):** Use FB-6 and the existing truck phase. No duplicate truck, simulation writes, new extraction or independent gameplay clock. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Show one representative worker or loading gesture tied to actual loading and unloading. Keep the entrance clear. Hide the figure without a valid anchor. Check idle, work, departure, pause, interruption, recovery and cancellation. Keep the truck identity stable at two zooms. Add tests for state transitions and removal. Escalate missing renderer support to FB-6.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::truck_view::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel --charts logistics
```

### [RL-2] Check rail blocks
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** RL-10
- **Subsystem Scope:** `src/systems/navigation/rail_legs.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/navigation/rail_legs.rs`, `src/economy/logistics/rail_dispatch.rs` → `fn publish_rail_signal_frame_system(sim: Option<Res<crate::economy::logistics::orders::LogisticsOrderSimRes>>, book: Res<SiteRailLegBook>, mut frame: ResMut<crate::economy::logistics::rail_dispatch::RailSignalFrame>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-10 audit existing src/economy/logistics/rail_dispatch.rs reservations despite earlier “not started” handoff. Verify follower spacing, opposing holds, tail clearance and read-only signal frame against occupancy before double track.
- **Evidence 2026-12-23:** Signals now follow a train while the lines stay the same (test in `rail_legs.rs`). Open: no clearance behind the last car, `claim` in `rail_dispatch.rs` overwrites a shared block holder, returning trains are not held, production runs single track only.
- **Evidence 2026-12-23 (later):** In code: `claim_train` holds every block under the real train length until the last car clears, the first holder keeps a block, and a train claims the whole single-track run before it leaves. Tests pass (3,713 library tests pass). Open: no game run has shown two trains on one line.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [TY-1] Depot pads
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/site_staging.rs`, `src/presentation/truck_view.rs` → `pub fn attach_depot_yard_system(`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Verify HQ pads clear junctions, Gravel driveway enters through link book, trips start and end inside the pad and src/presentation/truck_view.rs parks trucks in bays.
- **Evidence 2026-12-23:** Fault: the AI base yard (x 206 to 211, z 203 to 206) has no way in; its driveway is refused as too steep. Fix under SETTLE-ROAD, then recheck. The player yard has a way in and now starts its trips there (TRUCK-START).
- **Run 2026-12-24 (`batch_1224g`, dam seed 77):** Every yard has a way in; the AI yard failed this before its base moved.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib yard_bays_fill_rows
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [TY-4] Capacity
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** TY-3
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/site_staging.rs`, `src/gui/hud/yard_card_section.rs`, `src/presentation/truck_view.rs` → `fn site_bays<'a>(yard: &DepotYard, lots: impl Iterator<Item = &'a DepotYard>) -> Vec<Vec2>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After TY-3 count touching bays in src/gui/hud/yard_card_section.rs and src/presentation/truck_view.rs. Overflow waits hidden in shed per 12-11 decision. Verify AI requests one side after 120 full steps.
- **Evidence 2026-12-23:** Seen: 32 and 26 bays. Left: trucks parked and waiting hidden, and the AI side request, are not in the dump.
- **Evidence 2026-12-23 (later):** `20261223_193800` (seed 77, past the breach): player yard 32 parked in 32 bays with 24 hidden, AI yard 15 of 26. The AI made no side request, so that part is unproven.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_depot_parks_in_lots
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [TY-5] Works pads
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/yards.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/yards.rs` → `fn pad_tris(pad: &SiteStagingArea, flat: &mut FlatTris)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare works pad with TY-1. Capture gravel edge without bay markings. Keep pad geometry separate from parking capacity.
- **Evidence 2026-12-23:** Left: a person must judge a still of a gravel works pad.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib yard_draws_slab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [SAVE-8] Save/load
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/io/save/post_load_rebuild.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/post_load_rebuild.rs`, `src/io/save/play_session.rs` → `pub fn rebuild_saved_cell_stand_row_derived(row: &mut SavedCellStandRow)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Cold-load a menu save starting with zero chunk entities. Verify restored chunks and overlays once creation completes. Requires a populated save and manual menu pass.
- **Evidence 2026-12-23:** Finding, no code changed: loading from the menu despawns the world (`src/gui/app_shell.rs`) and no caller was found that rebuilds terrain; saved jobs for missing chunks are dropped silently (`src/io/save/apply.rs`). Decide which owner rebuilds the world on load. Also: `LogisticsOrdersHydrateState` is not reset by a load, so loading the same folder twice skips the orders, and `hydrate_strike_package_overlay_system` restores strike packages only once per program start.
- **Note 2026-12-23:** Order and strike package reloads are fixed (SAVE-RELOAD). If a load ever rebuilds terrain, it must do so before clearing jobs are restored, or they are dropped as belonging to an older world.
- **Evidence 2026-12-23 (batch):** Checked: the order and strike package faults were already fixed. The three delivery demand lists are cleared on a load too (`reset_demand_book_on_play_load`, `orders/plugin.rs`; `demand_reload_tests` pass).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib post_load_rebuild
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [WATER-LAB] Recheck lake fill and river moats
- **Track:** C | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** None
- **Finding 2026-12-22 (reproduced):** `compacted_m` does not survive a reload. `loose_rubble_stays_loose_after_reload` puts down 3 m of loose rubble and gets the height back with 0 m loose (`debug_runs/rubble_reload.log`). It is ignored as a known defect until the fix. The save keeps only the height change, and restore replays all of it as `GroundDeformOp::Grade`, which marks raised ground as engineered. Loose rubble therefore reloads as hard fill that floods erode less. A fix needs a saved split between loose and compacted fill, so it is a save-format decision.
- **Subsystem Scope:** `src/scenario/water_lab/scene.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/water_lab/scene.rs`, `src/scenario/water_lab/recorder.rs` → `pub fn pin_water_lab_sources_system(state: Res<WaterLabScene>, mut field: ResMut<SurfaceWaterField>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare lake level and adjacent dry cells over time using `src/scenario/water_lab/recorder.rs`. Report persistent moats. Recheck `compacted_m` across save and reload before proposing any persistence change.
- **Evidence 2026-12-23:** Seen: 0 moat cells in `20261223_112323`. Left: lake level over time, and the save format decision above.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib breach_cuts_back_exactly_what_placing_raised_in_the_notch
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene waterlab --view voxel
```

### [LOD-HALO] Inspect plant LOD and selection feedback
- **Track:** C | **Wave:** 7 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/selection_halo.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/selection_halo.rs`, `src/render/world_map_vegetation_mesh.rs` → `fn push_outline(buf: &mut MeshBuf, field: &PixelWorldTerrainField, tiles: &[IVec2])`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Code landed December 4. Pan and zoom across vegetation tiers in `src/render/world_map_vegetation_mesh.rs`. Confirm stable silhouettes, one outline and no stale halo after deselection.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_ring_is_a_closed_band_fading_outward
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [SHORE] Inspect bank slopes after world generation
- **Track:** C | **Wave:** 7 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/terrain/generation/world_gen_dense_cache.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/terrain/generation/world_gen_dense_cache.rs` → `fn soften_water_banks(elevation: &mut [f32], classes: &[WaterClass], w: usize, h: usize)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Inspect a generated coast and river bank. Confirm a continuous ramp and intact bank above the bed. Record the seed, location and still.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib authored_channel_beds_keep_their_banks_above_the_channel
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual --view voxel --seed 77
```

### [FB-8] Preview the same work area in Artist Studio
- **Track:** B | **Wave:** 7 | **Status:** [PROPOSED] | **Depends On:** FB-5, FB-6
- **Resume when:** FB-6 agrees where a figure and truck may stand. Its card forbids handing this over earlier.
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/presentation/truck_view.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `fn point_on_route(route: &[Vec2], along_m: f32) -> Option<(Vec2, Vec2)>`
- **Hard Constraints (Bevy 0.20):** Reuse the Plan page and entrance_review. Studio previews are illustrative. Keep the engine and shared schemas read-only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Follow the [Studio exercise](../../docs/artist_studio_task_reviews.md#representative-activity). Preview one door, bay, worker path and truck footprint. Rotate, block and remove the bay. Flag invalid positions and preserve the draft. Run the Studio checks in tools/mcp/python/tests/test_study_plan.py. Engine checks are downstream only.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::truck_view::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [FIRE-DIAL] Compare three woodland moisture plots
- **Track:** C | **Wave:** 7 | **Status:** [OPEN] | **Depends On:** DF-WATER
- **Subsystem Scope:** `src/systems/fire/cell_spread.rs` | **Edit Scope:** `src/systems/fire/cell_spread.rs`
- **Contract / Entry Points:** `src/systems/fire/cell_spread.rs` → `pub fn moisture_spread_mul(dest_moisture: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the three equal-density plots in `docs/TESTING.md` §3. After observing the dam, retune the production curve only if needed. Dry should spread, moderate should slow and moist should die out. Record all three outcomes.
- **Evidence 2026-12-23 (batch):** The curve was right already; `cell_spread.rs` now pins it (dry spreads, moist does not). Left: a look during the dam run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib moisture_spread_mul_ranks_dam_flood_harness_bands
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [F7-F8] Review tray craft and Peek transitions
- **Track:** C | **Wave:** 7 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/context_tray.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/context_tray.rs`, `src/dev/plan_fire_mission_control_v1.md` → `pub fn on_tab_pressed(&mut self, tab: ContextTrayTab)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/dev/plan_fire_mission_control_v1.md`. Check opening, Peek, expand and return at each width. Record clipped labels or lost focus. Keep the review visual.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib context_tray_tab_peek_then_expand
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [RND-02] Verify culling while moving the camera
- **Track:** C | **Wave:** 7 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/render/world_map_vegetation_mesh.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/world_map_vegetation_mesh.rs` → `fn frustum_filter_veg_instances(instances: &[VegInstance], lod: VegLod, frustum: &crate::render::culling::FrustumPlanes) -> (Vec<VegInstance>, u32, u32)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Ledger adoption stands. Record matching vegetation views and submitted/visible counts across a pan. Include the DX-2 visual check. Keep RND-12 adopted.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pan_updates_frustum_counters_and_quads_without_resample_or_mesh
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PK-8] Add house, flat and shop kits with starters
- **Track:** B | **Wave:** 7 | **Status:** [PARTIAL] | **Depends On:** PK-2
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/design_study.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/design_study.py` → `pub fn from_hint(hint: &str) -> Self`
- **Hard Constraints (Bevy 0.20):** Studio tools only; the engine side is read-only and is checked downstream. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Porch, veranda, dormer, bay window, garage, shed, fence, hedge, garden bed, rain tank, balcony stack, stair core, roof tank, awning and sign band. Terrace, detached house, flat and corner shop starters. Soft recipes: street-face door and windows, a back yard.
- **Evidence 2026-12-23:** In code: `residential_access` kit and home starters with hints (`design_study.py`). Tests pass. Open: no page offers the starters yet, balconies reach one storey only, and `residential` is listed twice.
- **Evidence 2026-12-23 (later):** The design lab offers the home starters ("Start from"), balcony stacks reach 2 to 6 storeys and the double `residential` family is gone. Studio tests pass (101 passed, 1 skipped). Open: the studio playcheck on this card has not been run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CAT-2] Declare menu placement and visibility on every building role
- **Track:** B | **Wave:** 7 | **Status:** [IN CODE] | **Depends On:** CAT-0, LIB-0
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `src/construction/building_definitions.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `assets/configs/buildings`, `tools/validators`
- **Contract / Entry Points:** `src/construction/building_definitions.rs` → `fn infer_family(archetype: SiteArchetype, raw: &BuildingDefinitionFile) -> BuildingFamily`
- **Hard Constraints (Bevy 0.20):** Sim reads no UI. `infer_family` stays for simulation readers; menus stop reading it. No scenario-specific fixes. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Add `library_visibility` and `library_subcategory` to `BuildingDefinitionFile`; fill every row once from today's inference and review the table by hand. Warehouses → Logistics, SAM and radar → Defense, extraction rows → Industry → Extraction. `pilot:`, `mock:`, `builtin:` test forms, `new_building` and `*_copy` rows become `dev` or are deleted after review. A new `tools/validators/building_library.py` fails a `player` row with no subcategory. Tests: placement per migrated group; `dev` rows absent from the player picker.
- **Review (2026-12-17):** Taxonomy `assets/configs/buildings/library_taxonomy.ron` + `src/construction/library_taxonomy.rs` (`LibraryTaxonomy`, `LibraryVisibility`). `BuildingDefinitionFile`/`BuildingDefinition` carry `library_visibility` and `library_subcategory`; all 46 rows migrated (warehouses and terminal → `logistics.*`, SAM/SHORAD/ABM/radar → `defense.air_defense`, `new_building` and `concrete_production_plant_copy` → `dev`, visual configs → `hidden`); pilots and mocks register `dev`. Menus read the declared fields: `player_defs_in_category`, `menu_rows::category_section`; industrial, utilities, residential/commercial, sim picker (Civic, Logistics, new *Air defense* section under Defense) and editor toolbox (Industrial also lists Logistics and Air defense until CAT-3); editor *Mock shapes* lists every other `dev` row. Fixed in passing: `intent_from_archetype` picked a random (HashMap order) row for *Generic factory/depot*, sometimes a pilot; it now prefers player rows in id order. Studio *Roles* page edits both fields, new and duplicated rows start `dev` (`game_catalog.py`). Validator `python tools/validators/building_library.py` → 46 rows, 23 subcategories, 0 errors. Tests: `cargo test … -- construction:: sim_build_picker entities::production::power ai::faction economy::` → 770 passed, 0 failed (new: `player_roles_declare_a_known_subcategory`, `declared_placement_reaches_defense_and_logistics_tabs`, taxonomy tests, industrial absent-row checks); Studio pytest 269 passed. Playcheck `--scene studio` with an alumina refinery plot request: 7 sites, 6 operational, same as run 20261217_153105; new fails only fire.heat_seen, fire.wind_elongation, trees.on_land (unrelated domains). Edit scope grew to the menu builders, `build_toolbox.rs`, `mock_shapes_menu.rs` and the Studio Roles files.
- **Resume when:** An operator opens the build rail in game: Defense shows *Air defense* with the SAM site, the Shapes slot shows the rail warehouse under *Logistics*, and no `pilot:` or `copy` row appears in any player tab. Then move this card to the done log.
- **Regression found 2026-12-21:** All three full-lib runs fail `player_roles_declare_a_known_subcategory` at `building_definitions.rs:2049`: tracked `assets/configs/buildings/studio_package_limits_v1.json` (schema studio_package_limits_v1; not a role definition) is discovered as a player role with no subcategory. Catalog owner should exclude non-building config by schema/loader contract, preserve Studio limit readers; verify taxonomy and full-lib. Blocks TEST-FORT full-green gate. No catalog edits in this batch.
- **Repair 2026-12-21:** Runtime role loader and building_library.py exclude the explicit `studio_package_limits_v1` schema, preserving its agreed path and Studio package readers; legacy role rows remain unchanged. Studio role discovery already excludes this non-role by structural fields. Taxonomy validator: 46 roles, 23 subcategories, 0 errors. Rust registry regression asserts absence from both role templates and definitions. Operator menu observation still pending.
- **Rust regression verification 2026-12-21:** Three consecutive wrapped full parallel `cargo test -p proc_A_dine01 --lib` runs: 3351 passed, 0 failed, 17 ignored each (6.57/6.37/6.28 s test time); logs `debug_runs/sim_review/catalog_active_regression_{1,2,3}.log`. Catalog test passes all three. Menu observation remains the sole CAT-2 closure gate.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_build_picker
powershell -NoProfile -File tools/heavy.ps1 python tools/validators/building_library.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PAR-CRATE] Decide the Studio seam crate boundary
- **Track:** A | **Wave:** 7 | **Status:** [PLANNING] | **Depends On:** None
- **Inventory 12-18:** `rg -l studio src -g '*.rs'` found 26 files. Simulation and adapters include construction/{build_interaction,building_definitions,demolish,driveway,mod,studio_entrance,voxel_massing}, strategic/site/systems and economy/resource_flow. Harness includes construction/build_readability_harness, dev/{sim_run_dump,sim_run_dump_massing}, engine/{engine_with_worldgen,launch_args,test_harness} and scenario/{mod,studio_plot}. Presentation includes presentation/vehicle_atlas, render/particle_domains/exhaust and render/pixel_world/{camera,equipment_kits,layers,mod,power_lights,studio_facade,studio_package}. Pure package data is embedded in studio_package. That reader imports construction’s DoorLayout. No sim → presentation import appeared in matching lines.
- **Decision (2026-12-19):** PAR-PKG owns a Bevy-free studio_package leaf (serde, serde_json, ron, sha2), DoorLayout, shared records, limits and validation. studio_package_check <path> emits a JSON verdict and exits nonzero on rejection. Keep adapters and re-export shims at current paths. Route construction/render back-edges to CS-3.
- **Resume when:** Check valid and oversized fixtures against CLI and game during PAR-PKG.
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `src/construction/studio_entrance.rs`, `src/dev/plan_crate_split_v1.md` → `pub(super) fn refresh_packages(`
- **Hard Constraints (Bevy 0.20):** Design gate. Follows the crate split direction (core → sim → client). Creates only the `studio_package` leaf; every other move stays with CS-1…CS-7. No Bevy in the leaf.
- **Acceptance & Verification Gate:** Record the crate contents and dependencies, the `studio_package_check` binary interface (input path, JSON verdict out) the Studio calls, the shim plan, and back-edges handed to CS-3 ([parity plan](plan_engine_studio_parity_v1.md#crate-reorganization-along-the-way)). Smallest test: the crate validates one good and one over-limit package with no Bevy dependency.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CSP-NAME] Decide the public Command Studio scope
- **Track:** A | **Wave:** 7 | **Status:** [PROPOSED] | **Depends On:** None
- **Decision (2026-12-19):** Command Studio with recommended optional Blender integration per command plan.
- **Resume when:** Operator selects tabs and lore. Verify export without Blender.
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs`, `tools/mcp/art_pipeline_suite/design_lab.py` → `pub fn seed_studio_plot_sites_system(`
- **Hard Constraints (Bevy 0.20):** Product decision. MCP production rules hold (no AI-generated final art, deterministic seeds). No engine code.
- **Acceptance & Verification Gate:** Record the shipped tab list, the name, Blender status and the lore framing in [the plan](plan_command_studio_v1.md#slices). Play check: a player-facing build of the chosen tabs exports a package the `--test studio` plot loads.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [ART-DMG-TIER] Decide staged equipment damage beyond the origin rule
- **Track:** A | **Wave:** 7 | **Status:** [PROPOSED] | **Depends On:** PK-0
- **Decision needed:** Recommend derived visual tiers (intact ≥ 0.999, impaired ≥ 0.5, wrecked > 0, removed) from the minimum health of the tiles under the piece, keeping the PK-0 origin rule for removal and incidents. Presentation only; no per-part health or save change. Sources: [workflow damage](plan_artist_workflow_v2.md#damage-and-materials), [parity damage](plan_artist_parity_v2.md#decisions-for-review-before-changing-contracts), `studio_facade.rs` → `draw_piece`.
- **Subsystem Scope:** `src/render/pixel_world/studio_facade.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/studio_facade.rs` → `fn draw_piece(&self, buf: &mut MeshBuf, p: &PlacedPiece,`
- **Hard Constraints (Bevy 0.20):** Design gate. PK-0 amendment. Simulation owns health and incidents; pixels never infer production loss.
- **Acceptance & Verification Gate:** Record tier thresholds and fallback art. Smallest test: a distal strike on a two-bay tank shows impaired in Studio preview and game; an origin strike removes it in both.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 8

### [PH-1] Unify simulation time
- **Track:** A | **Wave:** 8 | **Status:** [PARTIAL] | **Depends On:** None
- **Decision (2026-12-17):** The sim clock owns unconsumed elapsed time. Retain whole-step debt and fractional remainder across the 30-step limit. Pause freezes both. An explicit single step advances one tick without draining previous debt or adding paused time. Resume oldest work first. Order both clocks after advance_sim_tick. Replay fire draws by tick identity, including folded intervals.
- **Test:** The `sim_control` filter passed on 2026-12-16. Cross-speed equivalence still requires the matched captures below.
- **Review:** [Clock trace](plan_physics_scale_v1.md#ph-1-architecture-review--2026-12-16--partial) found a missing ordering edge for substeps, discarded time above 30 whole ticks and a skipped ember draw when fire ticks fold. The effect on final state is unmeasured.
- **Resume when:** The operator approves the patch. Schedule changes require a separate reviewed patch and matched-seed state comparison.
- **Evidence 2026-12-22 (CLOCK-DEBT):** Ordered step and substep IDs across hitch, pause, step and resume are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md). A 32.5 s jump drops 2.5 s; split updates do not. `clock_record_current_policy_ph1_replaces_one_jump_drops_whole_steps_past_the_cap` must change with the new policy.
- **Subsystem Scope:** `src/systems/sim_control.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/sim_control.rs` → `fn advance_sim_step_clock(time: Option<Res<SimTimeMicros>>, mut clock: ResMut<SimStepClock>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** In `src/systems/sim_control.rs`, the listed function drives whole ticks. On 12-04 frame-slicing tests covered fixed steps, 0.2 s advection and steering, water backlog and folding beyond four substeps. Check fire folding when speed exceeds FPS. Capture seed 77 twice at 1× and 10× with matched simulation time. Compare burnt cells, water volumes and mover tiles. Set speed separately and retain each dump before the next run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_control
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --seed 77
```

### [TY-LOTS] Price lot materials and review freehand painting
- **Track:** B | **Wave:** 8 | **Status:** [OPEN] | **Depends On:** TY-2, TY-3
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `src/construction`
- **Contract / Entry Points:** `src/construction/site_staging.rs`, `src/construction/lots.rs` → `pub fn lay_lot_plans_system(`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After TY-2/3 route gravel and concrete bills through works. Test shortages and single charge. Separately extend src/construction/lots.rs beyond boxes and x-only bays, testing footprint rejection and preview parity.
- **Evidence 2026-12-23 (batch):** Written and held back: a price per tile (placeholder 8 Gravel and 2 Concrete). Lots must be saved first, and the operator sets the price.
- **Check 2026-12-24 (read against the code):** The price per tile and the saved tier are in code (TY-TIERS). Left here: freehand painting, and one test each for a shortage and a single charge.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_staging::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [RL-1] Track count
- **Track:** B | **Wave:** 8 | **Status:** [PROPOSED] | **Depends On:** RL-2
- **Subsystem Scope:** `src/economy/logistics/rail_dispatch.rs` | **Edit Scope:** `src/economy/logistics`
- **Contract / Entry Points:** `src/economy/logistics/rail_dispatch.rs` → `fn from_points(points: &[Vec2], tile_m: f32, block_m: f32, tracks: &dyn Fn(IVec2, IVec2) -> u8) -> Self`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-2 verify one shared track vs two directional tracks with opposing trains. Verify existing behavior first. Gate new code on rail plan adoption.
- **Evidence 2026-12-24 (batch):** Tests show one shared track makes the second train wait and two tracks do not. The game always lays single track. The rail plan is not adopted.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [DX-3] GPU tree instances
- **Track:** B | **Wave:** 8 | **Status:** [PARTIAL] | **Depends On:** DX-3A
- **Test:** 2026-12-16 wrapped library batch passed 41/41 across `pixel_world::layers`, `pixel_world::instance_cull`, `gpu_frustum_cull::`, `sim_control` and `dam_valley_fixture_loads_or_defaults`. New checks cover frame resets, all four footprint edges and workgroup boundaries.
- **Progress:** The CPU path uses the shared two-tile footprint. The fire path uses the extracted compact/finalize encoder. Compare `pixel_world.tree_rebuild_chunks_frame` and `pixel_world.tree_rebuild_ms_frame` separately from terrain remeshing. Next implement resident tree rows and typed GPU bindings, then the shader and draw path with CPU fallback. No live performance claim.
- **Subsystem Scope:** `src/render/pixel_world/instance_cull.rs` | **Edit Scope:** `src/render`, `assets/shaders/cull`, `src/dev/sim_run_dump_reporters.rs`
- **Diagnostics scope:** Expose only the two tree rebuild counters in the existing `dump_pixel_world_measure_section` reporter.
- **Shader scope:** Only modify `assets/shaders/cull/frustum_instance_cull.wgsl` and add `assets/shaders/cull/pixel_world_tree.wgsl` per the [DX-3A contract](plan_destruction_render_extras_v1.md#dx-3a-shared-gpu-culling-contract-2026-12-16).
- **Contract / Entry Points:** `src/render/pixel_world/instance_cull.rs`, `src/render/pixel_world/layers.rs`, `src/render/pipelines/gpu_frustum_cull.rs`, `src/render/pixel_world/measure.rs` → `fn overlaps_aabb(self, aabb_min: Vec2, aabb_max: Vec2) -> bool`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Move tree position, species, LOD and burn state into a GPU instance buffer at `src/render/pixel_world/layers.rs` (`sync_pixel_world_trees`). Share `src/render/pipelines/gpu_frustum_cull.rs` with the existing pass. Preserve `src/render/pixel_world/instance_cull.rs` semantics, the listed function. DX-2 already defaults culling on. Compare matching stills with camera motion and stand changes. Only stand changes should remesh. Record near-zero camera remesh time via `src/render/pixel_world/measure.rs` for RND-02.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::layers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [U-3] Render individual member bodies
- **Track:** B | **Wave:** 8 | **Status:** [PARTIAL] | **Depends On:** None
- **Implementation 2026-12-22:** One body per living member, at most 0.9 tile; six stances change tint and shape; losses rank by formation and member entity, not the reassigned slot. Kinds without own art stay tinted bodies (no Ural stand-in). Full library run 3382 passed, 0 failed, 17 ignored (`debug_runs/parallel_batch_test.log`).
- **Design review 2026-12-22:** Agency: compare strength and stance before ordering. Room: bodies stay inside their tile. Readability: posture and losses show on the bodies. Trade-off: plain bodies until military art lands. Play check: DamFlood, zoom in on infantry for four figures, losses remove the same ones, zoom out for the symbol only. A selected formation keeps its symbol over the bodies on purpose, as the selection ring (`src/render/world_map_front_mesh.rs`).
- **Resume when:** OPS-WATCH clears the DamFlood play check.
- **Subsystem Scope:** `src/presentation/formation_view.rs` | **Edit Scope:** `src/presentation`
- **Contract / Entry Points:** `src/presentation/formation_view.rs`, `src/combat/formation_members.rs` → `pub(crate) fn living_member_set(`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Map each `FormationMember` from `src/combat/formation_members.rs` to a family in `src/presentation/formation_view.rs`. Show posture, engagement and seeded losses from strength. Verify 2–4 appropriate bodies per DamFlood formation without fillers and a distant symbol fallback. Covers the MP-6 stand-in alongside U-5.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib formation_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [APS-V1] Complete family sheets
- **Track:** C | **Wave:** 8 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `assets/configs/vehicles/vehicle_family_spec_v1.json`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `assets/configs/vehicles/vehicle_family_spec_v1.json`, `tools/mcp/python/tests/test_vehicle_family_spec.py` → `fn load_vehicle_grammar_registry() -> VehicleGrammarRegistry`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Ural and bus are present. Civilian `night_e16` remains off-catalog. Reconcile `assets/configs/vehicles/vehicle_family_spec_v1.json` with `tools/mcp/python/tests/test_vehicle_family_spec.py` and verify loading via `src/presentation/vehicle_grammar/validate.rs`. Inspect promoted sheets in 2D without changing civilian art. Coordinate catalog writes with U-5. 2026-12-16: the spec names five military families (`mbt_01`, `ifv_01`, `spg_01`, `aa_01`, `recon_01`) that borrow Ural sheets under MP-6 in `gaps`. The test requires spec ⊆ catalog and that each stand-in borrows only pinned sheets. `test_vehicle_family_spec.py` + `test_vehicle_studio_panels.py` pass 27/27. Open: 2D sheet inspection.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib truck_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FEAT-13] Event log · S
- **Track:** B | **Wave:** 8 | **Status:** [IN CODE] | **Depends On:** None
- **Implementation 2026-12-22:** `src/gui/hud/event_log_panel.rs` gives the Events tab category filters and grouped notices (first cause, count, latest state, recovery). A located row pans the main map and minimap through their existing requests; an unlocated row is disabled. Tests: filter `event_log_panel::`, 5 passed. Full library run: 3426 passed, 17 ignored, 1 failed (`debug_runs/batch4_test.log`). The failure is `faction_colour_survives_on_the_shipped_sheets`, in uncommitted vehicle art work outside this change.
- **Gaps 2026-12-22:** Dam and nuclear events record no position. Only unit rallies record a recovery. `format_player_event_tray_body` has no caller now.
- **Design review 2026-12-22:** Agency: players choose the filter and when to move the view. Room: uses the existing tray, so no more map is covered. Readability: cause, latest state and location sit together. Trade-off: two-line rows show fewer at once.
- **Resume when:** OPS-WATCH clears the play check at accelerated speed.
- **Subsystem Scope:** `src/sim/effects/player_event_log.rs` | **Edit Scope:** `src/gui/hud`
- **Contract / Entry Points:** `src/sim/effects/player_event_log.rs`, `src/gui/hud/simulation_session.rs` → `pub fn format_player_event_row_line(`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Filter existing events by category. Send a pan request for a located row through the camera owner. Verify unlocated rows leave the view unchanged. Cover the AD-6/8 event-row follow-up. At accelerated speed, group repeated notices while retaining first cause, count, latest state and recovery time.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: grouped notices keep first cause and count past the log limit. Left: recovery times of dam repairs and restored power; a look at high speed.
- **Evidence 2026-12-24 (second batch):** In code: repaired dams and restored offsite power record a recovery time. Left: a look at high speed; an outage that spans a load gets no recovery row.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib effects::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 9

### [PH-3] Process awake fields
- **Track:** A | **Wave:** 9 | **Status:** [OPEN] | **Depends On:** PH-1
- **Decision (2026-12-17):** Each domain publishes its own dirty set. Fire wakes a neighbor ring before update. Sediment includes dry disturbed slopes until settled. Rain marks changed cells and navigation invalidates affected patches. Deduplicate by stable coordinate before bounded work. Carry unfinished work forward. Test a boundary wake and an isolated dry slump against a full scan.
- **Subsystem Scope:** `src/systems/water/sediment.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/water/sediment.rs`, `src/systems/fire/chunk_surface_fire.rs`, `src/systems/water/rain.rs`, `src/systems/navigation/offroad_speed.rs` → `fn cell_flow(field: &SurfaceWaterField, x: usize, z: usize) -> (f32, f32, f32)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Limit `src/systems/fire/chunk_surface_fire.rs` to awake chunks plus a ring. Restrict `src/systems/water/sediment.rs` to active wet tiles. Budget `src/systems/water/rain.rs` and refresh only dirty chunks in `src/systems/navigation/offroad_speed.rs`. Compare idle cost at 512² and 2048² with equal awake work. Require flat cost.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib systems::water::sediment
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RL-3] Passing loops
- **Track:** B | **Wave:** 9 | **Status:** [PROPOSED] | **Depends On:** RL-1
- **Subsystem Scope:** `src/economy/logistics/rail_dispatch.rs` | **Edit Scope:** `src/economy/logistics`
- **Contract / Entry Points:** `src/economy/logistics/rail_dispatch.rs` → `fn from_points(points: &[Vec2], tile_m: f32, block_m: f32, tracks: &dyn Fn(IVec2, IVec2) -> u8) -> Self`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-1 prove two opposing trains meet inside a loop and both clear the single-track section. Verify existing behavior first. Gate new code on rail plan adoption.
- **Evidence 2026-12-24 (batch):** A dispatcher test has two trains meet in a loop. A loop shorter than the train (about 198 m) can deadlock and must be refused. The rail plan is not adopted.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [DX-4] Kinematic debris
- **Track:** B | **Wave:** 9 | **Status:** [BLOCKED] | **Depends On:** None
- **Test:** Wrapped library filters `pixel_world::rubble construction::destruction:: node_damage air_threat_edge_pills::` passed 11/11 on 2026-12-17. The new regression covers the 0.75 m threshold, six-chunk cap and stable positions and appearance as the heap grows.
- **Review (2026-12-17):** Settled chunks use aggregate loose depth. Both blast and fire demolition publish `SiteDestroyed` via `src/construction/demolish.rs`. For full-site removal read `src/construction/destruction.rs` for `leaves_wreckage()`, origin, material and footprint. Avoid inferring a collapse from changes in terrain. Static density limits do not bound moving debris.
- **Resume when:** The transient debris feature is authorized. Use the existing message for eligible removals, preserve the heap writer, and verify the live count and four-second handoff for both causes.
- **Subsystem Scope:** `src/render/pixel_world/rubble.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/rubble.rs`, `src/render/pixel_world/field.rs` → `fn tile_chunks(t: IVec2, loose_m: f32) -> Vec<Chunk>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/render/pixel_world/rubble.rs` and `PixelWorldTerrainField` in `src/render/pixel_world/field.rs`. On blast or fire collapse, seed debris by site, vary it by material and footprint, bounce under gravity and settle within 4 s. Fade into the authoritative heap. Capture both causes, demonstrate a bounded live count under repeated collapse and compare unchanged simulation counts. VD-3 is optional.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::rubble
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [U-4] Show vehicle socket states
- **Track:** B | **Wave:** 9 | **Status:** [PARTIAL] | **Depends On:** U-3
- **Evidence 2026-12-22:** Night draws white headlamps and red tail lamps at the grammar's points, outside the hull, on trucks and train engines in 3D. Wagons carry none. The load shows by day and night. The Studio preview matches through the shared fixture. Test: `night_lamps_show_outside_the_hull_of_every_powered_vehicle`.
- **Fixed with it:** `facing_from_dir` counted anticlockwise from west while every sheet runs clockwise from north, so 2D trucks showed the wrong angle. Test: `facing_picks_the_cell_that_drives_that_way`.
- **Design review:** Agency: none taken, display only. Room: lamps stay within 0.4 m of the hull. Readability: direction and night traffic read from the lamps. Trade-off: lamps are bright boxes and light nothing around them. Play check: a night convoy shows red going away and white coming on.
- **Resume when:** VPART-LOOK draws damaged, burning and wrecked vehicles from published part damage.
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `src/presentation`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `src/presentation/truck_view.rs`, `src/presentation/formation_view.rs` → `fn validate_vehicle_grammar(grammar: &VehicleGrammar) -> Result<(), String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Read sockets via `src/presentation/vehicle_grammar/validate.rs`. Update `src/presentation/truck_view.rs` and `src/presentation/formation_view.rs` for load, night lights, scorch, attached fire and temporary wrecks. Capture both vehicle classes through damage, burning, wreck and cleanup. Reuse fire particles and remove duplicate wreck sprites.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib required_sockets_present_on_all_families
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [U-5] Bake selected 2D views
- **Track:** B | **Wave:** 9 | **Status:** [IN CODE] | **Depends On:** APS-V1
- **Evidence 2026-12-22:** `vehicle_sheets.py` bakes `mbt_01`, `ifv_01`, `spg_01`, `aa_01` and `recon_01` from the game's vehicle files: day and night, 8 angles, same bytes on every run. Each `atlas_meta.json` records grammar hash and seed. `test_vehicle_sheets` 6 passed. Civilian art is unchanged.
- **Found:** the `ifv_01` barrel sits inside its hull, and the `spg_01` turret barely rises above it. `spg_01` is drawn at 0.93 size so its barrel fits the cell.
- **Installed 2026-12-22:** operator accepted the sheets. The catalog and family spec name them, with grammar hash and seed (`vehicle_sheets --install`). Units on the 2D map draw them instead of plain boxes. The faction colour multiplies a sheet, which left them almost black, so `sheet_tint` lifts it. Tests: `faction_colour_survives_on_the_shipped_sheets`, `catalog_ron_parses_and_lists_families`, `test_vehicle_sheets` 8, `test_vehicle_family_spec` 9.
- **Limits:** the one-piece sheets were replaced by hull and turret sheets (VPART-2D). A changed vehicle file fails `test_shipped_military_sheets_match_todays_vehicle_files` until its sheets are baked and reviewed again.
- **Resume when:** a live look on the 2D map, day and night (OPS-WATCH).
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `assets/configs/vehicles`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `assets/configs/vehicles/vehicle_family_spec_v1.json` → `fn load_vehicle_grammar_from_path(path: &Path) -> Result<VehicleGrammar, String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Audit existing Ural and bus sheets before filling missing states. Bake five military sheets from grammar via ortho or Blender. Record source and seed in `assets/configs/vehicles/vehicle_family_spec_v1.json`. Check `src/presentation/vehicle_grammar/validate.rs`. Verify actual 2D sheets and unchanged handmade civilian art.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ship_grammars_load_without_errors
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [GROW-STACK] Stop towns building the same building on one tile
- **Track:** B | **Wave:** 9 | **Status:** [IN CODE] | **Depends On:** None
- **Evidence 2026-12-22:** Under the default AutoAll policy a generated town commits three shops on one tile, or four when the funnel runs before the policy. The Portland fixture adds a warehouse to the same tile every frame without limit. `corner_shop`, `grocery` and `warehouse` have no catalog row, so the commit carries no placement and skips the overlap gate in `src/strategic/site/systems.rs`. With a row, the repeat is refused once every frame. Four `growth_record_current_behaviour_*` tests record this (`debug_runs/batch3_test2.log`).
- **Approved 2026-12-22:** operator. [Growth plan step 1](plan_ai_town_growth_v1.md#step-1-free-land-and-a-pace-grow-stack).
- **Implementation 2026-12-22:** Every growth building takes the nearest free land in its district through `GrowthLand::place` (`src/strategic/settlement/growth_site.rs`). A district starts at most two a game day (`GrowthPace`). The record tests now require this.
- **Resume when:** the test run passes and a live look counts separate buildings.
- **Subsystem Scope:** `src/strategic/settlement/growth.rs` | **Edit Scope:** `src/strategic/settlement/execute.rs`, `src/strategic/settlement/growth.rs`
- **Contract / Entry Points:** `src/strategic/settlement/growth.rs` → `pub fn growth_proposal_tick_system(`
- **Hard Constraints (Bevy 0.20):** Construction stays in its single execute funnel. No save change. Old stacked saves load unchanged and hold no occupancy, so the tile picker also checks `SiteFootprint`.
- **Acceptance & Verification Gate:** Without a catalog row, growth commits a solid placement from the entry footprint. Growth proposes the first free tile in the district that is clear of buildings, roads, water and door approaches, else proposes nothing. Rewrite the four record tests to require one building per tile and no refusal every frame. Agency: Manual districts still wait for the player. Room: buildings spread instead of stacking, and streets stay clear. Readability: every building is visible. Trade-off: towns fill more ground. Play check: leave a new town on automatic growth for a day and count separate buildings.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [TOWN-9] Town growth
- **Track:** C | **Wave:** 9 | **Status:** [PARTIAL] | **Depends On:** None
- **Resume when:** Scope covers registration, controls and projection. The inspector alone has no registered pressure display. Trace `DistrictBook` and `DevelopmentPressureBook` in settlement/district.rs through the HUD tray (hud/dock_shell.rs) and minimap_shell.rs mask. Independent switches allow comparison but can obscure streets. Verify each layer alone, combined and reset with the same district in view.
- **Subsystem Scope:** `src/strategic/settlement/growth.rs` | **Edit Scope:** `src/gui/construction_growth_inspector.rs`
- **Contract / Entry Points:** `src/strategic/settlement/growth.rs`, `src/gui/construction_growth_inspector.rs` → `pub fn growth_proposal_tick_system(district_book: Res<DistrictBook>, pressure_book: Res<DevelopmentPressureBook>, saturation_book: Res<MarketSaturationBook>, mut queue: ResMut<GrowthProposalQueue>)`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Expose independent Pr/Pc/Pi pressure toggles from existing district data. Confirm each layer and reset visually. See [the original growth plan](../../docs/archive/2026-11-repo-cleanup/src-dev/plan_organic_growth_exec_001_v1.md).
- **Evidence 2026-12-23 (batch):** In code: Homes, Shops, Industry and Clear switches show pressure per district on the minimap, the top-down map and the voxel view (`src/render/world_map_front_mesh.rs`). Left: a look in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 10

### [FB-9] Compare one order with district activity and exact totals
- **Track:** C | **Wave:** 10 | **Status:** [BLOCKED] | **Depends On:** FB-7, FB-8
- **Subsystem Scope:** `src/gui/hud/yard_card_section.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/yard_card_section.rs`, `src/presentation/truck_view.rs` → `pub fn truck_yard_lines(snap: &LogisticsOrdersSnapshot, depot: SiteId, fleet: &str) -> String`
- **Hard Constraints (Bevy 0.20):** Use comparable simulation ticks and seed. Do not count visible figures as simulation records. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare Studio and play at the same site. Follow one real load, dispatch and receipt amid other traffic at 1× and accelerated speed. Record site, order, time window, bay use, waiting trucks, stock, completed deliveries and frame cost. Compare motion on and off. Require identical simulation outcomes and legible cause and effect at close and district zoom. Flag missing controls or data as gaps.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib yard_section_systems_have_disjoint_queries
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel --seed 77 --charts logistics
```

### [PH-4] Step water per island
- **Track:** A | **Wave:** 10 | **Status:** [OPEN] | **Depends On:** PH-1
- **Decision (2026-12-17):** step_surface_water_system owns disjoint island stepping. Give each shared face one canonical key and one flux accumulator in step_kernel.rs. Limit transfer by both sides and available donor volume including pending debits. Apply equal and opposite totals once at synchronization before repartition. Check signed mass balance and seam oscillation against the uniform solver.
- **Subsystem Scope:** `src/systems/water/step_kernel.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/water/step_kernel.rs`, `src/systems/water/solver_tick.rs` → `fn wave_substeps(dx_m: f32, h_max_m: f32, dt_s: f32) -> u32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/systems/water/step_kernel.rs` per awake island in `src/systems/water/solver_tick.rs`. Bound face steps by both sides. Accumulate fine flux, apply once per coarse step. Require volume error below 1e-4 and no seam oscillation for one simulated hour between deep and shallow islands. Preserve DF-10 scores and lower full-reservoir solver time.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib water::step_kernel
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RL-4] Interlocking
- **Track:** A | **Wave:** 10 | **Status:** [PROPOSED] | **Depends On:** RL-3
- **Decision (2026-12-17):** Runtime RailBoard owns conflicting route reservations. Keep plan_joins topology-only. Acquire the whole conflict set or none before entry. Release only after the last occupied segment clears. Signals consume reservations. Verify opposing requests, cancellation before entry and tail clearance against existing claim/check_enter/release before adding any locks.
- **Subsystem Scope:** `src/construction/network_junction.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/network_junction.rs` → `fn plan_joins(existing: &[ExistingSpanRef], head: BuildSiteTile, tail: BuildSiteTile, new_class: NewLineClass) -> Vec<PlannedJoin>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-3 check route locks exclude conflicting moves until the tail clears. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib network_junction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [ROAD-MESH] Inspect road mesh v2
- **Track:** B | **Wave:** 10 | **Status:** [PARTIAL] | **Depends On:** None
- **Test (2026-12-17):** 11 mesh, four road profile and three bridge tests passed, including all three new geometry checks. No change to widths, grading or production mesh generation.
- **Review (2026-12-17):** Check emitted road vertices at a right-angle bend, both outer edges against a diagonal tee polygon and square seams at both approaches to a deck. Keeping the road width unchanged preserves space beside the junction. Pan along the approach at street zoom and check that a player can follow markings and shoulders through each transition.
- **Resume when:** Compatible stills or OPS-WATCH clearance allow a visual comparison of bends, tees, rail crossings and bridge transitions. Check a moving camera as well as fixed views.
- **Subsystem Scope:** `src/render/pixel_world/road_mesh.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/road_mesh.rs`, `src/construction/road_look.rs` → `fn joins(paths: &[PathLineRequest], xy: impl Fn(Vec3) -> Vec2) -> Joins`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check existing mitres and tee pads on bends. Capture continuous markings, shoulders, rail crossings and bridge transitions. Keep src/construction/road_look.rs widths authoritative and leave grading untouched.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_mesh::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [APS-S1] Review promotion gates
- **Track:** B | **Wave:** 10 | **Status:** [REVIEW] | **Depends On:** APS-V1
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/presentation/truck_view.rs`, `tools/mcp/art_pipeline_suite/vehicle_families_panel.py`, `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` → `fn point_on_route(route: &[Vec2], along_m: f32) -> Option<(Vec2, Vec2)>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The Families and Workspace shell exists. Refine job status, massing QC and the dashboard vehicle row in `tools/mcp/art_pipeline_suite/vehicle_families_panel.py` and `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` (both `def refresh(self) -> None`). Obtain designer sign-off. Check downstream truck placement in `src/presentation/truck_view.rs`. 2026-12-16: headless helpers cover family stage, job status, massing QC against grammar metres and a dashboard row. The Families tree shows kind, engine status and authored states. Open: designer sign-off on copy and layout.
- **Order (2026-12-24):** The checks move to the Vehicles page with STU-VEH-CHECKS. This card closes with that one.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib truck_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FEAT-11] Blocked hauls · S–M
- **Track:** C | **Wave:** 10 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/runbook_rounds.rs` | **Edit Scope:** `src/gui/hud`
- **Contract / Entry Points:** `src/strategic/runbook_rounds.rs`, `src/gui/hud/simulation_session.rs` → `fn reroute_recommended(route_congestion: f32, edge_damage: f32) -> bool`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Surface the blocking location from logistics and show reroute_recommended only when the existing predicate agrees. Compare a brief peak, persistent saturation and recovery using published queue and delivery figures. A shutdown can empty a queue without restoring service. Clear the prompt on confirmed recovery. Report unavailable data. See [control versus entropy](plan_program_sequence_v1.md#control-versus-entropy). 2026-12-17: `src/gui/hud/blocked_haul.rs` adds `BlockedHaulPrompt` (sole writer `track_blocked_haul_system`) and a narrow Logistics tray body system; the main tray system no longer writes that tab. Reads `LogisticsAiRuntime` (congestion, edge damage), `LogisticsDiagnostics` (newest `blocked_at` proof, else the most saturated edge, with its midpoint in metres) and delivered units from the order snapshot. Prompts only after `reroute_recommended` holds 30 sim s. Clears after 60 s false *and* new deliveries; a shutdown that empties orders shows "easing · no deliveries yet". No runtime shows "logistics data unavailable". `cargo test --lib -- blocked_haul context_tray runbook_rounds` 27/27 (8 new: peak, saturation with location, predicate gate, shutdown, recovery window, relapse, unavailable, base readout). Open: dam playcheck with the Logistics tab open; the edge id is not yet a place name; pan-to-location belongs to FEAT-13. Trade-off: a 30 s hold hides short jams to keep the tray quiet. Play check: block the dam road and the tab names the road within 30 s. 2026-12-17 dam playcheck (`--scene dam`, tick 9668, round `debug_runs/rounds/20261217_091236_debug_*`): new dump section `blocked_haul` shows `congestion` 1.0, `edge_damage` 0.0, predicate false, `prompts_shown` 0, no spot, while `road_flow` has `max_vc` 9.6 and `peak_vc` 11.4 on 32 edges. Gap (CHART GAP): `LogisticsAiRuntime.congestion_proxy` is the map mean of `1 - logistics_throughput` per cell (`src/strategic/sim.rs`), pegged at 1.0 here, not road load. `mean_edge_damage` reads 0 with no breach damage on roads. `LogisticsDiagnostics` has no `blocked_at` proof or saturated edge. Next round: feed the predicate from `RoadFlowBook` (worst edge v/c mapped to 0..1, `condition_mul` for damage) and take the spot from the busiest edge. 2026-12-17 round 2 (operator: "Switch to road load"): `worst_road` scores each road as `RoadFlowBook` v/c ÷ `VC_JAMMED` (2.0, so a jam alone never passes the predicate) plus `RoadConditionBook` damage. The spot is a `blocked_at` route proof, else the worst road, placed from its end tiles in metres. `LogisticsAiRuntime` is no longer read. Focused tests 30/30 (3 new: `worst_road_scales_load_so_a_jam_alone_never_recommends`, `damage_on_a_busy_road_tips_the_predicate`, `spot_position_comes_from_the_edge_end_tiles`). Dam playcheck `debug_runs/rounds/20261217_093421_debug_*` (tick 9758): `blocked_haul` phase `prompt`, `prompts_shown` 1, road 35 at 5040 m, 4160 m, congestion 0.08 + damage 1.00, tray line "HAULS BLOCKED · worst road 35 at 5040 m, 4160 m". The jammed but undamaged edge 48 (v/c 9.6) rightly did not prompt. Open: the tray itself not seen in a capture (no tab-open hook); 3203 units delivered elsewhere while the prompt held, so recovery is network-wide, not per road; road numbers are not place names.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: loads elsewhere no longer count as recovery, and the line keeps naming the blocked road. Left: a blocked road in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib runbook_rounds
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [PG-6] Verify transformer damage and district preview
- **Track:** A | **Wave:** 10 | **Status:** [PARTIAL] | **Depends On:** None
- **Decision (2026-12-17):** Route published pad heat through the existing damage owner once per elapsed simulation step before repair. Pause accrues zero. Hover compares immutable pre-cut and candidate reachability with the same graph and switch revision. Count each newly disconnected load once across alternate feeds. Group by load district, fall back to unnamed counts and discard on cancel.
- **Test:** Three node damage tests passed on 2026-12-17, covering blast radius, isolation and plant exclusion. Fire exposure and preview purity remain unverified.
- **Review (2026-12-17):** [Damage and preview contract](plan_power_grid_v2.md#pg-6-residual-architecture-review-2026-12-17-partial). The cut path discards copy after commit. Existing outage totals include prior failures. Preview only newly disconnected loads against an immutable snapshot before allowing the player to commit or cancel.
- **Resume when:** The fire owner confirms heat source, rate and step ordering or the district owner confirms a load-to-name mapping. Verify each branch separately before live comparison.
- **Subsystem Scope:** `src/construction/power_lines/node_damage.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/power_lines/node_damage.rs`, `src/construction/power_lines/cut_input.rs` → `pub fn knockout_preview_message(kind: PowerNodeKind, offline: u32) -> String`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Follow plan_power_grid_v2.md. Recheck transformer fire damage over time and show the affected district name in the knockout preview. Confirm preview leaves state unchanged.
- **Check 2026-12-24 (read against the code):** The outage count is worked out in `cut_input.rs` at the moment of the cut, so the player gets no warning before the click.
- **In review 2026-12-24 (patches read, not built):** A patch shows the loads that would newly lose power while the Demolish tool hovers a line or pad. Fire damage stays open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib node_damage
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 11

Attention, machinery, queues and presets

### [FB-10] Make a machine cycle readable on a working building
- **Track:** B | **Wave:** 11 | **Status:** [PROPOSED] | **Depends On:** FB-4, FB-7
- **Subsystem Scope:** `src/presentation/visual_asm.rs` | **Edit Scope:** `src/presentation`
- **Contract / Entry Points:** `src/presentation/visual_asm.rs`, `src/presentation/mod.rs` → `pub fn frame(&self) -> u8`
- **Hard Constraints (Bevy 0.20):** Follow FB-1 ownership. Read the operating state. Never advance production, invent workers or add a second phase clock. Keep asset changes in Studio.
- **Acceptance & Verification Gate:** Select one supported fan, hoist or conveyor. Show idle, work, interruption and restart alongside a stack and a loading truck. Confirm the motion matches actual work, stops on pause and leaves the loading bay readable. If no movable asset is available, record the missing anchor for Studio. Compare a single site with a busy district and verify unchanged simulation totals.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib phase_change_resets_age
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel --charts perf
```

### [PH-6] Apply field attention tiers
- **Track:** A | **Wave:** 11 | **Status:** [OPEN] | **Depends On:** PH-3, PH-4
- **Decision (2026-12-17):** build_sim_attention_frame publishes tiers only. Promote before incoming events, delay demotion through hysteresis and synchronize PH-4 faces first. Water reconstructs a common free surface over child beds with the parent volume. Fire preserves elapsed time and event order. Reject coarsening if a boundary cannot be reconciled. Check a moving focus against a full-rate reference.
- **Subsystem Scope:** `src/systems/sim_attention.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/sim_attention.rs` → `fn tier_for_chunk(&self, coord: IVec2) -> AttentionTier`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/systems/sim_attention.rs` for full-rate focus, distant 2×2 water and slower fire. Promote before incoming events, use hysteresis and PH-4 seams, and split volume by bed height on refinement. Move a far flood into focus alongside near fire. Require volume error below 1e-4, no visible ring and the plan’s p95 target.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_attention
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RL-5] Yard limits
- **Track:** B | **Wave:** 11 | **Status:** [PROPOSED] | **Depends On:** RL-4
- **Subsystem Scope:** `src/dev/sim_run_dump_rail.rs` | **Edit Scope:** `src/dev/sim_run_dump_rail.rs`
- **Contract / Entry Points:** `src/dev/sim_run_dump_rail.rs` → `fn sample(&mut self, tick: u64, sim: &LogisticsOrderSim, leg_m: &dyn Fn(SiteId, SiteId) -> Option<f32>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-4, measure platform queue and crane-limited transfer rate against yard capacity. Limit this slice to evidence. A new capacity model needs architecture review. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_series_tracks_trains
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [APS-S2] Refine the Studio workspace
- **Track:** B | **Wave:** 11 | **Status:** [REVIEW] | **Depends On:** APS-S1
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs`, `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` → `fn validate_vehicle_grammar(grammar: &VehicleGrammar) -> Result<(), String>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Expose tag vocabulary, generation history and promotion checks in `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py` (`VehicleWorkspacePanel`). Walk one rejected and one valid family through the UX rubric. Verify the consumer in `src/presentation/vehicle_grammar/validate.rs` sees only promoted content. 2026-12-16: the workspace shows artist tag vocabulary, generation history, ten promotion checks (Blocked, Promoted with gaps, Promoted) and game-read notes. Tests walk `civ_truck_01` to Promoted and `mbt_01` to Blocked. Open: operator rubric walk. Blocked stand-ins remain in the engine catalog by design.
- **Order (2026-12-24):** The checks move to the Vehicles page with STU-VEH-CHECKS. This card closes with that one.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [RPC-3-001] Separate fallback raster responsibilities
- **Track:** B | **Wave:** 11 | **Status:** [CODE READY] | **Depends On:** None
- **Evidence:** Moved CPU minimap repaint selection and simulation-entry follow sync into the minimap module. Both functions match after import normalization. All seven fallback tests passed in the 2026-12-16 batch (34 total, zero failures).
- **Resume when:** OPS-WATCH clears live captures or a compatible post-refactor capture is available. Compare minimap follow on entry, GPU and CPU fallback output, and dirty-region refresh.
- **Subsystem Scope:** `src/render/tile_world_fallback.rs` | **Edit Scope:** `src/render`
- **Contract / Entry Points:** `src/render/tile_world_fallback.rs`, `src/render/tile_world_fallback_atlas.rs`, `src/render/tile_world_fallback_minimap.rs` → `pub fn resize_for_world(&mut self, tex_w: u32, tex_h: u32)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check remaining responsibilities beside `src/render/tile_world_fallback_atlas.rs` and `src/render/tile_world_fallback_minimap.rs`. Move only cohesive helpers. Preserve dirty-region budget and minimap parity. RPC-3-003 is closed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib tile_world_fallback::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 12

Terrain, rail and vehicle tooling

### [WS-1] Make chunks authoritative
- **Track:** A | **Wave:** 12 | **Status:** [OPEN] | **Depends On:** PH-1
- **Decision (2026-12-17):** WorldGenParams still defaults to PerTileEntities. Choose chunk-backed storage once at world creation for both generation and play. Route readers by global cell and preserve the world extent. Keep compatibility conversion at import only. Compare representative field reads and entity counts at generation completion and play entry.
- **Progress (2026-12-23):** Worlds generated from the menu use chunk storage and get their chunks from `world_chunks.rs`. The `WorldGenParams` default and the map editor still use tile entities.
- **Subsystem Scope:** `src/terrain/world_map_scale.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/terrain/world_map_scale.rs`, `src/terrain/generation/world_generator_enhanced.rs` → `fn tiles_per_axis(self) -> u32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Retire play and generation use of `PerTileEntities` in `src/terrain/world_map_scale.rs` (`TerrainFieldStorage`, extent helper the listed function) and `src/terrain/generation/world_generator_enhanced.rs`. Migrate consumers that scan tile entities. Count zero such entities through generation and play at 1248².

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib world_map_scale
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene bigmap
```

### [WG-1] Break the grid in the terrain noise
- **Track:** B | **Wave:** 12 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/terrain/generation/world_generator_enhanced.rs` | **Edit Scope:** `src/terrain/generation`
- **Contract / Entry Points:** `src/terrain/generation/world_generator_enhanced.rs` → `fn build_world_noise_kernels`
- **Evidence (2026-12-23):** On the city map (seed 99001) one slope follows a grid line for 20 tiles, so its lake has a straight west shore and a square corner. The water follows the ground correctly.
- **Progress (2026-12-23):** The cause was a warp too weak and too broad to bend the shores. It is stronger now (`terrain_noise.rs`), and `shores_bend_instead_of_following_the_tile_grid` passes. The gate is not met: the longest straight lake shore is 11 to 21 tiles on seeds 7, 42, 77 and 1234 (320 and 512 tiles). Seed 99001 is not measured. Remaining: bend lake shores after the basins are filled.
- **Hard Constraints (Bevy 0.20):** Changes the ground of every seed. Needs the operator's approval. Re-pick the fixed scene seeds after it.
- **Acceptance & Verification Gate:** Rotate or warp the sample coordinates. No lake shore runs straight for more than 10 tiles on seeds 7, 42, 77, 1234 and 99001.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib terrain::generation
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene city --view voxel
```

### [RL-6] Train dynamics
- **Track:** B | **Wave:** 12 | **Status:** [PROPOSED] | **Depends On:** RL-5
- **Subsystem Scope:** `src/systems/navigation/rail_legs.rs` | **Edit Scope:** `src/systems/navigation`
- **Contract / Entry Points:** `src/systems/navigation/rail_legs.rs` → `fn plan_rail_legs_system(registry: Option<Res<LogisticsSiteRegistry>>, roads: TruckRoadNetwork, clock: Option<Res<SimStepClock>>, mut book: ResMut<SiteRailLegBook>, mut last: Local<Option<(u64, u64)>>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-5 compare braking, acceleration and gradient response for loaded and empty trains. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [RL-8] Look
- **Track:** B | **Wave:** 12 | **Status:** [PROPOSED] | **Depends On:** RL-2
- **Subsystem Scope:** `src/systems/navigation/rail_legs.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/systems/navigation/rail_legs.rs`, `src/render/pixel_world/road_mesh.rs` → `fn publish_rail_signal_frame_system(sim: Option<Res<crate::economy::logistics::orders::LogisticsOrderSimRes>>, book: Res<SiteRailLegBook>, mut frame: ResMut<crate::economy::logistics::rail_dispatch::RailSignalFrame>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-2 compare signal aspects, switches and spacing to frame snapshots in src/render/pixel_world/road_mesh.rs. Verify existing behavior first. Gate new code on rail plan adoption.
- **Evidence 2026-12-24 (batch):** No view draws rail signals or switches yet, so there is nothing to compare. A shared signal now shows the most restrictive aspect.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_mesh::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [U-6] Build the Blender vehicle module
- **Track:** B | **Wave:** 12 | **Status:** [PARTIAL] | **Depends On:** U-5
- **Subsystem Scope:** `src/presentation/vehicle_grammar/mod.rs` | **Edit Scope:** `tools/mcp`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/mod.rs`, `tools/mcp/python/rust_engine_mcp/server.py`, `tools/mcp/schemas/vehicle_grammar_v1.schema.json` → `fn load_vehicle_grammar_registry_system(mut res: ResMut<VehicleGrammarRegistryRes>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Add seeded `module_vehicle` through `tools/mcp/python/rust_engine_mcp/server.py` using `tools/mcp/schemas/vehicle_grammar_v1.schema.json`. Headless Blender was reported ready 12-01. Validate GLB bounds, materials and sockets before promotion. Verify matching ground contact and voxel fallback through `src/presentation/vehicle_grammar/mod.rs`.
- **Evidence 2026-12-24 (batch):** In code: seeded `module_vehicle` for `mbt_01` and `civ_truck_01`. Left: the Blender run. The game does not load these models.
- **Run 2026-12-24 (`batch_1224g`, dam seed 77):** Blender built both models without an error. Nobody has looked at them; not promoted.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib required_sockets_present_on_all_families
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FEAT-9] Streetscape palettes · S–M
- **Track:** B | **Wave:** 12 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/palette_catalog.rs` | **Edit Scope:** `src/construction/procedural`
- **Contract / Entry Points:** `src/construction/procedural/palette_catalog.rs`, `src/construction/procedural/tile_variant_resolver.rs` → `pub fn init_palette_catalog_registry(mut commands: Commands)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check registry loading before wiring `__pal_` variants. Verify deterministic choices and missing-palette fallback.
- **Review (2026-12-17):** Construction registers the palette loader. All four clean_day__pal_ entries in `assets/staging/tiles/tile_rowhouse_victorian_production_v1/atlas_meta.json` share clean_day UVs [0, 0, 0.25, 0.25]. Both site and map callers use the base resolver. Keep fire and damage legible over street variety. Compare a fixed frontage before and after reload and during a fire.
- **Test (2026-12-17):** Palette catalog, tile resolver and active atlas filters passed. Two new tests cover stable reload, absent or empty palette keys, missing artwork, and preserving the fire frame with and without matching art.
- **Resume when:** Distinct atlas cells are available and the shared site and map wiring is approved. Pass the same stable lot choice to both paths without changing parcel geometry.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib palette_catalog
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [RAIL-SHOPS] Give shops and logistics their own rail slot; Ecology keeps land tools
- **Track:** B | **Wave:** 12 | **Status:** [IN CODE] | **Depends On:** CAT-2
- **Implementation 2026-12-22:** New slot *Shops and logistics* between Industry and Ecology, with a symbol and tooltip. It lists generic office and retail, then the declared `shops` and `logistics` categories. Ecology lists Firebreak and a land-tools note. The cycle key visits both. Full library run: 3426 passed, 17 ignored, 1 failed (`debug_runs/batch4_test.log`). The failure is `faction_colour_survives_on_the_shipped_sheets`, in uncommitted vehicle art work outside this change.
- **Design review 2026-12-22:** Agency: land tools no longer sit among buildings. Room: freight buildings are next to Industry, where players plan hauls. Readability: each slot word matches its list. Trade-off: the rail is one slot taller.
- **Resume when:** OPS-WATCH clears the play check. Also check label wrapping and the rail on a small screen.
- **Subsystem Scope:** `src/construction/build_strip.rs` | **Edit Scope:** `src/construction/build_strip.rs`, `src/gui/hud/build_rail.rs`, `src/gui/hud/sim_build_picker_sheet.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `src/gui/hud/sim_hud_copy.rs`, `src/gui/in_game_hud.rs`, `src/dev/sim_hud_copy_registry_v1.md`
- **Contract / Entry Points:** `src/construction/build_strip.rs`, `src/gui/hud/build_rail.rs` → `pub const fn label(self) -> &'static str`, `pub fn build_rail_slot_anchor_xy(slot: ToolContext, left_stack_collapsed: bool) -> bevy::prelude::Vec2`
- **Hard Constraints (Bevy 0.20):** Operator decision 2026-12-17 (closes the CAT-1 remainder): the rail slot titled *Ecology* (`PICKER_TITLE_SHAPES`, `BuildPickerCategory::Shapes`) opens Shops and Logistics, which is wrong. Split it: a new `ToolContext` slot **Shops and logistics** opens the `shops` and `logistics` library categories (declared placement from CAT-2); **Ecology** keeps Firebreak and becomes the home of land tools (future tree planting and earthworks such as digging and bulldozing; those are separate features, not this card). Bevy UI only; the picker reads declared categories, never names. Update the locked copy in `sim_hud_copy_registry_v1.md` in the same change. Keyboard cycling (`build_strip.rs` next/prev) includes the new slot. ≤ 8 params per system.
- **Acceptance & Verification Gate:** Every `ToolContext` match handles the new slot (about 12 sites; grep `ToolContext::Ecology`). The rail shows one more slot with its own symbol and tooltip; slot anchors stay in order. Ecology's picker lists Firebreak (and a note that land tools land here). Shops and logistics lists Retail and the `logistics.*` roles. Tests: `sim_hud_copy` rail labels; every category offers a pick (existing test); the rail warehouse is under the new slot, Firebreak under Ecology. Design review: player agency (land tools and buildings no longer mixed), room in the world (logistics yards and warehouses found where players plan freight), readability (slot word matches its contents). Play check: open both slots from the rail and place a warehouse and a firebreak.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_build_picker
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 13

Residency, species and street edges

### [WS-2] Page resident fields
- **Track:** A | **Wave:** 13 | **Status:** [OPEN] | **Depends On:** WS-1, PH-3
- **Decision (2026-12-17):** sync_chunk_residency_from_scheduler publishes membership. Field owners retain dirty data until durable acknowledgement for that revision. Pin in-flight edits, reject stale completions and evict clean pages only. Treat absent as pending. Measure field allocations separately and revisit one edited border from both sides.
- **Subsystem Scope:** `src/io/streaming/residency.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/io/streaming/residency.rs` → `fn chunk_window_coords(focus: IVec2, radius: i32) -> Vec<IVec2>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Build one residency authority around `src/io/streaming/residency.rs`. Page water, ground deltas, travel cost and terrain cache. Retain edits across eviction. At 3424² check memory follows the resident window and revisiting restores edits.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib streaming::residency
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [RL-7] Electrification
- **Track:** A | **Wave:** 13 | **Status:** [PROPOSED] | **Depends On:** RL-6, PG-20
- **Decision (2026-12-17):** Keep SiteRailLegBook topology separate. Traction requests reference the supplying grid attachment. The grid settles draw once per interval and train motion reads confirmed service from the completed solve. Unknown supply cannot imply electric traction. Test an isolated feeder and restoration with another island unaffected.
- **Subsystem Scope:** `src/systems/navigation/rail_legs.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/navigation/rail_legs.rs` → `fn plan_rail_legs_system(registry: Option<Res<LogisticsSiteRegistry>>, roads: TruckRoadNetwork, clock: Option<Res<SimStepClock>>, mut book: ResMut<SiteRailLegBook>, mut last: Local<Option<(u64, u64)>>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-6 and power adoption verify catenary load reaches the supplying island and loss of service affects electric trains. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rail_dispatch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [FEAT-14] Tree species · M
- **Decision (2026-12-17):** [FEAT-14 review](plan_astra_handoffs_v1.md) → SEED-REBIND. Terrain ecology should own species identity, fire owns the fuel mapping and extraction owns shape. Keep the mixer unchanged. A salt collision cannot prove fresh generation lost a seed. Compare the same global cells before and after load.
- **Baseline (12-17):** SEED-REBIND done. `vegetation_visual_extract::tests::seed_rebind_uses_authored_seed_each_time_and_restores_salt` (1 test): absent seed leaves the table alone; 77, 1234, 77 keep `authoring_seed` and restore the 77 salt. Gap: fresh stand generation and schedule order are not covered.
- **Resume when:** A recorded nonzero seed is available at fresh generation and reload. Check ID-to-fuel mapping headlessly before any migration.
- **Track:** A | **Wave:** 13 | **Status:** [PARTIAL] | **Depends On:** None
- **Test (2026-12-17):** Eight species and seven extraction tests passed. Fresh-map seed propagation and species-to-fuel mapping remain unverified.
- **Review (2026-12-17):** [Seed and fuel ownership](plan_tree_species_seed_v1.md). World seeds 0 and 6949403057 produce the same visual salt. This collision alone does not prove a fresh-world seed failure. Keep species identity upstream of rendering.
- **Subsystem Scope:** `src/render/vegetation_species.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/vegetation_species.rs`, `src/terrain/fire/fuel.rs` → `pub fn species_noise_seed(authoring: u32, world: u64) -> u32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Reproduce the seed defect first. Verify reproducible species and fuel mapping from shared simulation inputs without reading the renderer back.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vegetation_species
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [FEAT-18] Street furniture · M
- **Track:** B | **Wave:** 13 | **Status:** [PARTIAL] | **Depends On:** None
- **Implementation 2026-12-22:** `derive_street_furniture` in `src/construction/procedural/street_furniture.rs` with shared-edge dedupe and clear entrances, corners, junctions and open space; eight tests pass. Full library run 3382 passed, 0 failed, 17 ignored (`debug_runs/parallel_batch_test.log`). No production caller, so nothing shows in game.
- **Design review 2026-12-22:** Agency: automatic, no control. Room: vacant and open land stays bare. Readability: frontage and divisions read as edges. Trade-off: generous clearances leave short frontages bare. Play check after wiring: two abutting blocks show one fence line with doors and junctions clear.
- **Resume when:** The settlement owner scopes wiring in `src/strategic/settlement/block_street_visual.rs`, with lamp and tree models and a check against existing road lamps.
- **Subsystem Scope:** `src/construction/procedural/edge_adjacency.rs` | **Edit Scope:** `src/construction/procedural`
- **Contract / Entry Points:** `src/construction/procedural/edge_adjacency.rs`, `src/construction/procedural/palette_catalog.rs` → `fn check_footprint_adjacency(grid: &FootprintGrid) -> Vec<AdjacencyViolation>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check edge() availability against block footprints. Place fences, trees and lamps along eligible edges. Verify shared edges produce no duplicates. Preserve entrances, sightlines and deliberately open civic space from ROOM-1. Compare the street before and after furnishing.
- **Check 2026-12-24 (read against the code):** `derive_street_furniture` has no caller in the game; a separate fence and vent spawner runs. Wire it without drawing fences or lamps twice.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib edge_adjacency
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 14

Generation and shared fields

### [WS-3] Generate chunks lazily
- **Track:** A | **Wave:** 14 | **Status:** [OPEN] | **Depends On:** WS-2
- **Decision (2026-12-17):** dispatch_chunk_jobs must distinguish missing chunks from dirty existing chunks. Budget both. Key generation by world seed, generator version and global coordinate. Sample borders from the same coarse plan. Apply deltas before publishing. Compare hashes and edge cells after reversed generation order and eviction.
- **Subsystem Scope:** `src/terrain/generation/chunk_worldgen_scheduler.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/terrain/generation/chunk_worldgen_scheduler.rs` → `fn pop_job(&mut self) -> Option<ChunkGenJob>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/terrain/generation/chunk_worldgen_scheduler.rs` with a coarse river, road and settlement plan. Hash early and late generation of the same seeded chunk and check rivers and roads join across edges.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib chunk_worldgen_scheduler
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [RL-9] AI upgrades
- **Track:** B | **Wave:** 14 | **Status:** [PROPOSED] | **Depends On:** RL-7
- **Subsystem Scope:** `src/ai/faction/infrastructure.rs` | **Edit Scope:** `src/ai/faction`
- **Contract / Entry Points:** `src/ai/faction/infrastructure.rs` → `fn plan_infrastructure(v: &InfraView, t: &AiRoadTuning, rail_reach: f32, rail_min_tiles: f32) -> Option<InfraAction>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RL-7 check loops before double tracking and platform additions under persistent queue pressure. Verify owner billing. Verify existing behavior first. Gate new code on rail plan adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib rubble_first_then
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts rail
```

### [FEAT-5] Visibility display · M–L
- **Decision (2026-12-17):** [FEAT-5 review](plan_astra_handoffs_v1.md) → VEIL-ISOLATION. Visibility belongs to simulation per viewer, world and revision. Project it once for HUD markers and compositor. Visible implies explored. Unknown availability must not invent enemy positions or erase known terrain. Reject stale viewer revisions and isolate replay.
- **Baseline (12-17):** VEIL-ISOLATION done. `visual_domain_snapshots::tests::marker_refresh_*` (2 tests): with no sites or formations, marker refresh keeps empty `chunk_samples` empty and leaves seeded veil/EW samples unchanged. Gap: no live viewer-scoped visibility writer exists to test.
- **Resume when:** The simulation publishes viewer-scoped data. Verify both display paths across viewer changes and loss of sight.
- **Track:** A | **Wave:** 14 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/minimap_compositor/state.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/minimap_compositor/state.rs`, `src/gui/hud/minimap_markers.rs` → `pub fn minimap_terrain_source_bind(terrain: &Handle<Image>, bake_handle: Option<&Handle<Image>>) -> MinimapTerrainSourceBind`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use visible and explored data for tray flags once the owning simulation publishes it. Verify display transitions and absence of synthetic data.
- **Review (2026-12-17):** The operational snapshot publishes unit markers only. No live writer supplies chunk visibility. HUD ground and air markers bypass the heat layer. A tray preference cannot establish visibility.
- **Test (2026-12-17):** Minimap compositor tests passed. Visibility transitions and hidden marker suppression remain unverified.
- **Contract check:** Visible cells belong to explored territory. Disable unsupported controls when data is unavailable. Clear stale layers on viewer or world changes and isolate replay. Check unseen → visible → explored only → visible. Terrain memory should aid route choices without revealing hidden units through HUD markers.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap_compositor
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [FEAT-6] Contamination · M–L
- **Decision (2026-12-17):** [FEAT-6 review](plan_astra_handoffs_v1.md) → AIR-DRIFT. Keep airborne toxicity in AtmosphereClipmapStack L0. FieldFill injects sources, WindAdvect owns transport and washout, and AtmosphereFrame supplies the published value. Keep soil and water out. Do not add exposure to the existing fire proxy twice.
- **Baseline (12-17):** AIR-DRIFT done. `atmosphere::advect::tests::toxicity_pulse_zero_motion_preserved_and_drift_deterministic` (1 test): zero wind keeps the pulse; one-texel +X drift is identical across runs, moves the pulse downwind and leaves smoke at zero. Gap: the one-texel step relies on the constant in `clipmap_advect.rs`; no exposure or real-sim check.
- **Resume when:** Health and growth owners agree on exposure units and the replacement for the fire proxy.
- **Track:** A | **Wave:** 14 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/systems/atmosphere/update.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/atmosphere/update.rs`, `src/strategic/settlement/growth.rs` → `pub(crate) fn mean_f32_slice(values: &[f32]) -> f32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Identify the field owner before adding spread and decay. Verify health and growth readers and a read-only overlay agree over time.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib atmosphere::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 15

### [WS-4] Draw the overview
- **Track:** A | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** WS-3
- **Decision (2026-12-17):** Publish one revisioned overview from world generation plus committed dirty reductions. Far terrain, strategic AI and minimap read the same global bounds. sync_minimap_gpu_image_node_system remains display only. Keep last complete data until replacement. Check unloaded corners and a changed crossing across all readers.
- **Subsystem Scope:** `src/gui/hud/minimap_window.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/hud/minimap_window.rs` → `fn minimap_image_transform(rotation: f32) -> UiTransform`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Publish coarse world data for far terrain, strategic AI and the minimap. Preserve `src/gui/hud/minimap_window.rs` as a consumer. Verify full 3424² coverage and matching far views while detail pages remain unloaded.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap_window
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [WS-5] Save chunk deltas
- **Track:** A | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** WS-2
- **Decision (2026-12-17):** build_incremental_save_manifest should reference versioned overview and coordinate deltas bound to seed and generator revision. Publish the manifest after durable pages. Reject mismatched revisions before mutation. Retain legacy loading. Use load_chunk_body_for_coord to compare cold sparse and dense restores without materializing the world.
- **Subsystem Scope:** `src/io/save/pipeline.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/io/save/pipeline.rs` → `fn chunk_artifact_path(bundle_dir: &Path, chunk: IVec2) -> PathBuf`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Extend `src/io/save/pipeline.rs` to persist the overview and touched deltas. Page on demand after load. Compare a few edits with many at 3424², measure load time and verify revisited state. Save growth should follow edits.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib save::pipeline
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [WS-8] Scale atmosphere coverage
- **Track:** A | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** WS-2
- **Decision (2026-12-17):** AtmosphereClipmapStack owns coarse coverage and a moving fine window. Assign each region one transport owner per step. Restrict outgoing tracer mass before rebasing, preserve overlap and initialize newly covered cells from coarse values. Publish AtmosphereFrame only after reconciliation. Compare tracer totals and samples across focus jumps.
- **Subsystem Scope:** `src/substrate/atmosphere/mod.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/substrate/atmosphere/mod.rs` → `fn clipmap_l0_smoke_max(stack: &AtmosphereClipmapStack) -> f32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Extend `src/substrate/atmosphere/mod.rs` (`AtmosphereClipmapStack`, the listed function) with coarse world coverage and a moving fine level at max size. Existing 4096-tile coverage fits base and large. Verify continuity at both ends of 6240².

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib clipmap_levels_initialized
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [FEAT-15] Water utilities · L
- **Decision (2026-12-17):** [FEAT-15 review](plan_astra_handoffs_v1.md) → PIPE-ISOLATION. Keep water reachability separate from electricity. The utility owner should project committed pipes into a service result shared by activation and overlay. Missing topology means unavailable. A disconnected service cannot activate a plant.
- **Baseline (12-17):** PIPE-ISOLATION done. `utility::graph::tests::water_edge_does_not_change_power_reachability` (1 test): adding and removing a water link with no power line leaves power edges, voltages and nodes unchanged. Gap: committed water pipes have no representation yet.
- **Resume when:** Pipe authoring and the activation owner agree on service units and a disconnected/restored fixture.
- **Track:** A | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/infrastructure/utility/graph.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/infrastructure/utility/graph.rs`, `src/infrastructure/utility/activation_link.rs` → `pub fn node_position_for_key(key: &str, index: usize) -> Vec2`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Start with utility authoring and solver ownership. Test disconnected and restored service at the activation gate. Verify the tool and overlay agree.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib utility::graph
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [PAR-READY] Confirm engine ↔ Studio parity before Command Studio work
- **Track:** C | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** PAR-0, PAR-NUM, PAR-PKG
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs`, `src/render/pixel_world/studio_package.rs` → `pub fn seed_studio_plot_sites_system(`
- **Hard Constraints (Bevy 0.20):** Verification only. Fixes return to the owning SEI or PAR card.
- **Acceptance & Verification Gate:** One Studio comparison round on `--test studio`: every SEI feature row is **Reads**, no **Problem** rows, the PAR-0 map has no unowned Partly or Not-in-engine row, two revisions show distinct hashes, the Studio's tag numbers match the dump, and a limit changed only in the limits file moves the Studio verdict, the dump and the build menu together. Record the run ID. This card gates CSP-PRICE, CSP-LIVE, CSP-SAVE and CSP-RIGHTS.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 16

World consumers and power sample

### [WS-6] Page the terrain bake
- **Track:** A | **Wave:** 16 | **Status:** [OPEN] | **Depends On:** WS-4
- **Decision (2026-12-17):** Keep GPU pages render-only. Key slots by global coordinate and generation, reject stale uploads and use the coarse overview until complete. Include border samples from neighboring pages. build_static_water_grid must use page dimensions. Check bounded allocation and wet-depth continuity after repeated corner jumps.
- **Subsystem Scope:** `src/render/pixel_world/water_gpu.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/water_gpu.rs` → `fn texel_surface(t: SheetTexel, height_scale: f32) -> Option<f32>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Page the near-camera bake and GPU fire and water fields. Preserve surface sampling in `src/render/pixel_world/water_gpu.rs`. Record bounded GPU memory and clean far-corner stills at 6240². Add origin shifting only for measured jitter.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sheet_and_minimap_share_the_wet_depth
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [WS-7] Route across world regions
- **Track:** A | **Wave:** 16 | **Status:** [OPEN] | **Depends On:** WS-2, WS-4
- **Decision (2026-12-17):** Navigation owns portal costs by topology and terrain revision. Refine selected corridors through lazy OffroadSpeedField pages. Invalidate affected portals on edits. An unloaded region is pending, never a free crossing. Bound solve_whole_map fallback to the reference fixture. Compare blocked rivers and border fords with the full solver.
- **Subsystem Scope:** `src/systems/navigation/offroad_speed.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/navigation/offroad_speed.rs` → `fn ground_scar_speed_mul(delta_m: f32, t: &OffroadTuning) -> f32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Route logistics over chunk portals and refine locally using lazy `OffroadSpeedField` in `src/systems/navigation/offroad_speed.rs`. Time cross-world queries at 3424² and 6240². Require bounded work without whole-map rebuilds.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib offroad_speed
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [FEAT-16] Relations R2–R5 · L
- **Decision (2026-12-17):** [FEAT-16 review](plan_astra_handoffs_v1.md) → REL-DIRECTION. Retain R0 behavior for absent R1 permissions. Apply explicit restrictions directionally at logistics order acceptance for both human and AI orders. Check solver bypasses before claiming enforcement. Keep diplomacy and the R5 card separate.
- **Baseline (12-17):** REL-DIRECTION done. `relations::book::tests::directed_edge_change_*` (2 tests): one `set_relation` changes only that directed edge; reverse and third-party edges keep their values. Gap: no embargo or access channel exists to test.
- **Resume when:** The order owner maps all acceptance paths and confirms legacy R0 save behavior. Keep R5 under operator review.
- **Track:** A | **Wave:** 16 | **Status:** [OPEN] | **Depends On:** None
- **Split 2026-12-22:** R1 permissions and alliance levels go to TRADE-LEVELS, and payment terms to TRADE-DEALS ([trade and deals](plan_trade_deals_v1.md)). R2 to R5 stay here.
- **Subsystem Scope:** `src/strategic/relations/book.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/relations/book.rs`, `src/io/save/faction_relations_overlay.rs` → `pub fn relation(&self, from: u8, to: u8) -> DirectedRelation`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Preserve adopted R0 and its three-faction save round trip. Review R1 access, R2 events, R3 status, R4 diplomacy and R5 player card in plan_faction_relations_v1.md order. R5 requires operator review. Require a contract for changes to shared relation state and save compatibility.
- **Check 2026-12-24 (read against the code):** `set_relation` is called only at the start and by a load, so relations never change during play. The sour-relations path of TRADE-GATE cannot happen until something does.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib relations::book
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FEAT-17] Smoke ES-4 · M
- **Track:** B | **Wave:** 16 | **Status:** [PARTIAL] | **Depends On:** None
- **Review 2026-12-22:** Fixed stale rows: cleared fire and smoke now leave the projection graph, and smoke stats follow the smoke source. Two tests pass. Full library run 3382 passed, 0 failed, 17 ignored (`debug_runs/parallel_batch_test.log`). No pass draws columns: `smoke_volume.wgsl` is deferred and `smoke_column.wgsl` is a quarantined stub.
- **Resume when:** A contract card settles the column shaders and pass order against particles and heat shimmer (`plan_final_gpu_presentation_v1.md`, ES-4).
- **Subsystem Scope:** `src/render/extraction/smoke_visual_extract.rs` | **Edit Scope:** `src/render`
- **Contract / Entry Points:** `src/render/extraction/smoke_visual_extract.rs`, `src/systems/fire/chunk_smoke_field.rs` → `pub fn build_smoke_visual_extract(smoke: Res<SimChunkSmokeVisualExtract>, mut witness: ResMut<SmokeVisualBridgeStats>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use the existing GPU fire visual input for the column pass. Verify columns appear with active smoke and disappear on clear without duplicate extraction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib smoke_visual_extract
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [PG-SAMPLE] Make the sample grid playable
- **Decision (2026-12-17):** [PG-SAMPLE review](plan_astra_handoffs_v1.md) → GRID-TARGETS. Keep direct entity hydration in the fixture. Playable placement must use hookup_grid.rs and normal repair through tick_power_repair_queue_system. Identify targets by authored names across runs.
- **Baseline (12-17):** GRID-TARGETS done. `sample_grid_tests::sample_grid_every_strike_resolves_to_one_named_target` (1 test): every strike in `power_grid_sample_v1.ron` names exactly one plant, yard or load present in `strike()`'s sets. Fixture unchanged. No gap found.
- **Resume when:** A playable scenario is commissioned with normal commits and a named cut. Require loss and repair in that scenario.
- **Track:** A | **Wave:** 16 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/entities/production/power/sample_grid_tests.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/entities/production/power/sample_grid_tests.rs`, `assets/scenarios/tests/power_grid_sample_v1.ron`, `src/scenario/hookup_grid.rs`, `src/construction/power_lines/repair.rs` → `fn load_grid() -> SampleGrid`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The RON at `assets/scenarios/tests/power_grid_sample_v1.ron` is a test fixture. Route playable placement through `src/scenario/hookup_grid.rs` and normal restoration through `src/construction/power_lines/repair.rs`. Confirm loss and recovery in play. Dam is only a regression check until the playable scenario exists.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sample_grid_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 17

Scale gate and plan reviews

### [WS-9] Validate the 6240² map
- **Track:** C | **Wave:** 17 | **Status:** [OPEN] | **Depends On:** WS-3, WS-4, WS-5, WS-6, WS-7, WS-8
- **Subsystem Scope:** `src/engine/launch_args.rs` | **Edit Scope:** `src/engine/test_harness.rs`
- **Contract / Entry Points:** `src/engine/launch_args.rs`, `src/engine/test_harness.rs` → `pub const fn stress_map_tiles(self) -> Option<u32>`
- **Hard Constraints (Bevy 0.20):** Keep the change local. Consume published state only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Extend `src/engine/test_harness.rs` with a max-size fixture and check launch routing in `src/engine/launch_args.rs`. Existing bigmap and hugemap reach 1248² and 3424² only. Establish the 6240² scenario before max validation. Run multiple fronts, save/load and end-to-end camera travel against WS-0 memory, frame and load budgets.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stress_map_params_match_ws0_extents
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene hugemap
```

### [REV-WATER] Review water W3 and trees T1
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/systems/water/visual_frame.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/water/visual_frame.rs`, `src/render/vegetation_species.rs` → `pub fn publish_surface_water_visual_frame_system(field: Res<SurfaceWaterField>, mut frame: ResMut<SurfaceWaterVisualFrame>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Review a single water appearance and live trees visually. Keep both grades separate. Review plan_close_voxel_water_v1.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib water::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [REV-STAND] Recheck stand persistence
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** SAVE-8
- **Subsystem Scope:** `src/io/save/stand_overlay.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/stand_overlay.rs`, `src/io/save/pipeline.rs` → `pub fn apply_chunk_cell_stand(snapshot: &ChunkCellStandSnapshot, world: &mut World)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Recheck the old unsaved ChunkCellStand claim. Pipeline registers write and hydration. Confirm roundtrip_preserves_burnt_clock and a cold reload before updating status. Review plan_drone_subsystem_fit_v1.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stand_overlay
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-SENSORY] Review sensory feedback
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/visual_asm.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/presentation/visual_asm.rs`, `src/sim/effects/player_event_log.rs` → `pub fn tick_visual_action_age(time: Res<Time>, mut q: Query<&mut VisualActionState>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Audit audio, VisualActionState and visual effects separately. Follow [the five feedback cycles](plan_program_sequence_v1.md#increasing-feedback-cycles) from input through long-term recovery at 1× and accelerated speed. Compare FB-2 activity cues with production and actual deliveries. Recheck with audio muted and motion reduced. Record unavailable states as gaps.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib visual_asm
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-FRONT] Recheck front presentation
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/gui/front_controls.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/front_controls.rs`, `src/strategic/frontline.rs` → `fn tile_center(t: IVec2) -> Vec2`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Re-grade plan_front_combat_v1.md separately from [the contested-front proposal](plan_military_presentation_v1.md#reading-a-contested-front). Review saturation, current and stale reconnaissance, confirmed disabled versus unknown radar and jammer status, Hunter role identity and personnel movement acknowledgements. Check that hidden state never leaks through animation. Keep completed MP phases closed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib front_controls
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-DAMAGE] Review destruction and GPU presentation
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/construction/destruction.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/destruction.rs`, `src/render/extraction/sim_visual_extract.rs` → `pub fn leaves_wreckage(&self) -> bool`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Live visual review only. Record discrepancies between visible damage and the published state. Review plan_destruction_presentation_v1.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::destruction
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-IO] Resolve notation decisions
- **Track:** C | **Wave:** 17 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/io/save/wire_format.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/wire_format.rs`, `src/io/save/pipeline.rs` → `fn active_save_wire_format() -> SaveWireFormat`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator decides the outstanding call list. Keep notation changes pending that decision. Review plan_io_notation_upgrade_v1.md.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib wire_format
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [REV-WSS] Reassess legacy water plans
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/substrate/hydrology/background_tick.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/substrate/hydrology/background_tick.rs`, `src/systems/water/solver_tick.rs` → `pub fn hydrology_background_tick_system(base: Res<State<BaseState>>, mut registry: ResMut<WorldSubstrateRegistry>, mut tick: ResMut<HydrologyTickState>, mut round: Local<crate::systems::map_round::MapRound<ChunkKey>>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Likely obsolete. Compare plan_wss_hydro_runtime_exec_001_v1.md and plan_wss_active_chunk_001_v1.md with current owners before retiring either.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib hydrology::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [REV-PERF] Measure release frame time
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/render/probes/frame_perf.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/probes/frame_perf.rs`, `src/lib.rs` → `pub fn stamp_frame_wall_pre_egui(mut wall: ResMut<FrameWallClock>)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** One 60 s release visual run without RASTER_* overrides. Verify measured frame p95 < 33 ms. A timeout or absent measurement is inconclusive. Review plan_visual_perf_production_exec_001_v1.md. Keep the release gate separate from the S7 budget.
- **Related 2026-12-22:** Release bigmap p95 about 28-35 ms and dam p95 about 18-22 ms (see PERF-DAM). The `visual` scene this gate names was not run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_perf
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual --release --min-secs 60 --ticks 0
```

### [REV-ART] Audit June–September art runs
- **Track:** C | **Wave:** 17 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/tile_atlas_index.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/procedural/tile_atlas_index.rs`, `src/construction/procedural/load.rs` → `pub fn init_tile_atlas_registry(mut commands: Commands)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Inventory dated executions under plan_art_pipeline_suite_exec_v1.md and plan_designer_mcp_art_toolchain_exec_001_v1.md. Review once per execution. Engine checks only cover asset consumption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib tile_atlas_index
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 18

Proposals, operator checks and baseline

### [DR-7] Review the shared simulation boundary
- **Track:** A | **Wave:** 18 | **Status:** [PLANNING] | **Depends On:** DR-4
- **Decision (2026-12-17):** Keep catalog lookup separate from mission state. drone_missions.rs owns mission progression. Use a single resolution path per simulation event and compare existing aggregate accounting before retiring scalar reports. Verify one event cannot produce two outcome records. Catalog tests alone cannot demonstrate parity.
- **Subsystem Scope:** `src/combat/drone_missions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/drone_missions.rs`, `src/combat/air_vehicle_catalog.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn step_drone_missions_system(`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Document current producer and consumer ownership before opening a coding slice. Preserve the DR-7 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- air_vehicle_catalog:: drone_missions::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [LV-GRADE] Plan LV service and full-width slopes
- **Decision (2026-12-17):** [LV-GRADE review](plan_astra_handoffs_v1.md) → ROAD-UNITS. Reuse the service-drop planner and construction commit funnel. Apply the 500 m limit in world metres. Keep corridor grading responsible for the entire formation and side slopes. Never compensate for an unconfirmed scale error in display code.
- **Resume when:** The roads owner confirms the conversion trace and approves any corrections.
- **Track:** A | **Wave:** 18 | **Status:** [PLANNING] | **Depends On:** None
- **Evidence 2026-12-22 (ROAD-UNITS):** Units are correct; no scale fix is needed. Gaps: distance is straight-line rather than routed length, sources have no owner filter, and the shoulder is a fixed 1.5 m with no congestion input.
- **Subsystem Scope:** `src/construction/power_lines/service_drop.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/power_lines/service_drop.rs`, `src/construction/corridor_grading.rs` → `fn plan_service_drop(lo: Vec2, hi: Vec2, graph: &UtilityGraph) -> ServiceDropPlan`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Attach one roads card before new code. [Handoff](handoff/roads_lv_grading.md) records f431816a and existing src/construction/corridor_grading.rs. Verify nearest compatible LV within 500 m via owner commit, no MV shortcut. Reuse congestion evidence for shoulders, cut 1V:1.5H and fill 1V:2H.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib service_drop::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [SHIP] Review shipping, barges and ports
- **Decision (2026-12-17):** [SHIP review](plan_astra_handoffs_v1.md) → SHIP-BASE. Require adjacent navigable cells across coarse boundaries and separate entry and exit depths. A closed dam remains a barrier. Give the full-pool fixture an open bypass that dries at drawdown. Depth changes inside the band must not churn graph revisions.
- **Resume when:** The planner adopts plan_shipping_v1.md and issues SH-1. No port or barge implementation before connectivity proof.
- **Track:** A | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Evidence 2026-12-22 (SHIP-BASE):** Fixture table is in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md). Proposed for SH-1: open at 2.25 m, close below 1.75 m (1.5 m draft + 0.5 m clearance), closed inside the band at first build, 4-neighbour cells, channel 2 cells wide crossing a block boundary, graph only. Missing: waterway graph and book, ports, barges, dump section and chart.
- **Subsystem Scope:** `src/economy/logistics/intermodal.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/intermodal.rs` → `fn plan_intermodal_system(clock: Option<Res<SimStepClock>>, snapshot: Option<Res<LogisticsOrdersSnapshotRes>>, rail: Option<Res<SiteRailLegBook>>, mut book: ResMut<IntermodalBook>, mut requests: MessageWriter<LogisticsOrderRequest>, mut last: Local<u64>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Planner must adopt [shipping plan](plan_shipping_v1.md) and write SH-1 card before code. Existing rail adapter is a regression reference. Specify depth graph hysteresis, waterways dump and draft chart. Fixture connects reservoir and river at full pool then splits at drawdown before ports or barges.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib intermodal::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [D-7] Define rubble removal and repair billing
- **Track:** A | **Wave:** 18 | **Status:** [DEFERRED] | **Depends On:** None
- **Decision (2026-12-17):** Keep clearance and rebuilding as distinct construction jobs. Account for labour and materials by durable job ID. Missing bills block paid work. See the D-7 proposal in plan_voxel_damage_v2.md. No change to free world bridges before explicit adoption.
- **Subsystem Scope:** `src/construction/rubble.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/rubble.rs`, `src/dev/plan_voxel_damage_v2.md` → `pub fn rubble_heap_op(tiles: &[IVec2], height_m: f32, material: SiteMaterial) -> Option<GroundDeformOp>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Add a proposal to `src/dev/plan_voxel_damage_v2.md` covering labour, clearance and rebuild via construction. Include the residual free bridge repair when a works bill is absent. Require adoption before coding and prove one charge per job.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib destroyed_standing_site_heaps_rubble_once
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-PROMO-LIGHT] Verify supply-scaled window light in play
- **Track:** C | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** PG-17
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs`, `src/render/pixel_world/layers.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Promoted from [Studio review §7](../../docs/artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). Window strips scale with supply: served 1.0, short 0.35, shed or disconnected dark. Strips sit on surviving exterior faces. 2026-12-16: `power_lights::` passed 14/14 on the working tree. Still open: one night still at the overload stage showing served, short and shed buildings side by side. Record whether 35% reads as a shortage at play zoom. Studio tests pin the same 35% value. 2026-12-16 run (`debug_runs/rounds/20261216_215311_debug_*`): the frame-1800 still shows Day 1 00:09 under daylight, grid 85% and a substation offline with no load. It is before the dam operates (S4 at tick ~11,500) and shows no served, short and shed row. Retake later in the run at night. 2026-12-16 day/night captures (`debug_runs/captures/daynight/`): the visual day is 480 s of sim time, so night falls at 360 s + n × 480 s (frame ~900 at ×10 shows Day 1 00:06 dark, with road and house lamps lit at PWR 100%). For the overload still, pick a tick past S4 whose sim time mod 480 s is near 360 s. Day length is TIME-DAY.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
```

### [APS-PROMO-GRAM] Check grammar variety at play zoom
- **Track:** C | **Wave:** 18 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/assembly_snapshot.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/procedural/assembly_snapshot.rs` → `pub fn grammar_rule_chain_snapshot(result: &GrammarGenerateResult) -> AssemblyGrammarRuleChain`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The grammar set reports tier G4. Capture two districts and count the distinct rule chains, then note which differences a player can see at play zoom. Each visible difference stays. Each invisible one is a candidate for a stronger silhouette, roof or entrance cue. Record one promote or keep decision per rule in Studio review §7. 2026-12-16: `python -m rust_engine_mcp.cli grammar-variety` sweeps every archetype and district over 24 seeds. It reads the grid unit, floor height and footprint shapes from engine source. It finds 41 distinct rule chains over 120 buildings, and 23 of 24 massing pairs differ in footprint, size or height. Play extraction takes only the footprint from the grammar and resolves the roof from the style pack's base slot, so grammar roofs do not reach play. Only IndustrialWarehouse has catalog buildings. CivicBlock roof slots `roof_flat_parapet` and `roof_terrace` are not slots in `style_colonial` or `style_victorian`. CivicBlock `stepped_block` and `row_infill` match in metres and are a candidate in §7. District, facade, detail and age change only tags, weathering or materials. `test_grammar_variety.py` passes. Open: the two-district capture at play zoom.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::procedural::assembly_snapshot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-PROMO-SCALE] Keep vehicle sprites at grammar metres
- **Track:** C | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `src/presentation/vehicle_atlas.rs`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs`, `src/presentation/truck_view.rs` → `pub fn sprite_size_for_family(`
- **Hard Constraints (Bevy 0.20):** Presentation only. Test the existing sizing. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Promoted from [Studio review §7](../../docs/artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). The sprite is a square sized from the longest grammar side. Drawn length to width holds only if every cell is square, every sheet matches its grid and the 5–16 m clamp never rescales a catalog family. Per-facing art proportions stay with the studio's `vehicle_massing_qc`. 2026-12-16: `catalog_sprites_keep_grammar_metres` checks all eight catalog families and their sheets. `vehicle_atlas::` passes 3/3. Open: one play look at a bus beside a Ural truck.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TOWN-CIVIC] Carry civic grammar through town growth
- **Decision (2026-12-17):** [TOWN-CIVIC review](plan_astra_handoffs_v1.md) → CIVIC-FIT. Map colonial civic grammar to main_street_civic at the grammar boundary only. Keep roofs style-owned. Require a fitted civic footprint through the construction funnel. An unsupported civic lot should stay pending instead of silently shrinking to one housing tile.
- **Resume when:** The planner approves civic archetype and footprint support. Verify both edges in CIVIC-SCENE after that gate.
- **Track:** A | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/settlement/block_rollout.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/settlement/block_rollout.rs`, `src/strategic/settlement/execute.rs`, `src/construction/procedural/mod.rs` → `fn growth_proposal_for_lot(`
- **Hard Constraints (Bevy 0.20):** Design gate. Construction stays in its single execute funnel. Preview never mutates gameplay. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** From [Studio review §7](../../docs/artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game). Colonial block recipes place `CivicBlock` lots in district `colonial`, which the civic grammar does not define. Growth files them as `CivilHousing` with a 1×1 footprint. Define the recipe-to-grammar district mapping, the site archetype and footprint for civic lots, and a frontage rule: `row_infill` keeps the street wall and `stepped_block` steps back to a forecourt. Decide whether grammar roof slots reach play extraction or stay with the style pack. Trade-off and play check: a civic street reads as continuous frontage that opens into a square ([urban rooms](plan_town_growth_v1.md#urban-rooms)).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib block_rollout
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-VEH-SHEETS] Author loaded, night and military vehicle sheets
- **Track:** C | **Wave:** 18 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `assets/textures/vehicles`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs`, `assets/configs/vehicles/vehicle_atlas_catalog.ron`, `assets/configs/vehicles/vehicle_family_spec_v1.json` → `pub fn family_for_unit_kind(`
- **Hard Constraints (Bevy 0.20):** Art pipeline only: seeded batches, no AI-generated final art, designer sign-off before promotion. Catalog writes coordinate with U-5.
- **Acceptance & Verification Gate:** From Studio review §7 (simulation readability). Ural and bus gain loaded and night sheets. `mbt_01`, `ifv_01`, `spg_01`, `aa_01` and `recon_01` gain own art and drop their Ural stand-ins. Each sheet passes `vehicle_massing_qc` and `catalog_sprites_keep_grammar_metres`. Play check: a loaded and an empty Ural and a night convoy read differently at play zoom.
- **Evidence 2026-12-24 (batch):** Military families already have own sheets. Loaded and night drafts of the Ural and the bus are in `assets/staging/vehicle_sheets`; not promoted, they read as plain boxes. The installer overwrites the empty sheet with the loaded one.
- **Evidence 2026-12-24 (second batch):** The installer now keeps loaded and empty sheets apart. Left: `KINDS` has no Ural or bus, so installing those fails after the textures are copied; the operator decides on the drafts.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [SAVE-BURN-AGE] Keep tree burn ages across a restart
- **Track:** B | **Wave:** 18 | **Status:** [PROPOSED] | **Depends On:** None
- **Finding 2026-12-22 (from code, not reproduced):** `collect_stand_rows` saves `burnt_at` as an absolute sim time. Sim time restarts at zero after a restart and is not saved, so a stand that burnt an hour ago reloads with a burn time in the future.
- **Subsystem Scope:** `src/io/save/stand_overlay.rs` | **Edit Scope:** `src/io/save/`
- **Contract / Entry Points:** `src/io/save/stand_overlay.rs`, `src/systems/ecology/cell_stand.rs` → `pub fn capture_chunk_cell_stand(`
- **Hard Constraints (Bevy 0.20):** Save the age since the burn and rebuild the absolute time on load. Do not restore sim time: combat relaxation, bridge fire damage and the water solver cannot take a jump. Keep negative values as never burnt.
- **Acceptance & Verification Gate:** First reproduce it with a save at a late sim time loaded into a fresh app. Test: the stand keeps its age and regrowth stage after a restart and after loading an earlier save in the same session.
- **Evidence 2026-12-24:** In code: schema 2 saves the age, `NEVER_BURNT` marks an unburnt cell and the regrowth seed survives a restart. Three tests. Left: test run.
- **Evidence 2026-12-23:** Blocked, no code changed: a negative `burnt_at` means "never burnt", and regrowth noise is seeded from its bits (`src/systems/ecology/cell_stand.rs`). Needs a separate never-burnt marker, a seed that survives a restart, and `cell_stand.rs` and `fuel_break.rs` in scope.
- **Run 2026-12-24 (`batch_1224g`, dam seed 77):** The three tests pass in the full run (3,917 passed).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib io::save
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad --view voxel
```

### [TIME-DAY] One adjustable day clock for HUD, sun and lamps
- **Decision (2026-12-17):** [TIME-DAY review](plan_astra_handoffs_v1.md) → CLOCK-BOUNDARY. Use a versioned optional save overlay. Sim control owns time, tick, speed, day length and phase anchor. Apply a validated restore before AdvanceSimTick. Legacy absence uses fresh defaults. Reject malformed data atomically. Keep calendar durations independent.
- **Resume when:** The Options click-through is checked in play.
- **Track:** A | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** None
- **Evidence 2026-12-22 (CLOCK-BOUNDARY):** Audit done. Saves store no day clock, so a reload after restart gives Day 1 08:00. Only the save owner's approval of the overlay is left.
- **Subsystem Scope:** `src/gui/tactical/sim_map_rtt.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/tactical/sim_map_rtt.rs`, `src/render/pixel_world/camera.rs`, `src/gui/hud/ops_strip.rs`, `src/render/pixel_world/power_lights.rs`, `src/systems/ecology/cell_stand.rs`, `src/systems/sim_control.rs` → `pub fn sim_map_daylight_factor(clock: &crate::systems::sim_control::SimDayClock) -> f32`
- **Hard Constraints (Bevy 0.20):** Design gate. One sim-owned day clock; render and UI read it. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Found 2026-12-16. The sun, sky, tactical map and lamps cycle every 480 s of sim time (`SIM_MAP_DAY_CYCLE_MICROS`). The HUD clock (`format_sim_tick_line`) and ecology (`GAME_DAY_SECS`) use 86,400 s, so "Day 1 00:09" renders in daylight and about 180 visual days pass per clock day. Define one day-length resource, adjustable in options and scenarios, that drives the HUD clock, sun, sky, lamps and ecology. Choose a default that gives a good flow of day and night at play speeds. Trade-off and play check: the HUD reads night when windows light, and players can tune how often night returns. 2026-12-16 (operator request): one day now. `SIM_DAY_SECS` (86,400 s) and `sim_time_of_day` in `src/systems/sim_control.rs` drive the HUD clock (`sim_clock_secs`), `sim_sun_phase`/`sim_map_daylight_factor` (sun, sky, tactical map, lamps, vehicle lights) and ecology `GAME_DAY_SECS`. 00:00 is midnight, 12:00 noon, and a run opens at 08:00 (`SIM_DAY_START_SECS`). `day_cycle_tests::sun_follows_the_hud_clock` plus 17 related tests pass (18/18). Capture `debug_runs/captures/daynight/fixed_f900.png`: Day 1 08:06, low morning sun. Still open: day length is fixed at 24 h, so at ×10 one day takes 2.4 real hours. Add the adjustable day length (options and scenario) and choose a play default. 2026-12-16 (operator request), adjustable day: `SimControlState.day_length_secs` (default 7,200 s = 2 h sim, 12 real min at ×10; ladder 20 min, 1 h, 2 h, 6 h, 12 h, 24 h) is set by Options → Day length (`src/gui/options_day_length_ui.rs`) and the scenario step `SetDayLength { secs }` (60 s – 7 days). `SimDayClock` (sole writer `publish_sim_day_clock` in AdvanceSimTick) re-anchors on change so the time of day carries on. HUD clock, map clear, voxel sun/sky, power night and vehicle lights read it. Tests: `sun_follows_the_hud_clock_at_any_day_length`, `changing_day_length_keeps_the_time_of_day`, `day_length_steps_through_the_ladder_and_labels_read_plainly`; focused run 41/41. Capture `debug_runs/captures/daynight/daylen2h_f900.png`: Day 1 09:16, morning light. Open: Options section not clicked through in a capture; ecology durations stay on the 86,400 s calendar day (`SIM_DAY_SECS`); day length is not saved with the game. 2026-12-17: saving day length needs a save-schema change. `src/io/save/` stores no sim clock at all (no `SimTimeMicros`, `SimTick`, speed or day length), so a loaded game restarts the clock. Route one "sim clock in save" slice to A before adding the field.
- **Check 2026-12-24 (read against the code):** The clock overlay is in the save (`src/io/save/sim_clock_overlay.rs`). Left: the Options click-through.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib day_cycle_tests
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [APS-BUB-LOAD] Show the game's electrical load in the studio
- **Track:** C | **Wave:** 18 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/entities/production/power/ratings.rs` | **Edit Scope:** `tools/mcp/python`
- **Contract / Entry Points:** `src/entities/production/power/ratings.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `pub fn catalog_load_mw(power_consumption: f32) -> f32`
- **Hard Constraints (Bevy 0.20):** Studio reads engine data and never writes it. No engine edits. Load stays catalog `power_consumption` ÷ `consumption_units_per_mw`.
- **Acceptance & Verification Gate:** Bubbled up from Studio review §7: a transformer marker or utility tag does not create demand. A project can name its catalog row. `power_review` reports the game load in MW and its share of one transformer yard. It warns when markers suggest a load the game does not have. The export package carries the review. The brownout map follows the studio's single 35% value, which the tests compare with the engine's. 2026-12-16: `Study.catalog_id` and the Game row picker added (now in the Plan page Game checks). `power_review` reads `power_ratings.ron`, the catalog JSON and the grid-equipment roles from `utility_infrastructure_role.rs`. `abm_site_v1` reads 4.5 MW, or 45% of a 10 MVA yard. `test_study_plan.py` passes. `test_design_lab_walk.py` drives the real Tk Design lab: no row, then `abm_site_v1` at 4.5 MW and 45%, shown again in Review & export. Open: an artist using the panel.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_plan.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib entities::production::power::ratings::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [RD-LINE] Inspect the line tool
- **Track:** C | **Wave:** 18 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/construction/roads/input.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/roads/input.rs` → `fn update_road_path_preview_system(tool: Res<ActiveBuildTool>, keys: Res<ButtonInput<KeyCode>>, pick: ConstructionMapPick, snap: Res<RoadSnapSettings>, world: RoadPathWorld, mut placement: ResMut<ActiveRoadPlacement>, mut feedback: ResMut<ConstructionPathFeedback>, water: WaterTileProbe)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Park until human session. Exercise road and rail bends, snapping, cancellation and commit. Compare ghost and finished route. Confirm preview leaves gameplay unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib egr_armed_road_preview
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [VD-1] Capture the voxel damage sequence
- **Track:** C | **Wave:** 18 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/rubble.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/rubble.rs`, `src/dev/plan_voxel_damage_v2.md` → `fn tile_chunks(t: IVec2, loose_m: f32) -> Vec<Chunk>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Operator stills only. Compare damage, collapse, debris and ground treatment against `src/dev/plan_voxel_damage_v2.md`. Leave unseen stages parked.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib a_rubble_heap_gets_chunks_a_thin_spill_does_not
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PT-6] Inspect tile variants in play
- **Track:** C | **Wave:** 18 | **Status:** [OPERATOR] | **Depends On:** None
- **Subsystem Scope:** `src/gui/map_tile_atlas_stamp.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/map_tile_atlas_stamp.rs`, `src/dev/plan_procedural_building_tiles_production_v1.md` → `pub fn variant_key_for_site_phase(phase: SiteConstructionPhase) -> &'static str`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Record stamp transitions and missing atlas entries against `src/dev/plan_procedural_building_tiles_production_v1.md`. Check warehouse frames 5–8 only after the art blocker clears. Shopfront and bunker remain dropped.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib variant_key_switches_on_abandoned
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 19

Conditional work and deferrals

### [CIVIC-SCENE] Grow one civic street and square in a test scenario
- **Track:** C | **Wave:** 19 | **Status:** [PROPOSED] | **Depends On:** TOWN-CIVIC
- **Subsystem Scope:** `src/strategic/settlement/block_rollout.rs` | **Edit Scope:** `assets/scenarios/tests`
- **Contract / Entry Points:** `src/strategic/settlement/block_rollout.rs`, `assets/configs/settlement/block_recipes/low_density_res_v1.ron` → `pub fn release_staged_block_lot_proposals_system(`
- **Hard Constraints (Bevy 0.20):** Scenario data only. Consume the TOWN-CIVIC contract. No scenario-specific gameplay fixes.
- **Acceptance & Verification Gate:** Add a test scenario that rolls out one colonial block with civic lots beside a square. Capture at street and map zoom. Check that `row_infill` holds the street wall, `stepped_block` opens a forecourt and the civic entrances face the square. Record the ROOM-1 review in the ticket.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib block_rollout
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DR-5] Review degraded-link state presentation
- **Track:** A | **Wave:** 19 | **Status:** [PLANNING] | **Depends On:** DR-7
- **Decision (2026-12-17):** Keep link status in the mission snapshot. The catalog is static. No confirmed degraded-link transition was found in Fire Control. Display unavailable until the owner publishes state. Test known, degraded, recovered and missing states without inferring them from marker motion.
- **Subsystem Scope:** `src/combat/drone_missions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/drone_missions.rs`, `src/combat/air_vehicle_catalog.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn step_drone_missions_system(`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** List the available state labels and missing UI transitions. Preserve the DR-5 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- air_vehicle_catalog:: drone_missions::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-1] Map core type ownership
- **Track:** A | **Wave:** 19 | **Status:** [PROPOSED] | **Depends On:** None
- **Decision (2026-12-17):** Start with terrain/world_scale_contract.rs. Separate leaf math and IDs from world_map_scale.rs serialization. Allow explicit external dependencies only where required. Preserve exact type identity through pub use at former paths. Verify old and new imports accept the same value. Do not move the engine plugin into core.
- **Subsystem Scope:** `src/engine/engine_with_worldgen.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/engine/engine_with_worldgen.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Specify dependency-free types and the public re-export boundary. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [WH-V2] Complete burn frames
- **Track:** B | **Wave:** 19 | **Status:** [BLOCKED] | **Depends On:** None
- **Subsystem Scope:** `src/gui/map_tile_atlas_stamp.rs` | **Edit Scope:** `tools/mcp`
- **Contract / Entry Points:** `src/gui/map_tile_atlas_stamp.rs`, `tools/mcp/python/tests/test_warehouse_v2_full_spec.py` → `fn variant_key_for_site_phase(phase: SiteConstructionPhase) -> &'static str`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Node 22 was found during the audit. Check Blender and the bake dependencies. Supply Blender burn keyframes, pack the atlas and correct lookup and stamp selection. Check `tools/mcp/python/tests/test_warehouse_v2_full_spec.py` and `src/gui/map_tile_atlas_stamp.rs` (the listed function, `stamp_request_for_site`). Confirm each burn frame resolves and displays, including damaged and ruined states. Keep blocked until assets and runtime lookup both work. If runtime stamp logic needs edits, return a separate GUI ticket to the integrator.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib map_tile_atlas_stamp
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [J-3] Check service-drop junction reuse
- **Track:** C | **Wave:** 19 | **Status:** [DEFERRED] | **Depends On:** None
- **Subsystem Scope:** `src/construction/network_junction.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/network_junction.rs`, `src/construction/power_lines/service_drop.rs` → `fn plan_joins(existing: &[ExistingSpanRef], head: BuildSiteTile, tail: BuildSiteTile, new_class: NewLineClass) -> Vec<PlannedJoin>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Power owner checks existing src/construction/power_lines/service_drop.rs mid-span tee against split-link semantics, mismatch warning and isolated crossings. Keep adopted junction rows closed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib network_junction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [WARN-24] Warnings
- **Track:** A | **Wave:** 19 | **Status:** [DEFERRED] | **Depends On:** None
- **Hold (2026-12-17):** Keep round 3 closed. Require a named v5 domain and a fresh warning count before approving any signature churn.
- **Subsystem Scope:** `src/strategic/settlement/growth.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/settlement/growth.rs`, `src/lib.rs` → `pub fn growth_proposal_tick_system(district_book: Res<DistrictBook>, pressure_book: Res<DevelopmentPressureBook>, saturation_book: Res<MarketSaturationBook>, mut queue: ResMut<GrowthProposalQueue>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Round 3 CLOSED. No 15+ arity, TMA 302→259. Residual ≤14 deferred pending a v5 decision under plan_compile_warnings_v4.md. Run only for a reopened domain.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

### [EXEC-05] Keep attention consumers independently owned
- **Track:** C | **Wave:** 19 | **Status:** [LOCKED] | **Depends On:** None
- **Subsystem Scope:** `src/systems/sim_attention.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/systems/sim_attention.rs`, `src/dev/ref_books_index/adoption.tsv` → `pub fn tier_for_chunk(&self, coord: IVec2) -> AttentionTier`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The scaffold is sufficient. Keep the partial lock in `src/dev/ref_books_index/adoption.tsv`. Require a named consumer, a production caller and before/after cost before opening another attention task.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib tier_for_chunk_uses_chebyshev_rings
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DEFER-BOOKS] Review the nine reference-book triggers
- **Track:** C | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/render/stage6_virtualization.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/stage6_virtualization.rs`, `src/dev/ref_books_index/adoption.tsv`, `src/dev/plan_ref_books_defer_unlock_v1.md` → `pub fn chunk_in_residency_consumer_window(coord: IVec2, frame: &Stage6VirtualizationFrame) -> bool`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Use `src/dev/ref_books_index/adoption.tsv` and `src/dev/plan_ref_books_defer_unlock_v1.md`. Keep LEARN-02, TAC-10, RND-07, RND-06, TAC-14, ANIM-03, PHYS-11, DEC-09 and DES-03 deferred until each trigger and owner charter are recorded. The entry and commands here concern RND-07 only. Require a measured atlas bottleneck.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib intersect_visible_chunks_with_residency_window
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DEFER-RESTOCK] Revisit deferred production recipes only on demand
- **Track:** A | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Hold (2026-12-17):** Retain the P0–P6 registry and production owner. Reopen only for a named consumer missing an actual recipe. Require a material balance example.
- **Subsystem Scope:** `src/economy/supply_chain.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/supply_chain.rs`, `src/dev/plan_production_restock_spine_v1.md` → `pub fn insert_supply_chain_runtime_for_catalog(commands: &mut Commands, entity: Entity, catalog_id: &str, registry: &BuildingDefinitionRegistry)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Keep P0–P6 shipped in `src/dev/plan_production_restock_spine_v1.md`. Name a blocked consumer before adding recipe depth. On reopening, demonstrate registry lookup and one haul to consumption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib supply_chain_catalog_covers_concrete_and_aluminum_steps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [W5] Keep salinity separate from the water class
- **Track:** A | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Hold (2026-12-17):** Keep salinity outside water classification. Require a named consumer and an agreed persistence and conservation requirement before allocating another field.
- **Subsystem Scope:** `src/systems/water/salinity.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/water/salinity.rs`, `src/dev/plan_water_depth_truth_v1.md` → `pub fn at_world(&self, wx: i32, wz: i32) -> Option<f32>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Reopen `src/dev/plan_water_depth_truth_v1.md` only for an identified consumer. Specify field ownership, bounds and persistence. Test freshwater defaults and outside-map access.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib water_at_a_sim_time_is_the_same_at_any_frame_rate
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [GPU-TERRAIN] Revisit the tilemap adapter
- **Track:** A | **Wave:** 19 | **Status:** [BLOCKED] | **Depends On:** None
- **Hold (2026-12-17):** Retain the existing renderer until a compatible tilemap dependency is verified against this workspace. Require a small compile and extraction comparison before adopting an adapter.
- **Subsystem Scope:** `src/terrain/generation/chunk_worldgen_scheduler.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/terrain/generation/chunk_worldgen_scheduler.rs`, `src/dev/plan_gpu_terrain_production_exec_001_v1.md` → `pub fn queue_mission_hint_jobs(mut hints: ResMut<ChunkGenMissionChunkHints>, mut queue: ResMut<ChunkGenQueue>)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Wait for compatible upstream `bevy_ecs_tilemap` support per `src/dev/plan_gpu_terrain_production_exec_001_v1.md`. Verify compatibility against `Cargo.toml` before enabling anything. Prove unchanged chunk ownership and CPU fallback.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib queue_dedupes_same_coord
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [PH-RIGID] Assess deterministic rigid bodies only if requested
- **Track:** A | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Hold (2026-12-17):** Keep the existing simulation clock and contact owners. Require a concrete missing interaction and deterministic replay fixture before choosing a physics backend.
- **Subsystem Scope:** `src/systems/sim_control.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/sim_control.rs`, `src/dev/plan_physics_scale_v1.md` → `pub fn sim_step_due(clock: Option<Res<SimStepClock>>) -> bool`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Require an adopted body-contact use case per `src/dev/plan_physics_scale_v1.md`. Prove same-seed replay on the simulation clock with one writer before selecting a crate.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib fixed_sim_steps_split_sub_steps_and_fold_only_past_the_cap
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [DR-DEST-PVS] Retain the portal decision
- **Track:** C | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/instance_cull.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/instance_cull.rs` → `fn contains_point(self, p: Vec2) -> bool`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Open terrain lacks enclosed cells. Keep DX-2/3 culling in `src/render/pixel_world/instance_cull.rs`. No portal implementation is queued. The checks cover existing visibility.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::instance_cull
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [DR-DEST-HIZ] Hierarchical depth culling
- **Track:** B | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** DX-3
- **Subsystem Scope:** `src/render/pixel_world/measure.rs` | **Edit Scope:** `src/render/pixel_world/measure.rs`
- **Contract / Entry Points:** `src/render/pixel_world/measure.rs` → `fn note_remesh(&mut self, chunks: u32, ms: f32, pending_after: u32)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Revisit only if DX-1 measurement after DX-2/3 shows hill overdraw limits frames. Compare hill and open views using `src/render/pixel_world/measure.rs` plus GPU timings. Remesh counts alone cannot establish overdraw.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::instance_cull
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [DR-DEST-MESHSHADER] Mesh shaders
- **Track:** B | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** DX-3
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `src/render/pixel_world/layers.rs`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs` → `fn tree_chunk_key(row: &VegExtractRow, band: i32, field_rev: u64) -> u64`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Require Bevy pipeline cache and material support plus measured vertex saturation after DX-3. Keep the fallback in `src/render/pixel_world/layers.rs`. Compare GPU time and fallback stills before adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::layers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [DX-7] Per-unit damage volumes
- **Track:** A | **Wave:** 19 | **Status:** [PARKED] | **Depends On:** None
- **Hold (2026-12-17):** Leave damage on simulation aggregates. Require DX-6 and an adopted per-unit gameplay consequence before allocating volumes. Presentation bodies cannot determine hits.
- **Reopened as (2026-12-22):** the operator asked for damageable parts. VPART-HITS and VPART-EFFECTS build them. Hits from drawn shapes stay on hold here.
- **Subsystem Scope:** `src/presentation/formation_view.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/presentation/formation_view.rs` → `fn phase_for(f: &Formation) -> VisualActionPhase`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Require DX-6 and an adopted simulation requirement for per-unit damage volumes. Preserve the display boundary in `src/presentation/formation_view.rs`. Check that visual changes leave simulation counts unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib formation_view
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 20

Interchange and terrain boundaries

### [J-6] Review interchange geometry
- **Track:** B | **Wave:** 20 | **Status:** [DEFERRED] | **Depends On:** RD-9
- **Subsystem Scope:** `src/construction/network_junction.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/construction/network_junction.rs`, `src/render/pixel_world/road_mesh.rs` → `fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)>`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** After RD-9 scope motorway ramps and deck look in src/render/pixel_world/road_mesh.rs. Preserve separated crossings and verify only ramps connect.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib motorway_crossing_is_grade_separated
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
```

### [DR-8] Review selectable body presentation
- **Track:** C | **Wave:** 20 | **Status:** [PLANNING] | **Depends On:** DR-5
- **Subsystem Scope:** `src/gui/hud/context_tray.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/context_tray.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn on_tab_pressed(&mut self, tab: ContextTrayTab)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check labels, focus and dismissal in the existing picker. Preserve the DR-8 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib context_tray_tab_peek_then_expand
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-2] Define terrain dependencies
- **Track:** A | **Wave:** 20 | **Status:** [PROPOSED] | **Depends On:** CS-1
- **Decision (2026-12-17):** Terrain depends on core. Move app startup and preview integration out of world_generation_plugin.rs. Replace raster invalidation calls from stamp and dense cache with terrain-owned dirty data. Keep water/fire orchestration above generation. Verify generation runs without presentation imports or a window.
- **Subsystem Scope:** `src/terrain/world_map_scale.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/terrain/world_map_scale.rs`, `src/dev/plan_crate_split_v1.md` → `pub const fn tiles_per_axis(self) -> u32`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Prove terrain generation can remain independent of presentation. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib medium_small_map_extent
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 21

Presentation boundary review

### [DR-6] Review aircraft catalog integration
- **Track:** A | **Wave:** 21 | **Status:** [PLANNING] | **Depends On:** DR-8
- **Decision (2026-12-17):** The existing hypersonic_glide row does not prove the proposed glide_kit identifiers exist. Keep catalog IDs authoritative, validate references before use and mark missing entries unavailable in Fire Control. Record catalog and display gaps separately after DR-8.
- **Subsystem Scope:** `src/combat/air_vehicle_catalog.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/air_vehicle_catalog.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn get(&self, id: &str) -> Option<&AirVehicleDef>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Record missing catalog references and presentation gaps only. Preserve the DR-6 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib air_vehicle_catalog::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-3] Remove reverse presentation dependencies
- **Track:** A | **Wave:** 21 | **Status:** [PROPOSED] | **Depends On:** CS-2
- **Decision (2026-12-17):** Classify reverse edges in systems/sim_attention.rs, weather/overlay_bake.rs and construction/structural_cascade.rs by runtime, client-only and test use. Move display work to client and expose immutable simulation data. Preserve sync_view_manager_bridge as the sole camera writer before fire extraction. Verify headless equivalence.
- **Subsystem Scope:** `src/gui/view_authority.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/view_authority.rs`, `src/dev/plan_crate_split_v1.md` → `pub fn view(&self, id: ViewId) -> Option<&ViewInstance>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Inventory simulation imports from view code and define immutable projections. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap_follow_camera_never_suspect
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 22

Simulation boundary review

### [DR-9] Review AI score reporting
- **Track:** A | **Wave:** 22 | **Status:** [PLANNING] | **Depends On:** DR-6
- **Decision (2026-12-17):** Use faction slot and the existing explanation record from ai/faction/log.rs. Keep scoring in tools and report absent family or generation dimensions explicitly. Compare the dump against a known fixture with two factions. Do not reconstruct missing identity from aggregate totals.
- **Subsystem Scope:** `src/ai/faction/log.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/ai/faction/log.rs`, `src/combat/air_vehicle_catalog.rs`, `src/dev/plan_drone_families_v1.md` → `pub fn explain(&self) -> Vec<String>`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Check whether the existing report exposes a stable explanation and faction identity. Preserve the DR-9 scope in `src/dev/plan_drone_families_v1.md`. This is a planning review only. The command pair checks the existing integration.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- air_vehicle_catalog:: ai::faction::log::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CS-4] Define the engine_sim boundary
- **Track:** A | **Wave:** 22 | **Status:** [PROPOSED] | **Depends On:** CS-3
- **Decision (2026-12-17):** engine_sim depends only on core and terrain within the engine. Move domain plugins with their messages, initialization and set definitions. Keep cross-domain ordering in assembly. Snapshot EnginePlugin registration and startup dependencies before extraction. Compare minimal headless startup for duplicate writers and missing resources.
- **Subsystem Scope:** `src/engine/engine_with_worldgen.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/engine/engine_with_worldgen.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Map the simulation plugin and set ownership to an acyclic crate graph. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 23

Client boundary review

### [CS-5] Define the engine_client boundary
- **Track:** A | **Wave:** 23 | **Status:** [PROPOSED] | **Depends On:** CS-4
- **Decision (2026-12-17):** engine_client consumes sim, terrain and core. Keep binaries, saves and plugin composition in proc_A_dine01. Preserve the interleaved order in engine_with_worldgen.rs until explicit set edges prove equivalence. Check first-frame extraction, input isolation and startup with debug bridges disabled.
- **Subsystem Scope:** `src/engine/engine_with_worldgen.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/engine/engine_with_worldgen.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Show client registration above the simulation and preserve startup order. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 24

Harness migration review

### [CS-6] Map tests and tools
- **Track:** A | **Wave:** 24 | **Status:** [PROPOSED] | **Depends On:** CS-5
- **Decision (2026-12-17):** Keep reset_dam_flood_latches and integrated scenario harnesses in the runnable facade. Unit tests follow their owning modules. Preserve proc_A_dine01 package and dump paths used by tools/sim_review/playcheck.py and docs/TESTING.md. Compare test discovery and two successive resets before CS-7.
- **Subsystem Scope:** `src/engine/test_harness.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/engine/test_harness.rs`, `src/dev/plan_crate_split_v1.md` → `pub fn reset_dam_flood_latches(&mut self)`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. Identify one writer and readers before editing. No worker implementation. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** List which harnesses and tooling resolve through the new public paths. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_flood
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 25

Rebuild comparison

### [CS-7] Repeat the baseline
- **Track:** C | **Wave:** 25 | **Status:** [PROPOSED] | **Depends On:** CS-6
- **Subsystem Scope:** `src/engine/engine_with_worldgen.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/engine/engine_with_worldgen.rs`, `src/dev/plan_crate_split_v1.md` → `fn build(&self, app: &mut App)`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. Wait for the stated gate. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare the same edit and build profile with CS-0 and document costs. Planning only under `src/dev/plan_crate_split_v1.md`. Leave `Cargo.toml` untouched until adoption. Time the wrapped check with Measure-Command and record cache state and profile.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cli_playquad_maps_quadrant_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 26

Independent architecture follow-ups. Each card is a baseline check with no dependency on future feature code. The integrator records findings on the parent. Tests alone cannot close a parent.

### [CIVIC-FIT] Check frontage and civic footprint inputs
- **Track:** C | **Wave:** 26 | **Status:** [PARTIAL] | **Depends On:** None
- **Evidence 2026-12-22:** Gate not met. Staged lots never release, because every block already holds a site (`release_staged_block_lot_proposals_system`). A 1x1 default at the minimum corner lands on the rear tile for +X and +Z streets. No plaza opening is guaranteed. Entry edge, rotation, forecourt and civic footprint are not carried to `execute.rs`.
- **Approved 2026-12-22:** operator chose repair. In code: a block owns its whole cell, one free lot per district waits, and the lot keeps its place and depth. [Growth plan step 2](plan_ai_town_growth_v1.md#step-2-block-lots-civic-fit).
- **Resume when:** the test run passes and a live look shows a row on its street. The plaza opening and civic building stay with TOWN-CIVIC.
- **Plan 2026-12-22:** Repair is recommended over retirement: lots are the only growth that knows street frontage. Derive lot land from the block cell, offer one visible lot per district, build it after one game day under AutoAll, wait under Manual, and remove the release gate last. No save change.
- **Subsystem Scope:** `src/strategic/settlement/block_rollout.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/strategic/settlement/block_rollout.rs` → `fn lot_usage_for_archetype(name: &str) -> BuildingUsage`
- **Hard Constraints (Bevy 0.20):** Read only. Return evidence to the integrator. No production, schedule, asset or schema edits. No playcheck for this task. The command below belongs to TOWN-CIVIC after approval and gameplay changes.
- **Acceptance & Verification Gate:** Trace one row_infill and one stepped_block from growth_proposal_for_lot to src/strategic/settlement/execute.rs. Return a fixture table with available depth, entry edge, footprint and forecourt. Flag missing dimensions. Keep the row on the street and a walkable opening at the square. Report a nonzero focused test count and any gap to TOWN-CIVIC.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib block_rollout::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual
```

## Wave 27

Independent checks for existing behavior. These cards do not authorize parent implementation.

### [APS-STUDIO-PREVIEW] Preview damage, operating states and lights in the studio
- **Track:** C | **Wave:** 27 | **Status:** [CODE READY] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs`, `src/economy/facility_inputs.rs`, `tools/mcp/python/rust_engine_mcp/study_preview.py` → `pub fn building_light_state(connected: bool, supply: Option<(PowerState, f32)>) -> PowerLightState`
- **Hard Constraints (Bevy 0.20):** Studio reads engine states and never writes engine data. Preview state is never stored in a design. No engine edits.
- **Acceptance & Verification Gate:** Operator play notes 2026-12-17. (1) Damage preview reached only the plan: the shaded render ignored the stage and a small footprint could miss every hit. The render now mirrors `build_site`: broken 16 m tiles become jagged rubble (engine `broken_block_top`, `BROKEN_COLUMN_GONE_FRAC`), exposed inner walls scorch (studio cue), equipment and lights on broken tiles go. Another placement rolls the world tile seed. (2) Operating states reuse `PowerState`, `PowerLightState`, `VisualActionPhase` Idle/Work and `FacilityFlowState.output_full`: running, idle, paused, brownout, unpowered. Lights, red warning lamp (1.2 s blink), symbolic smoke and steam (FB-3 pending) and fans animate. Paused draws like idle, as in game. (3) Lighting step: plan with Roof lamp, Wall lamp, Floodlight, Beacon and Sign brushes, any number per design, per-light colour, Steady/Pulse/Blink, 0.1–5 Hz and irregularity. Lights export to `building_bays.json`; old Lamp features migrate to Roof lamps. (4) Game checks became Link to a game building, with plain wording and tooltips. Library import became Start from a game building. The dotted `….example` catalog row could not be linked (validation bug, fixed); power plants now show generation. (5) Use tags: see APS-TAG-SIM. Trade-off: a preview-state bar under every Building view keeps the work area visible while states change; nothing is saved. Play check: an artist steps a lit design through all five states and three damage stages and the result matches the game's lamp and rubble read. 2026-12-17: `test_study_preview.py` (9) and `test_design_lab_walk.py` (5) pass; screenshots in the session notes. Round 2 (operator notes 2026-12-17): (a) Damage gains **Strikes**: click the plan to place impacts from `warheads_v1.ron`; columns lose integrity by distance as in `carve_dam_columns` (linear falloff, 1.35 r spall rim, `ragged_unit` seed, two overhang-settle passes, `BLAST_SITE_COLLAPSE_HIT_FRAC` collapse gate, stage from `destructible_stage_from_integrity`). The four stages stay as the fire/flood fallback pattern. (b) Lights: Lighthouse type; Floodlight, Beacon and Lighthouse take aim 0–359° (0 = street side, clockwise from above), swivel Fixed/Sweep/Rotate, sweep arc 10–360° and 1–60 rpm, with a click-to-aim compass; exported as `aim_deg`/`swivel`/`sweep_arc_deg`/`turn_rpm`; eight-field lights upgrade on load. (c) **Game buildings** page (`game_buildings.py`, `rust_engine_mcp/game_catalog.py`): lists catalog rows, explains game building vs design vs link, edits the fields `BuildingDefinitionFile` reads, shows what `file_to_definition` derives (archetype, family, workers, build ticks, grid MW) and governance warnings, adds or duplicates rows, links the open design and saves after a confirm naming changed fields; other keys are kept. Finding: `storage_warehouse`, `freight_yard` and `rail_warehouse` supply-chain roles in three rows are not parsed by `IndustrialSupplyChainRole::from_json_role`, so the game ignores them. `test_game_buildings.py` (3) and 3 new `test_study_preview.py` tests pass; full tools suite 558 passed, same 2 HEAD failures.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_study_preview.py tools/mcp/python/tests/test_design_lab_walk.py tools/mcp/python/tests/test_study_damage.py tools/mcp/python/tests/test_game_buildings.py -q
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 28

Street lamps and Studio art requests

### [SL-LAMP] Street lamps follow road damage and stay previewable
- **Track:** B | **Wave:** 28 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/street_lamps.rs` | **Edit Scope:** `src/render/pixel_world/street_lamps.rs`, `src/render/pixel_world/power_lights.rs`, `src/render/pixel_world/roads.rs`, `src/gui/options_street_lights_ui.rs`, `src/gui/hud/road_info_card.rs`, `src/io/save/street_lamps_overlay.rs`, `tools/mcp/python/rust_engine_mcp/street_lamp_preview.py`
- **Contract / Entry Points:** `src/render/pixel_world/street_lamps.rs` → `pub fn fixture_for_lamp(` · `pub fn lamp_forced_dark(`
- **Hard Constraints (Bevy 0.20):** Lamps stay presentation fixtures. `publish_street_power_lights` stays the only `StreetPowerLights` writer. Preview never writes sim. No construction entities.
- **Acceptance & Verification Gate:** Plan [`plan_street_lamps_art_requests_v1.md`](plan_street_lamps_art_requests_v1.md). Washed-out or fallen stretches drop posts. Flooded stretches stay standing and dark. A rebuilt road keeps burnt-out posts until Relight. The road card strips, restores, restyles, sets night hours and relights one run. Save overlay keeps paint and residue. Studio Street lamps preview uses the same states. Play check: night dam flood, scoured valley road vs dry high road. Open: night capture. Operator notes 2026-12-17: road-card lamp buttons showed no hover and seemed dead; "Next lamp style" cycled blind. Now on the shared button kit (hover / pressed / disabled), disabled with a reason when the stretch has no lamp run, and "Lamp style…" opens a picker of drawn swatches (post height to scale, bulb colour, spacing) from `StreetLampStyleBook::ordered`. Open: in-game click check and the reported camera jump (no recentre path found in code).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib street_lamps
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lights::
powershell -NoProfile -File tools/heavy.ps1 python -m pytest tools/mcp/python/tests/test_street_lamp_preview.py -q
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [LOG-PRIO] Player delivery priority 1–15 per site, trucks shared on a curve
- **Track:** B | **Wave:** 28 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/snapshot.rs`, `src/economy/logistics/orders/tests.rs`, `src/gui/logistics_orders_panel.rs`, `src/gui/hud/site_priority_card_section.rs`, `src/gui/hud/context_tray.rs`, `src/gui/in_game_hud.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/model.rs` → `pub fn site_priority(&self, site: SiteId) -> u8` · `pub fn site_priority_share(priority: u8) -> u32`
- **Hard Constraints (Bevy 0.20):** The order sim stays the only writer (`site_priority`, saved with the sim, default 8 not stored). UI writes only `LogisticsOrderRequest`. At default priorities allocation equals an even spread.
- **Acceptance & Verification Gate:** Operator notes 2026-12-17: the Logistics and Build tray tabs are text strips; buildings need an easily edited priority and trucks should favour higher priority on a curve, not all-or-nothing. Done in code: with equal site priorities `allocate` keeps the old round-robin (one vehicle per order per round, rank order); with mixed priorities it is weighted-fair on recently sent vehicles, `(recent + 1) / share` (ties by rank), share = site curve (×1.15 a step, 100 at 8, 15 ≈ 7× 1), memory decays ×15/16 per send so trip length does not bias it. First try counted vehicles on the road: `game_loop_e2e` concrete chain stalled at 210 / 440 t (long hauls penalised), so it was replaced. Tests: spread 10 trucks (15 vs 4), single truck over 3000 ticks (high ≥ 2× low, low ≥ 1), clamp / default / unknown / remove, curve monotonic. Site card gets a 15-segment bar with − / +; the logistics window gets a Priorities tab (receiving sites, highest first, quick low / normal / high / top, expected truck share); the tray Logistics tab opens that window. Trade-off: weighted share instead of strict order keeps low sites supplied (agency without starvation); share % on the card keeps the outcome readable. Play check: two construction sites short of Cement, set one to 15 and one to 4, ten trucks: about 8 / 2 on the road. Open: Build tray tab still a text strip; in-game click-through not yet run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib logistics::orders
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib game_loop_e2e
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 29

Third path: engine ↔ Studio parity and early decisions ([parity plan](plan_engine_studio_parity_v1.md) · [Command Studio plan](plan_command_studio_v1.md))

### [GN-JAM] Define a simulated jammer for the SEAD loop
- **Track:** A | **Wave:** 29 | **Status:** [PROPOSED] | **Depends On:** None
- **Trace 12-18:** `air_defense/mod.rs` runs `publish_air_coverage_system` after the picture publisher and AdvanceSimTick. Only coverage.rs writes AirCoverageSnapshot. Consumers include picture.rs and gui/hud/air_defense_hud.rs. A change invisible to the site fingerprint and terrain epoch could leave stale coverage.
- **Decision (2026-12-19):** Simulation owns temporary effects with authored metric radius and expiry. Omit affected sites in publish_air_coverage_system and invalidate on membership change. Restore on the next due step after the last overlapping effect ends.
- **Resume when:** Trace REV-FRONT beyond air_defense_hud.rs and picture.rs. Verify surviving coverage, expiry and unknown versus confirmed disabled.
- **Subsystem Scope:** `src/combat/air_defense/coverage.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/combat/air_defense/coverage.rs` → `pub fn publish_air_coverage_system(`
- **Hard Constraints (Bevy 0.20):** Design gate. One writer for coverage. Presentation shows confirmed-disabled vs unknown, never hidden state.
- **Acceptance & Verification Gate:** Contract for jammer state (owner, range, effect on coverage, how it is disabled) so saturation → recon → hunter → advance is observable in play ([REV-FRONT](plan_military_presentation_v1.md#reading-a-contested-front)). Play check: disabling a jammer visibly reopens radar coverage on the overlay.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib air_defense::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 30

Third path: Command Studio single-player packages ([plan](plan_command_studio_v1.md#slices))

### [CSP-PRICE] Decide the derived cost of authored buildings
- **Track:** A | **Wave:** 30 | **Status:** [PROPOSED] | **Depends On:** PAR-READY
- **Decision needed:** Recommend a published formula from footprint, storeys, bay count and tag shares to build cost and build time, computed in `file_to_definition` and mirrored in the PAR-NUM fixture so the Studio shows the same number before export. Authored values never set cost. Sources: brief Q1, `building_definitions.rs`.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs` → `fn file_to_definition(`
- **Hard Constraints (Bevy 0.20):** Design gate. Economy owns cost. No second writer. Package data never enters the sim.
- **Acceptance & Verification Gate:** Record the formula, its owner and failure behaviour, and the fixture rows. Play check: two packages differing only in storeys show proportionate costs in the Studio and the build menu.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib building_definitions::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CSP-LIVE] Reload a Studio package when its revision changes
- **Track:** B | **Wave:** 30 | **Status:** [PROPOSED] | **Depends On:** PAR-READY
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `src/render/pixel_world/studio_package.rs`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs` → `pub(super) fn refresh_packages(`
- **Hard Constraints (Bevy 0.20):** Render-side only under SEI-0 and PAR-REV. `refresh_packages` stays the only `StudioPackageBook` writer. No sim writes. No parallel extraction.
- **Acceptance & Verification Gate:** While the game runs, a new revision is detected, its SHA-256 verified, and the book reloads it. A bad hash or invalid package logs once and keeps engine geometry. Test: revision change and bad-hash cases. Play check: promote a second revision during a `--test studio` run and see it replace the first without restart.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CSP-SAVE] Record Studio package revisions in saves
- **Track:** B | **Wave:** 30 | **Status:** [PROPOSED] | **Depends On:** PAR-READY
- **Subsystem Scope:** `src/io/save/manifest.rs` | **Edit Scope:** `src/io/save`
- **Contract / Entry Points:** `src/io/save/manifest.rs` → `pub fn build_save_world_manifest(`
- **Hard Constraints (Bevy 0.20):** One new RON overlay (`overlays/studio_packages.ron`) following the existing overlay pattern. Legacy saves load without it. No machine paths.
- **Acceptance & Verification Gate:** Revision pinning and recall moved to CSP-SAVE-REV (wave 9, 2026-12-17). Save records package id, SHA-256 and rights per placed Studio row beside the pinned revision, and owns pruning (PAR-REV rule 6). Load with a missing or mismatched package keeps the saved catalog snapshot for the sim and flags render fallback. Test: round trip plus missing-package load. Play check: save, delete the package, reload: engine geometry with a notice.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib io::save::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CSP-RIGHTS] Add provenance and rights to blueprint presets
- **Track:** B | **Wave:** 30 | **Status:** [PROPOSED] | **Depends On:** PAR-READY
- **Subsystem Scope:** `src/construction/blueprint_preset.rs` | **Edit Scope:** `src/construction/blueprint_preset.rs`
- **Contract / Entry Points:** `src/construction/blueprint_preset.rs` → `pub fn blueprint_preset_entry_from_pending(`
- **Hard Constraints (Bevy 0.20):** DTOs only; presets keep no placement authority. Placement stays in the construction funnel. `#[serde(default)]` on every new field.
- **Acceptance & Verification Gate:** `BlueprintPresetEntryR8` gains optional author, package hash and rights `{use, source, trade}`. Old presets load unchanged. Test: RON round trip old and new. Play check: import a preset with `use` only and place it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib blueprint_preset
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 31

Third path: build menu and trade contracts

### [CSP-MENU] Define a live build-menu entry for a new catalog revision
- **Track:** A | **Wave:** 31 | **Status:** [PROPOSED] | **Depends On:** CSP-LIVE, CSP-PRICE
- **Worker prep:** Trace the catalog load path (`load_building_definitions_from_dir`, `BuildingDefinitionRegistry` readers, build picker) and return the single writer, when a runtime revision could be read, and the smallest test, within 120 words.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs` → `pub fn load_building_definitions_from_dir(`
- **Hard Constraints (Bevy 0.20):** Design gate. One catalog writer; promote stays the file writer. Validation off-screen. Placement only through the construction funnel. Preview never mutates gameplay.
- **Acceptance & Verification Gate:** Contract for validating → available → rejected-with-reason menu states, the writer, schedule set and failure behaviour. Play check: export a workshop while the game runs; it appears as validating, then available with its derived cost.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib building_definitions::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CSP-TRADE] Make blueprints a transfer class between factions
- **Track:** A | **Wave:** 31 | **Status:** [PROPOSED] | **Depends On:** CSP-RIGHTS, FEAT-16
- **Worker prep:** Read relations R1 in `plan_faction_relations_v1.md` and `FactionRelationBook`; return where a blueprint transfer class and `Licensed { price_mul }` tariff would live and the smallest test, within 120 words.
- **Note 2026-12-22:** Blueprints become one kind of good in a deal ([trade and deals](plan_trade_deals_v1.md)). Decide only the rights they carry here.
- **Subsystem Scope:** `src/strategic/relations/book.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/relations/book.rs` → `pub fn set_relation(`
- **Hard Constraints (Bevy 0.20):** Design gate. Relations own transfer permissions; logistics enforces them. AI factions receive catalog items, never author packages.
- **Acceptance & Verification Gate:** Contract for blueprint transfer (gift, licensed sale, embargo), rights carried, tariff source and save slice. Play check: an ally with better relations delivers a blueprint at a lower price than a neutral faction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib relations::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CAT-7] Decide player-made building variants through Command Studio
- **Track:** A | **Wave:** 31 | **Status:** [PROPOSED] | **Depends On:** CAT-4, CSP-LIVE, CSP-RIGHTS
- **Decision needed:** Recommend a user library folder outside `assets/`, validated and quarantined by CSP-LIVE before a variant enters `BuildingLibrary`, with rights from CSP-RIGHTS and lineage from CAT-4. Sources: [plan](plan_building_catalog_v1.md#slices), brief §4.
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/building_definitions.rs` → `pub fn load_building_definitions_from_dir(dir: impl AsRef<Path>) -> BuildingDefinitionRegistry`
- **Hard Constraints (Bevy 0.20):** Design gate. Player content never changes a role's process. No machine paths.
- **Acceptance & Verification Gate:** Record where player variants live, how they are validated, how saves name them and what a missing one loads as. Smallest test: a user variant loads into the library and a save without it falls back to the base.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 32

Third path: requests and network (later)

### [CSP-REQ] Define in-match requests from a player to a faction
- **Track:** A | **Wave:** 32 | **Status:** [PROPOSED] | **Depends On:** CSP-TRADE
- **Worker prep:** Trace how faction AI turns goals into `AiOrder`s (`plan_orders`) and return where an incoming request would enter and be answered, within 120 words.
- **Note 2026-12-22:** A request and its answer use the offer record of TRADE-DEALS.
- **Subsystem Scope:** `src/ai/faction/orders.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/ai/faction/orders.rs` → `pub fn plan_orders(`
- **Hard Constraints (Bevy 0.20):** Design gate. Sim never reads UI; requests enter as a queue drained by the faction owner. No per-AI Studio instance.
- **Acceptance & Verification Gate:** Contract for request states asked → accepted → in production → delivered or refused with a reason, owner and save slice. Play check: ask an allied AI for a depot; see acceptance and delivery or a stated refusal.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CSP-NET] Decide the net layer and package sync
- **Track:** A | **Wave:** 32 | **Status:** [PARKED] | **Depends On:** PH-1, CS-4, CSP-MENU
- **Resume when:** PH-1 deterministic stepping and CS-4 `engine_sim` boundary are closed.
- **Subsystem Scope:** `src/io/save/wire_format.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/io/save/wire_format.rs` → `pub fn wrap_chunk_artifact_body(`
- **Hard Constraints (Bevy 0.20):** Decision only. No networking code before PH-1 and CS-4. Encryption only for unreleased content (brief C8).
- **Acceptance & Verification Gate:** Record lockstep vs server-authoritative, crate choice, chunked package transfer with SHA-256, server-held grants and lease locks per `(match, blueprint)`. Smallest test: two headless instances agree on a package hash and grant.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib wire_format
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 33

Ruins and rubble clearing

### [RUIN-1] Turn fully destroyed buildings into ruins that players clear with trucks
- **Track:** B | **Wave:** 33 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/construction/ruin.rs` | **Edit Scope:** `src/construction/ruin.rs`, `src/gui/hud/ruin_card.rs`, `src/render/pixel_world/ruin.rs`
- **Contract / Entry Points:** `src/construction/ruin.rs` → `pub fn spawn_ruins_from_destroyed_sites_system(`, `pub fn drive_ruin_clearing_system(`, `pub fn dump_rubble_at_sinks_system(`
- **Hard Constraints (Bevy 0.20):** A building (not a dam) that the demolish funnel removes with wreckage spawns one `Ruin` entity instead of a ground heap. Its rubble (t) is the concrete and steel built into it, or 20 t per tile without a bill. A ruin blocks transit only through `DebrisRouteBlockBook::ruins`, published from `RuinBook`. It is no logistics site until a player clears it. The Clear button sends `RuinClearRequest`. The ruin then becomes a `SiteRole::Ruin` site whose starting stock is its rubble. One one-off `Rubble` run goes to the owner's nearest depot, which tips the rubble on arrival. The ruin despawns when no rubble is on it or on a truck. Ruins and their clear orders persist in the destruction overlay.
- **Design trade-off:** Agency: the player decides which ruins to clear and when, and pays for it in truck time. A ruin left standing keeps a street closed. Room: an uncleared ruin closes its footprint to roads and units. Clearing it reopens the space. Readability: the card shows what the building was and the tonnes left. The voxel pile shrinks as trucks load. Alternative rejected: keeping the DW-2 ground heap, which water and road systems poll every frame, with no clear order or progress.
- **Acceptance & Verification Gate:** Unit and app tests cover the rubble bill, ruin spawn, gating of cancelled builds and dams, tile blocking and release, sink choice, the clear decision table, a real order-sim haul to despawn, depot tipping and the save round trip. **Play check:** blast a player building in PlayQuad and see a rubble pile that trucks route around. Click it and press Clear. Trucks haul it to the depot, the pile shrinks, and the tiles reopen when it is gone. Nothing is built on a ruin. `commit_construction_site_system` refuses a footprint covering one (`footprint_on_ruin`). The build ghost shows `footprint_on_ruin`, which the HUD reads as "A ruin stands here — click it and press Clear…". **Remaining:** no dedicated dump building exists (depots are the sink). The 2D map has no ruin marker.
- **Verification 12-18:** Wrapped `cargo test --lib -- ruin destruction_overlay rubble debris_block` passed 42 (including `a_cleared_ruin_is_hauled_to_the_depot_and_despawns` and `destruction_write_then_hydrate_round_trip_across_apps` with a ruin). The full lib suite passed 3137 with 8 failures, all in `fire_visual_extract` (missing `SiteOperatingFrame` in `tick_exhaust_particles`). They are unrelated to this change. No playcheck has been run yet. **Placement block (12-18):** the code and tests are written (`the_commit_funnel_builds_nothing_on_a_ruin`, `a_footprint_touching_a_ruin_is_refused`, `ruin_error_tells_the_player_to_clear_it`). All three passed in the 2026-12-22 full library run (`debug_runs/batch3_test.log`). Only the play check is left.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ruin
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad --view voxel
```

## Wave 34

Combat test stability. Fold into the combat and formation overhaul.

### [ART-PARITY-SPATIAL] Resolve typed reservation, topology and shared placement contract
- **Track:** A | **Wave:** 34 | **Status:** [PARTIAL] | **Depends On:** None
- **Decision (2026-12-22, adopted under P3/P4/P6; Astra):** DoorApproachBook retains by_site and one owner per tile with typed Hard, Soft, Connection {tie_id, service, facing} claims. Construction preflights and atomically replaces/releases; legacy/untyped/courtyards hard. Pure shared road verdict permits attachment only at matching outward vehicle endpoint; hard overlap and through-crossing reject even for self. Soft warnings require explicit consent bound to proposal and sorted owner/tile/claim set, rechecked before mutation; stale/missing consent rejects, AI cannot infer consent. Redevelopment explicit owner replacement. Planned connection never confers active service; actual compatible connectivity and capacity checked, radius legacy only. Smallest tests: conflicting owner rollback, endpoint vs crossing, self-courtyard, stale consent, planned vs active. Issued ART-SPATIAL-CLAIMS, ART-SPATIAL-ROADS, ART-SPATIAL-SERVICE. Resume when all pass and a Studio live capture verifies player/AI courtyard and attachment.
- **Resume when:** ART-SPATIAL-CLAIMS, ART-SPATIAL-ROADS and ART-SPATIAL-SERVICE pass; compatible Studio capture permitted. Decision adopted; no further architecture review without conflicting evidence.
- **Subsystem Scope:** `src/strategic/site/validation.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/site/validation.rs` → `pub fn validate_network_access_for_site(`
- **Hard Constraints (Bevy 0.20):** Read-only ownership trace; policies adopted 2026-12-19. No new shared schema, resource or schedule write until concrete choice resolved. Issue bounded child cards, not a duplicate owner.
- **Acceptance & Verification Gate:** Identify hard/soft/connection rules, preview/commit equivalence, legal redevelopment and planned vs active service; observe compatible road attachment and preserved courtyard across AI/player. Record owner/readers, invariant, failure behavior and smallest test. Only unresolved concrete choices go to decision routing; close only with required evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site::validation
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [ART-KIT-CONTRACT] Resolve equipment workspace, port and published kit lineage extensions
- **Track:** A | **Wave:** 34 | **Status:** [PARTIAL] | **Depends On:** None
- **Decision (2026-12-22, adopted under P5/P8; Astra):** equipment_variants.py owns paired RON/JSON publication; immutable published piece_id, studio_variant_of root, optional studio_predecessor_id immediate predecessor and explicit reassignment. In-place override only proven unused, unpublished draft; unknown usage or pair failure rejects. Extend shared EquipmentPortSpec (currently id/local_m only) with optional kind/facing, typed direction, resource ID, capacity per tick and clearance metres; preserve existing local axis convention and legacy defaults. ConnectorRow retains points/tier; optional ordered endpoint pins (instance_id, piece_id, port_id). Missing pins legacy visual only, stale/ambiguous/incompatible/unsnapped pins reject; never infer simulated flow. Smallest tests: old consumer unchanged on replacement, draft override/rollback, legacy/pinned roundtrip, reversed direction and stale ID rejected. Issued ART-KIT-LINEAGE, ART-KIT-PORTS, ART-KIT-PINS. Resume when all pass and integrated workspace/game preview verified.
- **Resume when:** ART-KIT-LINEAGE, ART-KIT-PORTS and ART-KIT-PINS pass and integrated workspace/game preview verified. Decision adopted; no further architecture review without conflicting evidence.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Read-only ownership trace; policies adopted 2026-12-19. No new shared schema, resource or schedule write until concrete choice resolved. Issue bounded child cards, not a duplicate owner.
- **Acceptance & Verification Gate:** Test old kit consumers unchanged after replacement, explicit unused-draft override, port compatibility and round-trip; no simulated flow inferred from visual run. Record owner/readers, invariant, failure behavior and smallest test. Only unresolved concrete choices go to decision routing; close only with required evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [ART-REFIT-CONTRACT] Resolve compatibility-aware equipment and site conversion boundaries
- **Track:** A | **Wave:** 34 | **Status:** [PLANNING] | **Depends On:** None
- **Worker prep:** Trace authoritative repair/equipment operations, site_upgrade, variant/profile lineage, persistence and role/footprint conversion readers. Propose separate transactions and compatibility checks without reopening pins.
- **Subsystem Scope:** `src/construction/site_upgrade.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/site_upgrade.rs` → `pub fn for_site(&self, site: Entity) -> Option<&SiteUpgradeWorks>`
- **Hard Constraints (Bevy 0.20):** Read-only ownership trace; policies adopted 2026-12-19. No new shared schema, resource or schedule write until concrete choice resolved. Issue bounded child cards, not a duplicate owner.
- **Acceptance & Verification Gate:** Same-profile look free, paid cross-profile refit, explicit compatible replacement, reject incompatible footprint/role in ordinary refit; preserve save pins and access space. Record owner/readers, invariant, failure behavior and smallest test. Only unresolved concrete choices go to decision routing; close only with required evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_upgrade
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 41

### [ROADLAB-R3] Verify physical disruption and route recovery
- **Track:** C | **Wave:** 41 | **Status:** [PARTIAL] | **Depends On:** ROADLAB-R1
- **Subsystem Scope:** `src/economy/logistics/orders/road_lab.rs` | **Edit Scope:** `src/economy/logistics/orders/road_lab/disruptions.rs`, `src/economy/logistics/orders/road_lab/motion.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/road_lab.rs` → `fn road_lab_batch()`
- **Hard Constraints (Bevy 0.20):** No production schedule changes; distinguish route cost closure, flood physics, observed position and rendering; record absent capabilities.
- **Acceptance & Verification Gate:** Closure, bypass, isolation and restoration; actual authoritative positions where supported; record already-on-edge policy, first divergence and missing capabilities. Player check: keep both approaches visible and review route, frontage and delivery consequences; live capture separate.
- **Evidence 2026-12-23:** In code: hold reasons are checked, and `road_lab_removed_occupied_road_isolates_then_bypasses` covers a road removed under trucks. Fixed: a replanned trip over the same path kept the old road ids. Open: live capture and City geometry.
- **Review:** Source trace: active road countdown at sim.rs:948 and finish_leg at 1200 do not require current reachability; trip_position_m in stuck_watchdog.rs:165 can project origin on route loss before watchdog correction. Ignored active-closure regression reproduced at tick 54, vehicle 1, 248.889 m jump (closure77; Cargo 101). Stable 16/64/256 projected motion and predeparture closure/repair tests passed; no impossible delivery observed before failure. Next: active-route decision and repair under ROADLAB-ACTIVE-ROUTE, then 16/64/256 authoritative vehicles on City geometry (not just the 7-node injected road fixture), full terrain/flood and player observation when allowed.
- **Verification 2026-12-21:** Sparse/dense 1,024-node, 1,954-edge, 128² tile injected lattice tests passed; 2,653/9,318 wall tiles, 16 additional cross-city route pairs, 16 loaded trucks held on cut and changed geometry; all observed on restored primary bridge, delivered 160 units, zero inbound/reserved. Each reporter 3 windows, 0 findings. This is representative injected geography, not generated 16k-node City, live vegetation/hydrology/physics or multi-yard fleets.
- **Evidence 2026-12-24 (late batch):** No fault found by reading. Left: `road_lab::motion` with `--include-ignored` (city and 256 trucks), and a watched recovery in play.
- **Evidence 2026-12-24 (repair batch):** `road_lab_scale_256_motion` failed on its time limit: 256 trucks leave 8 s apart and need about 2,230 ticks, the limit was 1,712. The limit now follows from the gate gap. Possible fault: the gate gap uses the speed of an empty first stretch, so trucks may leave 8 s apart instead of about 2 s.
- **Evidence 2026-12-24 (`batch_1224r` tests):** All 8 road_lab::motion tests pass, with the 256-truck case inside its new window.
- **In review 2026-12-24 (patches read, not built):** A patch stops an empty first stretch from slowing the depot gate (2 instead of 8 ticks between trucks).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 42

### [ROADLAB-ACTIVE-ROUTE] Preserve loaded truck continuity and delivery validity when the road route closes
- **Track:** A | **Wave:** 42 | **Status:** [PARTIAL] | **Depends On:** None
- **Pickup priority:** 2
- **Decision (2026-12-21):** Astra adopts navigation-published immutable road plans (Pending/Cut/Ready, version and geometry); order sim solely persists per-vehicle accepted route/cursor/confirmed pose and gates progression/arrival, never refund or reseat mid-leg on cut/pending/changed geometry. Same-site immediate, unmanaged headless models keep legacy clock. Identical reopened geometry resumes from cursor with current caps; changed geometry holds until navigation validates a suffix from exact pose (separate follow-up). Since TruckRoute lacks edge identity, conservative hold includes occupied edge. Planner marks hard-stale pairs before budget; planner before order step, waypoint sync after. Consumers read confirmed pose; pause/multiple due ticks and save/load preserve state. Await ROADLAB-ACTIVE-CORE, ROADLAB-ACTIVE-NAV, ROADLAB-ACTIVE-READ, ROADLAB-ACTIVE-VERIFY. No new cross-domain writer.
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/stuck_watchdog.rs` → `fn advance_vehicles(&mut self, travel: &dyn TravelModel)` · `fn finish_leg(&mut self, vid: VehicleId, travel: &dyn TravelModel)` · `pub fn trip_position_m(`
- **Hard Constraints (Bevy 0.20):** No new cross-domain writer without adopted contract. No route-closure special case in presentation or scenario; no duplicate stock claims. Existing closure and off-road alternatives must remain legal where supported.
- **Acceptance & Verification Gate:** At tick 54 vehicle 1 in hauling jumped 248.889 m from (320.889,200) to (72,200) when route revision 2 invalidated. Reproduce then eliminate with the ignored test; verify reachable bypass, cut, already-on-edge handling, recovery with stock and reservation conservation. Capture live DamFlood when OPS-WATCH allows. Show route change and waiting reason to player; preserve yard frontage and choice of bypass without committing automatically.
- **Review:** `debug_runs/sim_review/road_lab_scale/closure77/road_lab_scale.json`, Cargo exit 101. Projection discontinuity observed; impossible delivery was not observed before the first failure.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_active_closure_motion -- --ignored --nocapture
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [ROADLAB-ROUTE-PERF] Profile the route-search scaling slope against live route requests
- **Track:** C | **Wave:** 42 | **Status:** [PARTIAL] | **Depends On:** None
- **Pickup priority:** 4
- **Live 2026-12-22 (`dam77_turn`):** hard replans 1,222 against 5,679 in `dam77_home`, failed plans 7 against 2,117. Of 1,864 searches for held trucks, 1,518 were put off.
- **Subsystem Scope:** `src/economy/logistics/routes.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/routes.rs` → `pub(super) fn dijkstra_path_between_nodes(`
- **Hard Constraints (Bevy 0.20):** Read-only evidence; no cache lifecycle or shared route authority change without an adopted contract. Host route latency is not frame time; report route request frequency and existing revision/cache ownership separately.
- **Acceptance & Verification Gate:** Seed 77 graph p95 scales 4.23/38.48/252.24/700.75 ms for 2k/16k/100k/250k nodes (198/50/30/22 samples). Trace adjacency rebuild, edge-cost calls and search separately; compare representative DamFlood route sizes/request frequencies and hitch evidence before attributing frame stalls. Propose smallest bounded fix or explicit no-change result. Preserve closure correctness and deterministic outcomes.
- **Review 2026-12-21:** Source trace routes.rs:90-99,337-346 rebuilds sorted adjacency and mode-filtered ends for each query; 25 truck candidate pairs (50 when free-flow comparison also needed), planner budget 4 legs/frame. Existing dump 1797718509-s77-t11138: 62 transport/truck edges, 66 cached legs (63 reachable), 858 hard + 178 soft plans, 12 unreachable; not 16k+ graph. No per-frame solve timings/request count, cannot attribute DamFlood hitch. Request-local reuse ROADLAB-ROUTE-REUSE, live profiling held by OPS-WATCH.
- **Offline review 2026-12-21:** Existing graph reports confirm 4.2298/38.476/252.2369/700.7501 ms p95 at 2k/16k/100k/250k nodes (165.67x latency for 125x nodes; unequal sample counts). PreparedRouteGraph now builds incidence once per request (routes.rs:99), edge cost memoization is per Dijkstra search (routes.rs:152); truck/rail reuse already implemented and parity verified. Prior 1,104-edge benchmark 67.24 -> 50.27 ms for 64 queries + 0.205 ms prep. DamFlood 62 edges, 66 cached legs, 858 hard/178 soft plans are cumulative; no per-frame request/solve evidence. No additional cache change; resume matched probe/request timing after OPS-WATCH clearance.

- **Live evidence 2026-12-22 (`dam77_perf`, debug):** `plan_site_leg_routes_system` cost 6.24 ms per frame over 27,917 frames on 51 road edges, 43 cached legs. The graph is not the cost. Three triggers were: (1) any rubble or ruin change anywhere (3,177) re-planned every leg; (2) two trucks cut off by lost bridges lost their "no route" answer on every flood change (7,418), and a failed search covers the whole map; (3) the stuck-truck watchdog asked again every 60 steps for legs known to be cut (610 tries each). The share of each is not measured.
- **Fix 2026-12-22 (in code, tests not run yet):** Rubble is checked per route like floods (`BlockFlipLog`, `stamp_without_blocks`). A failed search from a held truck stands for 60 steps unless the roads change (`suffix::NoWay`); backing off a broken bridge is still decided at once. A cut leg keeps its back-off. Trade-off: a truck cut off by water or rubble may wait up to 60 steps after the way opens, and a truck on a detour may take up to 600 steps to return to a cleared road. Play check: clear rubble from a blocked road and watch the held truck leave within a minute. The dump now counts `suffix_searches` and `suffix_searches_skipped`.
```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_city_graph -- --ignored --nocapture
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [ROADLAB-ALLOC-PERF] Isolate the city order-clock throughput bottleneck
- **Track:** C | **Wave:** 42 | **Status:** [PARTIAL] | **Depends On:** None
- **Pickup priority:** 4
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs` → `fn allocate(&mut self, travel: &dyn TravelModel)`
- **Hard Constraints (Bevy 0.20):** Measure production allocate/step separately from Road Lab audit and serialization. Do not remove starvation/priority/stock invariants or use real-world frame claims from synthetic host clock. No new shared resource or scheduling authority without adopted contract.
- **Acceptance & Verification Gate:** City 77, 4,096 initial orders, 512 fleet, 4,119 peak concurrent. First 80 ticks took 37.47 host seconds, backlog peak 3,675; drain tick 445 and 30,000-tick run 101.224 s. Trace repeated order/vehicle scans and candidate selection, benchmark comparable Small vs City and count actual allocation and audit work; propose bounded fix and preserve deterministic outcomes. Region/Soak order tests remain deferred until headroom.
- **Review 2026-12-21:** sim.rs:1570-1584 min-by-key repeated scan O(N²+NS), City tick 1 ≥8,390,656 candidate key evaluations vs Small 32,896, excluding reinserts. Mixed fairness decay changes every key on assignment, so no naive heap. Audit and metrics scan retained rows; separate host timings in workload. ROADLAB-ALLOC-FAST targets only exhausted pool, preserving reason precedence and refilling.
- **Headroom 2026-12-21:** City 30k ticks 101.224→20.482 s, first 80 ticks 37.469→1.826 s, exact drain and latency controls preserved. Production 8.392 s, audit 10.443 s, metrics 1.639 s. This is sufficient measured headroom to attempt bounded Region opt-in; do not claim instrumented allocation comparison counts or frame speedup.
- **Scale result 2026-12-21:** Region 77/311/901 host 71.467/70.174/72.395 -> 6.322/6.107/6.145 s (11.30/11.49/11.78x), production 5.940/5.703/5.746 s, exact raw u64 fingerprints and all 8 non-host windows matched. Soak 77: 65,536 initial, 65,727 peak concurrent, 65,725 completed, 3 cancelled, drain 416, 36.423 s host / 34.929 s production / 1.232 s audit / 0.185 s metrics, 40.18 MiB peak, zero inbound/reserved, conservation pass. Evidence `debug_runs/sim_review/road_lab_scale/{region-rank-seed77,region-rank-seed311,region-rank-seed901,soak-orders-seed77}/`. Scale headroom satisfied; actual allocator-only comparison counts and live frame attribution remain unmeasured; no frame gain claim.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_city_orders -- --ignored --nocapture
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 45

### [ROADLAB-ACTIVE-READ] Consume confirmed active pose across watchdog and presentation
- **Track:** B | **Wave:** 45 | **Status:** [PARTIAL] | **Depends On:** ROADLAB-ACTIVE-CORE
- **Subsystem Scope:** `src/economy/logistics/orders/stuck_watchdog.rs` | **Edit Scope:** `src/economy/logistics/orders/stuck_watchdog.rs`, `src/economy/logistics/orders/vehicle_fire.rs`, `src/economy/logistics/orders/vehicle_blast.rs`, `src/economy/logistics/orders/snapshot.rs`, `src/presentation/truck_view.rs`, `src/gui/logistics_orders_overlay.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/stuck_watchdog.rs` → `pub fn trip_position_m(` · `pub fn truck_stuck_watchdog_system(`
- **Hard Constraints (Bevy 0.20):** Read confirmed pose and held state, no origin fallback for active managed route, suppress watchdog recall/reseat for held active trip, no UI authority. Preserve legacy unmanaged and rail paths.
- **Acceptance & Verification Gate:** Held pose remains visible and no false destination credit or source refund. ETA/status reflects hold. Validate original discontinuity in projected and rendered layers separately.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 47

### [PERF-WINDOWS] Record bounded sustained-frame and worst-stall windows
- **Track:** B | **Wave:** 47 | **Status:** [PARTIAL] | **Depends On:** None
- **Verification 2026-12-21:** Three frame_performance tests pass (warm-up, adjacent stalls, wrap/partial/reset), dashboard smoke reads old/new fields. Cap denominator corrected; matched probe overhead and complete stage attribution remain open.
- **Pickup priority:** 2
- **Verification 2026-12-22 (dashboard):** Opens with what failed, where, when and the replay command; readable at 390 and 1440 px; missing values say so. `test_score_dump.py` 5 passed; scores unchanged on three dumps. Not checked: keyboard focus, contrast, window tables. `--multi` and `--help` crash on a cp1252 console.
- **Subsystem Scope:** `src/render/probes/frame_hitch.rs` | **Edit Scope:** `src/render/probes/frame_hitch.rs`, `src/render/probes/frame_performance.rs`, `src/dev/sim_run_dump.rs`, `tools/sim_review/score_dump.py`
- **Contract / Entry Points:** `src/render/probes/frame_hitch.rs` → `pub fn detect_frame_hitches(`
- **Hard Constraints (Bevy 0.20):** No new schedule or per-frame disk writes. Bound 300-frame nonoverlapping windows and 30 preceding samples for worst stall; optional legacy fields, no inference of GPU time. Count total wall duration even when retained percentile samples cap; label overlapping scope coverage.
- **Acceptance & Verification Gate:** Pure sequence tests of warm-up, boundaries, cap, adjacent stalls, wraparound and resets; old JSON remains readable. Compare matched probe-on/off overhead only after OPS-WATCH clearance. No frame-rate gain claimed from instrumentation.
- **Evidence 2026-12-23:** In code: the frame window recorder is fed through `SimRunDumpState::record_frame`; Python tests pass. Open: overhead with the probe on and off, and stage attribution.
- **A/B preparation 2026-12-21:** `RUST_ENGINE_PERF_WINDOWS=0` disables only bounded window capture; default/on retains it. Detector, baseline frame samples, hitch counts and dumps remain in both. `perf.performance_windows_enabled` identifies run mode; dashboard distinguishes off/legacy/no snapshot. Queue after OPS-WATCH: same binary, scene dam, seed 77, voxel, camera/resolution, fixed warm-up, duration and tick range, alternate off/on/off/on; compare matched wall time per tick and frame p95 separately, retain workload/coverage. No live benchmark yet.
- **Verification 2026-12-21:** `performance_windows_default_on_and_explicit_off` passed all 3 full parallel library runs; Python dashboard disabled/enabled-without-snapshot/legacy smoke 3/3. Full library had unrelated CAT-2 failure, not a probe failure.
- **Verification 2026-12-22:** Explicit accepted/rejected samples, missing frame IDs, completed/evicted windows and valid phase coverage; old/new score smoke passed. Wrapped cargo test --lib frame_performance: 4 passed (perf_windows_coverage_20261222.log); CIM inaccessible, Node free-memory preflight used. Matched A/B and complete stage attribution still held; no improvement claim.

- **Fix 2026-12-22:** `score_dump.py --help` and `--multi` no longer crash on a cp1252 console; both ran under `PYTHONIOENCODING=cp1252`, 14 script tests pass.
- **Evidence 2026-12-23 (batch):** In code: the worst stall of a window records where the time went. Left: overhead with the probe on and off.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** Two tests pin `--help` and `--multi` on a cp1252 console. Left: cost of the probe on and off.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib frame_hitch::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [PG-20-EVIDENCE] Account for disconnected eligible demand and pending service
- **Track:** B | **Wave:** 47 | **Status:** [PARTIAL] | **Depends On:** None
- **Review 2026-12-21:** `PowerFlowBook.buildings` includes disconnected non-source states; island dispatch excludes them. Both denominators now exported, stable construction site ID, owner entity, phase, attachment nodes and service status included; pending and intentional idle explicitly null without authoritative evidence. Python tests 5/5; legacy table preserves five repeated/tick-ordered samples. Protection reads grouped within their single domain; two reporters now seven parameters each.
- **Scorer correction:** PG-20 uses eligible served share (strictly >0.8), not dispatch-only share; legacy P4 without eligible denominator skips, not passes. Six Python controls pass including 9/9 dispatch vs 9/26.5 eligible. The AI town's individual restoration still requires owner/site review; aggregate share alone cannot establish the terminal's service.
- **Rust verification:** actual reporter fixture 9/9 MW dispatch and 9/26.5 MW eligible, site 5 and owner identity, disconnected 17.5 MW and pending unknown; classifier and existing footprint attachment fixture pass (3 tests). No live PG-20 recovery or authoritative pending surface.
- **Pickup priority:** 1
- **Subsystem Scope:** `src/dev/sim_run_dump_power.rs` | **Edit Scope:** `src/dev/sim_run_dump_power.rs`, `tools/sim_review/power_town_table.py`
- **Contract / Entry Points:** `src/dev/sim_run_dump_power.rs` → `pub fn dump_power_section(`
- **Hard Constraints (Bevy 0.20):** Read-only domain snapshot; no change to attachment or flow authority. Join stable site identity to loads, include owner and demand even if no island; distinguish disconnected, shed, intentional idle and unknown. Pending age/rejection only if planner publishes it; no invented evidence.
- **Acceptance & Verification Gate:** Existing 9/9 MW dispatch can coexist with 17.5 MW disconnected operational AI terminal. Show both denominators, node/island/pending where known, and first unserved eligible site. Verify temporary trip and intentional idle; retain each stage in tick order. P4 recovery remains PG-20 gate.

- **Live evidence 2026-12-22 (`dam77_perf`):** Both denominators, the disconnected load and the first unserved site show in tick order through five stages: 9/9 MW dispatched against 9/26.5 MW eligible, 17.5 MW disconnected (site 1, no nodes, no island), unchanged from tick 929 to the end. The AI terminal was never connected. Pending age stays unknown. The run did not reach P4, so recovery is still open.
- **Evidence 2026-12-23 (batch):** In code: each power island records `isolated_by` (protection trip, open switch or unknown) and the town table shows it. Left: the live recovery on PG-20.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** 26.5 MW eligible: 9.0 served, 17.5 disconnected (the AI import terminal, whose plant is under construction).
- **Evidence 2026-12-24 (late batch):** In code: `pending_service` lists line works still waiting for material, and a load names the works that end at its own nodes. Drops waiting for a low-voltage source are not published yet. Left: a run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_run_dump_power::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
python tools/sim_review/power_town_table.py debug_runs/sim_run_dump.json
```

## Wave 48

### [ROADLAB-SUFFIX] Define authority for validated changed-route recovery from confirmed pose
- **Track:** A | **Wave:** 48 | **Status:** [PARTIAL] | **Depends On:** ROADLAB-ACTIVE-CORE, ROADLAB-ACTIVE-NAV
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/orders/sim.rs` → `pub fn plan_site_leg_routes_system(`
- **Decision (2026-12-21):** Gpt-6.3 Astra adopts exact-pose recovery. Navigation exclusively publishes immutable per-vehicle request results in the SiteLegRouteBook domain, separate from pair cache; RoutedTravel exposes lookup; only advance_road_vehicle accepts and writes cursor. Key vehicle, unique assignment/leg generation, phase, pair, accepted route revision, segment, exact offset and pose bits, hard network/wall/flood revisions and access identity. Return matching key, validated points/caps and per-segment provenance or typed hold reason. Persist directed edge identity/interval, authored connector identity or traversable off-road span. Prove occupied span and forward remainder to legal exit, every suffix segment and destination approach, exact metric origin. Closed occupied edge, ambiguous origin/provenance, unknown legacy pose, stale key, invalid access or no path hold without movement/refund. Deduplicate, cache failures until relevant revisions change, discard superseded results and flush transient results on load; share current planning budget fairly and preserve identical geometry fast path. Accepted suffix is independent of pair cache until invalidated. Preserve cargo, claims, delay and cumulative distance; reset only local segment/offset and derive local fraction for projection (never use cumulative fraction on suffix). Pause freezes progression. Player can inspect bypass/hold, close frontage and retain alternate corridors. No automatic relocation. Await ROADLAB-SUFFIX-PROVENANCE, ROADLAB-SUFFIX-PLAN, ROADLAB-SUFFIX-ADOPT, ROADLAB-SUFFIX-READ.
- **Hard Constraints (Bevy 0.20):** Do not loosen wall/flood/road closure validation, teleport, refund, change rail, or shift authority to rendering. No unconditional route acceptance on geometry overlap. Keep same-geometry resume fast. Respect player's ability to inspect bypass, close frontage and leave corridors open.
- **Acceptance & Verification Gate:** From exact mid-segment confirmed pose, a validated open suffix resumes without jump and preserves cargo/inbound/stock. Stale result, closed occupied segment, invalid connector or unavailable route hold. Test 16/64 managed trucks with distinct poses, pause and save/load. Player observes chosen bypass and held reason. Live proof still gated by OPS-WATCH.
- **Decision prep 2026-12-21:** `RoadTrip` is order-sim owned; `TruckRoute` stores points/caps only; planner pair book has network/wall/flood revisions. Recommend one bounded immutable per-vehicle suffix result keyed by active order/leg identity, pair, accepted revision, exact cursor (segment/offset/pose), and validated topology/wall/flood revisions. Reject stale keys, unknown legacy pose, unproven occupied edge/connector or closed segment; no movement/refund. Accept exact origin only, keep cargo/claims and distinguish cumulative driven metres from new suffix distance. Existing pair plans/caps remain fast path; no new authority until gate.
- **Verification 2026-12-21:** CORE/NAV scoped offline gates closed. Decision adopted; implementation and live proof pending.
- **Implementation 2026-12-22:** All scoped implementation paths landed. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim. Remaining focused edge cases and visual verification tracked in child cards; OPS-WATCH hold unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [ROADLAB-LEGACY-MIG] Represent unknown confirmed position in old managed mid-leg saves
- **Track:** A | **Wave:** 48 | **Status:** [PARTIAL] | **Depends On:** ROADLAB-ACTIVE-CORE
- **Subsystem Scope:** `src/economy/logistics/orders/model.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/persistence.rs`, `src/economy/logistics/orders/sim.rs` → `pub fn confirmed_pose_m(`
- **Decision (2026-12-21):** Gpt-6.3 Astra adopts explicit serde-defaulted UnknownLegacyHeld on Vehicle, mutually exclusive with validated RoadTrip; keep schema 1. Normalize on restore before publishing state: managed intersite pickup/haul with missing geometry and elapsed travel, including negative-distance sentinels, becomes unknown; unstarted legs await validated departure. Preserve unmanaged headless countdown, rail, same-site and exact valid cursors. Reject inconsistent cursor data atomically, not partial overlay. Order sim freezes unknown legs, assignment, cargo, reservations and ledger across reloads. Block cancellation that releases unknown pickup, recovery/watchdog, suffix, delivery and positional damage; do not fabricate coordinates from pair/fraction/site fallback. Readers expose unknown status, no position/progress, suppress stale proxies, markers, interpolation, heat and watchdog sampling. Player loses spatial tracking/capacity but sees vehicle/order/cargo/claims and can keep held or explicitly load verified earlier save through existing controls; no in-place reset/refund or recovery without historical evidence. Await ROADLAB-MIG-STATE and ROADLAB-MIG-UI.
- **Hard Constraints (Bevy 0.20):** Existing valid new saves round-trip exact cursor. Unknown old pose cannot cause phantom delivery, false positional damage/refund, or accidental reroute. Preserve headless legacy and same-site/rail behavior. No global schema change without migration tests.
- **Acceptance & Verification Gate:** Genuine old schema text missing trip field loads; held unknown position does not claim exact pose, or affect stock without an explicit recovery. New managed save holds exact pose across pending and resume. Player sees clear status and can make recovery decision.
- **Implementation 2026-12-22:** All scoped implementation paths landed. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim. Remaining focused edge cases and visual verification tracked in child cards; OPS-WATCH hold unchanged.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib managed_road
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 50

### [ROADLAB-MIG-UI] Expose legacy held status and explicit recovery choices
- **Track:** B | **Wave:** 50 | **Status:** [PARTIAL] | **Depends On:** ROADLAB-MIG-STATE
- **Subsystem Scope:** `src/gui/hud/vehicle_info_card.rs` | **Edit Scope:** `src/gui/hud/vehicle_info_card.rs`, `src/gui/logistics_orders_panel.rs`, `src/gui/logistics_orders_overlay.rs`, `src/economy/logistics/orders/snapshot.rs`
- **Contract / Entry Points:** `src/gui/hud/vehicle_info_card.rs` → `pub fn vehicle_card_lines(`
- **Hard Constraints (Bevy 0.20):** Use immutable snapshot; no new recovery mutation. Suppress unknown map dot; existing load controls only. Player may preserve held cargo and choose an earlier verified save.
- **Acceptance & Verification Gate:** Show Position unknown · legacy save plus order, cargo and claims, no invented ETA/map marker; verify keep held and existing load path, no hidden automatic cancel. Unit status and overlay tests; live visual check held.
- **Implementation 2026-12-21:** Vehicle card and fleet panel show unknown legacy hold, order/cargo/claims and existing verified earlier-save load choice. Overlay suppresses unknown dot. Tests pass first full run; live interaction remains unverified.
- **Verification 2026-12-22:** Card and overlay tests pass; player inspection and verified earlier-load interaction still require live clearance. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.
- **Evidence 2026-12-23 (batch):** In code: held trucks are listed first with one line on why. Left: Cancel is still offered on their orders; a live check.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib managed_road
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [ROADLAB-SUFFIX-PROVENANCE] Publish and persist route segment provenance for confirmed cursors
- **Track:** B | **Wave:** 50 | **Status:** [CODE READY] | **Depends On:** ROADLAB-MIG-STATE
- **Verification 2026-12-22 (gaps):** Old save without provenance holds on a changed route and resumes the original; authored connector repeating the occupied span holds; twin or reshaped edge is not substituted. Full library run 3382 passed, 0 failed, 17 ignored (`debug_runs/parallel_batch_test.log`). Remaining: live check only.
- **Verification 2026-12-22 (hold reason):** An ambiguous connector now reports `UnknownProvenance`; only a closed occupied span reports `BlockedOccupied`. Off-road ambiguity cannot arise, because each off-road span carries its endpoints. `debug_runs/batch3_test.log`: 3400 passed, 0 failed, 17 ignored.
- **Subsystem Scope:** `src/economy/logistics/routes.rs` | **Edit Scope:** `src/economy/logistics/routes.rs`, `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/orders/persistence.rs`, `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/tests.rs`, `src/systems/navigation/rail_legs.rs`, `src/economy/logistics/track_wear.rs`, `src/systems/navigation/road_vehicles_motion.rs`
- **Contract / Entry Points:** `src/economy/logistics/routes.rs` → `pub fn truck_road_route(`
- **Hard Constraints (Bevy 0.20):** Road route builder publishes directed edge identity/interval, authored connector identity or traversable off-road span; accept and persist alongside geometry through sole order cursor writer. No new authority, no change to rail/headless route semantics. Old confirmed routes without provenance may hold or reopen identical geometry but cannot qualify for changed suffix without proof.
- **Acceptance & Verification Gate:** Route builder tests preserve point/cap alignment and direction; valid/ambiguous edge, connector and off-road provenance, exact accepted cursor roundtrip, old provenance absent holds changed geometry; existing road tests green.
- **Implementation 2026-12-21:** `RoadSpan` records directed transport edge ID, endpoints, profile and control points; off-road and access spans carry endpoints and site/direction. `TruckRoute` aligns caps and provenance, accepted RoadTrip persists proof and local/cumulative distance. Rail/track-wear literal compatibility only; no behavior changes. Builder direction and save tests pass first full run.
- **Verification 2026-12-22:** Directed spans, cap alignment, accepted cursor RON and supercover/geometry tests pass. Explicit authored connector ambiguity and old provenanceless changed-route test still needed. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.
- **Check 2026-12-24 (read against the code):** Its dependency is in the done log. Left: a held and rerouted truck seen in a game.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 51

### [ROADLAB-SUFFIX-PLAN] Validate exact-pose suffixes under shared route planner budget
- **Track:** B | **Wave:** 51 | **Status:** [PARTIAL] | **Depends On:** ROADLAB-SUFFIX-PROVENANCE
- **Verification 2026-12-22 (gaps):** Added no-route hold and recovery, a cached closed span until a wall changes, authored-access invalidation, pause, and a 4-item planner budget per frame for the fleet. `debug_runs/batch3_test.log`: 3400 passed, 0 failed, 17 ignored. Remaining: city scale. Note: after an unreachable destination, recovery waits for the pair planner back-off (at least 120 steps).
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `src/systems/navigation/road_vehicles_motion.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/routes.rs`, `src/economy/logistics/orders/mod.rs`, `src/economy/logistics/orders/road_lab/motion.rs`, `src/systems/navigation/road_vehicles_motion/suffix.rs`, `src/economy/logistics/orders/suffix.rs`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs` → `pub fn plan_site_leg_routes_system(`
- **Hard Constraints (Bevy 0.20):** Planner is sole publisher of immutable vehicle results; key full active leg/phase/revision/segment/offset/pose plus hard and access identities. Validate occupied span, remainder, suffix and destination; no overlap heuristic, reverse snap or unverified connector. Deduplicate, discard stale, cache failure until relevant change, no save of transient results. Share bounded planner budget fairly with pair plans, keep identical route fast path.
- **Acceptance & Verification Gate:** 16/64 distinct poses, blocked occupied edge, invalid access, stale and superseded request, relevant hard revision, budget pressure, pause and no-path; assert exact metric origin and provenance/caps. Measure request count and per-frame budget, not FPS.
- **Implementation 2026-12-21:** New navigation helper validates occupied/full forward spans, exact connector path, off-road supercover and destination; immutable candidate or typed hold; round-robin four combined item budget, hard/access/restore invalidation. Extra directory write generation and closed identity detect equal-count replacement; pair plans also invalidated before budget after second code pass. Unit supercover/direction tests pass first full run. Distinct fleet fixture first failed on identical capped speeds; corrected setup and equal-count cut test pending second run.
- **Verification 2026-12-22:** Scheduled 16/64 distinct origins and hard topology replacement pass; occupied-cut control and conservative grid/direction checks pass. Explicit authored-access identity change, repeated failure invalidation and measured planner work/large-city scale remain gaps. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 52

### [ROADLAB-SUFFIX-ADOPT] Adopt validated suffix at exact confirmed cursor and preserve ledger
- **Track:** B | **Wave:** 52 | **Status:** [PARTIAL] | **Depends On:** ROADLAB-SUFFIX-PLAN
- **Verification 2026-12-22 (gaps):** Two reroutes in one leg with a reload between them keep exact pose, distance and ledger. Pause and four due ticks a frame match single ticks. `debug_runs/batch3_test.log`: 3400 passed, 0 failed, 17 ignored. Remaining: full-world performance.
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/travel.rs`, `src/economy/logistics/orders/persistence.rs`, `src/economy/logistics/orders/plugin.rs`, `src/economy/logistics/orders/tests.rs`, `src/economy/logistics/orders/mod.rs`, `src/economy/logistics/orders/suffix.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs` → `fn advance_road_vehicle(`
- **Hard Constraints (Bevy 0.20):** Only order sim accepts exact matching immutable result; no movement before validation, no re-seat/refund/double stock/inbound. Separate local cursor/length/fraction from accumulated metres, preserve delay/cargo/claims, invalidate result on leg/cursor/revision change, use a restore epoch published by the load owner so navigation rejects and clears transient results on load; the loader must not write the navigation book. Accepted suffix does not depend on unrelated pair cache.
- **Acceptance & Verification Gate:** Distinct mid-edge origins, repeated reroutes and accumulated distance; stale result, hard revision, unknown legacy and occupied cut stay held; same geometry fast path, pause/multiple due ticks, save/reload, exact delivery/ledger. Tests cover 16/64 distinct positions.
- **Implementation 2026-12-21:** TravelModel exposes exact matching keyed suffix result and generation/revision clearance; order owner alone applies it with exact metric origin, local cursor, cumulative metres, caps and proof; persists and holds without clearance on load. Synthetic stale-key/clearance, save/load and ledger test passed first full run. Repeated reroute and full-world performance remain open.
- **Verification 2026-12-22:** Both stale-key and missing-clearance holds, valid adoption, exact first pose, cumulative metres and RON reload/hold/resume ledger pass. Additional real planner repeated-reroute and pause/multiple due-tick evidence remains. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 53

### [ROADLAB-SUFFIX-READ] Expose confirmed suffix and hold reason; verify end-to-end recovery
- **Track:** B | **Wave:** 53 | **Status:** [PARTIAL] | **Depends On:** ROADLAB-SUFFIX-ADOPT
- **Verification 2026-12-22 (gaps):** Damage, watchdog and proxy readers see the adopted suffix pose. Largest displacement in one tick across two reroutes: 5.0 m, limit 10.0 m (`debug_runs/batch3_displacement.log`). `debug_runs/batch3_test.log`: 3400 passed, 0 failed, 17 ignored. Remaining: live visual and `truck_view` drawing. The vehicle card says "Awaiting validated continuation" during a back-off, which tells a player little.
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `src/systems/navigation/road_vehicles_motion.rs`, `src/presentation/truck_view.rs`, `src/gui/hud/vehicle_info_card.rs`, `src/economy/logistics/orders/snapshot.rs`, `src/economy/logistics/orders/stuck_watchdog.rs`, `src/economy/logistics/orders/vehicle_fire.rs`, `src/economy/logistics/orders/road_lab/motion.rs`, `src/gui/logistics_orders_panel.rs`, `src/gui/logistics_orders_overlay.rs`, `src/systems/navigation/road_vehicles_motion/suffix.rs`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs` → `pub fn sync_truck_motion_waypoints_system(`
- **Hard Constraints (Bevy 0.20):** Presentation and positional consumers read exact local pose and hold reason, never interpolate ahead or use cumulative fraction on suffix. No second writer or new dev panel. Respect frontage and player bypass choices. Live run only on OPS-WATCH clearance.
- **Acceptance & Verification Gate:** Scheduled closure/bypass from distinct origins, 16/64 trucks, unchanged stock/reservations, exact proxy and damage/watchdog position, pause/load, stale held; show bypass and hold reason to player; record largest displacement and bounded planner work. Live capture remains separate from offline proof.
- **Implementation 2026-12-21:** Existing proxy reads confirmed local fraction/pose; HUD shows bypass progress and typed hold reason. Scheduled occupied-cut hold, proxy continuity and 160 delivery control passed first full run. New 16/64 distinct fleet actual planner test corrected setup (first run failed equal capped speeds); second full run pending. Actual live visual inspection held.
- **Verification 2026-12-22:** Held proxy continuity control, exact-order motion bound, 16/64 trucks deliver all cargo with no inbound claims; card/overlay unit checks pass. Direct post-suffix proxy/positional damage and live visual check remain. Wrapped full Rust regression `debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 passed, 1 failed, 17 ignored; all road, migration, ledger and UI tests pass, including scheduled 16/64 distinct-origin recovery and equal-edge-count topology replacement. Only failure `strategic::site::voxel_occupation::tests::voxel_occupation_from_env_force_off`; isolated serial pair passed 2/2 (`road_suffix_voxel_env_isolated.log`), consistent with concurrent process-env mutation; not a green full-suite claim.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 54

### [ROAD-GAME-LAB] Drive hard road shapes in the real game and fix what breaks
- **Track:** B | **Wave:** 54 | **Status:** [PARTIAL] | **Depends On:** None
- **Live 2026-12-22 (`dam77_home`, 30 min debug):** Idle trucks drive home. All 32 tracked trucks end at the depot yard (276-280, 280-284); in `dam77_perf` they ended at the lost dam (300-304, 320). Deliveries equal (855), trucks lost to flood 6 against 8. **Open:** five oil trucks stand on the road with *No validated continuation* and replan for the rest of the run (two in `dam77_perf`). The bridge on the oil run is lost and the order still reads *active* with 6 trucks. Next: an empty truck on a cut leg gives up the job and drives home, a loaded one turns back if it can, and the order reads *no route* and takes no more trucks.
- **Fixed 2026-12-22 (`dam77_turn`, 30 min debug, same breach and 15 washed-out bridge sections):** A truck whose road is cut turns back after a failed new plan: empty it drives home, loaded it returns its load (not counted as delivered). End of run: 0 trucks held (5 before), 5 turned back, the oil order reads *no route* with no trucks. Test `a_truck_with_no_way_on_turns_back`; full library 3,534 pass. Trucks lost to flood 10 against 6. **Watch:** trucks 22 and 67 asked for a new route over 80 times each before the end.
- **Repeat 2026-12-23 (`dam77_stripe`, to tick 18,618):** 0 trucks held, 8 turned back, 6 lost to flood.
- **Subsystem Scope:** `src/scenario/road_lab_scene/mod.rs` | **Edit Scope:** `src/scenario/road_lab_scene`, `assets/scenarios/tests/road_lab.scenario.ron`, `tools/sim_review/road_lab_game.py`, `src/systems/navigation/road_vehicles_motion.rs`, `src/systems/navigation/road_vehicles_motion/suffix.rs`, `src/economy/logistics/orders/sim.rs`, `src/presentation/truck_view.rs`
- **Contract / Entry Points:** `src/scenario/road_lab_scene/mod.rs` → `pub fn road_lab_rise_m(`
- **Request (2026-12-22):** The user saw a truck stuck in the dam scene. The headless road tests use simple grids and miss this, so the complex test must run in the game.
- **Hard Constraints (Bevy 0.20):** Roads through the player's corridor tool, freight through ordinary orders. The scene never moves a truck. Drawing reads the confirmed position and never runs ahead of it.
- **Found before the first run:** (1) Ground closing behind or under a truck froze it for good. (2) Drawn trucks hopped once per sim step. (3) They drove on the centre line, through oncoming traffic. (4) Trucks loaded together drove inside each other. Fixes in code.
- **Junction pile-up (user, 2026-12-22, dam tile 296,236):** 12 of 32 tracked trucks within 40 m at step 608. Bridged road works unloaded at the line's first point, the junction, and trucks stopped in the lane.
- **User decisions (2026-12-22):** A drop-off is always off the road. Slowdown is dynamic, not a fixed road limit. In code, untested: each road works gets a cleared, drawn yard beside the road, gone when the road is supplied (`drop_off_yard`). A truck slows only for the truck ahead (`orders/road_queue.rs`), mud, damage and level crossings (`RoadFlowBook::drive_mul`). Hourly road capacity now only guides route choice, AI upgrades and HUD warnings. Trade-off: a yard takes about 80 × 48 m of open ground during works, and trucks do not yet give way to crossing traffic. Play check: place a road through a junction and watch trucks turn off into its yard while others pass.
- **Shared works yards (2026-12-23, user: too many pads, not selectable):** Road works of one owner within 48 tiles (768 m) share one yard and one merged bill, and a click on the yard opens its card. Dam run to tick 12,823: 12 unfinished lines use 4 yards; the run before had one yard per line (13 sites at tick 9,318). Tests pass; the card has not been clicked in the game. Trade-off: trucks unload further from some lines. Play check: draw a long road, click its yard and read which stretches it serves.
- **Fixed, dam scene start (2026-12-23):** All 43 depot trucks at (280,280) were lost in one step: the water was seeded from the generated map (2.6 m there) a frame before `author_valley` stamped the scene. The valley is now authored before the seed. Dam run to tick 12,618: 0 trucks lost to flood, 79 trucks, 672 deliveries. The breach had not happened by then.
- **User decisions (2026-12-22, later):** (1) Floods and falling bridges damage or destroy trucks. In code, untested: `orders/vehicle_flood.rs`. Water from 0.4 m wears a truck and slows it by up to 60 %, repaired in 240 s while parked at any stop. At 2 m, or depth × current of 1.5 m²/s (half that on a washed-out road), it is lost with its load. A fallen bridge section takes its trucks. A truck on a standing section backs off to the bank when it has another route. The alert strip says how many were lost. (2) Trucks take a road even when it is 10 times as long. In code, untested: off-road 8 km/h and weighed 15 times, two unjoined roads are crossed at their narrowest gap, and about 10 passes turn the gap into a mud track (15 km/h dry, 6 km/h wet). Trade-off: unjoined sites are supplied far more slowly until a road reaches them. Play check: leave a 100 m gap between two roads and watch a mud track form in it.
- **Results (2026-12-22, evening).** Library tests 3495 passed, 0 failed (`debug_runs/live_1222/full_lib_roads9.log`). Full dam run `dam77_flood` against `dam77_roads`: 860 deliveries and 13,407 units against 907 and 13,263, 13 trucks and 216 units lost to the flood, one mud track formed (none before). Its `truck_track` follows only the 32 lowest truck numbers and keeps the last 5,000 samples each, so distance totals from it are not fleet totals. Short dam run to frame 3000 (`dam77_losses`, before the dam is built): no truck lost. Road run4 to run5: jumps 16 to 0, largest pile 18 to 3 trucks, trips given up 5 to 0. Run5 also showed trucks waiting 248 steps at the depot gate (queue spaced for the slowest ground anywhere on the route) and about-turns from parked trucks shuffling between bays. Both fixed in code with tests. Road run6: jumps 0, about-turns 8 (59 in run5), pile 3 trucks, 8 waits over 120 steps at the depot (longest 294, unexplained: held for a route or still queued).
- **Lake approach flooding (found in run6).** 22 trucks and 986 units were swept away at tiles (120,212) and (152,212), south of the lake bridges, in still water 2.2 m deep (run5: 20 trucks). Deliveries at the same sim time fell from 327 in run4 (before flood losses) to 216. Cause: `corridor_grading.rs` ran a stretch's bed from a node standing in the lake, cutting the bank below water level. Fixed with a test, not yet seen in a game run. Whether this also explains the dam scene losses is not proven. Library tests after the fix: 3499 passed, 1 failed in `systems::water::sources` (water work in progress, not this ticket).
- **Gaps left.** Where and when the 13 trucks were lost is not proven (losses are now logged in `game.log`). The "Flood took N trucks" row has not been seen on screen. A truck stood 8,204 steps on a closed north bridge deck until a way back opened. Trucks heading to a cut-off source hold their order while they wait. A pull-out from a yard can join the road at its end node instead of the nearest point (one about-turn at 168,88). The dam comparison after these last fixes is not run.
- **Idle pile at the ruined dam (user screenshot, 2026-12-22).** In `dam77_perf`, 50 of the 56 player trucks stood idle at the collapsed dam for over 15,000 steps: a truck out of work stayed where it last unloaded. In code, tests not run yet: after 60 ticks without work it drives home by road (`VehiclePhase::Returning`, `send_idle_trucks_home`) and can take a new job on the way. A collapsed dam now retracts its supply orders and stops claiming ground. That claim was the blue band seen across the river (player territory tint on the dam's old footprint). Trade-off: more empty trucks on the road, and a job near the last drop can start from further away. Play check: let the works run dry and watch trucks leave for the depot; after the dam falls the blue band fades.
- **Agency / Room / Readability:** A road the player draws keeps working when they build beside it. Trucks keep to their lane and leave space. Queues and held trucks can be told apart. Trade-off: a large convoy takes longer to leave a depot. Play check: order 1,200 t from the depot and watch trucks leave one behind another.
- **Acceptance & Verification Gate:** In `--test roads` every order finishes, no truck stands on a trip for 120 steps without a stated reason, none jumps or drives over water away from a bridge. Compare the dam scene before and after. `python tools/sim_review/road_lab_game.py` lists the faults of a run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view topdown --ticks 9000
```

### [CLEAR-AREA] Mark an area and have it cleared, with the wood brought in
- **Track:** B | **Wave:** 54 | **Status:** [CODE READY] | **Depends On:** None
- **Request (2026-12-23):** The user wants more ways to clear land: an order to clear an area that also collects the wood. A base in a small forest clearing is then a fair start: the player fells trees and builds roads out of it.
- **Subsystem Scope:** `src/construction/land_clearing.rs` | **Edit Scope:** `src/construction/land_clearing.rs`, `src/gui/hud/ruin_card.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `src/systems/ecology/stand_works.rs`, `src/io/save/destruction_overlay.rs`, `src/io/save/stand_overlay.rs`, `src/scenario/place_corridor.rs`
- **Contract / Entry Points:** `src/construction/land_clearing.rs` → `pub fn apply_land_clearing_requests_system(`
- **In code 2026-12-23:** Ecology menu, Clear area, drag a box of up to 32 x 32 tiles (512 m). The card shows the tiles and tonnes before release. Felling runs from the side nearest the depot inward, 8 s a tile of trees and 2 s of brush. A full tile gives 6 t of Timber, stacked at the first tile and hauled to the nearest depot. The card shows progress, why wood is waiting (no depot, no way for trucks) and Stop felling. Jobs and cleared ground are saved; before this, ground cleared for good was not in the save. Script step `ClearArea` gives the same order.
- **Game run 2026-12-23 (seed 4242, scripted order):** Two areas joined to the base finished and all 488 t reached the depot; a third behind a strip of trees kept its 43 t and its haul read "no route". The first run delivered nothing: trucks were held for good by jobs they could not reach, because any road change restarted their wait, and a cut route was never searched again once no truck was on it. Both are fixed in `orders/sim.rs` and `road_vehicles_motion.rs`, with a test. Works no longer draw from a clearing's pile. Not checked by hand: the mouse drag and the card.
- **Hard Constraints (Bevy 0.20):** Ecology is the only writer of the stand; the job lists felled tiles in `StandClearArea`. Freight goes through ordinary orders. The drag preview changes nothing.
- **Agency / Room / Readability:** Players choose what to open up and can stop at any time. Clearing makes room for streets, yards and sightlines, and leaves the trees they do not mark. The box, count and tonnes show before the order; progress and the reason for a delay show after. Trade-off: crews are not units, so felling can start anywhere, but wood from deep forest waits until a road reaches it. Play check: mark trees beside the base, watch them go from the near side and Timber rise at the depot; then mark trees deep in the forest and read why the wood waits.
- **Gaps left:** The AI does not clear land. Rubble, rock and earthworks are separate. No crew or machine is drawn. A job outlives starting a new world without restarting the game.
- **Acceptance & Verification Gate:** On a normal map trucks bring the felled wood to the depot and the cleared ground can be driven on and built on. Reloading halfway carries on.
- **Evidence 2026-12-23:** Fixed: cleared cells in idle chunks kept walling trucks until the next redraw. A save made halfway carries on in a fresh world (test). Open: Stop before anything is felled, then load, clears the first tile; a save between a stacking request and its apply loses that wood; jobs survive into a new world.
- **Evidence 2026-12-23 (later):** Wood being stacked is saved, stopping before anything is felled leaves no job, and jobs from an older world are dropped. Tests pass. Still open: the mouse drag and the card, by hand.
- **Check 2026-12-24 (read against the code):** Everything is wired and tested. Left: the mouse drag and the card, by hand.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib land_clearing
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --seed 77 --ticks 1200
```

### [START-SPREAD] Choose starting places that suit the map
- **Track:** B | **Wave:** 54 | **Status:** [PARTIAL] | **Depends On:** None
- **Request (2026-12-23):** The first base was in a bad place. Location and spread across the map matter and need refining; as a minimum a base must not start on bad ground.
- **Subsystem Scope:** `src/ai/faction/start_ground.rs` | **Edit Scope:** `src/ai/faction/start_ground.rs`, `src/ai/faction/start.rs`, `assets/configs/scenario/faction_start_v1.ron`
- **Contract / Entry Points:** `src/ai/faction/start_ground.rs` → `pub fn place_bases(`
- **In code 2026-12-23:** Normal games put each base on the nearest dry, gentle ground to its configured tile, out from under the trees, both on one landmass and 768 m apart where there is room. Forest does not count as cut off. On seeds 77, 4242 and 14046650793090929382 all six configured tiles were unsuitable and all six bases moved; no truck was lost to flood. Those runs still counted forest as a barrier. Trucks are stopped by every standing tree, not only dense forest, so the logged landmass size is not what trucks can reach: after about 4,000 sim seconds, tiles reachable without a road from the player / AI base were 61 / 605 (seed 4242), 279 / 381 (77) and 352 / 634 (14046650793090929382). At 4242 every player haul waited with "no route"; the AI delivered on all three. A base closed in by trees is a fair start (user, 2026-12-23): it now gets a clearing of 6 tiles (96 m) radius, and clearing or building a way out is up to the player. No start message.
- **Hard Constraints (Bevy 0.20):** Read the generated world only; no per-seed fixes. Test scenes keep their exact tiles. A loaded base returns to its saved tile.
- **Direction (user, 2026-12-23):** Every player gets a start zone, a region of the map apart from the other players' zones. A human player picks their own base tile inside their zone; only AI players have theirs picked for them, inside their own zone, with the ground rules above. How zones are drawn and handed out is still to be designed. Until then the human player's base is placed automatically too.
- **Still open:** (1) Start zones and the player's own pick, as above. They replace the two configured tiles, which sit in one corner of a 512 map. (2) Weigh room to build, water, resources, towns and existing roads. (3) The demo concrete plant at (40,40) and rowhouse at (52,46) ignore the ground. (4) A normal start has no Timber, yards or trains. (5) No automated check starts a plain new game.
- **Agency / Room / Readability:** A fair start leaves the player to choose where to grow. The base gets open ground with land to clear around it. Its place should make sense at a glance. Trade-off: bases move from the configured tiles, so the opening distance between the sides varies. Play check: start three new games and confirm the base is dry and can build and supply a first road.
- **Acceptance & Verification Gate:** On several seeds and map sizes every base is dry, can expand and can reach the other by land.
- **Evidence 2026-12-23:** Fixed: a lone clearing could put both bases on one tile. Tests cover several map sizes with scattered lakes and forest. Open: a run on the real generator.
- **Evidence 2026-12-23 (batch):** In code: tests on worlds from the real generator. They found that a base may get no level yard; fix under BASE-TIDY.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib faction::start
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --seed 4242 --ticks 600
```

## Wave 57

### [BRIDGE-REWORK] Rework how bridges look, join the road and carry traffic
- **Track:** B | **Wave:** 57 | **Status:** [PLANNING] | **Depends On:** ROAD-GAME-LAB
- **Subsystem Scope:** `src/construction/bridges.rs` | **Edit Scope:** `src/construction/bridges.rs`
- **Contract / Entry Points:** `src/construction/bridges.rs` → `pub fn edge_state(`
- **Request (2026-12-22):** The user finds bridges janky: they do not always look good and probably have other faults.
- **Known from the road lab (2026-12-22):** (1) A deck on several road pieces counted only the middle piece, the ends read as flooded road and nobody could cross. Fix in code, not yet run. (2) Works unloaded on the far bank, so the crossing needed itself to be built. Fixed, both sites reachable in run 3. (3) Drawing (`carries`) and routing (`overlaps`) still use different tests for "this road is on a bridge". A long deck may be drawn on its middle piece only.
- **Seen by the user (2026-12-22, dam scene, day 1 11:56):** Both bridge decks over the river sag and hump in waves, on the paved crossing and the one north of it. A deck should be level or one smooth arch.
- **To inspect first:** Bank ramps, deck height against the road, piers, railings, long and curved spans, skewed overpasses, a bridge under construction, a fallen section, and 2D against 3D. Take pictures before choosing changes. Split drawing work in `src/render/pixel_world/layers.rs` into its own card.
- **Hard Constraints (Bevy 0.20):** `BridgeBook` keeps one writer. Drawing and routing read the same answer. No scenario-specific fixes.
- **Agency / Room / Readability:** The player sees where a bridge lands before paying and why a type or span is refused. Banks keep room for the approach and for boats or roads below. A closed or unfinished bridge looks closed. Trade-off: longer approaches take more bank. Play check: build a 120 m lake bridge and follow one truck across.
- **Acceptance & Verification Gate:** Before and after pictures of each case above. In `--test roads` both lake bridges finish and trucks reach the south yard over the deck, with no step at either bank.
- **Evidence 2026-12-23:** Cause traced in code, not seen in game: deck height is computed per road piece and only the middle piece uses the deck. Fix: one height profile over the whole bridge, clipped per piece, with `on_stretch` using overlap (`bridges.rs`, `layers.rs`). Waits for `layers.rs`, open in another session.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib bridges
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 9000
```

### [ART-SPATIAL-SERVICE] Separate planned attachment from active service and exact placement parity
- **Track:** B | **Wave:** 57 | **Status:** [PARTIAL] | **Depends On:** ART-SPATIAL-ROADS
- **Pickup priority:** 4
- **Evidence 2026-12-22:** Planned, disconnected and connected are told apart, with one access check for players and AI. Rust `--lib` 3365 passed, 0 failed, 17 ignored.
- **Resume when:** a contract says which owner publishes service capacity. "Capacity constrained" has no source today, and guessing it here would cross domains.
- **Subsystem Scope:** `src/strategic/site/validation.rs` | **Edit Scope:** `src/strategic/site/validation.rs`, `src/construction/preview_commit_guard.rs`, `src/strategic/site/systems.rs`
- **Contract / Entry Points:** `src/strategic/site/validation.rs` → `pub fn validate_network_access_for_site(`
- **Hard Constraints (Bevy 0.20):** Adopted ART-PARITY-SPATIAL decision; shared exact cells/access predicate; no AI-validity bypass, legacy radius only. Existing service owner supplies actual connectivity and capacity; explicit redevelopment transaction only.
- **Acceptance & Verification Gate:** Planned/disconnected/connected/capacity constrained distinctions, no active claim before actual attached usable route, exact courtyard/terrain outcome same for player and AI; verify no mutation on rejection. Integrated Studio capture held pending OPS-WATCH; reuse existing evidence.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site::validation
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 60

### [STU-KIT-WORKSPACE] Build the kit workspace in the Studio
- **Track:** B | **Wave:** 60 | **Status:** [IN CODE] | **Depends On:** STU-KIT-DOC
- **Evidence 2026-12-22:** `kit_workspace.py`, commit `5a7c338e`. One of two flare stacks can be swapped alone. `test_kit_workspace` 6, `test_studio_shell` 25 passed. Open: the swapped pair in the game after save and load.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/equipment_library.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/studio_shell.py`, `tools/mcp/python/tests/test_study_equipment.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** View layer over STU-KIT-DOC. Studio undo, save prompt and preview worker are reused. [Plan](plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Parts list, plan and 3D preview, inspector and publish bar. Update kit shows the difference and swaps only the chosen instances. Keyboard access, disabled reasons and contrast pass. Two flare stacks, one swapped: only that one changes after save and load. Live capture held pending OPS-WATCH.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_study_equipment.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## Wave 62

### [STU-VEH-EDITOR] Build the Studio vehicle editor on the adopted document
- **Track:** B | **Wave:** 62 | **Status:** [IN CODE] | **Depends On:** STU-VEH-CONTRACT
- **Evidence 2026-12-22:** `vehicle_editor.py`, commit `a1f01f13`: sizes, parts, colours and attach points, 8 angles, 7 states, all sheets, drafts, undo and publish. One fixture holds the preview and the engine mesher to the same shape. `test_vehicle_document` 8, `test_vehicle_editor` 7, Rust `presentation::` 46 passed. Open: a published change seen in the running game.
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py`, `tools/mcp/art_pipeline_suite/vehicle_families_panel.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/python/tests/test_vehicle_studio_panels.py`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs` → `pub fn sprite_size_for_family(`
- **Hard Constraints (Bevy 0.20):** Implements STU-VEH-CONTRACT only. No second vehicle format. [Plan](plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Edit size in metres, body, bed, wheels and livery with a 3D preview at 8 facings. All sheets and empty, loaded, night and damaged states can be viewed. A corrupt spec shows an error. A published change appears in game. Live capture held pending OPS-WATCH.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_studio_panels.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene playquad
```

## Wave 63

### [STU-OLD-TABS] Confirm which old tabs stay, move or retire
- **Track:** B | **Wave:** 63 | **Status:** [REVIEW] | **Depends On:** STU-MAT-EDITOR, STU-VEH-EDITOR
- **Evidence 2026-12-22:** Every old tab has a verdict with its output, engine reader and replacement in the [plan](plan_studio_editors_v1.md#old-tab-review). Nothing removed.
- **Resume when:** the operator approves or rejects the retire rows.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/app.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `src/dev/plan_studio_editors_v1.md`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Classify before removal. Keep any tab whose output the engine reads until a replacement passes. [Plan](plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Each old tab has a verdict with its output, engine reader and replacement. Moved tabs keep the Studio theme and return path. Nothing retires without operator approval. Live capture held pending OPS-WATCH.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_navigation.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## Wave 65

### [VPART-2D] Turn turrets on the 2D map
- **Track:** B | **Wave:** 65 | **Status:** [IN CODE] | **Depends On:** None
- **Evidence 2026-12-22:** `vehicle_sheets.py` bakes a hull sheet (8 headings) and a turret sheet (16 aims) from one vehicle file. All 128 pairs match the whole vehicle with its turret turned. The operator approved the sheets and they are installed. `formation_turrets.rs` turns each turret toward `Formation::aim` at 40° per sim second and back to the front without a target. Rust `--lib` 3448 passed, 0 failed. `test_vehicle_sheets` 13 passed.
- **Night colour:** hull lamps had hidden that turrets were too dark at night, so night tint is a quarter brighter. All 16 faction colours pass on hull and turret.
- **Design review 2026-12-22:** Agency: none taken, display only. Room: turrets stay inside the body's picture. Readability: the guns show who is being fought. Trade-off: `ifv_01` and `recon_01` guns are hard to see, and clearer ones mean editing their vehicle files. Play check: two tank formations meet, turrets swing to each other, pause holds them, and they return to the front after the fight.
- **Resume when:** a live look on the 2D map, day and night (OPS-WATCH).
- **Subsystem Scope:** `src/presentation/formation_view.rs` | **Edit Scope:** `src/presentation/formation_view.rs`, `src/presentation/formation_turrets.rs`, `src/presentation/vehicle_atlas.rs`, `tools/mcp/python/rust_engine_mcp/vehicle_sheets.py`
- **Contract / Entry Points:** `src/presentation/formation_view.rs` → `pub fn sync_formation_presentation(`
- **Hard Constraints (Bevy 0.20):** Display only. Turn rate uses sim time and stops on pause. New sheets need operator review before install. [Plan](plan_vehicle_parts_v1.md).
- **Acceptance & Verification Gate:** Hull and turret bake apart from the same vehicle file and line up at all 64 heading and aim pairs. The turret follows the published aim and returns to the front without one. Day, night and all 16 faction colours stay readable.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib formation_view
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_sheets.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [VPART-3D] Draw military vehicles in 3D with moving turrets
- **Track:** B | **Wave:** 65 | **Status:** [IN CODE] | **Depends On:** VPART-SPLIT, VPART-AIM, U-3
- **Evidence 2026-12-22:** `src/render/pixel_world/military.rs` draws one body per living member, the same members as the 2D map. Hull, wheels, turret and gun are separate pieces with shared meshes per kind and faction, so a turning turret uploads nothing. Turrets turn at 40° per sim second, artillery raises its gun to fire, guns kick back and wheels roll with the distance driven. Infantry get a box soldier. Beyond 8 px per tile the symbol returns. Full Rust `--lib` run: 3469 passed, 3 failed, 17 ignored. All combat, presentation and 3D view tests pass. The 3 failures are truck driving tests in files another session was editing.
- **Design review 2026-12-22:** Agency: none taken, display only. Room: a body never grows past 0.9 tile. Readability: guns show who is being fought, and faction colour covers half the paint. Trade-off: recoil repeats every 4 s because combat resolves fire as a rate, not single shots. Play check: in the 3D view two tank formations meet, turrets swing to each other, pause holds them, and lost tanks disappear as on the map.
- **Resume when:** OPS-WATCH clears a live look in the 3D view and the frame-time run with thousands of vehicles.
- **Subsystem Scope:** `src/render/pixel_world/military.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/military.rs` → `fn sync_pixel_world_military(`
- **Hard Constraints (Bevy 0.20):** Reuse the vehicle mesh catalogue and the member order from `formation_view.rs`. No parallel extraction. Display never writes combat. [Plan](plan_vehicle_parts_v1.md).
- **Acceptance & Verification Gate:** One body per living member with turret aim, gun recoil while firing and turning wheels. Far zoom keeps the symbol. The same members disappear in 2D and 3D. Frame time is measured with the thousands-of-vehicles scene.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 66

### [VPART-EFFECTS] Make lost parts limit a formation
- **Track:** B | **Wave:** 66 | **Status:** [IN CODE] | **Depends On:** None
- **Evidence 2026-12-22:** `FormationCondition` publishes the speed and guns a formation has left. Movement and the resolver read it. A stopped vehicle keeps its tile, stops counting as a gun beyond 3 tiles and rejoins after repair. A jammed turret fires only when standing, and only within 22.5° ahead if the vehicle cannot turn. Repair needs supply above 0.3 and no contact, one part at a time: 180 s a side, 300 s turret or gun, 360 s engine. Undamaged formations keep today's numbers. Full Rust `--lib` run: 3469 passed, 3 failed, 17 ignored. All combat, presentation and 3D view tests pass. The 3 failures are truck driving tests in files another session was editing.
- **Trade-off:** an attacker that takes losses now also slows and loses fire, so fights settle sooner than before. Weights and times are first values in `front_balance_v1.ron`.
- **Play check:** one tank of a formation breaks a track, stays behind, stops firing with it and rejoins after repair (`a_stopped_tank_is_left_behind_then_rejoins_after_repair`).
- **Resume when:** OPS-WATCH clears a DamFlood run before and after, to record the balance.
- **Subsystem Scope:** `src/combat/formation.rs` | **Edit Scope:** `src/combat`
- **Contract / Entry Points:** `src/combat/formation.rs`, `src/combat/resolve.rs` → `pub fn advance_formations_system(`
- **Hard Constraints (Bevy 0.20):** The resolver writes part state, movement reads it. No damage scales fire twice. [Rules](plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** Lost engine, tracks, turret and gun act as in the adopted rules. A stopped vehicle stays where it is and rejoins after repair. With no lost parts all combat numbers match today. Repair needs supply and no contact. Record balance before and after on DamFlood.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [VPART-TRUCKS] Let trucks lose an engine or tyres
- **Track:** B | **Wave:** 66 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/model.rs` → `pub fn tick(`
- **Hard Constraints (Bevy 0.20):** The order simulation is the only writer. Its own small system turns each new detonation in `BlastCraterBook` into a hit request, as combat does. Older saves load undamaged. [Rules](plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** A blast can stop or slow a truck. It keeps its load and claims, reports why, and moves to the verge where there is room. A depot repairs it. Save and load keep the damage. Cargo totals do not change.
- **Evidence 2026-12-23:** Partial: `orders/truck_parts.rs` gives trucks engine and tyre damage with depot repair (600 and 240 ticks, 300 tick call-out). Open: stopped trucks do not move to the verge so others drive through them; the repair times and call-out need an operator decision.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib logistics::orders
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 67

### [VPART-LOOK] Show lost parts on vehicles
- **Track:** B | **Wave:** 67 | **Status:** [PARTIAL] | **Depends On:** VPART-EFFECTS, VPART-TRUCKS, VPART-SPLIT, VPART-3D
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `src/presentation`, `src/render/pixel_world`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Display only. Reuse the fire and smoke particles and the sockets. Closes the damaged, burning and wreck part of U-4. [Rules](plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** Smoke marks the engine, a bare rim or thrown track the running gear, a stuck turret stops turning and a lost gun droops. Far zoom shows one damaged mark. Repair clears them. Simulation counts do not change.
- **Evidence 2026-12-23:** In code: bare rims or a thrown track, a drooping gun, engine smoke for formation vehicles, one far mark, and damaged trucks. Tests pass (3,713 library tests pass). Open: trucks have no engine smoke, flat sprites are unchanged, and nobody has looked at it in a game.
- **Evidence 2026-12-23 (batch):** In code: trucks with a hit engine smoke. Left: a look in play; the flat 2D sprites are unchanged.
- **Evidence 2026-12-24 (batch):** In code: a truck or formation with a lost part has a scorched flat sprite.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [VPART-CARD] Name lost parts on the unit card
- **Track:** C | **Wave:** 67 | **Status:** [OPEN] | **Depends On:** VPART-EFFECTS, VPART-TRUCKS
- **Subsystem Scope:** `src/gui/hud/vehicle_info_card.rs` | **Edit Scope:** `src/gui`
- **Contract / Entry Points:** `src/gui/hud/vehicle_info_card.rs` → `pub fn vehicle_card_lines(`
- **Hard Constraints (Bevy 0.20):** UI reads a published snapshot and never writes back. Player words only. [Rules](plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** The truck card and the selected formation name each lost part, what it prevents and what repairs it. Text fits at 1280 × 720.
- **Evidence 2026-12-23:** In code: the truck card and the selected formation name each lost part, what it prevents and what repairs it. Two tests. Open: a look at 1280 × 720; only the first selected formation is shown.
- **Evidence 2026-12-23 (batch):** In code: several selected formations show the total of their lost parts.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_info_card
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 68

AI settlement, trade and trees. Roads first, then power by the best way available.

### [VEG-SMOOTH] Trees stay in view and change size smoothly with zoom
- **Track:** B | **Wave:** 68 | **Status:** [PARTIAL] | **Depends On:** None
- **In code 2026-12-22:** Trees were culled against flat ground at the focus height, so hills and valleys lost theirs on screen. The cull now covers the height range of the map with a wider margin before dropping. Zoom rebuilt every tree in steps of about 9%; the vertex shader now sizes each plant for the exact zoom, in the main and shadow pass.
- **Live 2026-12-22 (`dam77_turn`):** Tests pass, no shader errors, trees fill the picture to its edges. Smoothness while zooming and panning still needs a look in play.
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs`, `src/render/pixel_world/tree_growth.rs` → `pub(crate) fn sync_pixel_world_trees(`, `pub fn follow(&mut self, px_per_tile: f32, dt: f32) -> (f32, GrowBand)`
- **Hard Constraints (Bevy 0.20):** Presentation only. The zoom goes in `MeshTag`, because depth passes bind no material. Cost follows the view, never the map size.
- **Acceptance & Verification Gate:** Zoom in and out and pan over hills on the dam map: no tree appears or vanishes in one step, no tree is missing at the screen edges, and shadows match crowns. Game log has no shader error. Compare tree rebuild time and frame time with `dam77_perf`. Trees that die, burn or are cut still change at once.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [TRADE-GATE] A haul on a foreign site needs permission
- **Track:** B | **Wave:** 68 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs` → `fn create_order(`
- **Hard Constraints (Bevy 0.20):** Check at order acceptance, for player and AI alike (REL-DIRECTION). Relations are read, never written. Keep hauls that scenarios and allied help rely on.
- **Acceptance & Verification Gate:** From [trade and deals plan](plan_trade_deals_v1.md). Found 2026-12-22: `create_order` checks that both sites exist, not who owns them. List every path that accepts an order first and note which can reach a foreign site. An order on a hostile depot is refused with a reason the player can read. Own hauls and help for a friendly town are unchanged.
- **Evidence 2026-12-23:** In code: `orders/access.rs` refuses a haul to a hostile site (`OrderRefusal::HostileSite`). Open: accepted orders are not rechecked when relations sour; the panel can publish a demand on a hostile site before the refusal.
- **Evidence 2026-12-23 (later):** Accepted orders are rechecked when relations sour: a truck not yet loaded drops the job, a loaded one brings its load home, and the line resumes when relations recover. The panel refuses before it publishes a demand. Tests pass (3,713 library tests pass). Open: a returning train jumps on the map; `auto_supply.rs` does not look for another source while a line waits on a hostile site; not seen in a game.
- **Evidence 2026-12-23 (batch):** In code: a supply line stuck 30 ticks on a hostile source looks for another. Left: lines that supply a side that turned hostile; a called-off train jumps to its yard.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib logistics::orders
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TRUCK-START] Start truck trips from the yard the trucks park in
- **Track:** B | **Wave:** 68 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/systems/navigation/road_vehicles_motion.rs` | **Edit Scope:** `src/systems/navigation/road_vehicles_motion.rs`
- **Contract / Entry Points:** `src/systems/navigation/road_vehicles_motion.rs` → `fn site_unload_tile(`
- **Hard Constraints (Bevy 0.20):** Order simulation stays the owner of truck positions; the drawn truck only follows.
- **Acceptance & Verification Gate:** A trip starts and ends on the site's yard, or beside it while the yard is blocked. Play check: at the start of a dam game, trucks leave the player base by the road bend north of it and none slides across the corner or climbs the hill.
- **Trade-off:** Agency: none changed. Room: trucks use the yard already laid out. Readability: a truck is seen leaving the yard it stood in.
- **Evidence 2026-12-23:** In code: a trip now starts at the yard, not at the building uphill, when the yard centre is blocked. Tests pass (full library run, 3678 passed). The still in `debug_runs/batch_1223/dam2` shows trucks on the yard and on the roads by the player base. Open: watch the first departures in the game. The scene's north and south roads at that base are not joined, so trucks still cross the yard ground between (280,280) and (280,285).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_vehicles_motion
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [ROAD-MERGE] Merge doubled roads into one section
- **Track:** B | **Wave:** 68 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/construction/corridor_network.rs` | **Edit Scope:** `src/construction/corridor_network.rs`, `src/construction/corridor_works.rs`, `src/construction/construction_pipeline.rs`
- **Contract / Entry Points:** `src/construction/corridor_network.rs` → `pub fn road_spans(`
- **Hard Constraints (Bevy 0.20):** Lines stay separate underneath, so undo, bills and bridges keep working. Section order in the transport graph does not change when a line is added. Motorways and rail never merge with other roads.
- **Acceptance & Verification Gate:** Roads that run over each other are drawn and driven as one section of the better road, with a junction only where another road joins. An upgrade does not close the standing road while it waits for material. Play check: order a paved road over a gravel one; trucks keep using the gravel until the paving is done, then one paved road remains.
- **Trade-off:** Agency: an upgrade can be undone and the old road returns. Room: one road width instead of several. Readability: a junction marks a real choice of way.
- **Evidence 2026-12-23:** In code; tests pass (full library run, 3678 passed). Dam run `20261223_182646`: the stretch (280,280) to (280,279), which carried three stacked sections before, is one section. Open: the paved-over-gravel play check.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib corridor_network
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 69

### [SETTLE-PROJECT] One list of AI projects with their needs in order
- **Track:** A | **Wave:** 69 | **Status:** [OPEN] | **Depends On:** SETTLE-SPOT
- **Subsystem Scope:** `src/ai/faction/mod.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/ai/faction/mod.rs`, `src/ai/faction/infrastructure.rs`, `src/ai/faction/power.rs` → `pub fn faction_ai_tick_system(`, `pub fn ai_infrastructure_system(`, `pub fn ai_power_grid_system(`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. No worker implementation before it is adopted. One writer for the list. Planners read it and send requests to existing funnels.
- **Acceptance & Verification Gate:** From [AI settlement plan](plan_ai_settlement_v1.md). Contract names the project, its ways, needs, commitment, refusal memory and save data. Proof: the plant waits for the road and is then built, and the same seed gives the same order.
- **Evidence 2026-12-23:** Prep (read-only): planners do not coordinate, no AI plan is saved, refusals are invisible. Recommended: one saved `AiProjectBook` per slot with a single writer after the AI tick and before economy, infrastructure and power; sort factions for a fixed order. Risk: a project that waits forever.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TRADE-LEVELS] Alliance levels and permissions to trade
- **Track:** A | **Wave:** 69 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/strategic/relations/book.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/relations/book.rs` → `pub fn set_relation(`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. No worker implementation before it is adopted. Levels fill in channels and are never a second truth. Absent permissions keep R0 behaviour. Old saves load.
- **Acceptance & Verification Gate:** From [trade and deals plan](plan_trade_deals_v1.md). Carries out relations R1 from FEAT-16. Contract covers transfer classes, passage, the levels, signing, notice, trust needed and save data. Proof: signing a trade treaty opens fuel both ways, and a channel changed by hand stays changed.
- **Evidence 2026-12-23:** Prep (read-only): nothing in play writes relations yet. Recommended: a `TransferClass` with optional permission per class, default none. Risk: a missing permission read as neutral. Fixed: the relations file was reread every frame and overwrote live relations; it is now read once per load (`FactionRelationsHydrateState`, two tests).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib relations::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 70

### [SETTLE-SOURCE] Choose the best power source for a town
- **Track:** B | **Wave:** 70 | **Status:** [OPEN] | **Depends On:** SETTLE-PROJECT
- **Subsystem Scope:** `src/ai/faction/power.rs` | **Edit Scope:** `src/ai/faction/power.rs`
- **Contract / Entry Points:** `src/ai/faction/power.rs` → `pub fn plan_power_step(`
- **Hard Constraints (Bevy 0.20):** Compare from catalog and power flow data. Distance adds cost and never forbids a line.
- **Acceptance & Verification Gate:** From [AI settlement plan](plan_ai_settlement_v1.md). Without fuel access wind or solar wins. With a coal producer on the road coal wins. Spare power on an own distant grid beats a new plant when the line costs less.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TRADE-DEALS] One record for gifts, barter, credit and loans
- **Track:** A | **Wave:** 70 | **Status:** [OPEN] | **Depends On:** TRADE-GATE, TRADE-LEVELS
- **Subsystem Scope:** `src/strategic/relations/book.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/relations/book.rs` → `pub fn relation(&self, from: u8, to: u8) -> DirectedRelation`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. No worker implementation before it is adopted. A deal never moves stock or power. It permits hauls and counts deliveries. One writer. Saved. What is given is an open list of kinds, so currency can join later.
- **Acceptance & Verification Gate:** From [trade and deals plan](plan_trade_deals_v1.md). Contract covers what each side gives, schedule, carrier, credit limit, late and unpaid steps, pauses and the reference value table. Proof: a loan of 500 t is repaid with 550 t across a save and load, and a flooded road pauses it without a breach.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib relations::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 71

### [SETTLE-SELL] Electricity as a good in a deal
- **Track:** A | **Wave:** 71 | **Status:** [OPEN] | **Depends On:** TRADE-DEALS
- **Resume when:** TRADE-DEALS is adopted. Terms are the seller's choice each time: gift, barter, credit or loan (operator 2026-12-22).
- **Subsystem Scope:** `src/strategic/relations/book.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/relations/book.rs` → `pub fn relation(&self, from: u8, to: u8) -> DirectedRelation`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. No worker implementation before it is adopted. Relations is the only writer of permissions and agreements. The power solver is the only writer of flows. Agreements are saved.
- **Acceptance & Verification Gate:** From [AI settlement plan](plan_ai_settlement_v1.md). Contract covers spare power and reserve, the MW limit, metering in MWh, war and who is shed first. Terms come from the [deal](plan_trade_deals_v1.md). Proof: an ally with spare power sells, a hostile faction never does, and war opens the switch.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 72

### [SETTLE-BUY] AI town buys power and builds the line
- **Track:** B | **Wave:** 72 | **Status:** [OPEN] | **Depends On:** SETTLE-PROJECT, SETTLE-SELL
- **Subsystem Scope:** `src/ai/faction/power.rs` | **Edit Scope:** `src/ai/faction/power.rs`
- **Contract / Entry Points:** `src/ai/faction/power.rs` → `pub fn ai_power_grid_system(`
- **Hard Constraints (Bevy 0.20):** The line goes through the power line request funnel and is billed to the buyer.
- **Acceptance & Verification Gate:** From [AI settlement plan](plan_ai_settlement_v1.md). A dark town with a willing ally is lit over its own line with no plant. When the ally ends the sale the town looks for another way.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [SETTLE-VIEW] Show AI projects and power offers to the player
- **Track:** B | **Wave:** 72 | **Status:** [OPEN] | **Depends On:** SETTLE-PROJECT, SETTLE-SELL
- **Subsystem Scope:** `src/gui/ai_explainability_ui.rs` | **Edit Scope:** `src/gui`
- **Contract / Entry Points:** `src/gui/ai_explainability_ui.rs` → `fn explainability_body(`
- **Hard Constraints (Bevy 0.20):** Play UI only. UI sends requests and never writes agreements.
- **Acceptance & Verification Gate:** From [AI settlement plan](plan_ai_settlement_v1.md). A player can say what the AI is building towards and what it is missing. An offer shows MW, price and route, and can be accepted, limited or refused.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TRADE-AI] AI factions offer, answer and explain deals
- **Track:** B | **Wave:** 72 | **Status:** [OPEN] | **Depends On:** TRADE-DEALS
- **Subsystem Scope:** `src/ai/faction/orders.rs` | **Edit Scope:** `src/ai/faction/orders.rs`
- **Contract / Entry Points:** `src/ai/faction/orders.rs` → `pub fn plan_orders(`
- **Hard Constraints (Bevy 0.20):** Same seed and situation give the same answer. Never below the own reserve. Sends offers and answers only.
- **Acceptance & Verification Gate:** From [trade and deals plan](plan_trade_deals_v1.md). One request gets a gift from a trusted ally in a flood, a price from a neutral faction and a refusal from an enemy, each with its reason.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ai::faction::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 73

### [TRADE-VIEW] Offer card, deals list and standing rules
- **Track:** B | **Wave:** 73 | **Status:** [OPEN] | **Depends On:** TRADE-AI, SETTLE-VIEW
- **Subsystem Scope:** `src/gui/logistics_orders_panel.rs` | **Edit Scope:** `src/gui`
- **Contract / Entry Points:** `src/gui/logistics_orders_panel.rs` → `pub fn consumer_for_role(`
- **Hard Constraints (Bevy 0.20):** Play UI only. UI sends offers and answers and never writes deals.
- **Acceptance & Verification Gate:** From [trade and deals plan](plan_trade_deals_v1.md). A player can give, name a price, lend or refuse, and can tell what is owed, to whom and by when. Text fits at 1280 × 720. Needs operator review.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib gui::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 74

### [TRADE-CURRENCY] A currency for each country
- **Track:** A | **Wave:** 74 | **Status:** [PLANNING] | **Depends On:** TRADE-DEALS, TRADE-AI
- **Subsystem Scope:** `src/strategic/relations/book.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/relations/book.rs` → `pub fn relation(&self, from: u8, to: u8) -> DirectedRelation`
- **Request (operator, 2026-12-23):** Each country has its own currency. Until then barter, goods only. Money is for trade between countries only. The simulation sets exchange rates. Each country sets its interest rate and may lend to countries and factions. Gold is a mined good. No currency, and not gold either, is safe from inflation or the market.
- **Resume when:** Barter deals work in play. The operator's choices are recorded in the [currencies plan](plan_currencies_v1.md).
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. No worker implementation before it is adopted. Currency is one more kind of thing in a deal, never a second trade system. Paying moves no cargo. One writer. Saved.
- **Acceptance & Verification Gate:** Country A sells steel for B's currency, saves and loads, then buys power from B with it. A barter deal behaves as before.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib relations::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 75

### [CLOUD-1] Varied clouds with matching soft shade
- **Track:** B | **Wave:** 75 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/render/weather_vfx/cloud_field.rs` | **Edit Scope:** `src/render/weather_vfx/cloud_field.rs`, `src/render/weather_vfx/cloud_shade.rs`, `src/render/pixel_world/clouds.rs`
- **Contract / Entry Points:** `src/render/weather_vfx/cloud_field.rs` → `pub(crate) fn advance_cloud_population(`
- **Hard Constraints (Bevy 0.20):** Presentation only, reads `AtmosphereFrame`. One cloud population feeds the drawn deck and the sun's shade map. Clouds never enter the hard shadow maps.
- **Acceptance & Verification Gate:** Clouds differ in kind, size and thickness, grow, drift and disperse, and each shadow follows its cloud's outline, movement and thickness. Play check: in the voxel view, a thin high streak barely dims the ground and a rain cloud is clearly darker.
- **Trade-off:** Agency: none changed. Room: the deck fades when the view comes down to it, so the work area stays visible. Readability: a darkening, spreading shade announces rain; it must not hide ground overlays.
- **Evidence 2026-12-23:** In code; cloud tests pass (full library run, 3678 passed). The storm still `debug_runs/batch_1223/storm/game_capture.png` shows mixed clouds with soft shade over land and water. Movement and growth are proven by tests only. Open: watch them move in the game.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib cloud
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [EVIDENCE-DUMP] Record the values the evidence tickets still miss
- **Track:** B | **Wave:** 75 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/dev/sim_run_dump_reporters.rs` | **Edit Scope:** `src/dev/sim_run_dump_reporters.rs`, `src/dev/sim_run_dump_construction.rs`, `src/dev/sim_run_dump_roads.rs`
- **Contract / Entry Points:** `src/dev/sim_run_dump_reporters.rs` → `pub fn dump_`
- **Hard Constraints (Bevy 0.20):** Dump only, one system per domain, counts and no verdicts. Bounded history. Never changes the simulation.
- **Acceptance & Verification Gate:** The dump holds water at building walls (FA-2), time and bill of each AI road action (RD-8), trucks parked and hidden per yard and the AI side request (TY-4), trucks on the road over time (DF-LONG), units delivered in total including finished orders (CHAIN). Tests cover each section.
- **Done before 2026-12-23:** Damage and time multiplier per road section (FA-1, RD-10) and cells cut over 4 m (FA-4).
- **Evidence 2026-12-23:** Recorded and seen filled in round `20261223_193800`: wall water, yard occupancy, trucks over time, units delivered in total. Open: `ai_road_actions` recorded no requests although AI links exist, so they do not come through `CorridorLinkRequest` (RD-8 stays unproven); a damaged but standing site has no recorded cause.
- **Evidence 2026-12-23 (batch):** In code: the dump has AI road action links, the fire stage of a site and AI plant spots. Left: no owner publishes the cause of standing damage.
- **Check 2026-12-24 (read against the code):** The causes of site damage are in the dump now (`sim_run_dump_construction.rs`). Left: a run with AI road requests and their bills; that belongs to RD-8.
- **Found 2026-12-24 (chart review):** The flow through a gap of collapsed columns is not recorded: `breach_flow_m3s` holds scripted breaches only. Also missing: material used, start and course of a repair, when each truck was lost, and why it waits for water.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_run_dump
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [BASE-TIDY] Check a base's yard and roads before building them
- **Track:** B | **Wave:** 75 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `src/construction/site_staging.rs`, `src/construction/corridor_link.rs`, `src/construction/corridor_network.rs`, `src/systems/ecology/vegetation_field.rs`, `src/systems/ecology/cell_stand.rs`, `src/dev/sim_run_dump_trucks.rs`
- **Contract / Entry Points:** `src/construction/site_staging.rs` → `pub fn choose_level_depot_yard(` · `pub fn yard_earthworks(`
- **Hard Constraints (Bevy 0.20):** Same rules for player and AI bases. Roads the player draws by hand are not changed. A road that others use is never taken up.
- **Acceptance & Verification Gate:** Yards take level ground, or the least uneven spot. Levelling twice changes nothing. A linked road is laid whole or not at all. A replaced driveway is removed. Standing forests do not grow in the first seconds. No truck blinks. Play check: start a game and look at the base for a minute; no ledge, no loose road ends, no blinking truck.
- **Trade-off:** Agency: the player still moves or resizes the yard; only the first proposal is better. Room: a yard may sit up to 10 tiles further out to find level ground. Readability: a refused road builds nothing and gives its reason, instead of leaving pieces.
- **Found 2026-12-23 (player screenshot):** The yard spot was picked without looking at slope. Each road change levelled it again on top of the last time, which raised a ledge. Links laid the stretches that passed and skipped the rest. A moved driveway left its old road. All forests climbed from the same start cover together.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_staging
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 76

### [TY-TIERS] Upgrade truck lots from gravel to paved, with yard buildings
- **Track:** B | **Wave:** 76 | **Status:** [PARTIAL] | **Depends On:** TY-LOTS
- **Request (2026-12-23):** The user wants tiers of truck yards: basic gravel, then a paved surface, then buildings.
- **Subsystem Scope:** `src/construction/site_staging.rs` | **Edit Scope:** `src/construction/site_staging.rs`, `src/construction/lots.rs`, `src/gui/hud/yard_card_section.rs`, `src/render/pixel_world/yards.rs`, `src/economy/logistics/orders/truck_parts.rs`
- **Contract / Entry Points:** `src/construction/site_staging.rs` → `pub fn lay_lot_plans_system(`
- **Hard Constraints (Bevy 0.20):** Bills go through the works funnel. An upgrade happens in place and charges only the difference. `site_staging` stays the only writer of lots; the tier is saved with the lot. Prices sit in data beside the road prices.
- **Plan:** [Yard tiers](plan_truck_yards_v1.md#yard-tiers).
- **Acceptance & Verification Gate:** A new lot is gravel. The yard card shows the next tier, its price and what it gives before the player pays. A lot stays in use while it is upgraded. A yard building takes bay space, shown in the ghost. Losing the building loses its benefit. Play check: pave a busy yard, add a workshop, and see trucks repaired sooner.
- **Evidence 2026-12-24:** In code: a price per tile, the first yard free, and gravel lots that can be paved for the difference; the tier is saved. Left: the workshop, and paving has no effect on speed yet.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_staging
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [ROAD-REPAIR] Repair washed-out and blast-broken roads
- **Track:** B | **Wave:** 76 | **Status:** [PARTIAL] | **Depends On:** RD-10
- **Request (2026-12-23):** A broken road needs repair, not an exemption. An ordinary river does not wear out the road on a bridge above it.
- **Subsystem Scope:** `src/construction/corridor_works/road_repair.rs` | **Edit Scope:** `src/construction/corridor_works/road_repair.rs`, `src/economy/logistics/road_condition.rs`, `src/gui/hud/road_info_card.rs`, `src/ai/faction/infrastructure.rs`
- **Contract / Entry Points:** `src/construction/corridor_works/road_repair.rs` → `pub fn tend_road_repairs_system(`
- **Hard Constraints (Bevy 0.20):** The road condition keeps one writer; finished repairs reach it through `RoadMendQueue`. Material is hauled. Only water over the deck harms a bridge road.
- **Trade-off:** Agency: the player orders each repair and sees its price first. Room: material is dropped at the end of the break, clear of junctions. Readability: the road card names what is missing or what it waits for.
- **Acceptance & Verification Gate:** A repair waits for the water to go, is hauled, then takes off the damage it was billed for. Play check: break a road, order its repair, watch it reopen.
- **Evidence 2026-12-24:** Tests pass. Left: a repair seen finished in a game. A repair cannot be cancelled, and trucks on a flooded stretch stay held.
- **Evidence 2026-12-24:** In code: a repair can be cancelled from the road card and its material goes back to the nearest depot; damage stays on its road when roads are split or merged. Left: a game check.
- **Found 2026-12-24 (`batch_1224q`):** A fallen bridge was never rebuilt: the AI did not order it and the player has no button. Helper patches (AI order, card button) are written, not built.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_repair
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 77

### [FIRST-YARD] Trucks arrive once their base has a yard
- **Track:** B | **Wave:** 77 | **Status:** [PARTIAL] | **Depends On:** TY-LOTS
- **Request (2026-12-23):** No trucks and no filled yard at the start. A yard is built first, then the trucks come.
- **Subsystem Scope:** `src/economy/logistics/orders/fleet_arrival.rs` | **Edit Scope:** `src/economy/logistics/orders/fleet_arrival.rs`, `src/construction/site_staging.rs`, `src/ai/faction/start.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/fleet_arrival.rs` → `pub fn arrive_waiting_fleets_system(`
- **Hard Constraints (Bevy 0.20):** Sole owner of arrivals. The waiting fleet is saved. An AI base lays its own first yard; the player lays theirs.
- **Trade-off:** Agency: the player picks where the first yard goes. Room: nothing is levelled before that choice. Readability: a message says how many trucks wait and why.
- **Acceptance & Verification Gate:** No truck exists before the yard. Trucks then appear in a bay, one after the other. Play check: start a game, lay a yard, watch the trucks come.
- **Evidence 2026-12-24:** Tests pass. In the dam game no truck existed at tick 60; 5 at tick 90, 56 at tick 240. Fault: trucks first show at the depot point (280.5, 279.8), outside the yard, and drive in over grass. Left: that fault, and a play check of the player's own first yard.
- **Decision (operator, 2026-12-24):** One truck per bay. The rest wait, with a message, until the yard is bigger or a truck is lost. Vehicles that are bought are not limited.
- **Request (operator, 2026-12-24):** Extend a yard from its card. The card offers the free sides that add bays, with price and extra bays; pointing at one shows its ground on the map.
- **Evidence 2026-12-24 (2):** 3,820 tests pass, 4 river tests of other open work fail. One dam picture shows trucks standing in marked bays, one road in and no brown strips round the yard. Left: play the yard limit and the Extend buttons by hand; the AI cannot enlarge its yard; trucks still cross grass between the northern pad and its road.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib fleet_arrival
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

## Wave 79

### [CLICK-OFFSET] Find why clicks land beside the pointer
- **Track:** B | **Wave:** 79 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/gui/options_window_ui.rs` | **Edit Scope:** `src/gui/front_controls.rs`
- **Contract / Entry Points:** `src/gui/options_window_ui.rs` → `fn apply_window_mode(`
- **Hard Constraints (Bevy 0.20):** No offset constant that hides the fault.
- **Acceptance & Verification Gate:** The player clicks a truck and a button in a window and both respond under the pointer.
- **Found 2026-12-24:** The player sees clicks to the lower right of the pointer. 930 pictures over two 240 s runs showed no shift. Full screen (Alt+Enter) has no frame and is the way round it until the cause is known.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib options_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [WATER-FRAMES] Shorten the longest water step
- **Track:** B | **Wave:** 79 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/systems/water/solver_tick.rs` | **Edit Scope:** `src/systems/water`
- **Contract / Entry Points:** `src/systems/water/solver_tick.rs`, `src/systems/water/step_kernel.rs` → `pub fn step_surface_water_system(`
- **Hard Constraints (Bevy 0.20):** Results stay the same to the bit. `sources.rs` belongs to the rivers work.
- **Acceptance & Verification Gate:** No water step over 50 ms in a 90 s dam run, and the same water as before.
- **Found 2026-12-24:** `step_surface_water_system` took 100 to 151 ms in the slowest frames of a dam run; the computer was busy at the time.
- **Evidence 2026-12-24 (batch):** The spikes are in `water_step::sub_step`, about 100 times its normal cost, with no breach. Likely the wait for worker threads. Left: a run on a quiet computer, then one without parallel passes.
- **Run 2026-12-24 (`batch_1224g`, dam seed 77):** On a quieter computer no water step is among the slowest frames, so the spikes came from load. The slowest is now road link planning, 93 ms.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib systems::water
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [COVER-EDGE] Close the gaps of the loading cover
- **Track:** B | **Wave:** 79 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/gui/splash.rs` | **Edit Scope:** `src/gui/splash.rs`, `src/render/pixel_world/measure.rs`
- **Contract / Entry Points:** `src/gui/splash.rs` → `fn drive_loading_cover(`
- **Hard Constraints (Bevy 0.20):** The simulation is not held back. The 10 s limit stays.
- **Acceptance & Verification Gate:** A map without trees lifts the cover as soon as its ground is ready. Shortcuts do nothing under the cover. Loading a save during play shows it.
- **Found 2026-12-24:** The cover waits for trees, so a treeless map keeps it for 10 s, and keys still work under it.
- **Evidence 2026-12-24 (batch):** In code: all three gaps are closed. Left: camera drag and wheel still work under the cover; a look in play.
- **Run 2026-12-24 (`batch_1224g`, dam seed 77):** Pictures each second: 3 s of cover, then the finished valley; nothing changes after it.
- **Evidence 2026-12-24 (evening batch):** In code: drag and wheel do nothing under the cover. Left: a look in play.
- **Evidence 2026-12-24 (night round):** The new test passes. Left: a look in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib splash
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [POWER-DMG-SAVE] Keep power line and node damage in saves
- **Track:** B | **Wave:** 79 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/power_lines/node_damage.rs` | **Edit Scope:** `src/construction/power_lines`, `src/io/save`
- **Contract / Entry Points:** `src/construction/power_lines/node_damage.rs`, `src/construction/power_lines/damage.rs` → `pub fn damage_node_by(`
- **Hard Constraints (Bevy 0.20):** Older saves load undamaged. Reset on load, so damage of the last session does not stay.
- **Acceptance & Verification Gate:** Save and load keep line and node damage with its cause.
- **Found 2026-12-24:** Neither power damage book is saved, so a load repairs the grid.
- **Evidence 2026-12-24 (batch):** In code: `io/save/power_damage_overlay.rs` keeps lines, yards and queued repairs. Left: material bills of unfinished lines (`PowerLineWorksBook`) are not saved.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: bills of unfinished lines are saved too. New blasts are not skipped after a load (checked). Left: a save and load in the game.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib power_lines
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [MOTION-REST] Calm the remaining motion under Reduced motion
- **Track:** B | **Wave:** 79 | **Status:** [OPEN] | **Depends On:** STUDIO-GAPS
- **Subsystem Scope:** `src/render/particle_domains/exhaust.rs` | **Edit Scope:** `src/render/pixel_world/plant_motion.rs`, `src/render/particle_domains/exhaust.rs`
- **Contract / Entry Points:** `src/render/particle_domains/exhaust.rs`, `src/gui/options_reduced_motion_ui.rs` → `pub fn steady_rate(`
- **Hard Constraints (Bevy 0.20):** Read the option, never write it. Fire, damage and warnings stay readable at rest.
- **Acceptance & Verification Gate:** With the option on, flicker, pulsing halos and blinking lamps hold a steady state that still shows the same information. With it off nothing changes.
- **Found 2026-12-24:** Fans and flares rest, but flames, rain, water, halos and warning lamps ignore the option.
- **Run 2026-12-24 (`batch_1224h`, dam seed 77):** In code: halo, warning lamps and authored lamps hold still. Left: flames.
- **Evidence 2026-12-24 (second batch):** In code: flames, embers and fire smoke hold still while size and density follow the fire; the option names what rests. Left: whether the fire light flickers, and a look in play.
- **Evidence 2026-12-24 (repair batch):** In code: fire light holds steady. Still moving with the option on: burning trees (`layers.rs`, `world_map_vegetation_mesh.rs`), front line pulses (`world_map_front_mesh.rs`), cloud flicker (`cloud_sheets.rs`), heat shimmer, water twinkle. Doubt: with the option off fire lights may go dark on frames without an extract.
- **In review 2026-12-24 (patches read, not built):** A patch holds burning trees, front pulses, cloud alpha and heat haze still. Water twinkle stays open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [FLEET-BAYS] Keep a depot fleet within its bays
- **Track:** B | **Wave:** 79 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/fleet_growth.rs` | **Edit Scope:** `src/economy/logistics/orders/fleet_growth.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/fleet_growth.rs` → `pub fn grow_depot_fleets_system(`
- **Hard Constraints (Bevy 0.20):** One writer of the fleet. No scenario-specific rule.
- **Acceptance & Verification Gate:** The operator chose one truck per bay. A depot builds no truck without a free bay, and trucks waiting outside do not stop it from building a kind it has none of. Play check: the yard card shows trucks and bays, and the numbers agree with the yard.
- **Found 2026-12-24 (breach run):** The player yard has 26 bays and 63 trucks, 37 of them drawn nowhere. Growth also stops while any truck waits outside.
- **Evidence 2026-12-24 (evening batch):** In code: a depot builds a truck only for a free bay; a full yard still builds one for a cargo no owned truck carries. The yard card says why no more are built. The AI extends a full yard when all its trucks have a job and work is left. Left: the running dam round, and a look at the card.
- **Evidence 2026-12-24 (night round):** `batch_1224n`, dam seed 77: the player has 26 trucks for 26 bays and none hidden (before: 63 trucks, 37 hidden). The dam was finished about 5,200 ticks later with the smaller fleet. Left: a look at the yard card.
- **Evidence 2026-12-24 (past the breach):** `batch_1224o`, dam seed 77, dam finished at stage tick 13,279, breach between ticks 22,158 and 22,218: the player ends with 26 trucks for 26 bays. The flood took 23 trucks, against 3 in `batch_1224l`; the dump does not say whose; 26 player and 11 AI trucks are left, and the AI base lies in the path.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib fleet_growth
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [MINIMAP-FLOOD] Show the flood on the minimap where it is
- **Track:** B | **Wave:** 79 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/minimap_compositor/water.rs` | **Edit Scope:** `src/render/minimap_compositor/water.rs`
- **Contract / Entry Points:** `src/render/minimap_compositor/water.rs` → `pub fn paint_minimap_water_system(`
- **Hard Constraints (Bevy 0.20):** Reads the water snapshot only; no second water rule.
- **Acceptance & Verification Gate:** At the flood peak the minimap misses no block that is mostly wet, and draws a dry riverbank dry unless its block is mostly wet. Play check: the flood edge on the minimap follows the one in the world.
- **Found 2026-12-24 (breach run, tick 17,418):** The minimap misses 846 wet cells, most in two patches near (270,200) and (370,200), and draws 3,241 dry cells wet. Before the flood it draws the river 17 tiles wide instead of 13.
- **Evidence 2026-12-24 (evening batch):** In code: depth comes from the exact ground, and a pixel is wet when half its block is, or when it holds narrow water. Left: the running dam round.
- **Evidence 2026-12-24 (night round):** Tests pass. In the pictures of `batch_1224n` the minimap follows the flood. Left: the count of missed blocks at the flood peak.
- **Evidence 2026-12-24 (past the breach):** `batch_1224o`, dam seed 77, dam finished at stage tick 13,279, breach between ticks 22,158 and 22,218: wrong minimap cells fell from 2,560 to 1,920 on the calm river and from 1,966 to 1,434 while the flood drains; the drawn river is 14 tiles wide for 13 (was 17). Left: the same count at the flood peak; no chart was taken there.
- **Evidence 2026-12-24 (repair batch):** In code: the minimap water is redrawn after a rebuild or a load; before, the old water stayed until a cell changed. Left: a count at the flood peak needs a new dump value.
- **In review 2026-12-24 (patches read, not built):** A patch records the minimap errors at the flood peak (`minimap_water_peak`).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib minimap
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts water_layers
```

### [ROUND-ERRORS] Fix every error the 2026-12-24 review found
- **Track:** B | **Wave:** 79 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/ai/faction/infrastructure.rs` | **Edit Scope:** `src/ai/faction/infrastructure.rs`, `src/gui/logistics_orders_advice.rs`, `src/construction/corridor_link.rs`, `tools/sim_review`
- **Contract / Entry Points:** `src/ai/faction/infrastructure.rs` → `pub fn plan_infrastructure(`
- **Hard Constraints (Bevy 0.20):** Fix causes in general rules, not for the dam map. The construction funnel stays the only writer.
- **Request (operator, 2026-12-24):** One ticket for all errors of the look run and the evidence run (`debug_runs/batch_1224h`, dam seed 77).
- **Acceptance & Verification Gate:** Each point is fixed with a test, or shown not to be a fault. 1. The AI ordered and paid the same 112 m paved road at (250.5, 236.5) six times, ticks 3697 to 6569; it must pay once. 2. Orders to the player's coal plant at (370, 294) and to Works 2 at (368, 233) wait with "no route", but the Logistics window says all vehicles are busy; it must name the missing road. 3. Planning one road link took 93 ms in a single frame (`batch_1224g`). 4. The alert "Truck yard full: 17 trucks wait for a fr…" is cut off. 5. Players read raw names (`utilities_coal_plant #1626`) and "1 trucks", "1 line(s)". 6. `industrial_fuel_refinery.pk7_twin_hc` revision 1 has no manifest file. 7. Trucks 2, 3 and 4 restart loading about nine times in the first 350 ticks. 8. Labels overlap in seven charts (`chart_check.py`), and the truck chart has a tall blank top.
- **Evidence 2026-12-24 (second batch):** In code: 1 (sections on order or done are skipped), 2 (open orders look for a way before a truck is sent, and the advice names the road), 3 (one route search a frame), 4, 5, 7 (a loaded truck with no route gives up on the second check) and 8. A removed yard now takes its driveway with it. Point 6 is data: revision 1 holds only `sim_profile.json` and needs a Studio export. Left: the test round and a dam run. Point 2 also needs a road: Works 2 waits for an unfinished river bridge, and the coal plant has no road past (376, 260).
- **Evidence 2026-12-24 (long dam run):** Found in the long dam run: 9. all tankers waited outside a full yard, so the dam got no diesel (changed in `fleet_arrival.rs`). 10. 24 orders of the AI for one road site wait on an empty gravel stock.
- **Evidence 2026-12-24 (shared round):** Seen working in the game: 2 (Logistics names the missing road), 4 (the whole alert shows) and 5 (plant names). Full test run: 3,956 pass; the 2 failures are in the unfinished river generator. 10. a road site booked the same 16 t of gravel about 60 times, because ordered stock counted as free; changed in `corridor_works.rs`. 11. trucks waiting outside a full yard stop the depot from building the tankers it is short of; the dam scenes now start with 26 trucks for 26 bays. A real game still needs a rule for this.
- **Evidence 2026-12-24 (AI road bills compared):** 1 is proven: the old build billed the AI 84 times for a road it had already ordered (tick 16,218); the new build bills each section once per tier (18,018 ticks), with one 16 m gravel piece at (250.5, 209.5) after its paving.
- **Evidence 2026-12-24 (third dam run):** 10 is proven: 3 one-off orders at tick 21,018 against 73 before. New: 12. a truck pulling out of a works yard was held for good when the yard was removed, with the last load of the dam on it; 13. a truck that turned round on a bridge found no way, because the search judged the river under the deck. Both changed in code (`suffix.rs`, `routes.rs`) with a test each; left: the running round.
- **Evidence 2026-12-24 (breach run):** 12 and 13 are proven (`batch_1224l`, dam seed 77, breach at tick 17,298): the dam got its last load and no truck is held; 3,962 tests pass, the 5 failures are in the unfinished river and dam site code of another session. 11 moves to FLEET-BAYS. Left: 6 (needs a Studio export).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib infrastructure
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 80

### [TRUCK-STRANDED] Bring home a truck that has no road left
- **Track:** B | **Wave:** 80 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/stuck_watchdog.rs` | **Edit Scope:** `src/economy/logistics/routes.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/stuck_watchdog.rs` → `pub fn trip_of(v: &Vehicle) -> Option<((SiteId, SiteId), f32)>`
- **Hard Constraints (Bevy 0.20):** No jump to another place. Navigation owns the position.
- **Acceptance & Verification Gate:** A truck at a site it can no longer drive home from finds a way over open ground, or says what blocks it. Play check: no truck is held at the end of a dam run without a reason the player can see.
- **Found 2026-12-24 (`batch_1224n`, dam seed 77):** Truck 4 of the player is held at (369, 290.5) on its way from site 7 to the HQ, from tick 13,940 to the end: 14 replans and one recall change nothing. The span starts and ends at the same point. It starts soon after the dam is finished.
- **Evidence 2026-12-24 (late batch):** A way home exists: the ground around the truck touches 12 road nodes, for example (369,259), (384,278) and (326,260), and all 73 nodes, both standing bridges included, are one network. The planner still calls 7 to 1, 1 to 7 and 5 to 1 `disconnected`. The fault is in the route search.
- **Cause 2026-12-24:** Cause: a missile hit on the bridge at z=236 left a crater in the river bed, and `route_edge_cost_with_nav` closed the road on the standing deck above it; the other crossing was not finished. In code: debris under an open deck no longer closes it. Left: a dam run where 7 to 1 is reachable. `road_look.rs` and `street_lamps.rs` still draw such a stretch as blocked.
- **Evidence 2026-12-24 (repair batch):** In code: roads, lamps and the road card use the routes' own rule, so a road over a crater under an open deck is shown open.
- **Evidence 2026-12-24 (second full dam run):** `batch_1224r`: 34 trucks stood in the HQ yard to the end as "road held". They were called back before they had left, and the way home had no length, which the replanner took for "no route". They were free for new work, but looked stuck and cost a search each time. A patch (not built) counts them as arrived, with a test. One truck is held on open ground at (307, 257), `Continuation blocked`, cause not found.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib stuck_watchdog
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [REPAIR-BILL] Repair a dam with materials and time
- **Track:** B | **Wave:** 80 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/site_repair.rs` | **Edit Scope:** `src/construction/site_repair.rs`, `src/gui/hud/repair_card_section.rs`, `src/ai/faction/site_repair.rs`, `src/scenario/repair_site.rs`
- **Contract / Entry Points:** `src/construction/site_repair.rs` → `pub fn advance_site_repairs_system(`
- **Hard Constraints (Bevy 0.20):** Same material and delivery path as other building work. The card only sends requests.
- **Acceptance & Verification Gate:** Repair of a dam or any other building costs material by the share that is lost, trucks bring it, and tiles come back one after another. The card shows the bill before the player agrees. Play check: repair a broken dam and watch the gap close.
- **Decision 2026-12-24 (operator):** Dams and all other buildings.
- **Evidence 2026-12-24:** In code, not built yet. The bill is the building's own construction bill times the loss. The crew waits for material, fire and flood; a new hit makes the bill larger; stopping sends the unused material back; a save keeps the repair. AI sides order the same way, two at a time. The dam game orders the repair of its dam after the flood. Left: tests, the dam game, a look at the card.
- **Evidence 2026-12-24 (repair batch):** A review by reading found six faults, all fixed in code with tests, not yet run: a hair of new damage could stall a repair for good; turbines stayed off after a dam repair; stopping without a depot blocked a new order; a save during the return of material lost it; a nearly lost building could "collapse" from its first new tile; the powerhouse was rebuilt while water would wreck it again.
- **Evidence 2026-12-24 (full dam run):** `batch_1224q`: the repair opened, billed 6,027 concrete, 2,411 steel, 1,206 diesel, 603 machinery, and trucks brought 2,448, 560, 0 and 480. No tile came back: no diesel arrived (the last tanker stood across the river) and the depot ran out of concrete and steel. The map stock now covers a repair.
- **Evidence 2026-12-24 (`batch_1224r` tests):** Build and tests pass; committed in 2505b7fb. Left: a finished repair seen in the game, and save and load during a repair.
- **In review 2026-12-24 (patches read, not built):** A patch keeps the material of a called-off repair and the shoring of a half-repaired gap through a load, with a test on the real save path.
- **Evidence 2026-12-24 (second full dam run):** `batch_1224r`, dam seed 77: diesel arrives and the first 6 of 104 tiles came back; then the repair stood still from about tick 28,278 with 8,349 concrete in the depot. Cause: material went to the middle of the dam, in the breach, and that spot was cut off once the first tiles were back. A patch (not built) unloads at the building's own yard and saves the spot. Left: a finished repair in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site_repair
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood
```

### [TRUCK-FLOOD] Trucks get out of a flood's way
- **Track:** B | **Wave:** 80 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/vehicle_flood.rs` | **Edit Scope:** `src/economy/logistics/orders/vehicle_flood.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/vehicle_flood.rs` → `pub fn flood_effect(`
- **Hard Constraints (Bevy 0.20):** The order simulation stays the only writer of trucks. Same rule for every owner. A truck reacts only to water that is near and rising, not to the whole flood ahead of time.
- **Acceptance & Verification Gate:** A truck does not drive into water it cannot pass; it waits before it or turns back, and says why. Trucks already caught may still be lost. Play check: break the dam and count the trucks lost.
- **Found 2026-12-24 (`batch_1224o`, dam seed 77):** 23 trucks were lost to the flood after the dam broke.
- **Evidence 2026-12-24 (repair batch, trucks and speed):** In code: a driving truck waits when water at least 0.5 m deep, or fast enough to sweep it, lies within 48 m along its route; bridge decks count as dry until water is over them. Of the 23 trucks lost in `batch_1224o`, 11 have usable tracks: they stood on or beside the valley road, 6 of them idle after their jobs ended at ticks 17,575 to 17,605. So this alone will not save most of them. Left: idle trucks must leave the road for home; check that no truck waits for good at a bridge end.
- **Evidence 2026-12-24 (repair batch, idle trucks):** Cause of the idle trucks on the road: `send_idle_trucks_home` counted a truck within 200 m of home as parked, also in the middle of a road. In code: a truck whose job ends on the road drives home at once. Not yet run. Left: count the trucks lost in the next breach.
- **Evidence 2026-12-24 (full dam run):** `batch_1224q` (before the fixes): the flood took 4 trucks, all standing or driving off a bridge in 0.5 to 1.6 m of fast water.
- **Evidence 2026-12-24 (stranded trucks):** In code: a loaded truck held for 12,000 ticks on one tile of rubble may now drive off it slowly (flood water still holds it). A depot builds a truck for cargo that waits there 600 ticks while every truck for it is cut off (`pickup_cut`, `CUT_OFF_TICKS`), also in a full yard. Limits: only for sides that run logistics automatically, and only with steel and machinery to spare.
- **Evidence 2026-12-24 (`batch_1224r` tests):** Tests pass; committed in f33c6700. Left: the game check.
- **Evidence 2026-12-24 (second full dam run):** `batch_1224r`, dam seed 77, with the fixes: 3 trucks lost (23 in `batch_1224o`, 4 in `batch_1224q`), all within two seconds at the bridges when the wave came. No truck was seen waiting before water; the record has no value for it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_flood
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

### [DAM-REPAIR] Repair a broken dam fully, also after a reload
- **Track:** B | **Wave:** 80 | **Status:** [PARTIAL] | **Depends On:** FA-4, WATER-FRAMES
- **Subsystem Scope:** `src/systems/water/surface_water.rs` | **Edit Scope:** `src/systems/water/surface_water.rs`
- **Contract / Entry Points:** `src/systems/water/surface_water.rs` → `pub fn rebuild_runtime(&mut self)`
- **Hard Constraints (Bevy 0.20):** Water mass is conserved. One writer of the barrier.
- **Acceptance & Verification Gate:** A repaired dam is no longer marked damaged and fills like a new one. After a reload the failed columns are still open and can still be repaired. Play check: break a dam, save, load, repair; the lake comes back.
- **Found 2026-12-24 (code review):** The `damaged` flag never clears. `rebuild_runtime` forgets failed columns. `barrier_installed` is not saved, so a load may put the full crest over the gap (not verified).
- **Evidence 2026-12-24 (night round):** In code: a full repair clears the damaged state and moves water out of the column; saves hold each dam with its failed columns; old saves load. Tests pass. Left: break, save, load and repair in play. Gate settings per dam are still not saved.
- **Evidence 2026-12-24 (repair batch):** In code: a save keeps each dam's gates, outlets and turbines. Also fixed: since 2026-12-22 (16ee7266) a fresh load refused every saved building, because its id was put in the book before the commit. Not yet run. Left: break, save, load, repair in play.
- **Evidence 2026-12-24 (second full dam run):** `batch_1224r`: 6 of 104 tiles back, then no way to the drop point; see REPAIR-BILL.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib surface_water
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood
```

## Wave 81

### [GROW-COUNT] Towns count their homes, jobs and shops
- **Track:** B | **Wave:** 81 | **Status:** [PROPOSED] | **Depends On:** None
- **Found 2026-12-24 (plan sweep):** Population, homes and jobs never change, so a town builds houses for ever. This step had no ticket.
- **Resume when:** The operator approves steps 3 to 9 of the plan.
- **Subsystem Scope:** `src/strategic/settlement/town_rollup.rs` | **Edit Scope:** `src/strategic/settlement/town_rollup.rs`, `src/strategic/settlement/market.rs`, `src/strategic/settlement/mod.rs`
- **Contract / Entry Points:** `src/strategic/settlement/town_rollup.rs` → `pub fn rollup_district_site_counts(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. First values live in one RON table.
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 3. A town with a shortage builds homes, fills them and stops. Losing homes starts it again.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [AD-MASK-VIEW] Show where hills hide targets from a radar
- **Track:** B | **Wave:** 81 | **Status:** [OPEN] | **Depends On:** None
- **Found 2026-12-24 (plan sweep):** The rings show range and horizon only, so a radar behind a hill looks as good as one on top.
- **Subsystem Scope:** `src/combat/air_defense/placement_preview.rs` | **Edit Scope:** `src/combat/air_defense/placement_preview.rs`, `src/combat/air_defense/coverage.rs`
- **Contract / Entry Points:** `src/combat/air_defense/placement_preview.rs` → `pub fn publish_ad_placement_preview_system(`
- **Hard Constraints (Bevy 0.20):** Use the line-of-sight test in `terrain_los.rs`; no second one. View only, the tracks do not change. Work out sectors once per tile and height, not every frame.
- **Acceptance & Verification Gate:** [Air defence plan](plan_air_defense_v1.md), left over from AD-7. While placing a radar, and in the coverage view, land and air it cannot see behind hills is shaded. The view agrees with what the radar tracks. Play check: place a radar behind a ridge, then on it.
- **In review 2026-12-24 (patches read, not built):** A patch hatches and outlines ground hidden by hills, with the same sight rule as the tracks. Also fixed in it: the sight cache kept one answer per patch of ground whatever the height of the target, so a hidden low missile could hide a high aircraft; and the placement ring took the map position for mast height.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib air_defense
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [EDIT-ROADS] Keep drawn roads when playing an edited map
- **Track:** B | **Wave:** 81 | **Status:** [OPEN] | **Depends On:** None
- **Found 2026-12-24 (plan sweep):** [Hydrology plan](plan_glacial_hydrology_v1.md) states that unbaked road markers are lost.
- **Subsystem Scope:** `src/gui/editor/map_editor/play.rs` | **Edit Scope:** `src/gui/editor/map_editor`
- **Contract / Entry Points:** `src/gui/editor/map_editor/play.rs` → `fn open_generated_world_in_editor(`
- **Hard Constraints (Bevy 0.20):** Roads reach the game through the corridor funnel only. Unchanged maps give back the same world.
- **Acceptance & Verification Gate:** Road markers drawn in the map editor and not baked are in the game after "Play this map", or the player is told before starting that they will be left out. Play check: draw one road, play the map, find the road.
- **In review 2026-12-24 (patches read, not built):** A patch lays the road markers of a loaded map when it is played, without a bill, and reports stretches that cannot be laid. Left: the editor has no way to place a marker (`place_road_marker` has no caller) or to bake, so the play check needs that tool first. All markers of a map join into one line.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib map_editor
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 82

### [GROW-NEED] Towns build what they lack most
- **Track:** B | **Wave:** 82 | **Status:** [PROPOSED] | **Depends On:** GROW-COUNT
- **Resume when:** The operator approves steps 3 to 9 of the plan.
- **Subsystem Scope:** `src/strategic/settlement/need_utility.rs` | **Edit Scope:** `src/strategic/settlement/need_utility.rs`, `src/strategic/settlement/faction_step.rs`
- **Contract / Entry Points:** `src/strategic/settlement/need_utility.rs` → `pub fn rank_town_need(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. 
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 4. Table tests for each need, and three towns with needs all build. Missing power is never answered with a warehouse.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib need_utility
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 83

### [GROW-PLACE] Suit the land to the building
- **Track:** B | **Wave:** 83 | **Status:** [PROPOSED] | **Depends On:** GROW-COUNT
- **Resume when:** The operator approves steps 3 to 9 of the plan.
- **Subsystem Scope:** `src/strategic/settlement/growth_site.rs` | **Edit Scope:** `src/strategic/settlement/growth_site.rs`
- **Contract / Entry Points:** `src/strategic/settlement/growth_site.rs` → `pub fn tiles_by_distance(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. Reuse the site commit checks.
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 6. Shops prefer corners, industry the edge. Every block keeps a way in and one shared open space.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib growth_site
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [GROW-WAR] Towns stop building under fire
- **Track:** B | **Wave:** 83 | **Status:** [PROPOSED] | **Depends On:** GROW-NEED
- **Found 2026-12-24 (plan sweep):** `defend_town` still answers a threat with a warehouse on that tile.
- **Resume when:** The operator approves steps 3 to 9 of the plan.
- **Subsystem Scope:** `src/strategic/settlement/faction_step.rs` | **Edit Scope:** `src/strategic/settlement/faction_step.rs`
- **Contract / Entry Points:** `src/strategic/settlement/faction_step.rs` → `pub fn select_faction_growth(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. 
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 8. No new start near an active threat, repairs before new buildings, no warehouse on a threatened tile.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib faction_step
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [GROW-CONTROL] Show why a town builds, and let a no count
- **Track:** B | **Wave:** 83 | **Status:** [PROPOSED] | **Depends On:** GROW-NEED
- **Found 2026-12-24 (plan sweep):** Reject only removes the row; the same proposal comes back.
- **Resume when:** The operator approves steps 3 to 9 of the plan.
- **Subsystem Scope:** `src/strategic/settlement/policy.rs` | **Edit Scope:** `src/strategic/settlement/policy.rs`, `src/gui/hud/growth_approve_panel.rs`
- **Contract / Entry Points:** `src/strategic/settlement/policy.rs` → `pub fn reject_top_waiting_growth_proposal(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. 
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 9. Each waiting building shows its reason. Reject holds that type in the district for one game day. Land can be marked to keep clear, and the mark is saved.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::policy
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 84

### [GROW-CATALOG] Town buildings with real art and costs
- **Track:** B | **Wave:** 84 | **Status:** [PROPOSED] | **Depends On:** GROW-NEED
- **Resume when:** The operator approves steps 3 to 9 and says who pays: the owning faction's stock (recommended), or a stock of the town.
- **Subsystem Scope:** `src/construction/checked_site_commit.rs` | **Edit Scope:** `assets/configs/buildings`
- **Contract / Entry Points:** `src/construction/checked_site_commit.rs` → `pub fn commit_placement_checked_sites_system(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. Material comes through the existing deliveries.
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 5. House, row house, shop, grocery and hall have a catalog row, a bill and workers. A cut road slows the town.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [GROW-STREETS] A full town opens a new street
- **Track:** B | **Wave:** 84 | **Status:** [PROPOSED] | **Depends On:** GROW-PLACE
- **Resume when:** The operator approves steps 3 to 9 of the plan.
- **Subsystem Scope:** `src/strategic/settlement/road_skeleton.rs` | **Edit Scope:** `src/strategic/settlement/road_skeleton.rs`
- **Contract / Entry Points:** `src/strategic/settlement/road_skeleton.rs` → `pub fn settlement_road_skeleton(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. Streets go through the corridor funnel.
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 7. One block at a time, never over water, a front line, player land or a drawn limit. Manual districts wait for approval.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_skeleton
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 85

### [MACH-WAY] Say what blocks a work site and plan the way in
- **Track:** B | **Wave:** 85 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/corridor_works.rs` | **Edit Scope:** `src/construction/corridor_works.rs`
- **Contract / Entry Points:** `src/construction/corridor_works.rs` → `pub fn supply_works_bill(`
- **New file:** `way_in.rs` in `src/construction`.
- **Hard Constraints (Bevy 0.20):** The planner is a pure function and changes no ground. Same rule for every owner and every kind of works. No rule for one map.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), steps 2 to 4. A site without a way in names the tile and the cause within a minute, in the event list and on its card. The plan lists tiles, cut, fill and time, or says why there is none. Deep water is never filled. Play check: break the road to a repair and read the reason.
- **Progress (2026-12-24):** Planner and detection are written and reviewed, not merged or built in the game. Run alone, the planner passes its 8 tests. A site behind water is answered in under 1 ms, an open 40-tile way in 11 ms, a site behind a cliff in 69 ms at most once per 300 order ticks. Still to do: the line on the site card, the way on the map, another drop point on reachable ground, trees in the way, and a play check.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib way_in
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts repair,trucks_held
```

### [MACH-ART] Make a bulldozer, digger, loader and grader in the vehicle pipeline
- **Track:** C | **Wave:** 85 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp`, `assets/configs/vehicles/grammar`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Same file and seed, same shape. No generated pictures. Published only after review.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Art. Schema, editor preview, model build and the four families carry implements. A review sheet shows each in eight directions, at rest and working, beside a truck. Player check: the operator accepts the look.
- **Progress (2026-12-24):** Four machines drawn and reviewed; 103 vehicle tests pass on copies and the ten older vehicles are unchanged. Waiting for the operator to accept the look. Still to do: the grader blade is hard to see when small, sprite sheets, the Blender model.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [MACH-MESH] Draw arms, blades and buckets from the vehicle file
- **Track:** B | **Wave:** 85 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `src/presentation/vehicle_voxel_mesher.rs`, `src/presentation/vehicle_grammar`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** One shared mesh with moving groups. Vehicles without implements keep the mesh they have today. Display only.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Art. The game loads the new files, and each implement turns about its pivot with its children. An unknown parent or a loop is refused at load. Play check: existing vehicles look the same.
- **Progress (2026-12-24):** Written and reviewed, not merged or built. Machines draw with implements at rest; a wreck loses them.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 86

### [MACH-FLEET] Buy, park, send and call back machines
- **Track:** B | **Wave:** 86 | **Status:** [OPEN] | **Depends On:** MACH-MESH
- **Subsystem Scope:** `src/economy/logistics/orders/fleet_growth.rs` | **Edit Scope:** `src/economy/logistics/orders/model.rs`, `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/fleet_growth.rs`
- **Contract / Entry Points:** `src/economy/logistics/orders/fleet_growth.rs` → `pub fn depot_may_build(`
- **Hard Constraints (Bevy 0.20):** The order simulation stays the only writer of vehicles. A machine is never given cargo. Older saves load.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Who owns what. A depot buys a machine from its stock and parks it in two bays. It drives to a job and back by road, can be lost to a flood, and is saved. Play check: buy a bulldozer and send it to a site.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib fleet_growth
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts logistics
```

## Wave 87

### [MACH-JOB] Machines open the way to a blocked site
- **Track:** B | **Wave:** 87 | **Status:** [OPEN] | **Depends On:** MACH-WAY, MACH-FLEET
- **Subsystem Scope:** `src/terrain/ground_deform.rs` | **Edit Scope:** `src/construction/site_repair.rs`
- **Contract / Entry Points:** `src/terrain/ground_deform.rs` → `pub fn drain_ground_deform_system(`
- **New file:** `ground_jobs.rs` in `src/construction`.
- **Hard Constraints (Bevy 0.20):** The ground queue stays the only way to change height. Work stops with pause and follows time scaling. Volume is counted.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), steps 3 to 5. A blocked site opens a job; machines or a hand crew work it off from the reachable end, and trucks follow. A lost machine leaves the job open; a save keeps its progress. Play check: break the dam and watch the repair finish.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib ground_jobs
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts repair,trucks_held
```

## Wave 88

### [MACH-LOOK] Show machines at work
- **Track:** B | **Wave:** 88 | **Status:** [OPEN] | **Depends On:** MACH-JOB, MACH-ART
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `src/render/pixel_world`, `src/presentation`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn part_pose(`
- **Hard Constraints (Bevy 0.20):** Display only. Reduced motion holds arms still. One body per machine.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Machines. Blade, arm and bucket move while the machine works and rest while it drives, in 3D and on the 2D map. Play check: tell the four machines apart at normal zoom.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_voxel
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [MACH-CARD] Buy and send machines from the yard card
- **Track:** B | **Wave:** 88 | **Status:** [OPEN] | **Depends On:** MACH-JOB
- **Subsystem Scope:** `src/gui/hud/yard_card_section.rs` | **Edit Scope:** `src/gui/hud/yard_card_section.rs`, `src/gui/hud/repair_card_section.rs`
- **Contract / Entry Points:** `src/gui/hud/yard_card_section.rs` → `pub fn ask_yard_extensions_system(`
- **Hard Constraints (Bevy 0.20):** The card only sends requests. Every value comes from the published summary.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Yards and purchase. The yard card buys, sends, calls back and switches automatic sending. The site card shows what blocks it, the planned way and progress. Play check: do all of it with the keyboard.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib yard_card
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 89

### [STU-ROLE-GAME] The game reads vehicle roles from one file
- **Track:** B | **Wave:** 89 | **Status:** [OPEN] | **Depends On:** None
- **New file:** `vehicle_roles.rs` in `src/presentation`; `vehicle_roles.ron` in `assets/configs/vehicles`.
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `src/presentation/vehicle_atlas.rs`, `src/presentation/formation_view.rs`, `src/presentation/truck_view.rs`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs` → `pub fn family_for_unit_kind(`
- **Hard Constraints (Bevy 0.20):** Looks only: no role changes speed, load or price. A bad file falls back to the built-in families. No picture changes with the first file.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), Roles. One lookup replaces the three fixed lists. Tests cover the default file, a swap, a wrong kind and a missing file.
- **Progress (2026-12-24):** Written and reviewed on copies; not merged or built. The role file waits with the machine files.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [STU-ROLE-EDIT] Give a vehicle its role in the Studio
- **Track:** B | **Wave:** 89 | **Status:** [OPEN] | **Depends On:** None
- **New file:** `vehicle_roles.py` in `tools/mcp/python/rust_engine_mcp`, `vehicle_role_panel.py` in `tools/mcp/art_pipeline_suite`.
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/scrollable.py`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs` → `pub fn validate_vehicle_grammar(`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), Roles. The panel lists fitting roles, who holds each now, both outlines at one scale and a size warning against a parking bay. It saves with undo.
- **Progress (2026-12-24):** Written and reviewed on copies; 15 tests pass. Not merged or placed on the page. Missing: outlines at game size, light theme.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_editor.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [STU-LAYERS] One layer list, first used in Equipment kits
- **Track:** B | **Wave:** 89 | **Status:** [OPEN] | **Depends On:** None
- **New file:** `layer_list.py` in `tools/mcp/art_pipeline_suite`.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/kit_workspace.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers. Hidden is never saved or published.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), One workspace. Show, lock and show alone work by mouse and keyboard. A locked part cannot be moved by accident; a hidden part is still published.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_kit_workspace.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [STU-NAV] Header tabs, unsaved marks and pop-up rules
- **Track:** B | **Wave:** 89 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/studio_shell.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), One workspace. Tabs in the order of the plan; a dot for unsaved work; Back returns to the same place. At 1280 x 720 and 150 percent every tab can be reached. Esc closes a pop-up and gives the keyboard back.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_navigation.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [STU-VEH-CHECKS] Move vehicle checks and tags to the Vehicles page
- **Track:** B | **Wave:** 89 | **Status:** [OPEN] | **Depends On:** None
- **New file:** `vehicle_checks_panel.py` in `tools/mcp/art_pipeline_suite`.
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/vehicle_workspace_panel.py`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs` → `pub fn validate_vehicle_grammar(`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers. The old tab stays until the operator retires it.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), step 6. One panel shows the ten promotion checks, tags and history in plain words, with the fix for each. It finishes the open parts of APS-S1 and APS-S2.
- **Progress (2026-12-24):** Written and reviewed on copies; its tests pass. Not merged. A vehicle without sheets is no longer blocked.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_studio_panels.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [STU-EXPORT] Check and time the way from Studio export to game load
- **Track:** B | **Wave:** 89 | **Status:** [OPEN] | **Depends On:** None
- **New file:** `test_studio_export_load.py` in `tools/mcp/python/tests`.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/studio_promote.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Published files stay as they are. A test writes only to its own temporary folder.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), From Studio to game. A table names each published file, its writer, both checks, its reader, size and time. One test per kind sends a good and a bad file through both sides. Each difference or unread file gets a fix or a ticket.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_publish.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 90

### [STU-VEH-PARTS] Vehicle parts tree with arms and blades
- **Track:** B | **Wave:** 90 | **Status:** [OPEN] | **Depends On:** MACH-ART, STU-ROLE-GAME, STU-ROLE-EDIT, STU-LAYERS, STU-VEH-CHECKS
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/vehicle_editor.py`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs` → `pub fn validate_vehicle_grammar(`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), The artist's path. Implements can be added, edited, nested and posed. Copy a vehicle makes a new family. Role and check panels sit on the page. Player check: copy a truck, reshape it, give it a role and see it in the game.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_editor.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [STU-PLAN-LAYERS] Layers on the building plan
- **Track:** B | **Wave:** 90 | **Status:** [OPEN] | **Depends On:** STU-LAYERS, STU-NAV
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/plan_canvas.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers. Hidden is never saved or published.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), One workspace. Rooms, doors, equipment, lights, yard marks and height can be hidden, locked or shown alone. Brushes skip locked layers and say so.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_shell.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [STU-FLOW] Few steps and quick answers on every Studio tab
- **Track:** B | **Wave:** 90 | **Status:** [OPEN] | **Depends On:** STU-NAV
- **New file:** `test_studio_flow.py` in `tools/mcp/python/tests`.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/studio_shell.py`, `tools/mcp/art_pipeline_suite/design_lab.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Keyboard reach and readable contrast in both themes. Nothing is published by a test.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), Flow on every tab. A test walks each tab through its real controls, counts steps and measures times against the table. What misses the goal is fixed or gets a ticket. Player check: the operator does one full pass per tab.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_navigation.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 91

### [STU-PAINT] Paint a vehicle or kit from a material
- **Track:** B | **Wave:** 91 | **Status:** [OPEN] | **Depends On:** STU-VEH-PARTS
- **Subsystem Scope:** `src/presentation/vehicle_grammar/validate.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/material_workspace.py`, `tools/mcp/art_pipeline_suite/vehicle_editor.py`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/validate.rs` → `pub fn validate_vehicle_grammar(`
- **Hard Constraints (Bevy 0.20):** Every edit can be undone. Keyboard reach and readable contrast in both themes. The Studio writes no simulation numbers. The page says that vehicles use the colour, not the texture.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), One workspace. A part takes its colour from a material; a material lists the walls, kits and vehicles that use it, with links both ways.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_material_workspace.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 92

### [STU-LINKS] Link related Studio pages and search them all
- **Track:** B | **Wave:** 92 | **Status:** [OPEN] | **Depends On:** STU-NAV, STU-VEH-PARTS, STU-PAINT
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/studio_shell.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Keyboard reach and readable contrast in both themes. No old page is removed without the operator's approval.
- **Acceptance & Verification Gate:** [Main Studio and old catalogue](plan_studio_editors_v1.md#main-studio-and-old-catalogue). A test opens every link and comes back to the same item. Search finds one of each kind and opens its page.
- **Progress (2026-12-24):** Traced: [link map](handoff/studio_links_v1.md). Pieces L1 to L8. L1 to L5 come first; they do not wait for the vehicle page.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_navigation.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 93

### [STU-CATALOG] Bring the old catalogue pages up to the new Studio
- **Track:** B | **Wave:** 93 | **Status:** [OPEN] | **Depends On:** STU-LINKS
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/app.py`, `tools/mcp/art_pipeline_suite/domain_router.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Keyboard reach and readable contrast in both themes. No old page is removed without the operator's approval.
- **Acceptance & Verification Gate:** [Main Studio and old catalogue](plan_studio_editors_v1.md#main-studio-and-old-catalogue). Every old page has its place, title, purpose, current look and way back. Buttons that call programs which no longer exist are gone.
- **Progress (2026-12-24):** Traced: [link map](handoff/studio_links_v1.md). All 15 old pages open and return. Found: Ctrl+1 to 3 stop working after an old page, Cancel stays open, five "Use" buttons change nothing, Run lod0 batch calls a removed program. Pieces C1 to C5; page removals R1 to R8 wait for the operator.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_windows.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
