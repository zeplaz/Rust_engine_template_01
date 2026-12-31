# Open work board

**Current pickup (28 December).** [Ranked assignments and holds](handoff/README.md#current-pickup) · [Game UI review](plan_game_ui_redesign_v1.md#review-and-next-batch) · [Wave 132](#wave-132). CAT-9-REFIT settled queue policy. Verify waiting and cancellation under PLAY-UI-FLOW before releasing PLOT-INSTALL.

**2026-12-16 · master · Rust + Bevy 0.20** · [Rules](../../AGENTS.md) · [Index](codebase_index_v1.md) · [Programs](development_plan_index.md) · [Testing](../../docs/TESTING.md) · [Done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)

**Programme backlog.** Use the ranked pickup above for the current round. The rows below group outstanding work by subject.

| # | Work | Tickets |
|:--|:--|:--|
| 0Q | Priority quality investigation: coverage/harness pilot done; establish bounded mutation baseline and reduce repeated compilation | QUALITY-HARNESS-SCOPE, QUALITY-MUTATION-QUEUE, QUALITY-MUTATION-WORKSPACE |
| Batch 30 | Outstanding play checks | CHECK-ROAD-RECOVERY, CHECK-DAM-OPERATIONS, CHECK-STUDIO-PARITY |
| 1 | Repair and flood: broken dams, buildings, bridges and roads come back; trucks survive | REPAIR-BILL, DAM-REPAIR, ROAD-REPAIR, TRUCK-FLOOD |
| 1b | Work sites that trucks cannot reach: say why, then machines open the way | MACH-WAY, MACH-ART, MACH-LOOK, MACH-CARD |
| 1c | Studio: vehicle roles, parts, paint, tabs and layers in one workflow | STU-EXPORT, STU-FLOW, STU-LINKS, STU-CATALOG |
| 1d | Studio: one shared look and grown-pad parity follow-up | STUDIO-LOOK, PLOT-LOD-HEIGHT |
| 2 | Clicks and the first minute of a game | CLICK-OFFSET, FIRST-YARD, BASE-TIDY |
| 3 | Frame rate | REV-PERF |
| 4 | Small faults a player meets | FA-PAUSE, AD-6-8, PG-6, MINIMAP-FLOOD, WATER-FRAMES |
| 5 | Yard tiers and the last truck faults | TY-TIERS, TY-LOTS, ROAD-GAME-LAB, VPART-TRUCKS |
| 6 | Power recovery after an outage | PG-20, PG-19 |
| 7 | Saves: menu load and tree burn ages | SAVE-8, SAVE-BURN-AGE |
| 8 | In code, one shared play check closes several | AD-11, RPC-3-001, FA-3, FA-6 |
| 9 | Gaps found by the plan sweep | AD-MASK-VIEW |
| 10 | Bridges and trees by eye | BRIDGE-REWORK, VEG-SMOOTH |
| 11 | AI projects, then trade | SETTLE-PROJECT, TRADE-GATE, TRADE-LEVELS |
| 12 | Trains carry nothing (the test map's rail link must build first) | RL-10, RL-2 |
| 13 | Same result at every game speed (schedule patch still needs the operator's approval) | PH-1 |
| 14 | Large maps and the building library | WS-1, LIB-2 |
| 15 | Studio leftovers | U-6, PK-6, FB-8 |
| 16 | Towns that grow by need, once the operator approves steps 3 to 9 | GROW-COUNT, GROW-NEED, GROW-PLACE, GROW-WAR, GROW-CONTROL, GROW-CATALOG, GROW-STREETS |
| 17 | Fuels named correctly, and gas as a product | FUEL-SORT, LNG-CHAIN, LNG-STOCK, LNG-KITS, LNG-FIRE, LNG-PROCESS, LNG-PORT, LNG-HEAT, VEH-FUEL |
| 18 | Ports and ships for every cargo | PORT-BASE, SHIP-FREIGHT |

**The live-run hold is lifted.** Where an older card says *OPS-WATCH clears*, that condition is met.

**After the list (operator 2026-12-17):** [engine ↔ Studio parity](plan_engine_studio_parity_v1.md) (**adopted** 12-17) then [Command Studio](plan_command_studio_v1.md), waves 29–33. Parity also builds the first leaf crate (PAR-PKG) for the crate split. Except the operator-elevated P0 ART-TILE-LIMIT/PAR-PKG extent repair, it never overtakes the list above. Find subjects in the [keyword index](keyword_index_v1.md) before opening plans.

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
| Artist Studio package, rotation, pad clearing, masks and door spans, civic growth and the shared day clock | SEI-0, APS-PROMO-DOOR, TOWN-CIVIC |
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

Earlier [access work](plan_artist_parity_v2.md#multi-sided-access-and-truck-service-space) and [Studio authoring](plan_studio_authoring_pass_v1.md#ordered-work) are historical context. Dispatch only IDs below.


- [Wave 1](#wave-1) · Power ownership and independent checks · STUDIO-LOOK, PG-20, PG-11, UI-7, FA-PAUSE, RL-10
- [Wave 2](#wave-2) · Grid baseline, feedback and truck contracts · PG-13, PG-14, TRK-1, ROOM-1, AD-9, AD-11, DR-3, DAM-LOOK, AIR-STILLS
- [Wave 3](#wave-3) · Fuel evidence and truck queues · TRK-2
- [Wave 4](#wave-4) · Overload, lights, recovery and road contact · PG-17, PG-18, PG-19, TRK-3
- [Wave 5](#wave-5) · Factory cues, flood, supply and road evidence · FB-2, FA-3, DF-CHANNEL, CHAIN, RD-FLOW, RD-9, DR-4, AD-6-8, TY-2, PK-CHEM
- [Wave 6](#wave-6) · Operating effects and long-run checks · FB-6, TRK-4, FA-6, DF-LONG, RD-10, TY-3, LIB-2, PK-6
- [Wave 7](#wave-7) · Yards, rail blocks and visual checks · FB-7, RL-2, TY-1, TY-4, TY-5, SAVE-8, WATER-LAB, LOD-HALO, SHORE, FB-8, F7-F8, RND-02, CSP-NAME
- [Wave 8](#wave-8) · Clock and bounded subsystem work · PH-1, TY-LOTS, RL-1, DX-3
- [Wave 9](#wave-9) · Active fields, vehicles and town display · PH-3, RL-3, DX-4, TOWN-9
- [Wave 10](#wave-10) · Water, junctions and studio tools · FB-9, PH-4, RL-4, ROAD-MESH, PG-6
- [Wave 11](#wave-11) · Attention, machinery, queues and presets · FB-10, PH-6, RL-5, RPC-3-001
- [Wave 12](#wave-12) · Terrain, rail and vehicle tooling · WS-1, WG-1, RL-6, RL-8, U-6, FEAT-9
- [Wave 13](#wave-13) · Residency, species and street edges · WS-2, RL-7, FEAT-14, FEAT-18
- [Wave 14](#wave-14) · Generation and shared fields · WS-3, RL-9, FEAT-5, FEAT-6
- [Wave 15](#wave-15) · Overview, persistence and utilities · WS-4, WS-5, WS-8, FEAT-15, PAR-READY
- [Wave 16](#wave-16) · World consumers and power sample · WS-6, WS-7, FEAT-16, FEAT-17, PG-SAMPLE
- [Wave 17](#wave-17) · Scale gate and plan reviews · WS-9, REV-WATER, REV-STAND, REV-SENSORY, REV-FRONT, REV-DAMAGE, REV-IO, REV-WSS, REV-PERF, REV-ART
- [Wave 18](#wave-18) · Proposals, operator checks and baseline · DR-7, LV-GRADE, SHIP, D-7, APS-PROMO-GRAM, TOWN-CIVIC, APS-VEH-SHEETS, SAVE-BURN-AGE, RD-LINE, VD-1, PT-6
- [Wave 19](#wave-19) · Conditional work and deferrals · CIVIC-SCENE, DR-5, CS-1, WH-V2, J-3, WARN-24, EXEC-05, DEFER-BOOKS, DEFER-RESTOCK, W5, GPU-TERRAIN, PH-RIGID, DR-DEST-PVS, DR-DEST-HIZ, DR-DEST-MESHSHADER, DX-7
- [Wave 20](#wave-20) · Interchange and terrain boundaries · J-6, DR-8, CS-2
- [Wave 21](#wave-21) · Presentation boundary review · DR-6, CS-3
- [Wave 22](#wave-22) · Simulation boundary review · DR-9, CS-4
- [Wave 23](#wave-23) · Client boundary review · CS-5
- [Wave 24](#wave-24) · Harness migration review · CS-6
- [Wave 25](#wave-25) · Rebuild comparison · CS-7
- [Wave 26](#wave-26) · [Architecture follow-ups](plan_astra_handoffs_v1.md) · CIVIC-FIT
- [Wave 29](#wave-29) · [Third path](plan_program_sequence_v1.md#third-path--player-features-and-gameplay-needs): parity and early decisions · GN-JAM
- [Wave 30](#wave-30) · Command Studio single-player packages · CSP-PRICE, CSP-LIVE, CSP-SAVE, CSP-RIGHTS
- [Wave 31](#wave-31) · Build menu and trade contracts · CSP-MENU, CSP-TRADE, CAT-7
- [Wave 32](#wave-32) · Requests and network (later) · CSP-REQ, CSP-NET

- Road Lab topology and reporter ROADLAB-R1/R4: [verified done](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)
- [Wave 42](#wave-42) - Active truck closure authority and graph scaling: ROADLAB-ROUTE-PERF, ROADLAB-ALLOC-PERF

- [Wave 54](#wave-54) - ROAD-GAME-LAB, START-SPREAD
- [Wave 57](#wave-57) - BRIDGE-REWORK, ART-SPATIAL-SERVICE
- [Wave 63](#wave-63) - STU-OLD-TABS
- [Wave 66](#wave-66) - What lost parts do: VPART-TRUCKS
- [Wave 68](#wave-68) - Trees, first AI town steps, trade permission: VEG-SMOOTH, TRADE-GATE
- [Wave 69](#wave-69) - SETTLE-PROJECT, TRADE-LEVELS
- [Wave 70](#wave-70) - SETTLE-SOURCE, TRADE-DEALS
- [Wave 71](#wave-71) - SETTLE-SELL
- [Wave 72](#wave-72) - SETTLE-BUY, SETTLE-VIEW, TRADE-AI
- [Wave 73](#wave-73) - TRADE-VIEW
- [Wave 74](#wave-74) - Later, after barter works: TRADE-CURRENCY
- [Wave 75](#wave-75) - CLOUD-1, EVIDENCE-DUMP, BASE-TIDY
- [Wave 76](#wave-76) - Truck yard tiers, road repair: TY-TIERS, ROAD-REPAIR
- [Wave 77](#wave-77) - First yard, then trucks: FIRST-YARD
- [Wave 79](#wave-79) - Faults found on 2026-12-24: CLICK-OFFSET, WATER-FRAMES, COVER-EDGE, MINIMAP-FLOOD, ROUND-ERRORS
- [Wave 80](#wave-80) - Dam repair and stranded trucks: REPAIR-BILL, TRUCK-FLOOD, DAM-REPAIR
- [Wave 81](#wave-81) - Gaps found by the plan sweep: GROW-COUNT, AD-MASK-VIEW
- [Wave 82](#wave-82) - Town growth: choose by need: GROW-NEED
- [Wave 83](#wave-83) - Town growth: land, war, player control: GROW-PLACE, GROW-WAR, GROW-CONTROL
- [Wave 84](#wave-84) - Town growth: real buildings and new streets: GROW-CATALOG, GROW-STREETS
- [Wave 85](#wave-85) - Machines: find the way in, vehicle format, art: MACH-WAY, MACH-ART
- [Wave 88](#wave-88) - Machines: look and cards: MACH-LOOK, MACH-CARD, MACH-AI
- [Wave 89](#wave-89) - Studio: roles, layers, tabs and checks: STU-EXPORT
- [Wave 90](#wave-90) - Studio: vehicle parts and plan layers: STU-REVIEW, STU-FLOW
- [Wave 92](#wave-92) - Studio: links and search: STU-LINKS
- [Wave 93](#wave-93) - Studio: old catalogue: STU-CATALOG
- [Wave 94](#wave-94) - Shared play checks for roads, DamFlood and Studio: CHECK-ROAD-RECOVERY, CHECK-DAM-OPERATIONS, CHECK-STUDIO-PARITY
- [Wave 96](#wave-96) - Vehicle hulls: read chamfered parts (HULL-SLOPE adopted 2026-12-26): HULL-MESH
- [Wave 97](#wave-97) - Vehicle hulls: reshape and working pose: HULL-DETAIL, HULL-POSE
- [Wave 98](#wave-98) - Vehicle hulls: play check: CHECK-HULL-LOOK
- [Wave 99](#wave-99) - Studio, plot installation and play UI checks: STU-ONE-LOOK, PLOT-INSTALL, PLAY-UI-FLOW, UI-DEV-SWEEP, STU-PASS-RECON
- [Wave 100](#wave-100) - Deep review: map, state and trace before changing ([rule](rule_deep_review_v1.md)): AUDIT-ORDER, AUDIT-HIDDEN, INV-SAVE, INV-DOMAIN, TRUST-LOAD, TRUST-TOOLS, SPEC-PICK
- [Wave 101](#wave-101) - Deep review: ranked order, damaged saves and one save path: AUDIT-RANK, INV-FUZZ, SAVE-KERNEL
- [Wave 103](#wave-103) - Production: trace, and doctrine figures into config: PROD-TRACE
- [Wave 104](#wave-104) - Production (PROD-MODEL adopted 2026-12-26): recipe by owner, designs by model: PROD-OWNER, PROD-KEY
- [Wave 105](#wave-105) - Production: lines and runs, and picking a run from the library: PROD-LINES, PROD-LIB-UX
- [Wave 106](#wave-106) - Production: batch quality to units: PROD-BATCH
- [Wave 107](#wave-107) - Production (PROD-VEH adopted 2026-12-26): armour hulls as stock: PROD-HULLS
- [Wave 108](#wave-108) - Vehicle upgrades (VUP-KITS adopted 2026-12-26): retrofit mode and recall: VUP-RETROFIT
- [Wave 111](#wave-111) - Equipment carved where and as hard as it was hit: DMG-LOOKS
- [Wave 116](#wave-116) - All buildings: inventory: BLD-INVENTORY
- [Wave 117](#wave-117) - All buildings: bring each family into the Studio model, batch by batch: BLD-BATCH
- [Wave 118](#wave-118) - All buildings: generator street side, kits for plants without one, and whether units set every plant's numbers: KIT-FAMILIES, KIT-NUMBERS
- [Wave 119](#wave-119) - Real building size (BLD-SCALE adopted 2026-12-26): one limit raised to 65 536 bays, equipment redrawn at about 0.7: SCALE-LIMIT, SCALE-KITS
- [Wave 120](#wave-120) - Real building size: unit counts and lots per plant, batch tool uses them: SCALE-PLANTS, SCALE-BATCH
- [Wave 121](#wave-121) - Aluminium plants rebuilt from the reference smelters, and the chain questions they raise: ALU-PLANTS, ALU-CHAIN
- [Wave 125](#wave-125) - Grown-pad live follow-up: PLOT-LOD-HEIGHT
- [Wave 129](#wave-129) - Quality harness execution scope and throughput: QUALITY-HARNESS-SCOPE
- [Wave 130](#wave-130) - Risk-ranked full-file mutation backlog: QUALITY-MUTATION-QUEUE
- [Wave 131](#wave-131) - Engine mutation workspace isolation and throughput: QUALITY-MUTATION-WORKSPACE
- [Wave 133](#wave-133) - Stored contents and secondary fires: HAZ-CONTENTS, HAZ-TILE
- [Wave 141](#wave-141) - Resident site rendering: GPU-SITE-LIGHT, GPU-SITE-RESIDENT, GPU-SITE-CULL, GPU-SITE-INDIRECT, GPU-OCCLUSION
- [Wave 142](#wave-142) - Fuel names and the LNG contract: FUEL-SORT, LNG-CHAIN
- [Wave 143](#wave-143) - LNG stock, delivery and kits: LNG-STOCK, LNG-KITS
- [Wave 144](#wave-144) - LNG fire, gas processing and ports: LNG-FIRE, LNG-PROCESS, PORT-BASE
- [Wave 145](#wave-145) - Ships and gas heating: SHIP-FREIGHT, LNG-HEAT
- [Wave 146](#wave-146) - LNG by sea and fuel for vehicles: LNG-PORT, VEH-FUEL
- [Wave 147](#wave-147) - Fire department contract: FIRE-DEPT
- [Wave 148](#wave-148) - Fire water, engines and stations: FIRE-WATER, FIRE-ENGINE
- [Wave 149](#wave-149) - Sending fire engines: FIRE-ORDER
- [Wave 150](#wave-150) - Vehicle wrecks on roads: TRUCK-WRECK
- [Wave 151](#wave-151) - Work yards sized, dressed and managed: WORKS-YARD
- [Wave 152](#wave-152) - Depots order and extend, rail: DEPOT-JOBS, DEPOT-GROW, DEPOT-RAIL
- [Wave 153](#wave-153) - Depots share a road: DEPOT-SHARE
- [Wave 154](#wave-154) - Repairs close one lane: DEPOT-LANE
- [Wave 155](#wave-155) - Lighting and grid: LIGHT-FIX, LIGHT-OPTIONS, GRID-FREQ
- [Wave 156](#wave-156) - Lighting and grid: LIGHT-POOL, GRID-SHED
- [Wave 157](#wave-157) - Lighting and grid: LIGHT-KINDS, GRID-VOLT
- [Wave 158](#wave-158) - Lighting and grid: LIGHT-BEAM, GRID-START
- [Wave 159](#wave-159) - Lighting: LIGHT-STREET-STUDIO, LIGHT-ROADS
- [Wave 160](#wave-160) - Lighting and grid: LIGHT-TOOL, GRID-ACDC
- [Wave 161](#wave-161) - Lighting: LIGHT-LOAD

## Wave 1

### [STUDIO-LOOK] Leftover looks from the Studio round
- **Track:** C | **Wave:** 1 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/scenario/studio_plot.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/scenario/studio_plot.rs` → `pub fn seed_studio_plot_sites_system(`
- **Hard Constraints (Bevy 0.20):** Review only. File a card for any fault found. No global schedule or FlatBuffers edits.
- **Request (operator, 2026-12-23):** Collected from closed cards so the rest of the round could close.
- **Acceptance & Verification Gate:** See each once in play, by the operator or in a shared run. 1. Diesel smoke at night, when solar gives nothing. 2. A dry diesel tank is reported and stops the plant. 3. Fans turn on a running plant. 4. Lamps are lit on the first frame of a night run. 5. A struck copy matches the Studio damage preview. 6. A struck Reinforced building keeps its frame. 7. A Studio entrance faces its street at the painted door.
- **Sweep 2026-12-27:** Reviewed debug_runs/live_1223/plume_backup/game_capture.png. Plumes and lit flares visible, but dump dispatch includes gas and wind. Cannot attribute smoke to diesel or infer fan motion. Item 13 shares CHECK-HULL-LOOK outcome 4.
- **Also checks (merged 2026-12-24):** (8) Paused and shut-down plants stop their plumes as the Studio preview shows, and roads stay legible under running plumes ([contract](plan_slice_c_sensory_v1.md#operating-effects)). (9) With Reduced motion on, voxel fans and flare light hold still and the static operating mark shows at every zoom. (10) The Studio Lighting step draws the plume at the chosen load. (11) Kit workspace by keyboard: disabled reasons and contrast pass; publish a taller flare, swap one of two, save, load, and only that one changed in game. (12) In that swap the pinned connector still joins its two ports in the Studio and in game. (13) A published vehicle size or colour change appears in game after a restart.
- **Merged cards:** Takes over FB-3, STUDIO-GAPS, STU-KIT-WORKSPACE, ART-KIT-CONTRACT, STU-VEH-EDITOR; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 200 --min-secs 20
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
- **Review 2026-12-27:** PowerFlowBook.buildings owns eligible demand; building_attach owns attachment, AI planner reads service/NoRoad. Prior Dam 9/26.5 MW, not 9/9. No new P4/terminal node or margin evidence; keep existing road/MV contract and hold. [Batch evidence](handoff/batch_1227_abc_v1.md).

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
- **Sweep 2026-12-27:** Scanned 432 dump candidates. 20261216_182902 P0Separate has coal at (3600,3592) dispatched 60 MW on island 1 but interconnect is 120 MW, above the <1 MW gate. Mixed owners [0,1] on that island also prevent PG-14 plant-colour proof. 20261216_215311 contains P1Tie and P1bOverload but no P0Separate for PG-13.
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
- **Review (2026-12-26):** Do F7-F8, REV-FRONT and AD-11 in this same run and record each outcome on its own card; they look at the same strip, tray and windows. Stills alone do not close this card: pair each with what the reviewer pressed and what happened. Step and time goals come from PLAY-UI-FLOW, including its transferred PLAY-UI-SCALE checks.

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
- **Evidence (2026-12-25):** Built and committed; the full library run passed for this part. One step is visible to every system in its frame (`SimControlSystemSet::LatchStep`). Left: the pause and step check in play.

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

### [DAM-LOOK] Inspect bridge, powerhouse and conductors
- **Track:** C | **Wave:** 2 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/power_lines/look.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/power_lines/look.rs`, `src/render/pixel_world/dam_look.rs` → `pub fn sag_polyline_3d(a: Vec3, b: Vec3, samples: usize, sag: f32) -> Vec<Vec3>`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Capture the paved bridge, toe powerhouse in `src/render/pixel_world/dam_look.rs`, and cable sag and fins. Check ground contact, continuity and silhouette at two zoom levels. Record the frame and view.
- **Sweep 2026-12-27:** OPS-WATCH released 2026-12-23. Seed 77 playcheck.py --scene dam --view voxel --frame 4600 --ticks 6100 --min-secs 25, VFX_CAPTURE_FOCUS=320,236,16 then 320,236,40. Reviewed debug_runs/rounds/closure_gpu_bridge/game_capture.png and closure_gpu_close/game_capture.png. Both logs clean. Continuous deck, six visible piers and joined ramps at both scales. Road markings stop at the pale ramps. Toe hall, conductors and crest progression remain unseen. Discard closure_bridge_close (old executable, mismatched shader, early exit). Fixed stale capture notes and verified 5 playcheck tests.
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

### [PG-17] Verify night lighting and the operations strip
- **Track:** C | **Wave:** 4 | **Status:** [PARTIAL] | **Depends On:** PG-16
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs`, `src/gui/hud/ops_strip_chips.rs`, `src/dev/sim_run_dump_power_lights.rs` → `pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState` · `pub fn power_chip_view(flow: Option<&PowerFlowBook>, wind: f32, solar: f32, offline: u32, trip: Option<&str>) -> PowerChipView`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Compare served and shed buildings in `src/render/pixel_world/power_lights.rs` with the readout in `src/gui/hud/ops_strip_chips.rs`. Both consume flow state. Inspect the counts published by `src/dev/sim_run_dump_power_lights.rs`. Pass the dump check when `power_lights.counts` is populated. Separately record a night observation of lit served buildings, outage indicators and the matching operations alarm. Leave an unseen night view on the operator list.
- **Evidence 2026-12-23:** Dump half passes: `power_lights.counts` in `20261216_215311` has 18 powered and 7 unpowered buildings. Left: a night look at the lights and the matching alarm.
- **Also checks (merged 2026-12-24):** At the overload stage one still shows served (1.0), short (0.35) and shed (dark) buildings side by side on surviving outer faces. Record whether 35 % reads as a shortage at play zoom. Night falls at 360 s + n x 480 s of game time.
- **Merged cards:** Takes over APS-PROMO-LIGHT; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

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
- **Bundle 2026-12-25:** Verified traffic and grading field ownership in sim_run_dump_traffic.rs and sim_run_dump_roads.rs. Still need a full-width roads_look capture.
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
- **Evidence (2026-12-25):** Built and committed; the full library run passed for this part. The picked track clears on a second click, when the tray closes or when the track is gone. Left: the operator assesses feel.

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

### [PK-CHEM] Add a chemical plant catalog and supply step
- **Track:** A | **Wave:** 5 | **Status:** [PROPOSED] | **Depends On:** PK-0
- **Subsystem Scope:** `src/economy/supply_chain.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/supply_chain.rs`, `assets/configs/industrial_supply_chains.json` → `pub fn insert_supply_chain_runtime(commands: &mut Commands, entity: Entity, def: &BuildingDefinition)`
- **Hard Constraints (Bevy 0.20):** Design gate. The economy owner decides inputs and outputs. No scenario-specific fixes. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Decide the chemical plant's place in a chain (inputs, products, power) and its kit recipe: reactor, column, storage and pipe rack required. Footprint comes from library variants. Trade-off and play check per the [design review](plan_studio_process_kits_v1.md#design-review).
- **Bundle 2026-12-25:** Read-only review found consumers but no Chemicals producer. IndustrialSupplyChainRole and insert_supply_chain_runtime own activation. Feedstock, water, labour and grid demand need economy review before implementation.
- **Decision needed:** Recommend existing abstract game resources Oil, Water, Labour and Electricity -> Chemicals, with existing reaction/separation/storage and required pipe rack; no new traded feedstock or adopted rates yet. Alternative: new dedicated feedstock, increasing chain complexity. See industrial_supply_chains.json, IndustrialSupplyChainRole, insert_supply_chain_runtime and [batch evidence](handoff/batch_1227_abc_v1.md). Test import vs domestic choice, yard fit, unmet-input readability.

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
- **Bundle 2026-12-25:** Two-texel filtering remains. The existing batch_1224s still shows the intact crossing. Need a timed post-breach still.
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
- **Batch 30 (2026-12-25)** `debug_runs/wrap30_full.log` · Small-screen wrapping and keyboard regressions passed. Era and space filters still need authoritative data.
- **Track:** B | **Wave:** 6 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/sim_build_picker_sheet.rs` | **Edit Scope:** `src/gui/hud/sim_build_picker_sheet.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `src/gui/hud/build_rail.rs`
- **Contract / Entry Points:** `src/gui/hud/sim_build_picker_sheet.rs` → `pub fn open_for_slot(&mut self, slot: ToolContext)`
- **Hard Constraints (Bevy 0.20):** Bevy UI only. Implements the adopted LIB-0 rule 6 window; no new decision. Until CAT-3 publishes `BuildingLibrary`, read `BuildingDefinitionRegistry` and `LibraryTaxonomy` through one adapter function in `sim_build_picker_panel.rs`, which CAT-3 swaps to the snapshot; never hardcode the category list. Placement still goes through the construction funnel. No dev panels. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Category tabs, subcategory list, variant card grid (thumbnail, footprint, cost, power, workers, outputs, units), detail pane, search and filters, recent and pinned. Keyboard navigation and focus across tabs, list and grid; disabled cards say why. The rail opens the library at its category. Tests: a rail slot opens the right tab; a new variant appears under its subcategory. Play check per the [building library](plan_studio_process_kits_v1.md#building-library-in-game).
- **Evidence 2026-12-23:** In code: library window with families, search and keyboard navigation (`src/gui/hud/sim_build_picker_panel.rs`). Open: no "no space" reason or era filter, recent and pinned last one session, Utilities opens the power sheet only, 840 px width on small screens, play check of the look.
- **Evidence 2026-12-23 (batch):** In code: the window fits small screens, recent and pinned buildings are saved per user, and Utilities opens the library. Left: the era filter and a "no space" reason have no data owner; a play check.
- **Also checks (merged 2026-12-24):** Find and place a 6x5 refinery in three clicks from the rail.
- **Merged cards:** Takes over LIB-0; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).
- **Design pass (2026-12-26):** Cards follow the [catalogue entry standard](plan_studio_editors_v1.md#every-catalogue-entry). The era filter and the "no space" reason have no data owner: hide the filter until one exists, and file the "no space" reason as its own card against the placement owner, since a disabled card must say why. Thumbnails come from the real piece at play zoom. Play check: find one building by picture alone, then by search, at 1280 × 720.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_build_picker
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [PK-6] Build and promote the first equipment GLBs
- **Track:** B | **Wave:** 6 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `assets/configs/buildings/_module_index.ron`, `tools/mcp/python/rust_engine_mcp`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `assets/configs/buildings/_module_index.ron` → `pub(super) fn resolve_prop_module(`
- **Hard Constraints (Bevy 0.20):** MCP production rules: seeded, deterministic, grid-aligned, no AI art. Promotion goes through `promote_staging_module`. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Geometry jobs, GLB validation and promotion for distillation column, fired heater, floating-roof tank, flare, cooling cells, pipe rack segment, conveyor gallery, pumpjack, rotary kiln, house porch and dormer. Each matches its primitive recipe's game size within 5 %. The engine resolves each new `module_id`.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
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
- **Contract / Entry Points:** `src/render/pixel_world/yards.rs` → `pub(crate) fn yard_tris(`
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
- **Track:** B | **Wave:** 7 | **Status:** [PROPOSED] | **Depends On:** FB-6
- **Resume when:** FB-6 agrees where a figure and truck may stand. Its card forbids handing this over earlier.
- **Subsystem Scope:** `src/presentation/truck_view.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite`
- **Contract / Entry Points:** `src/presentation/truck_view.rs`, `tools/mcp/python/rust_engine_mcp/study_plan.py` → `fn point_on_route(route: &[Vec2], along_m: f32) -> Option<(Vec2, Vec2)>`
- **Hard Constraints (Bevy 0.20):** Reuse the Plan page and entrance_review. Studio previews are illustrative. Keep the engine and shared schemas read-only. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Follow the [Studio exercise](../../docs/artist_studio_task_reviews.md#representative-activity). Preview one door, bay, worker path and truck footprint. Rotate, block and remove the bay. Flag invalid positions and preserve the draft. Run the Studio checks in tools/mcp/python/tests/test_study_plan.py. Engine checks are downstream only.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib presentation::truck_view::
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

## Wave 8

### [PH-1] Unify simulation time
- **Track:** A | **Wave:** 8 | **Status:** [PARTIAL] | **Depends On:** None
- **Decision (2026-12-17):** The sim clock owns unconsumed elapsed time. Retain whole-step debt and fractional remainder across the 30-step limit. Pause freezes both. An explicit single step advances one tick without draining previous debt or adding paused time. Resume oldest work first. Order both clocks after advance_sim_tick. Replay fire draws by tick identity, including folded intervals.
- **Test:** The `sim_control` filter passed on 2026-12-16. Cross-speed equivalence still requires the matched captures below.
- **Review:** [Clock trace](plan_physics_scale_v1.md#ph-1-architecture-review--2026-12-16--partial) found a missing ordering edge for substeps, discarded time above 30 whole ticks and a skipped ember draw when fire ticks fold. The effect on final state is unmeasured.
- **Approved (2026-12-26):** The operator approved the clock patch ("yah I guess"): keep whole-step debt and the fractional remainder past the 30-step limit instead of dropping time.
- **Resume when:** Schedule changes require a separate reviewed patch and matched-seed state comparison.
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
- **Sky clear 2026-12-27:** The tree pass could consume the first clear and override it with Load. Ordered it between opaque and transparent passes and preserved Bevy attachment operations. Wrapped cargo test --lib filters gpu_pixel_world_trees tree_gpu pixel_world::camera passed 13/13. Dam voxel frame 850, VFX_CAPTURE_FOCUS=25,25,1.5, debug_runs/rounds/sky_zoom_fix/game_capture.png shows clean off-map sky with soft clouds, no stale terrain or renderer errors. Automated focus change, no manual wheel sequence.
- **Sweep 2026-12-27:** Fixed four raw WGSL parse errors (#ifdef TREE_CULL) by splitting entry points within the shared shader. Wrapped cargo test -p proc_A_dine01 --lib -- gpu_frustum_cull gpu_pixel_world_trees tree_gpu passed 9/9. Seed 77 DamFlood 1280 × 720 frame 4600 at 320,236,16: compare debug_runs/rounds/{closure_bridge_wide,closure_gpu_bridge}/game_capture.png. Rebuilt GPU log clean, CPU tree chunks 12 → 0, both tick 6318 endpoints show 0 chunks/0 ms rebuilt. GPU crowns look lighter, less shadow and simpler silhouettes. Debug mean 20.88 → 25.90 ms and p95 33.07 → 36.92. One pair, no causal attribution. Keep open for shade/shape parity, motion and stand-change timings.
- **Verification (2026-12-27):** Same wrapped batch passed both tree_gpu tests and 70 pixel_world::layers matches. Supplemental gpu_pixel_world_trees passed all three ABI, cull parameter and shader export checks (debug_runs/seven_extra.log). No renderer comparison in these tests.
- **Review (2026-12-27):** Resident rows, shared cull adapter and draw shader now exist in the worktree. debug_runs/rounds/20261227_{195437,200114,200800}_debug_dump.json each sample 0 chunks and 0 ms. No GPU readiness or motion inference from endpoints. Capture matching CPU/GPU views, pan and zoom with unchanged stands, then change a stand and record per-frame counters.
- **Burnt trees (2026-12-28):** `ce1a9fe8` fixed the maturity lane in `assets/shaders/cull/pixel_world_tree.wgsl`, which had dropped charred trees. Six GPU tree tests passed. A playcheck capture at frame 4000 shows snags; debug mean 25.4 ms, p95 43.0 ms. Shade and shape parity and motion timings remain open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world::layers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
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
- **Sweep 2026-12-27:** See DAM-LOOK frame 4600 wide and close. Both ends touch the roadway. At 40 px/tile the centre dashes stop on the approach ramps and thin dark lines cross the grass alongside the banks. Investigate before acceptance. Bends, tees, rail and moving view remain.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_mesh::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood,logistics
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
- **Evidence (2026-12-25):** Built and committed; the full library run passed for this part. The Demolish tool shows which loads would newly lose power before the click. Left: district names, fire damage.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib node_damage
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 11

Attention, machinery, queues and presets

### [FB-10] Make a machine cycle readable on a working building
- **Track:** B | **Wave:** 11 | **Status:** [PROPOSED] | **Depends On:** FB-7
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
- **Approved (2026-12-26):** The operator approved changing the terrain noise ("huh I guess"), so treat it as a tentative yes. It changes the ground of every seed, including the fixed scenes. Before merging, list which scenes, expected score bands and saved maps depend on a seed's current ground (DamFlood pins seed 77), re-pick or re-baseline them in the same batch, and show the operator one before and after picture of the same seed.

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
- **Batch 30 (2026-12-25)** Studio pytest (201 passed including Tk) · Module tests passed. Review the model and its fallback in play.
- **Track:** B | **Wave:** 12 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_grammar/mod.rs` | **Edit Scope:** `tools/mcp`
- **Contract / Entry Points:** `src/presentation/vehicle_grammar/mod.rs`, `tools/mcp/python/rust_engine_mcp/server.py`, `tools/mcp/schemas/vehicle_grammar_v1.schema.json` → `fn load_vehicle_grammar_registry_system(mut res: ResMut<VehicleGrammarRegistryRes>)`
- **Hard Constraints (Bevy 0.20):** Use the existing owner and interface. Escalate cross-domain writes to A. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** Add seeded `module_vehicle` through `tools/mcp/python/rust_engine_mcp/server.py` using `tools/mcp/schemas/vehicle_grammar_v1.schema.json`. Headless Blender was reported ready 12-01. Validate GLB bounds, materials and sockets before promotion. Verify matching ground contact and voxel fallback through `src/presentation/vehicle_grammar/mod.rs`.
- **Evidence 2026-12-24 (batch):** In code: seeded `module_vehicle` for `mbt_01` and `civ_truck_01`. Left: the Blender run. The game does not load these models.
- **Run 2026-12-24 (`batch_1224g`, dam seed 77):** Blender built both models without an error. Nobody has looked at them; not promoted.
- **Upgrade pass (2026-12-26):** "Nobody has looked at them" is now item 5 of CHECK-HULL-LOOK. Do not promote before HULL-MESH: the Blender plan must read chamfers, or the model and its voxel fallback will differ in outline. After HULL-DETAIL, rebuild `mbt_01` and compare bounds, sockets and ground contact with the voxel mesh.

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
- **Track:** C | **Wave:** 15 | **Status:** [OPEN] | **Depends On:** None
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
- **Contract / Entry Points:** `src/engine/launch_args.rs`, `src/engine/test_harness.rs` → `pub fn stress_map_tiles(self) -> Option<u32>`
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

### [APS-PROMO-GRAM] Check grammar variety at play zoom
- **Track:** C | **Wave:** 18 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/procedural/assembly_snapshot.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/procedural/assembly_snapshot.rs` → `pub fn grammar_rule_chain_snapshot(result: &GrammarGenerateResult) -> AssemblyGrammarRuleChain`
- **Hard Constraints (Bevy 0.20):** Review only. Preserve simulation state and report missing evidence. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The grammar set reports tier G4. Capture two districts and count the distinct rule chains, then note which differences a player can see at play zoom. Each visible difference stays. Each invisible one is a candidate for a stronger silhouette, roof or entrance cue. Record one promote or keep decision per rule in Studio review §7. 2026-12-16: `python -m rust_engine_mcp.cli grammar-variety` sweeps every archetype and district over 24 seeds. It reads the grid unit, floor height and footprint shapes from engine source. It finds 41 distinct rule chains over 120 buildings, and 23 of 24 massing pairs differ in footprint, size or height. Play extraction takes only the footprint from the grammar and resolves the roof from the style pack's base slot, so grammar roofs do not reach play. Only IndustrialWarehouse has catalog buildings. CivicBlock roof slots `roof_flat_parapet` and `roof_terrace` are not slots in `style_colonial` or `style_victorian`. CivicBlock `stepped_block` and `row_infill` match in metres and are a candidate in §7. District, facade, detail and age change only tags, weathering or materials. `test_grammar_variety.py` passes. Open: the two-district capture at play zoom.
- **Bundle 2026-12-25:** G4 lists four archetypes and five districts. The snapshot retains only the first rule per layer. Two-district play-zoom comparison and per-rule decisions remain open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib construction::procedural::assembly_snapshot::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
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
- **Batch 30 (2026-12-25)** Studio pytest (201 passed including Tk) · Sheet and family tests passed. Review Ural and bus sheets.
- **Track:** C | **Wave:** 18 | **Status:** [REVIEW] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `assets/textures/vehicles`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs`, `assets/configs/vehicles/vehicle_atlas_catalog.ron`, `assets/configs/vehicles/vehicle_family_spec_v1.json` → `pub fn family_for_unit_kind<'a>(`
- **Hard Constraints (Bevy 0.20):** Art pipeline only: seeded batches, no AI-generated final art, designer sign-off before promotion. Catalog writes coordinate with U-5.
- **Acceptance & Verification Gate:** From Studio review §7 (simulation readability). Ural and bus gain loaded and night sheets. `mbt_01`, `ifv_01`, `spg_01`, `aa_01` and `recon_01` gain own art and drop their Ural stand-ins. Each sheet passes `vehicle_massing_qc` and `catalog_sprites_keep_grammar_metres`. Play check: a loaded and an empty Ural and a night convoy read differently at play zoom.
- **Evidence 2026-12-24 (batch):** Military families already have own sheets. Loaded and night drafts of the Ural and the bus are in `assets/staging/vehicle_sheets`; not promoted, they read as plain boxes. The installer overwrites the empty sheet with the loaded one.
- **Evidence 2026-12-24 (second batch):** The installer now keeps loaded and empty sheets apart. Left: `KINDS` has no Ural or bus, so installing those fails after the textures are copied; the operator decides on the drafts.
- **Progress (2026-12-25):** The installer checks everything before it copies, and knows the Ural and the bus (26 sheet tests pass). The drafts are not installed: the Ural reads as a plain box and blends into the ground, the bus as a block. The operator decides: redraw or install. Baking either again rewrites its draft list without the loaded sheets.
- **Upgrade pass (2026-12-26):** The five military sheets will be baked again after HULL-DETAIL; accept them once, there, not here. This card keeps the Ural and bus loaded and night sheets. The Ural draft that blends into the ground is a readability miss: give it a darker outline row and a cargo colour that differs from the bed before asking the operator again.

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
- **Review (2026-12-26):** DMG-LOOKS builds equipment damage on this voxel damage path and names this eye check in its play check. Do the stills in that run: damage, collapse, debris and ground, with equipment pieces in view. Stays parked until then.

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
- **Bundle 2026-12-25:** Keep environment checks, JSON mirror and map serialization in engine. Pure scale math is a candidate for re-export. Verify import identity for ember physics and map scale readers before moving it.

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
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs` → `fn tree_chunk_key(row: &VegExtractRow, band: i32, field_rev: u64, still: bool) -> u64`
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
- **Design pass (2026-12-26):** A reload must not change what the player is in the middle of using: a piece under a placement ghost or an open info card keeps its old look until that action ends, then swaps. A refused revision is told to the player once in the event log in plain words, not only in the log file.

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
- **Design pass (2026-12-26):** The contract also says how the three states look: validating, available and rejected differ by a word and a shape, a rejected entry keeps its reason until dismissed, and the menu does not reorder or jump while the player is choosing or placing. Entries follow the [catalogue entry standard](plan_studio_editors_v1.md#every-catalogue-entry), including where the revision came from.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib building_definitions::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

### [CSP-TRADE] Make blueprints a transfer class between factions
- **Track:** A | **Wave:** 31 | **Status:** [PROPOSED] | **Depends On:** CSP-RIGHTS
- **Worker prep:** Read relations R1 in `plan_faction_relations_v1.md` and `FactionRelationBook`; return where a blueprint transfer class and `Licensed { price_mul }` tariff would live and the smallest test, within 120 words.
- **Note 2026-12-22:** Blueprints become one kind of good in a deal ([trade and deals](plan_trade_deals_v1.md)). Decide only the rights they carry here.
- **Subsystem Scope:** `src/strategic/relations/book.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/strategic/relations/book.rs` → `pub fn set_relation(`
- **Also needs:** the deal record of TRADE-DEALS (wave 70).
- **Hard Constraints (Bevy 0.20):** Design gate. Relations own transfer permissions; logistics enforces them. AI factions receive catalog items, never author packages.
- **Acceptance & Verification Gate:** Contract for blueprint transfer (gift, licensed sale, embargo), rights carried, tariff source and save slice. Play check: an ally with better relations delivers a blueprint at a lower price than a neutral faction.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib relations::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel
```

### [CAT-7] Decide player-made building variants through Command Studio
- **Track:** A | **Wave:** 31 | **Status:** [PROPOSED] | **Depends On:** CSP-LIVE, CSP-RIGHTS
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

## Wave 42

### [ROADLAB-ROUTE-PERF] Profile the route-search scaling slope against live route requests
- **Batch 30 (2026-12-25)** Archived batch_1224o/after recorded 930 hard, 97 soft and 880 suffix searches with 159 deferred. Frame p95 75.89 ms. Missing planner timing per frame and live rubble clearance.
- **Track:** C | **Wave:** 42 | **Status:** [PARTIAL] | **Depends On:** None
- **Pickup priority:** 4
- **Live 2026-12-22 (`dam77_turn`):** hard replans 1,222 against 5,679 in `dam77_home`, failed plans 7 against 2,117. Of 1,864 searches for held trucks, 1,518 were put off.
- **Subsystem Scope:** `src/economy/logistics/routes.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/routes.rs` → `pub(super) fn dijkstra_path_between_nodes(`
- **Hard Constraints (Bevy 0.20):** Read-only evidence; no cache lifecycle or shared route authority change without an adopted contract. Host route latency is not frame time; report route request frequency and existing revision/cache ownership separately.
- **Acceptance & Verification Gate:** Seed 77 graph p95 scales 4.23/38.48/252.24/700.75 ms for 2k/16k/100k/250k nodes (198/50/30/22 samples). Trace adjacency rebuild, edge-cost calls and search separately; compare representative DamFlood route sizes/request frequencies and hitch evidence before attributing frame stalls. Propose smallest bounded fix or explicit no-change result. Preserve closure correctness and deterministic outcomes.
- **Review 2026-12-21:** Source trace routes.rs:90-99,337-346 rebuilds sorted adjacency and mode-filtered ends for each query; 25 truck candidate pairs (50 when free-flow comparison also needed), planner budget 4 legs/frame. Existing dump 1797718509-s77-t11138: 62 transport/truck edges, 66 cached legs (63 reachable), 858 hard + 178 soft plans, 12 unreachable; not 16k+ graph. No per-frame solve timings/request count, cannot attribute DamFlood hitch. Request-local reuse ROADLAB-ROUTE-REUSE, live profiling held by OPS-WATCH.
- **Offline review 2026-12-21:** Existing graph reports confirm 4.2298/38.476/252.2369/700.7501 ms p95 at 2k/16k/100k/250k nodes (165.67x latency for 125x nodes; unequal sample counts). PreparedRouteGraph now builds incidence once per request (routes.rs:99), edge cost memoization is per Dijkstra search (routes.rs:152); truck/rail reuse already implemented and parity verified. Prior 1,104-edge benchmark 67.24 -> 50.27 ms for 64 queries + 0.205 ms prep. DamFlood 62 edges, 66 cached legs, 858 hard/178 soft plans are cumulative; no per-frame request/solve evidence. No additional cache change; resume matched probe/request timing after OPS-WATCH clearance.
- **Review 2026-12-31:** Read-only trace. routes.rs reuses adjacency within a request but repeats searches for candidate pairs. Edge costs are cached per search. road_vehicles_motion/suffix.rs consumes budget before deferral. Count actual solves and skipped budget alongside adjacency time, edge calls and search time per frame. No live measurement or causal claim.

- **Live evidence 2026-12-22 (`dam77_perf`, debug):** `plan_site_leg_routes_system` cost 6.24 ms per frame over 27,917 frames on 51 road edges, 43 cached legs. The graph is not the cost. Three triggers were: (1) any rubble or ruin change anywhere (3,177) re-planned every leg; (2) two trucks cut off by lost bridges lost their "no route" answer on every flood change (7,418), and a failed search covers the whole map; (3) the stuck-truck watchdog asked again every 60 steps for legs known to be cut (610 tries each). The share of each is not measured.
- **Fix 2026-12-22 (in code, tests not run yet):** Rubble is checked per route like floods (`BlockFlipLog`, `stamp_without_blocks`). A failed search from a held truck stands for 60 steps unless the roads change (`suffix::NoWay`); backing off a broken bridge is still decided at once. A cut leg keeps its back-off. Trade-off: a truck cut off by water or rubble may wait up to 60 steps after the way opens, and a truck on a detour may take up to 600 steps to return to a cleared road. Play check: clear rubble from a blocked road and watch the held truck leave within a minute. The dump now counts `suffix_searches` and `suffix_searches_skipped`.
```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_city_graph -- --ignored --nocapture
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [ROADLAB-ALLOC-PERF] Isolate the city order-clock throughput bottleneck
- **Batch 30 (2026-12-25)** Archived 1,200-tick Region and Soak production took 5.940 and 34.929 s with zero residual claims. Still need isolated allocator timing and comparison counts.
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
- **Acceptance & Verification Gate:** Planned/disconnected/connected/capacity constrained distinctions, no active claim before actual attached usable route, exact courtyard/terrain outcome same for player and AI; verify no mutation on rejection. Reuse existing evidence.
- **Also checks (merged 2026-12-24):** One Studio capture shows player and AI keeping a courtyard and attaching a road at a matching outward endpoint. A planned connection shows no active service.
- **Merged cards:** Takes over ART-PARITY-SPATIAL; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib site::validation
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
```

## Wave 63

### [STU-OLD-TABS] Confirm which old tabs stay, move or retire
- **Track:** B | **Wave:** 63 | **Status:** [OPEN] | **Depends On:** STU-MAT-EDITOR, STU-VEH-EDITOR
- **Evidence 2026-12-22:** Every old tab has a verdict with its output, engine reader and replacement in the [plan](plan_studio_editors_v1.md#old-tab-review). Nothing removed.
- **Decision (2026-12-26):** Operator: retire the old pages, and while doing it make sure their features and anything useful are ported to the new Studio. Covers the retire rows of the [old tab review](plan_studio_editors_v1.md#old-tab-review) and R1 to R7 of the [link map](handoff/studio_links_v1.md). **Rule.** Before a page is removed, list every control and output it has and mark each one: ported (name the new page and control), not needed (say why and who was asked), or still to port (that page stays until it is). The vehicle promotion checks and tag list move first; the massing page's pilot export is checked for users first; the three landscape pages merge into one viewer. **Not covered:** R8, keeping or dropping the landscape atlas, waits for the landscape drawing decision. Pages with the verdict Keep stay. **Failure behaviour.** A page whose output the game still reads is not removed, whatever the list says. **Verification.** The per-page list is on this card; a test opens every former entry point and lands on its replacement.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/app.py`, `tools/mcp/art_pipeline_suite/design_lab.py`, `src/dev/plan_studio_editors_v1.md`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Classify before removal. Keep any tab whose output the engine reads until a replacement passes. [Plan](plan_studio_editors_v1.md).
- **Acceptance & Verification Gate:** Each old tab has a verdict with its output, engine reader and replacement. Moved tabs keep the Studio theme and return path. Nothing retires without operator approval.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_navigation.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## Wave 66

### [VPART-TRUCKS] Let trucks lose an engine or tyres
- **Track:** B | **Wave:** 66 | **Status:** [IN CODE] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `src/economy/logistics/orders`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/model.rs` → `pub fn tick(`
- **Hard Constraints (Bevy 0.20):** The order simulation is the only writer. Its own small system turns each new detonation in `BlastCraterBook` into a hit request, as combat does. Older saves load undamaged. [Rules](plan_vehicle_parts_v1.md#adopted-rules).
- **Acceptance & Verification Gate:** A blast can stop or slow a truck. It keeps its load and claims, reports why, and moves to the verge where there is room. A depot repairs it. Save and load keep the damage. Cargo totals do not change.
- **Evidence 2026-12-23:** Partial: `orders/truck_parts.rs` gives trucks engine and tyre damage with depot repair (600 and 240 ticks, 300 tick call-out). Open: stopped trucks do not move to the verge so others drive through them; the repair times and call-out need an operator decision.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib logistics::orders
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

## Wave 69

### [SETTLE-PROJECT] One list of AI projects with their needs in order
- **Track:** A | **Wave:** 69 | **Status:** [OPEN] | **Depends On:** SETTLE-SPOT
- **Subsystem Scope:** `src/ai/faction/mod.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/ai/faction/mod.rs`, `src/ai/faction/infrastructure.rs`, `src/ai/faction/power.rs` → `pub fn faction_ai_tick_system(`, `pub fn ai_infrastructure_system(`, `pub fn ai_power_grid_system(`
- **Hard Constraints (Bevy 0.20):** Astra owns the contract. No worker implementation before it is adopted. One writer for the list. Planners read it and send requests to existing funnels.
- **Acceptance & Verification Gate:** From [AI settlement plan](plan_ai_settlement_v1.md). Contract names the project, its ways, needs, commitment, refusal memory and save data. Proof: the plant waits for the road and is then built, and the same seed gives the same order.
- **Evidence 2026-12-23:** Prep (read-only): planners do not coordinate, no AI plan is saved, refusals are invisible. Recommended: one saved `AiProjectBook` per slot with a single writer after the AI tick and before economy, infrastructure and power; sort factions for a fixed order. Risk: a project that waits forever.
- **Direction 2026-12-25 (operator):** The game does not plan a missing road on its own. The player gets a notice and lays it; an AI faction decides for itself and lays it as the first need of its project. This includes dams: today no AI plans a dam (`plan_dam_site` in `src/construction/dam_site_plan.rs` can judge a spot for it).
- **Review 2026-12-31:** Read-only schedule trace. faction/mod.rs runs economy inside the AI tick. A writer after that tick misses same-tick economy. Consider splitting goal selection before dispatch or using the previous completed snapshot consistently. Reuse PlantSpotMemory. Verify road-first ordering, refusal revision and deterministic reload per faction slot.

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
- **Decision needed:** Use optional explicit allow/deny per transfer class on DirectedRelation, absence retains R0; FactionRelationBook::set_relation is sole writer, bilateral presets applied on treaty signing only, later manual overrides persist. Alternative separate level authority rejected as duplicate truth. Sources: strategic/relations/book.rs, economy/logistics/orders/access.rs, faction_relations_overlay.rs. Verify legacy save and bilateral fuel permission/override persistence.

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
- **Review (2026-12-26):** Before pickup: name the files to edit instead of all of `src/gui`, and add the three design answers. Agency: an offer can be compared, limited and taken back before it binds. Room: the list lives in the AI explain window and adds no panel over the map. Readability: each project names its missing need in words. Play check: accept, limit and refuse one offer by keyboard at 1280 × 720, with a plain reason on any disabled button.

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
- **Review (2026-12-26):** Before pickup: name the files to edit instead of all of `src/gui`; the entry point `consumer_for_role` is a logistics helper, so name where the offer card is drawn. Add a play check: make, answer and cancel one offer by keyboard, see what is owed after a save and load, with a plain reason on any disabled button.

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
- **Bundle 2026-12-25:** The history regression passed. DumpChanges retains 64 observed changes per reporter. Fleet samples include up to 32 water-wait IDs and cumulative losses. Repair samples retain progress and bills. Exact loss events, reasons for water waits, material consumption, collapsed-gap flow and RD-8 live bills remain unverified.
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
- **Evidence (2026-12-25):** Built and committed; the full library run passed for this part. A fallen bridge can be rebuilt from the road card, and AI sides order it themselves. Left: a repair and a rebuild seen finished in a game.
- **Evidence (2026-12-25):** `batch_1224s`, dam seed 77: the bridge at z=236 fell in the flood and still lies there at the end: nobody ordered its rebuild. Check whose road it is and whether the AI should have.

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
- **Track:** C | **Wave:** 79 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/gui/options_window_ui.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/options_window_ui.rs` → `fn apply_window_mode(`
- **Hard Constraints (Bevy 0.20):** No offset constant that hides the fault.
- **Acceptance & Verification Gate:** The player clicks a truck and a button in a window and both respond under the pointer.
- **Found 2026-12-24:** The player sees clicks to the lower right of the pointer. 930 pictures over two 240 s runs showed no shift. Full screen (Alt+Enter) has no frame and is the way round it until the cause is known.
- **Review (2026-12-26):** Pictures cannot show this fault, because a capture has no pointer in it. Next probe: in a framed window at 100, 125 and 150 percent system scaling, log for one click the pointer position in physical and logical pixels, the window scale factor, the inner and outer window size, and the picked tile and button. The first value that differs from full screen names the owner. Return the first divergent value and owner. Distinguish OS DPI from Options text size. Request a bounded patch card only after reproduction.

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

### [MINIMAP-FLOOD] Show the flood on the minimap where it is
- **Track:** B | **Wave:** 79 | **Status:** [PARTIAL] | **Depends On:** None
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
- **Evidence (2026-12-25):** Built and committed; the full library run passed for this part. The dump records `minimap_water_peak`. Left: its value from the running dam game.
- **Evidence (2026-12-25):** `batch_1224s`, dam seed 77: at the wettest sample (tick 24,018, 47,526 wet cells) the minimap misses 19 blocks and draws 8 dry ones wet. Left: why 19 are missed, and a look in play.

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

### [REPAIR-BILL] Repair a dam with materials and time
- **Track:** B | **Wave:** 80 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/site_repair.rs` | **Edit Scope:** `src/construction/site_repair.rs`, `src/gui/hud/repair_card_section.rs`, `src/ai/faction/site_repair.rs`, `src/scenario/repair_site.rs`
- **Contract / Entry Points:** `src/construction/site_repair.rs` → `pub fn advance_site_repairs_system(`
- **Hard Constraints (Bevy 0.20):** Same material and delivery path as other building work. The card only sends requests.
- **Acceptance & Verification Gate:** Repair of a dam or any other building costs material by the share that is lost, trucks bring it, and tiles come back one after another. The card shows the bill before the player agrees. Play check: repair a broken dam and watch the gap close.
- **Bundle 2026-12-25:** The shared Rust round passed 79 tests including 12 site_repair cases and a factory regression for 25% loss, preview without ordering, the button request and the matching repair bill. Live dam repair, non-dam completion and card inspection remain open.
- **Decision 2026-12-24 (operator):** Dams and all other buildings.
- **Evidence 2026-12-24:** In code, not built yet. The bill is the building's own construction bill times the loss. The crew waits for material, fire and flood; a new hit makes the bill larger; stopping sends the unused material back; a save keeps the repair. AI sides order the same way, two at a time. The dam game orders the repair of its dam after the flood. Left: tests, the dam game, a look at the card.
- **Evidence 2026-12-24 (repair batch):** A review by reading found six faults, all fixed in code with tests, not yet run: a hair of new damage could stall a repair for good; turbines stayed off after a dam repair; stopping without a depot blocked a new order; a save during the return of material lost it; a nearly lost building could "collapse" from its first new tile; the powerhouse was rebuilt while water would wreck it again.
- **Evidence 2026-12-24 (full dam run):** `batch_1224q`: the repair opened, billed 6,027 concrete, 2,411 steel, 1,206 diesel, 603 machinery, and trucks brought 2,448, 560, 0 and 480. No tile came back: no diesel arrived (the last tanker stood across the river) and the depot ran out of concrete and steel. The map stock now covers a repair.
- **Evidence 2026-12-24 (`batch_1224r` tests):** Build and tests pass; committed in 2505b7fb. Left: a finished repair seen in the game, and save and load during a repair.
- **In review 2026-12-24 (patches read, not built):** A patch keeps the material of a called-off repair and the shoring of a half-repaired gap through a load, with a test on the real save path.
- **Evidence 2026-12-24 (second full dam run):** `batch_1224r`, dam seed 77: diesel arrives and the first 6 of 104 tiles came back; then the repair stood still from about tick 28,278 with 8,349 concrete in the depot. Cause: material went to the middle of the dam, in the breach, and that spot was cut off once the first tiles were back. A patch (not built) unloads at the building's own yard and saves the spot. Left: a finished repair in play.
- **Evidence (2026-12-25):** `batch_1224s`, dam seed 77: the dam broke at tick 23,418 and all 96 cells were whole again by about 29,700; trucks brought the material and tiles came back one after another. Left: the card with the bill looked at in play, and the repair of a building that is not a dam.
- **Decision 2026-12-25 (operator):** A damaged building has a button that opens a repair window, where repairs are queued. The button sits under the card's text, because the dam controls pushed the old one off the screen. Trade-off: the window covers some of the map while it is open. Play check: click a flooded dam, open the window, queue the powerhouse. Seen in game 2026-12-25 on DamFlood: a wrecked powerhouse and breach went from waiting for materials to crew at work, and damaged housing was listed. 4,170 library tests pass. The changed-code mutation pass was not run.
- **Fixes 2026-12-25 (from play):** A destroyed tile no longer moves the merged ground strips (it opened a hole to the sky beside ruins); the mask only tints. Off-road routing counts a river's usual depth while a dam holds it back, so trucks no longer take the dry bed. Trade-off: a yard on a bank without a bridge waits for one. A dam still being built cannot lose its powerhouse to water. Play check: let the dam fill, watch trucks for the far bank wait or take a bridge; look at the ground beside a ruin. Evidence: 4,171 library tests; DamFlood to tick 24,618 lost 0 trucks to water, and every river crossing was on the bridge row 236 (earlier runs also crossed at rows 115, 259 and 276, off any bridge). With both bridges fallen the oil well leg reads disconnected.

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
- **Evidence (2026-12-25):** `batch_1224s`, dam seed 77: the repaired dam counts as whole and stands to the end of the run. Left: save, load and repair of a broken dam in play, and the lake coming back after it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib surface_water
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts dam_flood
```

## Wave 81

### [GROW-COUNT] Towns count their homes, jobs and shops
- **Track:** B | **Wave:** 81 | **Status:** [PROPOSED] | **Depends On:** None
- **Found 2026-12-24 (plan sweep):** Population, homes and jobs never change, so a town builds houses for ever. This step had no ticket.
- **Approved (2026-12-26):** The operator approved steps 3 to 9 of the plan.
- **Subsystem Scope:** `src/strategic/settlement/town_rollup.rs` | **Edit Scope:** `src/strategic/settlement/town_rollup.rs`, `src/strategic/settlement/market.rs`, `src/strategic/settlement/mod.rs`
- **Contract / Entry Points:** `src/strategic/settlement/town_rollup.rs` → `pub fn rollup_district_site_counts(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. First values live in one RON table.
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 3. A town with a shortage builds homes, fills them and stops. Losing homes starts it again.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [AD-MASK-VIEW] Show where hills hide targets from a radar
- **Track:** B | **Wave:** 81 | **Status:** [PARTIAL] | **Depends On:** None
- **Found 2026-12-24 (plan sweep):** The rings show range and horizon only, so a radar behind a hill looks as good as one on top.
- **Subsystem Scope:** `src/combat/air_defense/placement_preview.rs` | **Edit Scope:** `src/combat/air_defense/placement_preview.rs`, `src/combat/air_defense/coverage.rs`
- **Contract / Entry Points:** `src/combat/air_defense/placement_preview.rs` → `pub fn publish_ad_placement_preview_system(`
- **Hard Constraints (Bevy 0.20):** Use the line-of-sight test in `terrain_los.rs`; no second one. View only, the tracks do not change. Work out sectors once per tile and height, not every frame.
- **Acceptance & Verification Gate:** [Air defence plan](plan_air_defense_v1.md), left over from AD-7. While placing a radar, and in the coverage view, land and air it cannot see behind hills is shaded. The view agrees with what the radar tracks. Play check: place a radar behind a ridge, then on it.
- **In review 2026-12-24 (patches read, not built):** A patch hatches and outlines ground hidden by hills, with the same sight rule as the tracks. Also fixed in it: the sight cache kept one answer per patch of ground whatever the height of the target, so a hidden low missile could hide a high aircraft; and the placement ring took the map position for mast height.
- **Evidence (2026-12-25):** Built and committed; the full library run passed for this part. Ground hidden by hills is hatched while placing a radar and in the coverage view. Left: the play check behind and on a ridge.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib air_defense
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 82

### [GROW-NEED] Towns build what they lack most
- **Track:** B | **Wave:** 82 | **Status:** [PROPOSED] | **Depends On:** GROW-COUNT
- **Approved (2026-12-26):** The operator approved steps 3 to 9 of the plan.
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
- **Approved (2026-12-26):** The operator approved steps 3 to 9 of the plan.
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
- **Approved (2026-12-26):** The operator approved steps 3 to 9 of the plan.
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
- **Approved (2026-12-26):** The operator approved steps 3 to 9 of the plan.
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
- **Approved (2026-12-26):** The operator approved steps 3 to 9 of the plan. Town buildings are paid from the owning faction's stock; there is no separate stock of the town.
- **Subsystem Scope:** `src/construction/checked_site_commit.rs` | **Edit Scope:** `assets/configs/buildings`
- **Contract / Entry Points:** `src/construction/checked_site_commit.rs` → `pub fn commit_placement_checked_sites_system(`
- **Hard Constraints (Bevy 0.20):** One owner per step of the growth loop. Only the site commit writes land; the interface reads a published summary. Material comes through the existing deliveries.
- **Acceptance & Verification Gate:** [Town growth plan](plan_ai_town_growth_v1.md), step 5. House, row house, shop, grocery and hall have a catalog row, a bill and workers. A cut road slows the town.
- **Design pass (2026-12-26):** Design answers to add before pickup. Agency: the player can see what a town will build next and its bill, and refuse it (GROW-CONTROL). Room: each of the five kinds states its frontage and footprint, so a street's edge is predictable. Readability: house, row house, shop, grocery and hall are told apart by outline at play zoom, not by colour. Each catalog row follows the [catalogue entry standard](plan_studio_editors_v1.md#every-catalogue-entry). Play check: name all five in a grown street without opening a card.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib settlement::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [GROW-STREETS] A full town opens a new street
- **Track:** B | **Wave:** 84 | **Status:** [PROPOSED] | **Depends On:** GROW-PLACE
- **Approved (2026-12-26):** The operator approved steps 3 to 9 of the plan.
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
- **Track:** B | **Wave:** 85 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/corridor_works.rs` | **Edit Scope:** `src/construction/corridor_works.rs`
- **Contract / Entry Points:** `src/construction/corridor_works.rs` → `pub fn supply_works_bill(`
- **New file:** `way_in.rs` in `src/construction`.
- **Hard Constraints (Bevy 0.20):** The planner is a pure function and changes no ground. Same rule for every owner and every kind of works. No rule for one map.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), steps 2 to 4. A site without a way in names the tile and the cause within a minute, in the event list and on its card. The plan lists tiles, cut, fill and time, or says why there is none. Deep water is never filled. Play check: break the road to a repair and read the reason.
- **Verification (2026-12-27):** Wrapped 155-test batch in debug_runs/check_seven.log passed including trees_across_the_only_way_close_it and a_site_is_listed_only_after_the_wait_and_told_once_each_way. Pair with MACH-CARD for one broken-road repair check. Verify event and card within one minute, route overlay and alternate reachable drop. These remain unconfirmed.
- **Progress (2026-12-24):** Planner and detection are written and reviewed, not merged or built in the game. Run alone, the planner passes its 8 tests. A site behind water is answered in under 1 ms, an open 40-tile way in 11 ms, a site behind a cliff in 69 ms at most once per 300 order ticks. Still to do: the line on the site card, the way on the map, another drop point on reachable ground, trees in the way, and a play check.
- **Evidence (2026-12-25):** Built and committed; the full library run passed for this part. The planner and the event line for a cut-off site are in the game. Left: the line on the site card, the way on the map, another drop point, trees in the way.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib way_in
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts repair,trucks_held
```

### [MACH-ART] Make a bulldozer, digger, loader and grader in the vehicle pipeline
- **Track:** C | **Wave:** 85 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp`, `assets/configs/vehicles/grammar`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Same file and seed, same shape. No generated pictures. Published only after review.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Art. Schema, editor preview, model build and the four families carry implements. A review sheet shows each in eight directions, at rest and working, beside a truck. Player check: the operator accepts the look.
- **Sweep 2026-12-27:** Reviewed debug_runs/studio_agents/grader_blade_compare.png. Light blade distinguishes the implement from the yellow frame in daytime side views at 5 px/m. Night contrast still weak. No install or operator acceptance inferred.
- **Progress (2026-12-24):** Four machines drawn and reviewed; 103 vehicle tests pass on copies and the ten older vehicles are unchanged. Waiting for the operator to accept the look. Still to do: the grader blade is hard to see when small, sprite sheets, the Blender model.
- **Evidence (2026-12-25):** The operator accepted the look of all four machines on 2026-12-25. Files are in the repo (1c3395f2) and 214 tool tests pass. Left: grader blade hard to see when small, sprite sheets, the Blender model.
- **Progress (2026-12-25, later):** At-rest sheets for the four machines and a grader trial with a light blade are in `assets/staging/vehicle_sheets`, not installed. The sheet format has no working pose. Left: the operator picks the blade and accepts the sheets; the Blender model.
- **Upgrade pass (2026-12-26):** The missing working pose is HULL-POSE. For the grader blade that is hard to see when small, try a chamfered blade edge and a contrasting colour slot once HULL-MESH is in, before choosing between the two trial sheets. The Blender model waits for U-6.
- **Review 2026-12-31:** python -m rust_engine_mcp.machine_review compares the four grammar machines at rest and working with a Ural in eight directions at 5 and 14 px/m, day and night. Includes a pale chamfered grader trial in memory only. All four review sheets rendered to debug_runs/studio_agents/machines_{empty,night}_{5,14}.png. The pale blade is more distinct at 5 px/m. No install, atlas changes or acceptance. HULL-POSE owns runtime poses and U-6 owns Blender.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 88

### [MACH-LOOK] Show machines at work
- **Track:** B | **Wave:** 88 | **Status:** [OPEN] | **Depends On:** MACH-JOB, MACH-ART
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `src/render/pixel_world`, `src/presentation`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn part_pose(`
- **Hard Constraints (Bevy 0.20):** Display only. Reduced motion holds arms still. One body per machine.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Machines. Blade, arm and bucket move while the machine works and rest while it drives, in 3D and on the 2D map. Play check: tell the four machines apart at normal zoom.
- **Upgrade pass (2026-12-26):** On the 2D map the working look comes from the second sheet pose (HULL-POSE); in 3D from the moving implements. Both must agree on when a machine counts as working. With reduced motion on, the working pose is still shown, held still.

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
- **Sweep 2026-12-27:** debug_runs/closure_rust_repeat.log, 85 passed including yard_card. Verified buy/recall, full-yard reason, send by pointer, arrow keys and Enter, Esc isolation and auto/manual requests. Still need a blocked live site, plan and progress on the card.
- **Evidence (2026-12-25):** `batch_1225b`: logistics 307, gui 463, construction 708, save and presentation 195, ai 106 passed, 0 failed. The yard card buys, sends (click a tile, Esc cancels) and calls back, by keyboard except the tile itself. Left: picking the tile by keyboard, the switch for automatic sending (`GroundJobRequest::SetAutoSend` exists), the site card (`GroundJobsFrame`), and a look in play.
- **Evidence (2026-12-25, later):** `batch_1225b` (2026-12-25): construction 708, gui 472, logistics 307, ai 111, report 42 passed, 0 failed. Added: the site card section "Way in", the automatic sending switch, and picking the tile with arrows and Enter. Left: the planned way marked on the map (no ready-made tile marking exists), a tile marker outside the 3D view, and the play check.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib yard_card
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [MACH-AI] Computer players buy machines
- **Track:** B | **Wave:** 88 | **Status:** [OPEN] | **Depends On:** MACH-FLEET, MACH-JOB
- **Subsystem Scope:** `src/ai/faction/truck_yard.rs` | **Edit Scope:** `src/ai/faction`
- **Contract / Entry Points:** `src/ai/faction/truck_yard.rs` → `pub fn ai_extend_yard_for_waiting_trucks_system(`
- **New file:** `machine_yard.rs` in `src/ai/faction`.
- **Hard Constraints (Bevy 0.20):** The AI sends the same purchase request as the player and pays from its stock. It never sees more than its own jobs. No rule for one map.
- **Acceptance & Verification Gate:** [Machines plan](plan_construction_machines_v1.md), Yards and purchase. An AI side with a ground job worked by hand, and steel and machinery to spare, buys the kind the job needs most, one at a time. It does not buy while its repairs or plants wait for the same material. Play check: in a dam game an AI job is finished with a machine.
- **Evidence (2026-12-25, later):** `batch_1225b` (2026-12-25): construction 708, gui 472, logistics 307, ai 111, report 42 passed, 0 failed. In its dam game (seed 77, 38,118 ticks) no site was cut off, so no ground job opened and no machine was bought. Bills of road works are not counted as awaited material. Left: a game in which an AI job is finished with a bought machine.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib machine_yard
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --charts repair,trucks_held
```
## Wave 89

### [STU-EXPORT] Check and time the way from Studio export to game load
- **Batch 30 (2026-12-25)** Reuse the install check instead of rerunning after writing. Both regressions passed. Export suites had 65 passes and one expected failure. Equipment data ownership remains open.
- **Track:** B | **Wave:** 89 | **Status:** [PARTIAL] | **Depends On:** None
- **New file:** `test_studio_export_load.py` in `tools/mcp/python/tests`.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/studio_promote.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Published files stay as they are. A test writes only to its own temporary folder.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), From Studio to game. A table names each published file, its writer, both checks, its reader, size and time. One test per kind sends a good and a bad file through both sides. Each difference or unread file gets a fix or a ticket.
- **Progress (2026-12-25):** Traced and merged: catalogue tags are written whole or not at all, and a sign strip the game would refuse is refused at publish. One good and one bad file tested per kind. Faults found, still open: (1) published equipment adds no power, workers or capacity because `sim_profile.json` lacks those fields; (2) the shipped refinery variant has only its numbers file in `rev_1/`, so the game draws the plain building and a new revision cannot be published; (3) publish does not run the game's own check; (4) equipment warnings skip packages with revisions; (5) vehicle sheets are installed file by file; (6) 13.6 of 21.4 MB of textures are never read by the game; (7) street lamps have no publish and fall back silently. Load time in the game is not measured.
- **Progress (2026-12-25, later):** Publish now runs the game's package check when `studio_package_check` is built and writes nothing if it refuses. The hand-made refinery `rev_1` is kept and the next revision can be published (59 tests pass). Hold that revision until fault 1 is decided: it would have no equipment numbers.
- **Still open:** (1) who supplies equipment power, workers and capacity; recommended: the package stores unit ids and the game adds up the kit numbers. (2) and (3) Fixed and tested in Rust: a revisioned variant without pins loads, and the equipment check reads the live revision. (4) Done: street lamps have a publisher (`street_lamp_document.py`, `lamp_panel.py`); its five values are display only.
- **Design pass (2026-12-26):** Fault 1 is also a fault of what the artist is told. Until published equipment carries power, workers and capacity, the publish summary says in words which numbers the game will read and which it will not ("look only: no power or workers reach the game"). The summary lists each written file by its plain name with the result of both checks.
- **Review (2026-12-26, BLD-RUN):** Fault 1 now blocks the run that brings every other building into the Studio: a published plant would carry no power, workers or capacity. Settle it first; BLD-BATCH waits on this card.
- **Progress (2026-12-26, fault 1 fixed):** Publish now writes `equipment_power`, `equipment_workers` and `installed_capacity_per_tick` into `sim_profile.json` (`studio_promote.equipment_numbers`), summed by the rule the Studio already shows (`installed_profile`); the game already read all three. The expected-failure test is now a real test. `python -m pytest tests/test_studio_export_load.py tests/test_studio_publish.py tests/test_unit_numbers.py`: 58 passed. Not run: cargo test, play check. Still open: load time in the game, vehicle sheets installed file by file, unread textures. Note: only refinery pieces and six common pieces carry numbers (KIT-NUMBERS).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_publish.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 90

### [STU-REVIEW] Review new art inside the Studio
- **Track:** B | **Wave:** 90 | **Status:** [PARTIAL] | **Depends On:** None
- **New file:** `sheet_review.py` in `tools/mcp/python/rust_engine_mcp`, `sheet_review_window.py` in `tools/mcp/art_pipeline_suite`.
- **Subsystem Scope:** `src/presentation/vehicle_atlas.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/vehicle_sheets.py`
- **Contract / Entry Points:** `src/presentation/vehicle_atlas.rs` → `pub fn sprite_size_for_family(`
- **Hard Constraints (Bevy 0.20):** Nothing enters the game without Accept. Reject deletes nothing. Accept can be undone. Keyboard reach and readable contrast on the one dark look.
- **Acceptance & Verification Gate:** Operator request 2026-12-25. Staged sheets are listed, shown beside what the game has now in all directions, day, night, empty and loaded, and accepted or rejected with a note. A redrawn sheet waits again. The window opens in under 0.5 s. Player check: the operator reviews the four machines without help.
- **Progress (2026-12-25):** The window is built and tested (35 tests with the sheet tests): list, new beside current, day and night, empty and loaded, game size, note, Accept, Reject, Undo. Three clicks to accept a sheet. Its button is on the Vehicles page. Left: places in the game catalog for the four machines, and the operator review.
- **Design pass (2026-12-26):** New and current are shown at game size by default, same direction side by side, with one key to flip between them in place; a larger view is the second choice. Accept is the one highlighted button only after every direction was shown. Follows the [page standard](plan_studio_editors_v1.md#every-studio-page).
- **Progress (2026-12-28):** `sheet_review_window.py` opens at game size with New beside Now for each direction; Larger is the second choice. F or Flip (F) cycles both, new and now in place. Accept is highlighted only after all eight directions were shown. The window opens in 0.09 s. `test_sheet_review.py` passes. Left: places in the game catalog for the four machines, and the operator review.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_atlas
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_vehicle_sheets.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [STU-FLOW] Few steps and quick answers on every Studio tab
- **Track:** B | **Wave:** 90 | **Status:** [PARTIAL] | **Depends On:** STU-NAV
- **New file:** `test_studio_flow.py` in `tools/mcp/python/tests`.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/studio_shell.py`, `tools/mcp/art_pipeline_suite/design_lab.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Keyboard reach and readable contrast on the one dark look. Nothing is published by a test.
- **Acceptance & Verification Gate:** [Vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow), Flow on every tab. A test walks each tab through its real controls, counts steps and measures times against the table. What misses the goal is fixed or gets a ticket. Player check: the operator does one full pass per tab.
- **Also checks (merged 2026-12-24):** The operator's pass judges every page: text size and contrast, pointer and keyboard feel, 1280x720 at 150 %, plan kept on resize, role change and return, brush and wall-finish round trips, and plan, draft and game match. Headless evidence so far: 51 and 282 tests (2026-12-19).
- **Merged cards:** Takes over ART-AUTHOR; the old cards are in the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).
- **Progress (2026-12-25):** `test_studio_flow.py` walks every tab and prints steps and times. Goals missed: first opening of Vehicles 0.95 s and Materials 0.32 s (goal 0.3 s), edits 0.12 to 0.15 s on Designs, Kits and Vehicles (goal 0.1 s), Materials 4 steps (goal 3), Street lamps cannot publish. Pictures of every page at 100 and 150 percent text led to a list of 12 layout and wording faults; two subagents work on it.
- **Theme (2026-12-25):** There is no switch, and the Studio pages have fixed dark colours, so earlier "both themes" results did not cover them. Decided 2026-12-26 (STU-THEME): one dark look, no switch; STU-ONE-LOOK removes the light colours.
- **Progress (2026-12-25, later):** Wording and button faults of the list are fixed; Materials take 3 steps; Street lamps publish in 2. Layout at 150 percent text is repaired. Median times now: edits on Designs 0.10 s, Kits 0.03 s, Vehicles 0.15 s (goal 0.1 s; the picture itself changes after 0.02 s); Vehicles opens in 0.22 s, the slow first openings did not come back. Left: the template button on the role page and the last lamp note at 150 percent, long port names, the operator pass per tab, the theme decision.
- **Review (2026-12-26):** `test_studio_flow.py` prints NOT MET for a missed time goal but only fails at 6 s to open and 4 s to edit, twenty and forty times the goals. Add a failing limit near each goal (with headroom for a busy machine) so a slow page cannot come back unnoticed. The theme question is closed: one dark look (STU-THEME, 2026-12-26).
- **Design pass (2026-12-26):** Each tab is judged against the [page standard](plan_studio_editors_v1.md#every-studio-page) as one checklist, one result per line and page, so the operator pass ends in a table and not an impression. The step and time goals stay as they are.
- **Progress (2026-12-28):** `test_studio_flow.py` now fails above 1.0 s to open and 0.5 s to edit. Vehicle meshing and drawing in `vehicle_document.py` are batched, posed meshes and sheet cells are cached, the angle strip redraws alone and checks wait for the page. Every tab opens within 0.3 s (Vehicles 0.26 s, Materials 0.20 s). Edits: Designs 0.10 s, Kits 0.03 s, Materials 0.09 s, Street lamps 0.06 s, Vehicles 0.13 s (goal 0.1 s, still missed). Every step count meets its goal. `checklist` prints one page-standard line per tab; Header, Next action, Reach, Size and Look pass on all five. Library, Equipment kits and Materials each keep one highlighted button. Library and the kit chooser show no Undo. Other actions, State, Preview and Words are left for the operator pass.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_navigation.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 92

### [STU-LINKS] Link related Studio pages and search them all
- **Track:** B | **Wave:** 92 | **Status:** [PARTIAL] | **Depends On:** STU-NAV, STU-VEH-PARTS, STU-PAINT
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/design_lab.py`, `tools/mcp/art_pipeline_suite/studio_shell.py`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`
- **Hard Constraints (Bevy 0.20):** Keyboard reach and readable contrast on the one dark look. No old page is removed without the operator's approval.
- **Acceptance & Verification Gate:** [Main Studio and old catalogue](plan_studio_editors_v1.md#main-studio-and-old-catalogue). A test opens every link and comes back to the same item. Search finds one of each kind and opens its page.
- **Progress (2026-12-24):** Traced: [link map](handoff/studio_links_v1.md). Pieces L1 to L8. L1 to L5 come first; they do not wait for the vehicle page.
- **Progress (2026-12-25):** Merged: L3 to L5 (`studio_links.py`, `studio_search.py`, header search with Ctrl+F). 500 designs: first read 1.9 s, later 0.2 s, each search 0.2 ms. Left: read the list ahead of the first use, `search_box.changed()` after kit, material, vehicle and role saves, L6 to L8.
- **Progress (2026-12-25, later):** Search reads its lists ahead and notices saves; L6 to L8 are one header list, Links (Ctrl+L). Left: links from a vehicle role, and the operator view on one list instead of a button per row.
- **Review (2026-12-26):** Add a play check: the operator starts from one building, follows links to its kit, material and vehicle role and returns, by keyboard only.
- **Design pass (2026-12-26):** A link looks like a link before it is touched (name plus an arrow, not a bare button per row) and says where it leads. Back returns to the same item, scroll position and selection. Search results are grouped by kind, each with its picture at game size, and an empty search says what was searched.
- **Progress (2026-12-28):** `studio_links.py` opens a `vehicle_role` on its holder's Role view, and Back restores the picked role. The building role step and catalogue link to the light and heavy cargo roles; a vehicle links to the roles it holds, and a role links to its holder. Link rows end in an arrow. Search has a Vehicle roles group, says what was searched when nothing is found, and shows a game-size picture beside the selected result. `test_back_returns_to_the_page_item_and_scroll_place` now measures the vehicle fields panel. Left: the keyboard-only operator check, and whether one picture beside the list is enough or each row needs its own.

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
- **Hard Constraints (Bevy 0.20):** Keyboard reach and readable contrast on the one dark look. No old page is removed without the operator's approval.
- **Acceptance & Verification Gate:** [Main Studio and old catalogue](plan_studio_editors_v1.md#main-studio-and-old-catalogue). Every old page has its place, title, purpose, current look and way back. Buttons that call programs which no longer exist are gone.
- **Progress (2026-12-24):** Traced: [link map](handoff/studio_links_v1.md). All 15 old pages open and return. Found: Ctrl+1 to 3 stop working after an old page, Cancel stays open, five "Use" buttons change nothing, Run lod0 batch calls a removed program. Pieces C1 to C5; page removals R1 to R8 wait for the operator.
- **Progress (2026-12-25):** Merged: L1, L2, C1 to C3. Old pages have the Studio colours, one header (title, purpose, the tab they belong to, Back) and no button that does nothing; Run lod0 batch is gone; Ctrl+1 to 3 act on what is on screen. 292 interface tests pass. Left: C4, C5, doubled intro lines, words such as schema and witness, the first-use card that still says Parts and Atlas, the clipped hint line; R1 to R8 wait for the operator.
- **Progress (2026-12-25, later):** C4 and C5 are in: rows, footprint grid and rule graph work from the keyboard, colours come from the theme, and Undo and Redo are on four pages. Codes and doubled intro lines are gone, the hint wraps, the first-use card uses the page names, and vehicle role drafts are named when closing. The Vehicles page is laid out for 150 percent text. The whole Studio test folder passes; two tests now expect the plain words, and one material workspace test timed out beside three other groups and passes alone. Left: the last row name in the parts list is cut at 150 percent (shown in full by tooltip and status line), an undone variant patch still needs Save, and R1 to R8 wait for the operator.
- **Review (2026-12-26):** R1 to R8 and the retire rows of STU-OLD-TABS wait for the same operator answer; ask once and record it on both cards.
- **Design pass (2026-12-26):** Done for an old page means it meets the [page standard](plan_studio_editors_v1.md#every-studio-page); record the lines each of the 15 pages still misses. Rows that list buildings, kits or materials follow the [catalogue entry standard](plan_studio_editors_v1.md#every-catalogue-entry): a picture at game size, one name, and no entry that looks like its neighbour. The cut row name at 150 percent is a miss, not a note, while it needs a tooltip to read.
- **Decision (2026-12-26):** R1 to R7 are approved for retirement under the port-first rule recorded on STU-OLD-TABS; do the removals there, not here. R8 still waits for the landscape drawing decision.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_windows.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```
## Wave 94

### [CHECK-ROAD-RECOVERY] Verify truck holds, reroutes and yard departures
- **Track:** C | **Wave:** 94 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/road_lab.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/orders/road_lab.rs` → `fn road_lab_batch()`
- **Transferred checks** from the [December implementation log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md) — ROADLAB-R3, ROADLAB-ACTIVE-READ, ROADLAB-LEGACY-MIG, ROADLAB-MIG-UI, ROADLAB-SUFFIX, ROADLAB-SUFFIX-PLAN, ROADLAB-SUFFIX-ADOPT, ROADLAB-SUFFIX-READ, TRUCK-START, ROAD-MERGE.
- **Hard Constraints (Bevy 0.20):** Reuse matching evidence. Keep operator review separate from automated results. Retain all unfinished checks and thresholds from the listed cards.
- **Acceptance & Verification Gate:** Run one closure with both frontages visible. Record the yard exit, exact stop, reason and missing ETA, recovery by bypass and after save/load, final delivery and conserved claims. Verify unknown legacy position has no marker, ETA or cancellation. Check overlapping gravel and paved routes stay usable through the upgrade. Retain 16/64-truck planner counts and max displacement beside the live observations. Record a run ID and result per source card. Leave unobserved cases open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [CHECK-DAM-OPERATIONS] Verify damage, clearing, machinery and logistics controls
- **Mobile AA and Studio vehicles (2026-12-26).** Compare both views for the five revised families. The 3D rack shows stock without covering the field with a new panel. The map keeps a fixed silhouette for legibility. Cut off supply, watch one round disappear per launch, move the formation, save and reload at zero, then restore component deliveries. Check weapons hold and resumption only with stock. Check older saves and explicitly provisioned strike launchers separately.
- **Track:** C | **Wave:** 94 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/land_clearing.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/land_clearing.rs` → `pub fn apply_land_clearing_requests_system(`
- **Transferred checks** from the [December implementation log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md) — LOG-HUD-TOGGLE, LOG-HUD-LAYOUT, LOG-PRIO, FEAT-11, FEAT-13, CLEAR-AREA, VPART-CARD, TIME-DAY, SL-LAMP, POWER-DMG-SAVE, FLEET-BAYS, MACH-FLEET, MACH-JOB, MACH-LAND, MOTION-REST, FIRE-DIAL, TANKER-REPLACE, U-3, VPART-3D, VPART-EFFECTS, VPART-LOOK, MACH-MESH.
- **Vehicle checks 2026-12-26.** Compare the same formation near and far in 2D and 3D. Verify 2 to 4 infantry, stable casualties, stance, aim, recoil, wheels, damage marks and repair. Compare pre-change DamFlood weights with the current run. Check older vehicles beside all four machines. Record frame times separately in the thousands-of-vehicles scene.
- **Hard Constraints (Bevy 0.20):** Reuse matching evidence. Keep operator review separate from automated results. Retain all unfinished checks and thresholds from the listed cards.
- **Acceptance & Verification Gate:** At 1280 × 720 and a larger size, open, drag and close Logistics, inspect a blocked haul, change priority, verify focus and event history at speed and after load. Inspect damage text, grid cause and bills after reload. Compare day length, lamp loss and relighting, and water motion on/off. Check all three fire plots. Buy a machine, verify bay counts, dispatch to a cut site, grade and stop work, clear a box and reconcile timber hauled. After a tanker loss measure the replacement cost, dispatch delay and diesel arrival at the dam repair. Record any missing scenario separately. Record a run ID and result per source card. Leave unobserved cases open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib gui::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [CHECK-STUDIO-PARITY] Compare authored buildings and vehicles with the game
- **Track:** C | **Wave:** 94 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/building_definitions.rs` → `fn infer_family(archetype: SiteArchetype, raw: &BuildingDefinitionFile) -> BuildingFamily`
- **Transferred checks** from the [December implementation log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md) — SEI-CLEAR, APS-TAG-SIM, CAT-2, APS-STUDIO-PREVIEW, APS-PROMO-MASK, STU-VEH-CHECKS, GROW-STACK, PK-8, VPART-2D, STU-ROLE-EDIT, STU-LAYERS, STU-NAV, STU-VEH-PARTS, STU-PLAN-LAYERS, STU-PAINT.
- **Operator pass for the eight additional cards.** At 1280 x 720 with 150% text, navigate away and back to an unsaved draft. Check role reassignment and undo, implement poses, layer locks and solo mode, hidden-layer export and material links in both directions. Open all four home starters. Compare turret alignment and faction readability by day and night in play. Record each outcome separately.
- **Hard Constraints (Bevy 0.20):** Reuse matching evidence. Keep operator review separate from automated results. Retain all unfinished checks and thresholds from the listed cards.
- **Acceptance & Verification Gate:** Verify the whole pad and access edges, menu categories, both refinery revisions and their masks, night windows and damage stages. Compare workshop labour against a control. Walk the ten vehicle checks, tags, history and fixes with the designer. Inspect separate building positions after a day of automatic growth. Record each comparison with its package revision and image or value. Record a run ID and result per source card. Leave unobserved cases open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## Wave 96

### [HULL-MESH] Read chamfered parts in the game mesher, the Studio and the sheets
- **Track:** B | **Wave:** 96 | **Status:** [PARTIAL] | **Depends On:** HULL-SLOPE
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `src/presentation/vehicle_voxel_mesher.rs`, `src/presentation/vehicle_grammar`, `tools/mcp/schemas/vehicle_grammar_v1.schema.json`, `tools/mcp/python/rust_engine_mcp/vehicle_geometry.py`, `tools/mcp/python/rust_engine_mcp/vehicle_sheets.py`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs`, `src/presentation/vehicle_grammar/mod.rs`, `tools/mcp/schemas/vehicle_grammar_v1.schema.json`, `tools/mcp/python/rust_engine_mcp/vehicle_geometry.py`, `tools/mcp/python/rust_engine_mcp/vehicle_sheets.py` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Implement the HULL-SLOPE contract as adopted on 2026-12-26 ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): optional `chamfers`, up to four per part, an edge named by its two faces and two set-backs in metres, `schema_version: 2` for files that use it. Do not widen it. One shape kernel per reader, no per-family special cases. A chamfer only removes volume; bounding boxes stay. No change to hit boxes, sockets or saves. No global schedule or FlatBuffers edits.
- **Acceptance & Verification Gate:** The mesher, the Studio preview, the Blender plan and the baked sheet all draw chamfered parts, and the Studio part editor can add, change and remove a chamfer with a live preview. Tests: every existing grammar file meshes byte-identical to before; a chamfered part gives the same voxels in Rust and Python; a full-face set-back equals a hand-built wedge; the Studio refuses an unknown edge, a set-back out of range, a doubled edge and a fifth entry, each with a plain reason; the game draws such a part as its plain box, logs once and keeps running. Record the mesh time for `mbt_01` before and after.
- **Upgrade pass (2026-12-26):** The chamfer control in the Studio part editor follows the [page standard](plan_studio_editors_v1.md#every-studio-page): edge picked from a small picture of the box, set-backs in metres, live preview at game size, Undo, keyboard reach, a refusal in words. It sits with the other part fields; no new page.
- **Progress (2026-12-28):** `ce1a9fe8` adds optional chamfers in `src/presentation/vehicle_grammar/chamfer.rs` and `tools/mcp/python/rust_engine_mcp/vehicle_chamfer.py`, the schema, the mesher and the Studio part editor. Wrapped `cargo test -p proc_A_dine01 --lib vehicle_voxel_mesher` passed 19/19. `test_vehicle_chamfer.py` passes 4/4, including chamfered implement boxes and a chamfered hull treated as one shape by the gun check. Voxel playcheck averaged 20.7 ms, p95 34.8 ms. Open: the edge picker is still a list rather than a small picture of the box, and the `mbt_01` mesh time before and after is not recorded here.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 97

### [HULL-DETAIL] Reshape the five military hulls and their upgrades
- **Track:** C | **Wave:** 97 | **Status:** [OPEN] | **Depends On:** HULL-MESH
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `assets/configs/vehicles/grammar`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs`, `assets/configs/vehicles/grammar/mbt_01.ron`, `assets/configs/vehicles/grammar/mbt_01_refit.ron` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Same file and seed, same shape. No generated pictures. Overall length, width, height, sockets and ground contact of each family stay as they are. Published only after review.
- **Design review:** Agency: the player chooses the research; the upgrade must then be visible on the unit without opening a card. Room: footprints do not change, so spacing, roads and bays are untouched. Readability: break up the outline with chamfers (sloped glacis and rear plate, angled turret cheeks, bevelled hull corners, mantlet, stepped engine deck) before adding small surface parts that vanish when small. Trade-off: more parts per vehicle cost mesh and bake time, so each family gets a part budget recorded on the review sheet.
- **Acceptance & Verification Gate:** `mbt_01`, `ifv_01`, `recon_01`, `spg_01`, `aa_01` and their `_refit` files. A review sheet shows each in eight directions, standard beside upgraded, beside a truck. A refit changes the outline (armour blocks, sensor mast, barrel), not only colour. Play check: at the smallest play zoom the operator names each family, and tells standard from upgraded, from the outline alone. The operator accepts the look.
- **Upgrade pass (2026-12-26):** Tie each upgrade to its own part of the outline so a player can read which is fitted: armour on the hull sides and turret cheeks, sensor as a mast or dome on the turret roof, barrel by length and muzzle, motor by exhaust and engine deck, running gear by wheels or tracks. These are the five kit groups of `vehicle_equipment.py`. Until VUP-KITS is decided the game fits all at once, so the refit files show all of them.
- **Review (2026-12-26, VUP-KITS adopted):** Parts are fitted one by one, so the game needs each part's shape on its own, not only the all-fitted `_refit` file. Author each part as a named group in the grammar that can be shown or hidden; the `_refit` files become the case with every group shown.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

### [HULL-POSE] Give vehicle sheets a working pose
- **Track:** C | **Wave:** 97 | **Status:** [OPEN] | **Depends On:** HULL-MESH
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/vehicle_sheets.py`, `assets/configs/vehicles/vehicle_atlas_catalog.ron`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs`, `tools/mcp/python/rust_engine_mcp/vehicle_sheets.py`, `assets/configs/vehicles/vehicle_atlas_catalog.ron` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Follows HULL-MESH because both edit the sheet baker. A sheet without a second pose loads as it does today. If the game's sheet reader needs a new field, stop and file an A card; do not edit it here. Baked sheets stay in staging until accepted.
- **Acceptance & Verification Gate:** The sheet format carries an optional second pose per family: implement working for the four machines (the MACH-ART gap), gun at recoil for the military families. Tests: an old sheet bakes byte-identical; a two-pose sheet lists both in `atlas_meta.json`. Play check: a grader at work and a tank firing each show the second pose on the map.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --view voxel
```

## Wave 98

### [CHECK-HULL-LOOK] See the rebuilt vehicles in play
- **Track:** C | **Wave:** 98 | **Status:** [OPEN] | **Depends On:** HULL-DETAIL, HULL-POSE
- **Subsystem Scope:** `src/presentation/vehicle_voxel_mesher.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/presentation/vehicle_voxel_mesher.rs` → `pub fn mesh_vehicle_state(`
- **Hard Constraints (Bevy 0.20):** Review only. File a card for any fault found. Reuse matching evidence from CHECK-DAM-OPERATIONS and CHECK-STUDIO-PARITY. Keep operator review separate from automated results.
- **Acceptance & Verification Gate:** One shared run, each outcome recorded separately with a run ID. 1. Wheels turn and tracks circulate at speed and stop at rest. 2. A researched refit appears on a fielded unit after the research completes. 3. Standard and upgraded are told apart at normal zoom without a card. 4. A published vehicle size or colour change appears after a restart (STUDIO-LOOK 13). 5. The Blender `mbt_01` and `civ_truck_01` models are reviewed beside their voxel fallback (U-6). 6. Frame time in the many-vehicles scene against the run before HULL-DETAIL. Leave unobserved cases open.
- **Sweep 2026-12-27:** Six vehicle_grammar tests passed in closure_rust_repeat.log and Studio vehicle tests passed in closure_full_repeat.log. No frame sequence establishes rolling, research swap or a restart. Keep live outcomes open.
- **Upgrade pass (2026-12-26):** Also record what a refit costs the player today: it is instant and free for any vehicle formation out of combat once `vehicle.refit` is researched, and changes speed, range, firepower and losses by a tenth. Note whether that is noticed in play; it is the evidence VUP-KITS needs.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 99

### [STU-ONE-LOOK] Remove the light look and measure contrast on the dark one
- **Track:** B | **Wave:** 99 | **Status:** [PARTIAL] | **Depends On:** None
- **New file:** `test_studio_contrast.py` in `tools/mcp/python/tests`.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `tools/mcp/art_pipeline_suite/aps_theme.py`, `tools/mcp/python/tests`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs`, `tools/mcp/art_pipeline_suite/aps_theme.py`, `tools/mcp/art_pipeline_suite/studio_shell.py` → `pub(crate) fn box_finish<`
- **Request (operator, 2026-12-26):** STU-THEME adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): one dark look, no switch. The code still has `_LIGHT_TOKENS`, `load_theme_mode`, `save_theme_mode`, the `APS_THEME` override and a mode choice in `studio_shell.py` (line 117).
- **Hard Constraints (Bevy 0.20):** Studio only. Find every reader of the light tokens and the mode functions before removing them; a page that still asks for a mode gets the dark colours, not an error. The one line in `studio_shell.py` belongs to STU-FLOW's files: hand that edit to its worker or make it after STU-FLOW's batch is merged. No colour value changes except to meet the contrast figures.
- **Acceptance & Verification Gate:** The light tokens, the mode preference, the environment override and any control or text that offers a choice are gone; an old preference file asking for light is ignored. `test_studio_contrast.py` reads the remaining tokens and every text and background pair the Studio pages use, and fails below 4.5 to 1 for body text and 3 to 1 for large text and control outlines. Tests that ran once per theme run once. Record the pairs that had to change. Play check: the operator opens each tab and each old page and sees one look throughout.
- **Design pass (2026-12-26):** While the colours are touched, hold the accent to two uses: the next action and keyboard focus. Any state shown by colour alone (refused, unsaved, selected) gains a word or a shape. Record the pairs changed with before and after figures.
- **Progress (2026-12-28):** The light tokens, the mode preference and `APS_THEME` are gone; `apply_theme`, `tool_colours` and `studio_palette` ignore a mode and give the dark look. `test_studio_contrast.py` checks the tokens and every text and background pair on each Studio tab and old page, including pressed and selected states. Changed pairs: vehicle primary button pressed `#edf3fc` on `#93efda` 1.21 → `#111722` on `#93efda` 13.34; list selection `#1c2635` on `#263c50` 1.34 → `#edf3fc` on `#263c50` 10.21; material card hover `#1c2635` on `#32485f` 1.62 → `#edf3fc` on `#32485f` 8.45. Swatch labels pick their ink with `ink_on`. The accent is kept for the next action and keyboard focus; selections use an underline, bold text, a bar or a dash. 51 batch tests passed (`test_studio_tabs`, `test_studio_flow`, `test_studio_contrast`, `test_sheet_review`, `test_studio_links`, `test_studio_search`, `test_studio_navigation`). Left: the operator looks at each tab and old page.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_navigation.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [PLOT-INSTALL] Add equipment inside a pinned expansion yard
- **Track:** A | **Wave:** 99 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/site_addition.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/site_addition.rs`, `src/gui/hud/plot_editor.rs`, `src/construction/site_upgrade.rs` → `pub fn execute_site_addition_requests_system(`. [Fixed pad](plan_artist_parity_v2.md#fixed-pad-modular-installation).
- **Resume when:** PLAY-UI-FLOW confirms whole-building queue wait and cancellation. Keep live installation deferred until then.
- **Hard Constraints (Bevy 0.20):** Request-only plant card, construction commits once. Preserve lot and access. Reserve explicit growth space at the cost of less initial density.
- **Acceptance & Verification Gate:** Identify office, gate, tanks, flare and expansion yard from map. Reject contested bays atomically. Observe delivery, reload and output change only on commissioning.
- **Evidence 2026-12-28:** Fuel refinery compact Studio draft 112 × 76. pytest tools/mcp/python/tests/test_compact_refinery.py passed including export, access, flare and future unit fit. Map and live works checks remain.
- **Map check 2026-12-28:** Studio plot `s1_compact_refinery`, sandbox exe 2026-12-28 02:07, served slot origin (19, 60), footprint 27×18, focus 32.5,69.0,22, frame 900. Package 108×72, 32 equipment drawn / 0 skipped, served powered at 10 MW. From the map: office west of the street road, gate house east of it, crude tanks west, product tanks east, flare burning at the rear-east corner, empty expansion rectangle south of the office. Live installation stays deferred until PLAY-UI-FLOW confirms whole-building queue wait and cancellation.
- **Integration audit:** [Current implementation](plan_game_ui_redesign_v1.md#integration-audit-28-december). The request path already exists. Check stale revision, reciprocal refit exclusion, save during haul, cancellation and commissioning before widening access. The 115-test sweep included coordinate and Back tests only for the editor. It does not prove the live chain.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- site_upgrade:: site_addition:: plot_editor::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 200 --min-secs 20
```

### [PLAY-UI-FLOW] Check task steps and large text together at 1280 × 720
- **Track:** B | **Wave:** 99 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/gui/input_interaction_regression.rs` | **Edit Scope:** `src/gui/input_interaction_regression.rs`, `src/dev/plan_play_ui_polish_v1.md`
- **Contract / Entry Points:** `src/gui/input_interaction_regression.rs`, `src/dev/plan_play_ui_polish_v1.md` → `fn count_commit_events(`
- **Request (review, 2026-12-26):** The Studio has a table of step and time goals and a test that walks it. The play UI plan has stills and a reviewer's judgement only, and every slice but UI-7 is done, so nothing says what "good" is for the next change.
- **Hard Constraints (Bevy 0.20):** Tests drive the real input path and send requests only. No goal figure in production code. UI reads snapshots and never writes the simulation.
- **Acceptance & Verification Gate:** Add a task table to the plan with a step goal per task, by pointer and by keyboard: place a building, draw and confirm a road, give and re-prioritise a haul order, open a blocked haul and reach its cause, start a repair, buy and send a machine, change speed and pause. A test walks each task and fails when a goal is missed, not only prints it. Each task also lists its disabled reason, cancel path and the state shown while pending. What misses a goal is fixed or gets a card. Play check: the operator does each task once at 1280 × 720 and agrees with the counts.
- **Sweep 2026-12-27:** Reviewed 1280 × 720 Studio frame 1200 (closure_studio_prior/window_live.png) and DamFlood frame 600 (closure_dam_wide/game_capture.png) under debug_runs/rounds. Closed tray and open Build tray show intact rail and strip. Neither confirms 150% or task counts.
- **Verification (2026-12-27):** Wrapped cargo test -p proc_A_dine01 --lib -- site_upgrade way_in map_editor hud_ui_scale pixel_world::layers tree_gpu play_ui repair_window passed 155/155 (debug_runs/check_seven.log). Includes eight flow tests and Options/key equality. Supplemental wrapped cargo test -p proc_A_dine01 --lib -- density:: gpu_pixel_world_trees options_text_size passed 6/6 including saved_text_size_is_read_back. Capture each outcome separately. File any production fixes under the original owner.
- **EDIT-ROADS transferred:** 18 map_editor matches including saved marker ordering. Road tool now calls place_road_marker on minimap drag. Draw one distinctive bend, capture it before Bake, use Play this map without baking, compare endpoints and bend in game or verify a warning before launch.
- **REFIT-QUEUE transferred:** 19 site_upgrade and 3 repair_window matches. Tests include zero_stock_refit_waits_and_names_the_missing_material, stock_arriving_starts_refit_deliveries, completing_a_refit_debits_once_and_keeps_site_identity, removing_a_waiting_refit_costs_nothing, removing_a_refit_after_partial_delivery_keeps_the_old_profile_and_the_drop, save_and_load_keep_the_refit_queue and refits_are_listed_and_removed_by_button_or_backspace. Order two refits with stock for one. Capture the second waiting and its disabled reasons. Remove by keyboard and compare its original profile, footprint, pins and access. Check off independently of scale.
- **Review (2026-12-27):** Run once at normal size and repeat placement at 150%. Record pointer and keyboard counts separately. The machine cancellation test starts without a pick and does not prove purchase or dispatch. Keep operator agreement pending.
- **PLAY-UI-SCALE transferred:** Options shows text size with at least 100, 125 and 150 percent, reachable by keyboard, kept after a restart. Tests: the control and the key leave the same value; a saved value is read back. Play check: at 150 percent and 1280 × 720 the strip, each tray tab, the rail and every window are read without clipped text, and a building can still be placed with the tray open.
- **Scale ownership:** Keep HudDensityProfile single-writer. Options must use the keyboard request path. `src/gui/hud/hud_ui_scale.rs`, `src/gui/options_window_ui.rs`, `src/gui/style/density.rs`
- **Idle check 2026-12-28:** `debug_runs/studio_game_test/s1_compact_refinery_ui_play2/window_live.png`, frame 300, 1280 × 720 shows the idle rail prompt. The earlier queue-zero screenshot is superseded for this state. Still need input sequences, selected and blocked states, scale and refit cancellation. See [UI review](plan_game_ui_redesign_v1.md#review-and-next-batch).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib gui::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [UI-DEV-SWEEP] Sort debug-named files in the play UI folder
- **Track:** C | **Wave:** 99 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/gui/hud/debug_cursor_readout.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/debug_cursor_readout.rs`, `src/gui/hud/frame_budget_diagnostics.rs`, `src/gui/hud/context_tray_build_egui.rs`, `src/gui/hud/engineering_console.rs`, `src/gui/camera_focus_debug.rs`, `src/gui/gpu_tile_debug.rs`, `src/gui/map_presentation_diagnostics.rs`, `src/gui/vfx_fire_test_focus.rs`, `src/gui/lod_zone_authoring.rs` → `pub fn cursor_readout_text(xy: Option<Vec2>, ground_m: Option<f32>, water_m: Option<f32>) -> String`
- **Request (review, 2026-12-26):** The rule is play UI only, and egui is gone, yet these nine files carry debug, diagnostics, test or egui in their names and all are still referenced. Names alone prove nothing; some may be play features with an old name.
- **Hard Constraints (Bevy 0.20):** Review only. Classify before any removal ([cleanup plan](plan_cleanup_v1.md), item D3). Nothing is deleted or renamed here. File a card per verdict that needs work.
- **Acceptance & Verification Gate:** For each file record: what a player can see or press because of it, who reads it, whether it runs in a normal game, and a verdict of play feature (rename), debug only (gate or move out of `src/gui`), or unused (remove). Smallest test per verdict is named on the follow-up card.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib gui::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [STU-PASS-RECON] Match the Studio authoring pass plan with the board
- **Track:** C | **Wave:** 99 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs`, `src/dev/plan_studio_authoring_pass_v1.md`, `src/dev/keyword_index_v1.md` → `pub(crate) fn box_finish<`
- **Request (review, 2026-12-26):** The board's pickup notes and the keyword index name STU-PERF, STU-GEN, STU-WORKFLOW and STU-FAST. None has a card on the board or in the done log; the plan lists them with follow-up rows that carry results.
- **Hard Constraints (Bevy 0.20):** Review only. Reuse evidence already in the plan. The integrator makes the board and index edits from the result.
- **Acceptance & Verification Gate:** For each of the four, and each follow-up row under it, record done with its evidence, taken over by a named card (STU-REVIEW, STU-FLOW, STU-EXPORT), or still open. Open work gets a card; the pickup notes and the index row then name only IDs that exist.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## Wave 100

### [AUDIT-ORDER] List system order that bypasses named sets
- **Track:** C | **Wave:** 100 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/engine/engine_with_worldgen.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/engine/engine_with_worldgen.rs`, `tools/validators/sole_writer_check.py`, `src/dev/rule_deep_review_v1.md` → `fn build(&self, app: &mut App)`
- **Request (operator, 2026-12-26):** Method: [coupling audit](rule_deep_review_v1.md#1-coupling-audit), Order. A first count found `.after(` or `.before(` 987 times in 186 files; nobody knows how many name another domain's system instead of a set.
- **Hard Constraints (Bevy 0.20):** Review only. No schedule edit. A row is a direct system-to-system edge across two top-level folders of `src`, or a writer in no named set. Edges to a `SystemSet` are correct and are only counted. Bound: all of `src`, one pass, no more than the 40 rows with the most dependants.
- **Acceptance & Verification Gate:** Return, in the [finding format](rule_deep_review_v1.md#what-every-finding-must-carry): the command and totals (set edges, same-domain system edges, cross-domain system edges, per top-level folder); the row table; the writers `sole_writer_check.py` reports outside its baseline. Smallest test per row: the one ordering test that fails if the edge is removed. The integrator files the table under `src/dev/handoff/` and opens one A card per domain pair with more than five rows.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib engine::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [AUDIT-HIDDEN] List what the simulation reads that is not game state
- **Track:** C | **Wave:** 100 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/io/save/ron_file.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/ron_file.rs`, `tools/validators/determinism_lint.py`, `src/dev/rule_deep_review_v1.md` → `pub fn read_ron_file<T: DeserializeOwned>(path: impl AsRef<Path>) -> Result<T>`
- **Request (operator, 2026-12-26):** Method: [coupling audit](rule_deep_review_v1.md#1-coupling-audit), Hidden inputs and Mixed layers. A first count found file reads in 144 files, among them construction 18, systems 11, terrain 9, economy 7 and combat 6, and `OnceLock`, `lazy_static` or `once_cell` in 13 files. The count of `static mut` (29) is mostly `&'static mut` in query types and must be redone.
- **Hard Constraints (Bevy 0.20):** Review only. Folders in scope: `src/economy`, `src/construction`, `src/combat`, `src/systems`, `src/strategic`, `src/terrain`, `src/infrastructure`, `src/ai`. Tests and `#[cfg(test)]` blocks are counted apart. Start from what `determinism_lint.py` already reports.
- **Acceptance & Verification Gate:** Return three tables in the [finding format](rule_deep_review_v1.md#what-every-finding-must-carry). 1. Process-wide state: each true `static`, `OnceLock`, `thread_local`, with writer, readers and whether a save and load keeps it. 2. Outside inputs: each file read, wall-clock read, environment variable and unseeded random call, with the verdict startup only, per tick, or test only. 3. Mixed layers: simulation code that names a `gui` or `render` type, and `gui` code that takes `ResMut` or `Commands` on a simulation type. Smallest test per per-tick row: same seed, two runs, equal dump.
- **From PARITY-DUMP (2026-12-27):** Two DamFlood seed 77 dumps, compared with `python tools/sim_review/dump_diff.py`. These rows are Suspected: the dumps differed, and the source was not traced end to end. Command: the three diffs `debug_runs/rounds/parity_dam_77_t8_diff.txt`, `parity_dam_77_t824_diff.txt`, `parity_dam_77_t13818_diff.txt`.
  - `asset_churn` (26 fields at tick 8): `count_asset_churn` in `src/dev/system_span_timing.rs` counts image and mesh asset events; `dump_asset_churn_section` in `src/dev/sim_run_dump_reporters.rs` publishes them. Claim: two same-seed runs can record different asset rewrite counts. Smallest test: same seed, two runs, compare only `asset_churn`. Owner: debug dump.
  - Tick 824 also differed in `dam_flood_history` (122), `chain_history` (33), `ecology_flood` (28), and smaller groups including `day_clock` and `history[n].frame_ms`. Claim: those dump sections are not equal across the two runs. `history[n].frame_ms` is wall time and is not on the ignore list. Smallest test: same seed, two runs, compare each named section alone. Owner: the dump reporter for that section.
  - Tick 13818 differed in 722100 fields, mostly `truck_track` (699096), `rail_track` (15156) and `truck_flicker` (4186). Claim: late-run track and flicker samples diverge even when the seed matches. Smallest test: same seed, two runs, compare those three sections at one shared tick. Owner: logistics and rail dump reporters.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib save::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [INV-SAVE] Write down what each saved section promises
- **Track:** C | **Wave:** 100 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/io/save/load.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/load.rs`, `src/io/save/manifest.rs`, `src/io/save/post_load_rebuild.rs`, `src/dev/rule_deep_review_v1.md` → `pub fn validate_manifest(manifest: &SaveWorldManifest) -> io::Result<()>`
- **Request (operator, 2026-12-26):** Method: [invariants](rule_deep_review_v1.md#2-invariants-and-edge-cases). `src/io/save` holds 22 files named `*_overlay.rs`, and four more domains keep their own persistence file (`combat/fire_mission`, `economy/logistics/orders`, `systems/transport`, `substrate`). No single page says what each stores or what an old or damaged one does.
- **Hard Constraints (Bevy 0.20):** Review only. One row per saved section. "Unknown" is allowed and becomes the smallest test. Do not run the game to find out; read the code and the existing tests. Reuse SAVE-8 evidence.
- **Acceptance & Verification Gate:** Return one table: section, file, what it stores, owner that hydrates it, version field (or none), behaviour for missing, older, newer and damaged input (refused, default, repaired, panic, unknown), what must be rebuilt after load and in what order, the round-trip test that exists (or none). Then list the ten rows with the most "unknown" or "panic" cells. Feeds INV-FUZZ and SAVE-KERNEL.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib save::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [INV-DOMAIN] Write down the state rules of orders, sites and transport
- **Track:** C | **Wave:** 100 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/construction/site_staging.rs`, `src/systems/transport/snapshot.rs`, `src/dev/construction_invariants.md`, `src/dev/rule_deep_review_v1.md` → `fn allocation_key(mixed: bool, recent: u64, now: u64, share: u64) -> u64`
- **Request (operator, 2026-12-26):** Method: [invariants](rule_deep_review_v1.md#2-invariants-and-edge-cases). The two largest simulation files are `orders/sim.rs` (118 KB) and `site_staging.rs` (116 KB). Construction has a written invariant page; logistics orders and transport do not.
- **Hard Constraints (Bevy 0.20):** Review only. At most 15 invariants per domain, the ones a rewrite could break without a compile error. Each is one sentence that can be proved wrong. Do not restate types.
- **Acceptance & Verification Gate:** Return three tables (logistics orders, site staging, transport topology): the rule (for example: goods claimed equal goods in trucks plus goods reserved at sites), where it is enforced or "nowhere", the test that asserts it or "none", and what happens today when it is broken. For construction, mark which rows of `construction_invariants.md` have no test. The integrator opens one B card per domain for the untested rules.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib logistics::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [TRUST-LOAD] Trace outside files to their first unchecked use in the game
- **Track:** C | **Wave:** 100 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/io/save/load.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/io/save/load.rs`, `src/io/save/ron_file.rs`, `src/render/pixel_world/studio_package.rs`, `src/gui/editor/map_editor/play.rs`, `src/dev/rule_deep_review_v1.md` → `pub fn read_manifest_from_bundle(bundle_dir: &Path) -> io::Result<SaveWorldManifest>`
- **Request (operator, 2026-12-26):** Method: [trust boundary tracing](rule_deep_review_v1.md#3-trust-boundary-tracing). The game has no network code; what reaches it from outside is a save, a Studio package, a scenario or an edited map. A first count found `ron` or `serde_json` reads in 127 files.
- **Hard Constraints (Bevy 0.20):** Review only. Four entry kinds, in this order: save bundle, Studio package, scenario file, edited map. Follow a value only until its first use as a size, index, path, loop bound or allocation. Every row names how a player or artist supplies the file; a row nobody can reach is graded Suspected. No fix from the trace alone.
- **Acceptance & Verification Gate:** Return one table in the [finding format](rule_deep_review_v1.md#what-every-finding-must-carry): the field read, the path to its first use, the fault (`unwrap`, `expect`, unchecked index, unbounded growth, path that can leave its folder), Reach, Grade, and the smallest test as a file content that triggers it. Say which entry kinds were not finished. Shown rows feed INV-FUZZ; Traced and Suspected rows wait for the operator.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib save::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

### [TRUST-TOOLS] Trace tool arguments to commands, paths and unsafe code
- **Track:** C | **Wave:** 100 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/preview/assembly_worker.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/preview/assembly_worker.rs`, `src/economy/logistics/orders/road_lab/workloads.rs`, `tools/mcp/python/rust_engine_mcp/server.py`, `tools/mcp/python/rust_engine_mcp/promote.py`, `src/dev/rule_deep_review_v1.md` → `pub fn load_assembly_snapshot_json(path: &Path) -> Result<AssemblySnapshot, String>`
- **Request (operator, 2026-12-26):** Method: [trust boundary tracing](rule_deep_review_v1.md#3-trust-boundary-tracing). The tool side takes paths and names from an agent or an artist. A first count found process or socket use in 42 Python tool files and two `unsafe` blocks in the game (`assembly_worker.rs` line 434, `road_lab/workloads.rs` line 261).
- **Hard Constraints (Bevy 0.20):** Review only. Three questions, nothing else: can a tool argument become part of a command line; can a path argument read or write outside the repository's staging and asset folders; does each `unsafe` block state and keep its safety condition. Tests are out of scope.
- **Acceptance & Verification Gate:** Return one table in the [finding format](rule_deep_review_v1.md#what-every-finding-must-carry). For each MCP tool that takes a path or name: the argument, where it is checked, and the first use in a process call or file write. For promotion: the check that keeps the target inside `assets`. For each `unsafe` block: the condition, who guarantees it, and whether it is compiled on every platform. Smallest test per row: the argument value that should be refused.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib preview::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

### [SPEC-PICK] Pick modules that can be commissioned from a contract
- **Track:** C | **Wave:** 100 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/combat/flight_kinematics.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/combat/flight_kinematics.rs`, `src/gui/viewport_layout_solver.rs`, `src/economy/logistics/routes.rs`, `tools/quality/targets.json`, `src/dev/rule_deep_review_v1.md` → `pub fn path_fraction(origin: Vec2, target: Vec2, pos: Vec2) -> f32`
- **Request (operator, 2026-12-26):** Method: [commissioned subsystem](rule_deep_review_v1.md#5-commissioned-subsystem). Work is handed out as tickets against large files. Some modules are plain functions over plain data and could be given to a worker as contract plus harness.
- **Hard Constraints (Bevy 0.20):** Review only. A candidate takes no `World`, `Commands`, `Res` or `Query` in its entry point. Judge at most twelve modules; start with the three named in the entry points, then use `node tools/quality/clones.mjs find` and the [module map](codebase_index_v1.md) for the rest.
- **Acceptance & Verification Gate:** Return one row per module against the four tests of the rule: narrow surface, written contract (link or "missing"), harness (test count, fuzz target in `targets.json` or none, mutation result if one exists) and single entry point. Mark each ready, needs contract, needs harness or not suitable. For the three best, write the commission as it would stand on a card: contract in units and ranges, harness command, file, and what done means. The integrator opens those three as B cards.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib flight_kinematics
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 101

### [AUDIT-RANK] Rank what to change first from the audit results
- **Track:** C | **Wave:** 101 | **Status:** [OPEN] | **Depends On:** AUDIT-ORDER, AUDIT-HIDDEN, INV-SAVE, INV-DOMAIN, TRUST-LOAD, TRUST-TOOLS
- **Subsystem Scope:** `src/engine/engine_with_worldgen.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/engine/engine_with_worldgen.rs`, `src/dev/plan_cleanup_v1.md`, `src/dev/plan_crate_split_v1.md`, `src/dev/rule_deep_review_v1.md` → `fn build(&self, app: &mut App)`
- **Request (operator, 2026-12-26):** Step 2 of the [order of work](rule_deep_review_v1.md#the-order-of-work). Six audits return separate tables. Somebody has to turn them into one order, and keep what is proven apart from what is guessed.
- **Hard Constraints (Bevy 0.20):** Review only. Use only the six returned tables, the cleanup plan and the crate split cards CS-1 to CS-7; do no new search. Do not propose a design; name the boundary and the owner.
- **Acceptance & Verification Gate:** Return three things. 1. An architecture map of at most one page: domains, who writes what, and the edges the audits flagged. 2. Two lists kept apart, [confirmed defects and hypotheses](rule_deep_review_v1.md#hypothesis-or-defect), each row with its source card. 3. A ranked order of at most ten slices: the boundary, why it comes before the next one (it unblocks others, it is Shown, it is cheap to prove), the parity proof it will use, and what reverting it restores. Say which rows overlap an existing card instead of opening a second one. The integrator opens the first three slices as cards.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib engine::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [INV-FUZZ] Feed damaged saves to every saved section
- **Track:** B | **Wave:** 101 | **Status:** [OPEN] | **Depends On:** INV-SAVE, TRUST-LOAD
- **Subsystem Scope:** `src/io/save/load.rs` | **Edit Scope:** `src/io/save`, `tools/quality/targets.json`
- **Contract / Entry Points:** `src/io/save/load.rs`, `src/io/save/ron_file.rs`, `tools/quality/targets.json`, `tools/quality/README.md`, `src/dev/rule_deep_review_v1.md` → `pub fn validate_manifest(manifest: &SaveWorldManifest) -> io::Result<()>`
- **Hard Constraints (Bevy 0.20):** Tests and harnesses only, plus the smallest change that turns a panic into a refusal with a plain reason. No format or version change; that is SAVE-KERNEL's question. Seeded and bounded as the [quality rounds](../../tools/quality/README.md) require. One harness shared by all sections, not one copy per section.
- **Acceptance & Verification Gate:** Each section of the INV-SAVE table has a registered target in `targets.json` that reads cut, empty, wrong-version and random-field input and never panics. Every Shown row of TRUST-LOAD for saves has a named regression test. Each "unknown" cell of INV-SAVE is replaced by the observed behaviour. Record seeds, case counts and time per target. A damaged save offered from the load menu is refused with a reason the player can read; the game keeps running. Play check: load one cut save from the menu and see that message.
- **Slice and proof (2026-12-26):** One saved section per slice. Parity: every save that loaded before still loads to the same state; only input that used to panic changes behaviour, and that change is the stated intent. Verify in the [fixed order](rule_deep_review_v1.md#verify-outside-the-worker).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib save::
powershell -NoProfile -File tools/heavy.ps1 node tools/quality/sweep.mjs fuzz 5
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [SAVE-KERNEL] Decide whether saved sections share one read and write path
- **Track:** A | **Wave:** 101 | **Status:** [PROPOSED] | **Depends On:** INV-SAVE
- **Worker prep:** Trace read-only and return at most 120 words: for five of the `*_overlay.rs` files in `src/io/save` (construction sites, transport, fire, truck lots, settlement), the steps each takes to capture, write, read, check version and hydrate; which steps are the same code with only the type changed; evidence from `node tools/quality/clones.mjs find "overlay"`; the recommendation; the risk; the smallest test.
- **Subsystem Scope:** `src/io/save/construction_sites_overlay.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/io/save/construction_sites_overlay.rs`, `src/io/save/pipeline.rs`, `src/io/save/manifest.rs`, `src/dev/plan_anti_clone_kernel_v1.md`, `src/dev/rule_deep_review_v1.md` → `pub fn parse_site_archetype(name: &str) -> SiteArchetype`
- **Request (operator, 2026-12-26):** 22 overlay files look like the same protocol with the type swapped, which the [anti-clone rule](plan_anti_clone_kernel_v1.md) forbids. This has not been verified; the prep establishes it. If true, version handling and damaged-file behaviour can be decided once.
- **Hard Constraints (Bevy 0.20):** Design gate. Saved files stay readable; any format change is a separate decision. Each domain keeps hydrating its own state; a kernel must not become one system that knows every domain.
- **Acceptance & Verification Gate:** Record: the shared steps, the per-domain adapter, the one rule for missing, older, newer and damaged sections, and the order of migration. Smallest test: one existing overlay moved to the shared path writes a byte-identical file and loads a save made before the change. The migration itself is then a recipe under MIG-RECIPE where it is mechanical.
- **Slice and proof (2026-12-26):** The decision must name the adapter that lets old and new paths sit side by side, one section per slice, and the parity proof per section (a save written by one path and read by the other, byte-identical). Order the sections from AUDIT-RANK.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib save::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 103

### [PROD-TRACE] Trace how a design, a plant line and a finished unit connect
- **Track:** C | **Wave:** 103 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/research/engineering.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/research/engineering.rs`, `src/entities/production/core/manufacturing_plugin.rs`, `src/entities/production/core/manufacturing.rs`, `src/combat/formation.rs`, `src/gui/hud/engineering_console.rs`, `assets/configs/combat/capability_toe_v1.ron`, `src/dev/rule_deep_review_v1.md` → `pub fn recipe_from_design(d: &DesignEngineeringState) -> DesignRecipe`
- **Request (operator, 2026-12-26):** Review how kits and production lines work before adding several lines per plant and a library of runs. A first reading (grade Traced, nothing run) found the rows below. Confirm or dismiss each in the [finding format](rule_deep_review_v1.md#what-every-finding-must-carry).
- **Rows to settle:** 1. `tick_manufacturing_nodes` asks for the recipe of faction 0 for every plant, so another faction's plant would use the player's doctrine and aspects. 2. A design is keyed by the plant's blueprint id, not by a product model; one plant carries one blueprint, and only the drone line can retool. 3. `EngineeringCmd::FieldFeedback` and `NoteScaleLine` have no sender, so `scale_lines` stays 1 and nothing comes back from the field. 4. Of a recipe's seven values, throughput, time and failure rate reach production (failure rate cuts the output kept, `manufacturing_plugin.rs` line 326); quality, variance and spares are shown in the Engineering window but nothing else reads them, so a poor batch makes fewer units, not worse ones. 5. The stream of a design is guessed from words in the blueprint id. 6. Doctrine figures are written in `recipe_from_design`, not in a config. 7. No plant builds a named vehicle model: formations are refilled as strength and supplies, and the Studio's models, the `_refit` families and `vehicle.refit` do not meet the engineering designs anywhere.
- **Hard Constraints (Bevy 0.20):** Review only. Scope lock: `src/research`, `src/entities/production`, `src/combat/formation.rs`, `src/combat/capability_toe.rs`, the two config files; everything else is out. Bound: the seven rows plus at most five the trace turns up.
- **Acceptance & Verification Gate:** Each row is graded Shown, Traced or dismissed, with file and line, reach in a normal game, and the smallest test. Add one table: for each thing a faction can field (truck, each vehicle kind, drone roles, missiles, infantry), where it comes from, what it consumes, and whether a design, a doctrine or a quality figure touches it. Rows graded Shown may become fix cards; row 1 first.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib engineering
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 104

### [PROD-OWNER] Give each plant its own faction's recipe
- **Track:** B | **Wave:** 104 | **Status:** [OPEN] | **Depends On:** PROD-TRACE
- **Subsystem Scope:** `src/entities/production/core/manufacturing_plugin.rs` | **Edit Scope:** `src/entities/production/core/manufacturing_plugin.rs`
- **Contract / Entry Points:** `src/entities/production/core/manufacturing_plugin.rs`, `src/research/engineering.rs` → `pub fn tick_manufacturing_nodes(`
- **Request (operator, 2026-12-26):** PROD-MODEL adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)). `tick_manufacturing_nodes` calls `recipe_for(0, …)` (line 290), and batches are recorded the same way, so every plant uses faction 0's doctrine and aspects.
- **Hard Constraints (Bevy 0.20):** Start only when PROD-TRACE grades row 1 Shown; write its smallest test first and see it fail. Read the owner from the plant's existing ownership component; add no new one. A plant without an owner keeps today's behaviour. No other change to the tick.
- **Acceptance & Verification Gate:** Two plants of two factions with different doctrines produce at different rates in one test. Each faction's batches and unit counts are recorded under its own slot. The player's plants give the same output as before (parity: same seed, equal production figures). Record the before and after rates.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib manufacturing
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [PROD-KEY] Key engineering designs by faction and model
- **Track:** B | **Wave:** 104 | **Status:** [OPEN] | **Depends On:** PROD-TRACE, PROD-CONFIG
- **Subsystem Scope:** `src/research/engineering.rs` | **Edit Scope:** `src/research/engineering.rs`, `src/ai/faction/engineering.rs`
- **Contract / Entry Points:** `src/research/engineering.rs`, `src/ai/faction/engineering.rs`, `src/gui/hud/engineering_console.rs` → `pub fn recipe_from_design(d: &DesignEngineeringState) -> DesignRecipe`
- **Request (operator, 2026-12-26):** PROD-MODEL adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)). A design is keyed by a plant's blueprint id and its stream is guessed from words in that id (`from_blueprint_id`). The contract keys a design by faction and model and gives each model a stated stream.
- **Hard Constraints (Bevy 0.20):** Engineering stays the only writer of designs. One adapter maps a blueprint id to its model so plants that have no named model yet keep their design and history; nothing else guesses from names. The stream comes from data. A save keeps every design it had, under the mapped key. The Engineering window shows the same rows as before.
- **Acceptance & Verification Gate:** A design is found by faction and model id. Tests: an old save's designs load with their doctrine, aspects, units produced and batches; two blueprints that make the same model share one design; a model with no stream in data is refused at load with its name. Parity: with the adapter in place every existing recipe value is unchanged (same inputs, equal `DesignRecipe`). Record the mapping table on this card.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib engineering
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 105

### [PROD-LINES] Several lines per plant, each running an order for one model
- **Track:** B | **Wave:** 105 | **Status:** [OPEN] | **Depends On:** PROD-OWNER, PROD-KEY
- **Subsystem Scope:** `src/entities/production/core/uas_line.rs` | **Edit Scope:** `src/entities/production/core`
- **Contract / Entry Points:** `src/entities/production/core/uas_line.rs`, `src/entities/production/core/manufacturing.rs`, `src/entities/production/core/manufacturing_plugin.rs`, `src/research/engineering.rs`, `src/dev/plan_anti_clone_kernel_v1.md` → `pub fn tick_uas_assembly_retool_system(`
- **Request (operator, 2026-12-26):** PROD-MODEL adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)). Today a plant is one `ManufacturingNode` with one blueprint, and only the drone plant has a line that can retool (`UasAssemblyLine`).
- **Hard Constraints (Bevy 0.20):** One line kernel for every product; the drone line becomes its first user and no second copy is written. Production owns lines and runs; requests arrive on one queue that the owner drains; the interface and computer players never write a line. The number of lines comes from the plant's bays in its building data, not from code. Output goes to the existing plant stock; no second ledger. A plant with one line and no run behaves exactly as today. Slice order: kernel with the drone line moved onto it and parity proven; then run orders; then more than one line. Each slice can be reverted alone.
- **Acceptance & Verification Gate:** A line holds one model; a run carries model, fit, count and doctrine; a finished run repeats unless another is queued; runs can be queued, reordered and cancelled before they start; changing model starts a retool with no output. Tests: the drone plant gives the same output and retool timing as before (parity); two lines at one plant make two models at once and share the plant's inputs by a stated rule; inputs stopping pauses a line with its progress kept and a reason published; an unresearched model is refused with that reason; an old save loads as one line repeating its blueprint. The plant publishes one summary of its lines for the interface to read. Record throughput before and after for one plant.
- **Review (2026-12-26, VUP-KITS adopted):** A line has a mode, build or retrofit; only build is implemented here. Leave the mode in the line record and its published summary so VUP-RETROFIT adds behaviour without changing the saved form.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib manufacturing
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

### [PROD-LIB-UX] Lay out how a run is picked from the library
- **Track:** C | **Wave:** 105 | **Status:** [OPEN] | **Depends On:** PROD-MODEL
- **Subsystem Scope:** `src/gui/hud/engineering_console.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/gui/hud/engineering_console.rs`, `src/gui/hud/sim_build_picker_panel.rs`, `src/gui/hud/plant_info_card.rs`, `src/dev/plan_studio_editors_v1.md`, `src/dev/plan_play_ui_polish_v1.md` → `pub fn format_engineering_tray_overview(frame: &EngineeringFrame) -> String`
- **Request (operator, 2026-12-26):** Runs of different models should be easy to select in a library.
- **Hard Constraints (Bevy 0.20):** Design only; return a layout in words and states, no code. Play UI only. Use the windows that exist (build library, plant card, Engineering window); no new panel unless the layout shows why none of them fits. Entries follow the [catalogue entry standard](plan_studio_editors_v1.md#every-catalogue-entry).
- **Acceptance & Verification Gate:** Return: where the player starts (plant card or library) and the steps to queue a run, with a step goal by pointer and by keyboard; what a model entry shows (picture at play size, fit, cost per unit, time per unit, last batch quality, what is missing); how lines, queue, progress and retool are shown on the plant card; every disabled reason; cancel and reorder; how the same view looks at 1280 × 720 with 150 percent text. One play check per step goal. The integrator opens the build cards.
- **Review (2026-12-26, PROD-MODEL adopted):** Lay out the widgets named in the [play UI plan](plan_play_ui_polish_v1.md#4-production-and-library-widgets) and return a result for each row of its table. The data comes from the line summary that PROD-LINES publishes; do not design for fields it does not have without listing them as a request.
- **Review (2026-12-26, later):** Also lay out retrofit: switching a line's mode, choosing parts, choosing hulls from stock or recalling them from a formation (all or some), the waiting and returning states on the formation card, and cancel.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib gui::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 106

### [PROD-BATCH] Carry batch quality to units and send field results back
- **Track:** B | **Wave:** 106 | **Status:** [OPEN] | **Depends On:** PROD-LINES
- **Subsystem Scope:** `src/research/engineering.rs` | **Edit Scope:** `src/research/engineering.rs`, `src/combat/formation.rs`, `src/combat/capability_toe.rs`, `src/entities/production/core/manufacturing_plugin.rs`
- **Contract / Entry Points:** `src/research/engineering.rs`, `src/combat/formation.rs`, `src/combat/capability_toe.rs`, `src/entities/production/core/manufacturing_plugin.rs`, `assets/configs/combat/front_balance_v1.ron` → `pub fn recipe_from_design(d: &DesignEngineeringState) -> DesignRecipe`
- **Request (operator, 2026-12-26):** PROD-MODEL adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)). Today a poor batch makes fewer units, not worse ones: quality, variance and spares are shown in the Engineering window and read by nothing, and `EngineeringCmd::FieldFeedback` has no sender.
- **Hard Constraints (Bevy 0.20):** Three owners, three steps, each its own slice. Production stamps delivered stock with its batch figure. Combat reads the figure when it fills a unit from that stock and owns what it changes there. Combat sends breakdowns, losses and repairs to engineering as requests on `EngineeringCommandQueue`; engineering applies them. No system writes another domain's state. How much quality changes a unit is a figure in the balance file. Seeded: the same seed gives the same breakdowns.
- **Design review:** Agency: building few and good or many and plain now shows in the field, and feeding results back improves the next batch. Room: no change to land use. Readability: a unit's card names its batch and quality in words; a breakdown says "poor batch" when that is the cause. Trade-off: weaker units from a rushed run can feel unfair, so the batch figure is shown before the run is ordered and on delivery.
- **Acceptance & Verification Gate:** A unit filled from a poor batch breaks down or loses strength more often than one from a good batch, by the configured amount; spares shorten its repair. Field results raise or lower the model's failure bias and earn design points as the engineering plan states. Tests: quality set to average gives the same fight as before the change (parity); a stream of breakdowns moves the next batch's recipe; an old save loads units at average quality. Play check: order one rushed and one careful run of the same model and tell the two formations apart after a fight, from the card alone.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 107

### [PROD-HULLS] Build armour hulls on a line and issue them to formations
- **Track:** B | **Wave:** 107 | **Status:** [OPEN] | **Depends On:** PROD-LINES, PROD-TRACE
- **Subsystem Scope:** `src/combat/capability_toe.rs` | **Edit Scope:** `src/combat/capability_toe.rs`, `assets/configs/combat/capability_toe_v1.ron`, `assets/configs/economy/cargo_kinds_v1.ron`, `assets/configs/buildings`
- **Contract / Entry Points:** `src/combat/capability_toe.rs`, `assets/configs/combat/capability_toe_v1.ron`, `assets/configs/economy/cargo_kinds_v1.ron`, `src/combat/formation.rs`, `src/dev/plan_production_restock_spine_v1.md`, `src/dev/plan_combat_sustainment_v1.md` → `pub fn drone(&self, role: DroneRole) -> DroneRoleToe`
- **Request (operator, 2026-12-26):** PROD-VEH adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): hulls as stock, armour first.
- **Hard Constraints (Bevy 0.20):** Follow the [universal contract](plan_production_restock_spine_v1.md#universal-contract): capability, cargo tag, plant, haul, consumer, in that order, each with its existing owner. Issue hulls through the shared refill kernel and a typed sink; no new refill system. Only armour changes; every other kind refills as today. If a file outside the edit scope must change (the kernel, the formation), stop and ask the integrator to widen it; do not work around it. Old saves load with their strength counted as issued hulls. Figures in config.
- **Design review:** Agency: lost tanks now cost factory time, so where runs are spent matters. Room: a vehicle plant and its yard need land and a road, and hulls on the road can be cut off. Readability: a formation that cannot refill says "waiting for hulls" with the plant and route. Trade-off: armies recover more slowly; starting stock and plant rate are tuned here and recorded.
- **Acceptance & Verification Gate:** A cargo tag for the `mbt_01` hull, a plant that makes it on a line, a hull line in the equipment table, and issue on raise and refill. Tests: hulls made equal stock plus transit plus issued; an armour formation refills vehicle strength only as far as delivered hulls allow and people and supplies as before; a cut route leaves hulls at the last stock point; other kinds are unchanged (parity: same seed, equal result for a fight without armour); an old save loads. Computer players order hull runs. Record starting stock, plant rate and time to rebuild one formation. Play check: lose half an armour formation, watch it wait for hulls, deliver them and see it refill.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib capability_toe
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 108

### [VUP-RETROFIT] Set a line to retrofit and upgrade recalled or stocked hulls
- **Track:** B | **Wave:** 108 | **Status:** [OPEN] | **Depends On:** PROD-HULLS, VUP-NUMBERS, PROD-BATCH
- **Subsystem Scope:** `src/combat/formation.rs` | **Edit Scope:** `src/combat/formation.rs`, `src/combat/resolve.rs`, `src/entities/production/core`, `src/gui/front_controls.rs`, `assets/configs/research/capabilities_v1.ron`, `assets/configs/combat/front_balance_v1.ron`
- **Contract / Entry Points:** `src/combat/formation.rs`, `src/combat/resolve.rs`, `src/entities/production/core/uas_line.rs`, `src/gui/front_controls.rs`, `assets/configs/research/capabilities_v1.ron`, `assets/configs/combat/front_balance_v1.ron` → `pub fn can_refit(&self) -> bool`
- **Request (operator, 2026-12-26):** VUP-KITS adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): recall fielded vehicles for retrofitting, and let a factory be set to retrofit mode that takes vehicles sent in or collected from stockyards and upgrades them.
- **Hard Constraints (Bevy 0.20):** Four slices, each revertible alone: (1) the fit as four parts on a unit, with `refitted: true` read as all four and effects from the balance file, parity proven; (2) four research items in place of one; (3) retrofit mode on the shared line kernel, taking hulls from stock; (4) recall from a formation and return. Production owns the line and its mode; combat owns the unit and its fit; the card only sends requests. A hull is counted in exactly one place at every step. The instant refit (`RefitOrders`, `apply_refits`) is removed in the slice that replaces it, not before.
- **Design review:** Agency: the player chooses which formation to pull back, which parts to fit and whether a line builds or retrofits this week. Room: retrofitting takes a line and the road to it, so a second plant or more bays is a real choice. Readability: the line row says "Retrofit" with the count waiting and done; the formation card shows hulls away and when they return; each fitted part shows on the vehicle (HULL-DETAIL) and as a fit chip. Trade-off: a formation is weaker while its hulls are away, so a recall can be partial and can be cancelled.
- **Acceptance & Verification Gate:** A line switched to retrofit builds nothing and costs a retool to switch back. Hulls collected from a stockyard come back to stock with the new fit. Hulls recalled from a formation lower its strength when they leave and restore it, fitted, when they return. Parts are stock items delivered by truck; without them the line pauses with a reason and the order can be cancelled with hulls returned unfitted. A formation in a fight cannot send hulls and says why. Tests: only the armour part fitted gives fewer losses and no more speed; all four parts give the same fight as today's refit (parity); a hull is counted once through recall, fit and return; an old save loads. Computer players use the same orders. Widgets per the [play UI plan](plan_play_ui_polish_v1.md#4-production-and-library-widgets). Play check: recall half a formation, fit armour only, and tell the two halves apart on the map and in a fight.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib combat::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam
```

## Wave 111

### [DMG-LOOKS] Carve each equipment piece where and as hard as it was hit
- **Track:** B | **Wave:** 111 | **Status:** [PARTIAL] | **Depends On:** DMG-MARKS
- **Subsystem Scope:** `src/render/pixel_world/studio_facade.rs` | **Edit Scope:** `src/render/pixel_world/studio_facade.rs`, `tools/mcp/python/rust_engine_mcp/study_equipment.py`, `tools/mcp/art_pipeline_suite/study_damage.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_facade.rs`, `src/construction/studio_equipment_state.rs`, `src/render/pixel_world/equipment_kits.rs`, `src/render/pixel_world/destruction_mask.rs`, `tools/mcp/python/rust_engine_mcp/study_equipment.py`, `tools/mcp/art_pipeline_suite/study_damage.py`, `src/dev/plan_voxel_damage_v2.md` → `fn draw_piece(&self, buf: &mut MeshBuf, p: &PlacedPiece,`
- **Request (operator, 2026-12-26):** ART-DMG-TIER as amended ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): voxel damage, not five fixed looks. Corrected the same day: the hits decide what is gone. Each mark removes material by its own place, radius and strength; the state adds only what is not shape: dark and stopped, smoke, the shut-off mark, and the wreck at Destroyed.
- **Hard Constraints (Bevy 0.20):** Display only; reads the published copy of state and marks and writes nothing back. Material is removed and scorched from the piece's own voxels around its marks: no hand-made art per state. One carving rule for every piece kind, with each kind's existing damage class (`Damage`: pressure vessel, tank, open frame, building) choosing how it breaks, not a special case per kit. What is removed is the sum of the marks and nothing else; it is never scaled to match health. A small hit that stops a unit leaves a small hole on a dark unit, and a large hole in a part that does not matter leaves a unit that still runs. A piece below Online with no marks (older save, fire or flood damage) is carved from a seeded default place so it never looks whole. Attach to the existing extraction and mask contracts; no second damage pass and no second level-of-detail path. Rebuild a piece's mesh only when its state or marks change. Walls, yard and frame keep tile health. Reduced motion holds smoke and flicker still.
- **Design review:** Agency: the player sees which unit was hit, from which side and how badly, and can choose what to repair or isolate without opening a card. Room: no change to footprints or access. Readability: Derated shows local damage on a unit that still runs; Offline adds dark and stopped; Destroyed leaves a wreck that keeps its place; Isolated shows a shut-off mark on an intact unit. States differ by shape and brightness as well as colour at normal zoom. Trade-off: how broken a unit looks no longer tells how well it works, so the state cues (dark, stopped, smoke, shut-off mark) must read on their own at normal zoom, and the card gives the figure.
- **Acceptance & Verification Gate:** In the game and in the Studio damage preview: a hit on the east side of a tank removes and scorches material on its east side; a second hit elsewhere adds to it; a harder hit removes more than a lighter one at the same place; two pieces at the same health but hit differently look different, and the test says so; a lightly holed unit that is Offline reads as stopped; Offline and Destroyed are told apart; isolating a healthy piece shows the mark and no damage; a damaged piece with no marks is still visibly damaged; repair restores material as marks clear; the same state and marks give the same result in preview and game and on every run. Record frame time and mesh rebuild count on the refinery plot before and after a ten-strike salvo. Play check, with the VD-1 eye check done in the same run: strike a refinery from one side, point to the side that was hit on each damaged unit, name its state from the map, then open the cards and compare.
- **Review (2026-12-26, EQ-PARTS):** When components exist, a lost component adds its own cue at its place on the piece (a stopped drive, a broken connection), still from the published copy. Do not wait for it: this card closes on marks and whole-piece state.
- **Progress (2026-12-28):** `ce1a9fe8` publishes marks through `studio_equipment_state.rs` and carves from them in `studio_facade.rs` (`draw_carved_piece`), with the same rule in `study_equipment.py`. Tests cover an east hit, a harder hit, a second hit, repair and an isolated healthy piece. Wrapped `pixel_world::layers` passed 73/73. Studio voxel playcheck averaged 14.5 ms, p95 19.3 ms. Open: frame time and mesh rebuild count before and after a ten-strike salvo on the refinery plot, and the operator play check with VD-1.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib pixel_world
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 116

### [BLD-INVENTORY] List every building and what it needs to join the Studio model
- **Track:** C | **Wave:** 116 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `Read only`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/render/pixel_world/studio_package.rs`, `src/render/pixel_world/equipment_kits.rs`, `assets/configs/buildings/library_taxonomy.ron`, `src/dev/plan_studio_process_kits_v1.md`, `src/dev/rule_deep_review_v1.md` → `fn infer_family(archetype: SiteArchetype, raw: &BuildingDefinitionFile) -> BuildingFamily`
- **Request (operator, 2026-12-26):** "We need a run to update all other buildings too and run the pipeline for them." A first count: about 39 buildings in `assets/configs/buildings`, one Studio package (`industrial_fuel_refinery.pk7_twin_hc`), and kit families for cement, chemical, common, logistics, metals, oil well, power, refinery and residential. So one building has equipment pieces with their own health; every other is a plain catalogue building.
- **Hard Constraints (Bevy 0.20):** Review only. One row per building file; nothing is authored here. Scope lock: `assets/configs/buildings`, `assets/buildings/studio`, the kit book and the readers named in the entry points.
- **Acceptance & Verification Gate:** One table: building, family, what it makes or does, its footprint, the kit family that fits it and which of its pieces exist, whether it has a Studio package, how it is damaged today (columns, dam body, whole building), who reads its numbers, and a verdict: **plant** (gets a package with equipment and components), **structure** (dams, warehouses, yards, military sites: no process equipment, keeps column damage, gets a package only for looks), or **leave** (pilots, examples, copies: say which to retire). For each plant, list the equipment pieces it needs and which are missing from the kits. End with the batches for BLD-BATCH, five or more buildings each, ordered by how much play depends on them, and the list of missing pieces as cards for the integrator.
- **First findings (2026-12-26):** Recipes with every piece present: the eleven buildings of batch 1 and the refinery. A chemical recipe exists with no catalogue building (PK-CHEM). No recipe at all, so no equipment until a kit is written (KIT-FAMILIES): aggregate mine, bauxite mine, metal mine, basic concrete plant and its copy, both mixers, aluminium fabrication plant, machinery works, import terminal, three missile plants, three drone plants. Not plants: six dams, freight yard, two grid sites, solar field, wind turbine, four air defence and radar sites. Every catalogue row is role only and holds no footprint.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib building_definitions
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 117

### [BLD-BATCH] Bring the other buildings into the Studio model, batch by batch
- **Track:** C | **Wave:** 117 | **Status:** [OPEN] | **Depends On:** BLD-INVENTORY, BLD-HEADLESS, EQ-RULES, STU-EXPORT
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `assets/buildings/studio`, `assets/configs/buildings/process_kits`, `assets/configs/construction`, `assets/staging`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/render/pixel_world/studio_package.rs`, `src/construction/studio_equipment_state.rs`, `assets/buildings/studio/industrial_fuel_refinery.pk7_twin_hc/rev_1/sim_profile.json`, `src/dev/plan_studio_process_kits_v1.md`, `src/dev/plan_close_partials_v1.md` → `fn infer_family(archetype: SiteArchetype, raw: &BuildingDefinitionFile) -> BuildingFamily`
- **Request (operator, 2026-12-26):** Update all other buildings and run the pipeline for them, so every plant has equipment pieces with their own health, components (EQ-PARTS) and hit damage (DMG-MARKS, DMG-LOOKS), as the refinery has.
- **Hard Constraints (Bevy 0.20):** Data and art only; if code must change, stop and file a card. Batches and their order come from BLD-INVENTORY; the first guess is cement and concrete, then metals and aluminium, then power, then drone and missile plants, then logistics and the rest. One batch per [round](plan_close_partials_v1.md): build drafts with BLD-HEADLESS, review sheet, sign-off, promote, one play check, record. At most three rounds per batch; what still fails is parked with its reason, not forced. Each plant's numbers (power, workers, capacity, outputs) after publishing equal its catalogue numbers before, unless the operator approves a change by name. Each batch adds its pieces to the component rules file. Structures get a package for looks only and keep column damage. Saves made before a batch still load, with old sites keeping their look until rebuilt or refitted.
- **Design review:** Agency: every plant can now be struck, isolated and repaired unit by unit, not only the refinery. Room: equipment is laid out inside each building's present footprint, with its door, road tie and yard unchanged; a plant that cannot fit its equipment is reported, not enlarged. Readability: plants of different families are told apart by their equipment outline at play zoom, and each follows the [catalogue entry standard](plan_studio_editors_v1.md#every-catalogue-entry). Trade-off: more pieces per site cost frame time, so each batch records it and a batch that costs too much is held.
- **Acceptance & Verification Gate:** Per batch, a table row for each building: revision published, pieces and components, numbers before and after, checks passed, frame time on a plot of that batch before and after, the play check result and its run ID. Play check per batch: place each building, strike one unit in each, see that unit alone change and its plant's output follow, repair it, save and load. Done when every building marked plant by BLD-INVENTORY is published or parked with a reason, every structure has its verdict carried out, and the build library shows no building without a picture.
- **Batch 1 drafted (2026-12-26), awaiting sign-off:** `assets/staging/building_batch/b1` (`report.json`, `review_sheet.png`), seed 1, variant `b1`. All eleven passed the Studio checks and the game check: cement kiln, geopolymer kiln, alumina refinery, smelter (48 m by 32 m; the rest 32 m by 32 m), steel mill, oil well, coal plant, gas turbine plant, nuclear plant, rail warehouse, storage warehouse (no units). Power before and after is equal except coal plant and nuclear plant, 12 to 15, from common pieces that carry numbers; that change needs approval by name. Not promoted, not placed in the game, no play check. Lot sizes are the smallest that fit, not the buildings' present footprints, which the catalogue rows do not hold.
- **Hold (2026-12-26, operator):** "Our buildings are too small; a refinery or steel mill is much bigger in real life and we should match this." Batch 1 is not promoted until BLD-SCALE is decided: its plants are 32 m by 32 m with three to five units each, and would be redone at the adopted size.
- **Review (2026-12-26, BLD-SCALE adopted):** Heavy plants are redone at about 0.7 of real size after SCALE-KITS and SCALE-PLANTS; batch 1 stays a draft and is the proof that the pipeline runs. The two warehouses and the oil well are not heavy industry and may be signed off on their own.
- **Batch s1 drafted (2026-12-26), replaces the heavy plants of batch 1:** seven plants at the new size in `assets/staging/building_batch/s1` (see SCALE-PLANTS). Batch 1 stays only for the two warehouses and the oil well.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 118

### [KIT-FAMILIES] Write equipment kits for the plants that have none
- **Track:** C | **Wave:** 118 | **Status:** [PARTIAL] | **Depends On:** None
- **Integration review 2026-12-28:** All 16 catalog IDs drafted at 32 x 32 m with 59 installed units, unchanged power and both checks passed. See assets/staging/building_batch/kit_{mining,batching,assembly,logistics}/report.json and review_sheet.png. Four sheets inspected, canopy block corrected to an open shelter. Named promotion approval outstanding. Added 14 pieces, reused four, retained dev-only concrete copy for manufacturing and supply-chain ID references. See assets/configs/buildings/process_kits/README.md for mapping and source conventions. Registered the industrial families after UAS layouts skipped equipment, made starter sides alternate by seed and supplied both missing kiln coolers. PYTHONPATH=tools/mcp/python, python -m rust_engine_mcp.process_kits --write (12 families, 135 pieces, 32 recipes, 0 problems), python -m rust_engine_mcp.studio_batch draft --seed 1 --out <family-folder> <ids>, pytest -p no:cacheprovider test_process_kits.py test_study_kit_review.py test_studio_batch.py with dedicated basetemp (68 passed, one skipped). Wrapped cargo test -p proc_A_dine01 --lib equipment_kits (5) and studio_equipment_parts (17) passed. No promotion or live fan/flare verification.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `assets/configs/buildings/process_kits`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs`, `assets/configs/buildings/process_kits/README.md`, `tools/mcp/python/rust_engine_mcp/process_kits.py`, `src/dev/plan_studio_process_kits_v1.md` → `pub(crate) fn box_finish<`
- **Request (found in BLD-INVENTORY, 2026-12-26):** Fifteen plants have no recipe, so the batch run skips them: aggregate mine, bauxite mine, metal mine; basic concrete plant and its copy, concrete mixer, geopolymer mixer; aluminium fabrication plant, machinery works; import terminal; missile body, seeker and warhead plants; drone battery, fibre and final assembly plants.
- **Dispatch 2026-12-28:** The list names 16 entries including the concrete copy. Reconcile catalog IDs before reporting coverage. Split mining, batching and assembly into separate new family files. Integrator owns import terminal mapping in logistics, duplicate disposition, shared registration, mirrors and combined draft checks. Keep existing outlet edits intact. No promotion before sheet review.
- **Hard Constraints (Bevy 0.20):** Data only, through the kit pipeline (`process_kits --write`), per the [production rules](../../.claude/skills/mcp-production-rules/SKILL.md) and the [kit plan](plan_studio_process_kits_v1.md#kits-by-family). Three families, in this order: mining (crusher, screen, conveyor, stockpile, headframe), batching (silo, mixer, batching tower, aggregate bins) and assembly halls (press line, assembly cell, test stand, paint booth, clean room). Reuse common pieces first. Each new piece has ports, a damage class and a finish; numbers wait for KIT-NUMBERS. One recipe per plant with its required stages. Retire the concrete plant copy or say why it stays.
- **Design review:** Agency: these plants gain units the player can strike, isolate and repair one by one. Room: each recipe must fit a 32 m by 32 m lot with a street-row building, or say what lot it needs. Readability: a mine, a batching plant and an assembly hall are told apart by outline at play zoom. Trade-off: about fifteen new pieces to draw and keep.
- **Acceptance & Verification Gate:** Every plant above has a recipe whose pieces all exist; the kit checks pass; `studio_batch draft` passes each one with both checks; a review sheet per family is signed off before promotion. Record the pieces added and reused per family.
- **Review (2026-12-26, BLD-SCALE adopted):** Draw new pieces at about 0.7 of real size from the start, with the real size and its source on each.
- **Review 2026-12-31:** Reconciled the four staged report.json files against current JSON recipes and piece IDs. All required stages represented, both recorded checks passed, and role power matches published power. Mining 3 drafts / 13 units, batching 4 / 18, assembly 8 / 25, logistics 1 / 3. Existing reports and all four review sheets inspected. Wrapped process_kits found 12 families, 135 pieces, 32 recipes and zero problems. Combined vehicle and kit pytest with a dedicated basetemp passed 127, one Tk test skipped. Await named promotion approval.
- **Evidence 2026-12-31, detail and light pass (operator request):** All 16 drafts redone with working parts, conveyors between machines and lamps on the machines, per the [detail and light pass](../../assets/configs/buildings/process_kits/README.md#detail-and-light-pass). Power, workers and capacity are unchanged and no door is blocked. Sheets: `assets/staging/building_batch/kit_detail_{day,night}.png`. No conveyor in the battery plant (no room) or from press to cell in the machinery works. Left: the operator approves the sheets, then promotion. In play, check that machine lamps go out when their machine is destroyed.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [KIT-NUMBERS] Decide whether installed units set power, workers and output for every plant
- **Track:** A | **Wave:** 118 | **Status:** [PROPOSED] | **Depends On:** None
- **Decision needed:** Only refinery pieces and six common pieces carry workers, power and output figures; cement, metals, power, oil well, logistics and chemical pieces carry none. So a published refinery's numbers come from its units, and every other published plant keeps its catalogue numbers whatever is installed, except that a common piece with numbers adds on top (coal and nuclear plant: power 12 becomes 15). Recommend: yes, units set the numbers for every plant, one family at a time, with each family's piece figures chosen so that the reference layout of batch 1 totals exactly today's catalogue power, workers and output; until a family is done its pieces carry nothing and common pieces add nothing to it. Alternative: units are looks and damage only outside the refinery, and common pieces lose their numbers there. Sources: `construction/building_definitions.rs` (`apply_sim_profile`), `construction/studio_entrance.rs` (`EquipmentNumbers`, `install_totals`), `study_operations.py` (`installed_profile`), `process_kits/refinery.ron`, [refinery handoff](handoff/studio_engine_refinery_v1.md).
- **Subsystem Scope:** `src/construction/studio_entrance.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/studio_entrance.rs`, `src/construction/building_definitions.rs`, `src/economy/resource_flow.rs`, `assets/configs/buildings/process_kits/refinery.ron` → `pub fn install_totals<'a>(&self, piece_ids: impl IntoIterator<Item = &'a str>) -> (u32, u32)`
- **Design review:** Agency: if units set the numbers, losing or isolating a unit changes what the plant draws and makes, and adding one is a real choice. Room: no change. Readability: the plant card can show each unit's share of power, staff and output. Trade-off: every family needs balanced figures, and a careless figure changes the economy.
- **Hard Constraints (Bevy 0.20):** Design gate. Construction owns the published definition; the economy reads it. Figures in the kit files. Catalogue totals hold for the reference layouts unless the operator approves a change by name. Old saves load.
- **Acceptance & Verification Gate:** Record the answer, the order of families, how a family's figures are derived from its catalogue row, what the common pieces do in a family without figures, and the parity test (reference layout totals equal the catalogue row). Smallest test: the batch 1 cement kiln publishes with power 72 before and after its pieces gain figures.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib building_definitions
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 119

### [SCALE-LIMIT] Raise the building size limit to 65 536 bays from one source
- **Track:** B | **Wave:** 119 | **Status:** [PARTIAL] | **Depends On:** None
- **Integration review 2026-12-28:** Existing grown-pad results cover eight frame-time samples by plant, not the nine combinations of 256/512/1024 m and 0/50/200 units. The 1024 m Studio export (1.6 s, 6.1 MB) cannot establish mesh time or save/reload cost. Retain the staged limit, mesh, save and interactive pan/load checks.
- **Subsystem Scope:** `src/construction/studio_estimate.rs` | **Edit Scope:** `crates/studio_package/src/limits.rs`, `assets/configs/buildings/studio_package_limits_v1.json`, `src/construction/studio_estimate.rs`, `src/scenario/studio_plot.rs`, `tools/mcp/python/rust_engine_mcp/study_export_extent.py`, `tools/mcp/python/rust_engine_mcp/design_study.py`
- **Contract / Entry Points:** `src/construction/studio_estimate.rs`, `crates/studio_package/src/limits.rs`, `src/scenario/studio_plot.rs`, `src/render/pixel_world/studio_facade.rs`, `tools/mcp/python/rust_engine_mcp/study_export_extent.py`, `tools/mcp/python/rust_engine_mcp/design_study.py` → `pub(crate) fn estimate(layout: &Value, rate: u32, equipment: (u32, u32)) -> Result<StudioEstimate, String>`
- **Request (operator, 2026-12-26):** BLD-SCALE adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): heavy industry at about 0.7 of real size, and a much bigger limit. The limit of 4096 bays is written in at least four places: the limits file, `FootprintLimits::default()` (used directly by the estimate and the Studio plot), the Studio fallback in `study_export_extent.py`, and `MAX_LOT_BAYS` in `design_study.py`.
- **Hard Constraints (Bevy 0.20):** First make every reader take the limit from the limits file (the Rust default and the Python fallback stay only as the value used when the file is missing, and a test holds them equal to the file). Then raise it, in two steps with measurements between: 16 384 bays (512 m by 512 m), then 65 536. Find every per-bay cost before raising: the estimate's allocation guard, emission mask and albedo sizes, mesh build, footprint cells, save. A step whose measurements fail stays at the previous value, with the reason on this card. No change to tile or bay size. Published packages and old saves load unchanged.
- **Acceptance & Verification Gate:** A test fails if any of the four places disagrees with the file. A package one bay over the limit is refused by Studio and by game with the same words; one at the limit loads and is placed. Table on this card for 256 m, 512 m and 1024 m square plants with 0, 50 and 200 units: frame time, mesh build time, mask and albedo bytes, construction cost and ticks, save bytes. Play check: place a 1024 m plant, pan across it at play zoom, save and load.
- **Sweep 2026-12-27:** Full repeat debug_runs/closure_full_repeat.log: 304 passed, one Tk init skip. test_escape_drops_tool_but_empty_right_click_keeps_it passed in isolation.
- **Sweep 2026-12-27:** Removed the remaining 24-bay starter ceiling in study_kit_review.py. A square now grows in tile increments within MAX_LOT_BAYS. Six failing process roles reproduced. Gas turbine seed 2 and smelter seed 1 need 28 bays. Studio suite 296 passed, 9 failed before correction. Reran test_study_equipment*, test_study_kit_review with pytest after correcting axis bounds, flare families and clearances. All 64 passed, including all four seeds for each process recipe and export readiness. Fixed-size game matrix remains open.
- **Progress (2026-12-26):** One source: `Limits::shared()` in the package crate reads the limits file once; the estimate, the plot and the package loader use it; the Studio reads the file (`design_study._lot_limit`, `study_export_extent`), and the built-in fallbacks equal the file by test. Limit set to 65 536 bays in one step, not two. Studio measurements, two 700 m halls (1750 built bays): 852 m by 452 m exports in 0.9 s, 3.7 MB; 1024 m by 1024 m in 1.6 s, 6.1 MB; 1600 m by 640 m in 1.7 s, 6.0 MB; both checks pass at each. Fixed: the Studio plan picture crashed on lots near 1 km a side. Found: built bays have a separate limit of 4096 (65 536 square metres of roofed floor) because the light masks are one pixel per built bay and pictures over 4096 pixels are refused. Tests: Studio suites 94 passed before the site plans were added; package crate tests passed (11 and 1); the engine test run was stopped at the operator's request and has not been run since the change. Not measured: frame time, mesh time, save size in the game.
- **Game run (2026-12-26):** Test plot, built from current source. Gas turbine plant (288 m by 192 m): all five copies placed and matched (built, served, under construction, idle, brownout), 4 of 4 units loaded, masks, albedo, lights and doors read. Findings: one warning that the draft fell back to engine geometry for its art; the engine's tallest column reads 1 floor where the design has 2; one extra measured site matched no copy; feeds did not all start within 1200 steps. Smelter (852 m by 452 m): package and all 23 units loaded, but the pad is 1024 m a side and the plot needs 184 by 61 tiles for its rows, so nothing was placed and only the office massing drew. The refinery and steel mill do not fit the pad at all. Resume when the test plot can take one large building: no frame time, mesh time or save size has been measured for any plant over 300 m.
- **Review 2026-12-28:** The small pad blocker above is stale. PLOT-LOD-HEIGHT records 40/40 placements and 134/134 units on grown pads. Reuse those captures for scale metrics where available. Separate missing timing and save measurements from the targeted facade check.
- **Test plot grows (2026-12-26):** `studio_plot::plot_side()` reads the plot request once and `pad_side_for` returns 64 tiles when both rows fit, else the smallest chunk-aligned side that holds them, up to 256 (4 km); the world generator and every plot system use it; the Studio mirrors it in `game_test.pad_side`. A design is no longer fed by its own catalogue row (`PlotSlot::feed`), which removes the engine-geometry fallback warning and the extra unmatched site seen on the gas plant. Tests: engine `studio_` 158, `launch_args` 20, `test_harness` 10 passed; Studio game test suite 27 passed. Game runs, five copies each placed and matched, all units loaded: gas plant (64-tile pad) 37.9 s; smelter (128) 36.4 s; refinery (160) 38.2 s; steel mill (160) 42.3 s, wall time for the whole run. Open: open ground inside the large lots draws dark blue in the game; the brownout copy reads unpowered for the smelter and refinery and feeds are slow to start; the published refinery variant `pk7_twin_hc` has no manifest in its revision folder (older fault). Still not measured: frame time, mesh time, save size.
- **Review 2026-12-27:** Eight real grown-pad plants 7.81–17.38 ms average, 9.97–23.20 ms P95; package boundary and Python tests pass (28 + 1 skipped). [Per-plant table](handoff/batch_1227_abc_v1.md). 9-case fixed-scale/unit matrix, mesh, save/reload and other acceptance remain open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_estimate
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_export_load.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [SCALE-KITS] Redraw heavy industry equipment at about 0.7 of real size
- **Track:** C | **Wave:** 119 | **Status:** [PARTIAL] | **Depends On:** None
- **Integration review 2026-12-28:** [Audit and five truck comparison sheets](../../assets/configs/buildings/process_kits/scale_audit.md) cover all 78 base pieces. Published comparisons on 14 rows are partial. Remaining dimensions, compression reasons and visual approval are open. Wrapped equipment_kits 5 and studio_equipment_parts 17 passed.
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `assets/configs/buildings/process_kits`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs`, `assets/configs/buildings/process_kits/README.md`, `tools/mcp/python/rust_engine_mcp/process_kits.py`, `src/dev/plan_studio_process_kits_v1.md` → `pub(crate) fn box_finish<`
- **Request (operator, 2026-12-26):** BLD-SCALE adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): heavy industry at about 0.7 of real size, and a much bigger limit. Kit pieces are drawn at 0.1 to 0.4 of real size (potline hall 400 m real, 40 m in game; cooling tower 110 m real, 16 m; crude tank 60 m, 12 m). `compression` is only a label; each piece's footprint and height are written by hand.
- **Hard Constraints (Bevy 0.20):** Data only, through the kit pipeline, per the [production rules](../../.claude/skills/mcp-production-rules/SKILL.md). Families: refinery, metals, chemical, cement, power, in that order. For each piece: check `reference_size_m` against a second source and correct it; set footprint (whole 4 m bays) and height to 0.7 of it, or another factor with the reason written beside the piece; keep ports, damage class and finish, moving ports with the new size; set the family's `compression` to match. Height stays within the engine's height limit; a piece that cannot is listed, not squashed. The published refinery variant keeps working: its pieces keep their ids, and a site built before keeps its old look until refitted. Component boxes (EQ-RULES) are rescaled in the same change, or the check that compares them fails.
- **Design review:** Agency: bigger units are separate targets and separate repair jobs. Room: a tank or furnace now needs real standing room and access around it. Readability: units keep their outline at play zoom and no longer look like roof furniture. Trade-off: every existing layout no longer fits its lot and is redone under SCALE-PLANTS.
- **Acceptance & Verification Gate:** A table per family: piece, real size and its source, game size, factor, and the reason where the factor is not 0.7. Kit checks pass. A review sheet per family at game size beside a 4 m truck for scale, signed off before promotion. The kit limits test and the component box test pass.
- **Progress (2026-12-26):** Not a rescale of old pieces: 31 new, larger pieces were added beside them so the published refinery and its component boxes are untouched. Metals 17 (smelter 6, steel mill 7, alumina refinery 4), power 9, cement 5; kit checks pass (115 pieces, 0 problems). Sizes are about 0.7 of first real figures from general plant layouts, none checked against a second source. Limits met on the way: a piece is at most 96 m by 96 m and 120 m tall in the game, so halls are modules laid end to end and the 200 m flue stack is drawn at 120 m. No refinery, chemical or oil pieces yet. No figures (KIT-NUMBERS), no component entries (EQ-RULES), no sign-off.
- **Progress 2 (2026-12-26):** 37 larger pieces now (refinery 6 added, with figures and component entries). The engine tests caught two faults the Studio checks miss: a column's platform rings reach 0.65 of its diameter and two silos left their footprint (fixed by narrowing them); and every refinery piece must have a component entry in kit order. Engine: `cargo test -p proc_A_dine01 --lib studio_` 156 passed, `equipment_kits` 5 passed. Gap: the Studio kit check should apply the platform overhang.
- **Review 2026-12-28:** Platform gap fixed in shape_extent including grouped offsets. Before fix the 10 m test column returned 5 m instead of 6.5 m radius. Python 3.13 with PYTHONPATH=tools/mcp/python, python -m pytest -p no:cacheprovider -q tools/mcp/python/tests/test_process_kits.py passed 16 including mirrors. Family source tables and visual approval remain open.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 120

### [SCALE-PLANTS] Give each plant real unit counts and a lot size
- **Track:** C | **Wave:** 120 | **Status:** [PARTIAL] | **Depends On:** SCALE-LIMIT, SCALE-KITS
- **Subsystem Scope:** `src/construction/building_definitions.rs` | **Edit Scope:** `assets/configs/buildings`
- **Contract / Entry Points:** `src/construction/building_definitions.rs`, `src/render/pixel_world/equipment_kits.rs`, `assets/configs/buildings/process_kits/metals.ron`, `assets/configs/buildings/aluminum_smelter1.json`, `src/dev/plan_studio_process_kits_v1.md` → `fn infer_family(archetype: SiteArchetype, raw: &BuildingDefinitionFile) -> BuildingFamily`
- **Request (operator, 2026-12-26):** BLD-SCALE adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): heavy industry at about 0.7 of real size, and a much bigger limit. Recipes ask for one of each unit and catalogue rows hold no lot size, so a generated plant has three to five units on 32 m by 32 m.
- **Hard Constraints (Bevy 0.20):** Data only; if a reader must change, stop and file a card. Each heavy plant's recipe names how many of each unit a working plant has, and its catalogue row names a lot in metres under a new optional field that older readers ignore. Start with the smelter, using the operator's reference: two potroom halls of about 700 m by 20 m, casting house, rectifier yard, anode plant, alumina silos, on about 850 m by 450 m. Then refinery, steel mill, coal plant, cement kiln, each with a sourced real plan. Catalogue power, workers and output are not changed here (KIT-NUMBERS decides that); construction cost and time will rise with area and are recorded, not tuned.
- **Design review:** Agency: the player chooses where a kilometre of works goes and which parts to guard. Room: each lot leaves a street frontage, a gate, internal roads between unit rows and a stated side to expand on. Readability: a smelter reads as two long halls, a refinery as a tank farm and columns, a steel mill as furnaces and sheds. Trade-off: big plants take land from towns and farms and cost far more to build.
- **Acceptance & Verification Gate:** A table per plant: real site and building size with source, game lot, unit counts, bays used against the limit, construction cost and ticks before and after. Each plant's lot fits the limit of SCALE-LIMIT. `studio_batch draft` at the named lot passes both checks for each. Play check: place the smelter beside a town and a road, and walk a truck from the road to its gate.
- **Plant pattern (2026-12-26, from the aluminium review, applies to every heavy plant here):** Before laying out a plant, answer six questions from a real example, with its source. (1) *What is the repeated unit and how many?* (pots in a hall, tanks in a farm, coke ovens in a battery, boiler and turbine sets). (2) *What shape does the main building take?* (long narrow halls in parallel, a row, a ring, a tower). (3) *Which sections does a working plant always have that ours lacks?* (4) *What limits output: the count of the repeated unit, or one bottleneck stage?* (5) *What does the site hold besides buildings, and how much of it is open?* Real sites are two to three times the building area: stock yards, substations, rail, buffers. (6) *How does it grow?* (another line beside the first, a newer line replacing an old one). First answers to check and source: **refinery**: repeated unit is the storage tank (dozens, in bunded farms) and process trains; add tank farms, pipe racks, a loading rack, flare set apart; output limited by the crude unit. **Steel mill**: one or two blast furnaces with stove sets, a coke oven battery, sinter plant, converter shop, then long rolling sheds; add ore and coal yards and rail; grows by another furnace. **Coal plant**: boiler and turbine sets side by side in one long hall, one stack or one per two sets, a coal yard as large as the hall, cooling towers, switchyard; grows by another set. **Gas turbine plant**: turbine, heat recovery boiler and stack per block, small site, switchyard. **Nuclear plant**: one containment per reactor with turbine hall, cooling, switchyard, wide exclusion buffer; grows by another reactor. **Cement kiln**: one long kiln with preheater tower, raw mill, clinker store, cement silos, quarry link; grows by another line. **Alumina refinery**: rows of digesters, many settling tanks and precipitator tanks, calciners, and a residue pond larger than the plant. **Oil well**: not heavy industry; many small pads, not one big site.
- **Progress (2026-12-26):** Site plans are authored as data in `plant_plans.py` (lot, buildings, units) and the batch tool uses them in place of the generator. Seven plants drafted in `assets/staging/building_batch/s1`, all passing the Studio checks and the game package check: smelter 852 m by 452 m, 23 units; steel mill 1200 m by 560 m, 30; alumina refinery 560 m by 360 m, 15; coal plant 640 m by 440 m, 15; gas plant 288 m by 192 m, 4; nuclear plant 600 m by 440 m, 7; cement kiln 360 m by 240 m, 8. Catalogue power unchanged in every case. Lots are in the plan file, not yet in the catalogue rows. Not done: refinery (its pieces carry figures and components, so it waits for KIT-NUMBERS), geopolymer kiln, sourced real sizes, internal roads, sign-off, promotion, any run in the game.
- **Progress 2 (2026-12-26):** Refinery drafted at 1000 m by 640 m, 32 units: eight large crude tanks, twelve large product tanks, one process train, tall flare apart, loading gantry. Six larger refinery pieces carry figures set so the plan keeps the published 24 workers; published power reads 79 against a catalogue 40 (39 from units), which is the same sum the existing published variant shows. Quality pass applied to all eight plans in `plant_plans._yard`: paved aprons round every unit and building, a ring road with cross roads, grass verge by the street, tree belt on the other edges, two to four buildings each (offices, gatehouse, workshop), a finish and door type per plant, main door on the office. Not used yet: roof features placed by hand, lights, use tags (the game ignores tags). Studio suites 106 passed before the two silo fixes.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib building_definitions
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [SCALE-BATCH] Make the batch tool use each plant's lot size
- **Track:** B | **Wave:** 120 | **Status:** [OPEN] | **Depends On:** SCALE-LIMIT
- **Subsystem Scope:** `src/render/pixel_world/studio_package.rs` | **Edit Scope:** `tools/mcp/python/rust_engine_mcp/studio_batch.py`, `tools/mcp/python/tests/test_studio_batch.py`
- **Contract / Entry Points:** `src/render/pixel_world/studio_package.rs`, `tools/mcp/python/rust_engine_mcp/studio_batch.py`, `tools/mcp/python/rust_engine_mcp/study_variants.py`, `tools/mcp/python/tests/test_studio_batch.py` → `pub fn from_hint(hint: &str) -> Self`
- **Request (operator, 2026-12-26):** BLD-SCALE adopted ([done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md)): heavy industry at about 0.7 of real size, and a much bigger limit. `studio_batch` tries lots from 32 m to 64 m a side and takes the smallest that fits, and writes every map at 512 pixels whatever the lot.
- **Hard Constraints (Bevy 0.20):** The lot comes from the plant's catalogue row; the built-in list is used only when the row names none, and the report says which. The generator must fill a large lot sensibly (unit rows, internal roads, counts from the recipe) or the tool reports that it cannot and stops; no stretching a small design. Write only the files publish reads into the draft folder. Same inputs, same files.
- **Acceptance & Verification Gate:** Tests: a row with a lot uses it; a row without one falls back and says so; a lot over the limit is refused with the limit named; rerun changes no file. The draft folder for eleven buildings is recorded in megabytes before and after. Time for the smelter at its lot is recorded.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_package
powershell -NoProfile -File tools/heavy.ps1 python -m pytest -q tools/mcp/python/tests/test_studio_batch.py
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 121

### [ALU-PLANTS] Rebuild the aluminium plants from the reference smelters
- **Track:** C | **Wave:** 121 | **Status:** [PARTIAL] | **Depends On:** SCALE-LIMIT, SCALE-KITS
- **Subsystem Scope:** `src/construction/supply_chain_role.rs` | **Edit Scope:** `assets/configs/buildings/process_kits/metals.ron`, `assets/configs/buildings/aluminum_smelter1.json`, `assets/configs/buildings/aluminum_fabrication_plant.json`
- **Contract / Entry Points:** `src/construction/supply_chain_role.rs`, `src/economy/supply_chain.rs`, `assets/configs/buildings/process_kits/metals.ron`, `assets/configs/buildings/aluminum_smelter1.json`, `assets/configs/buildings/aluminum_fabrication_plant.json`, `src/dev/plan_studio_process_kits_v1.md` → `pub fn from_catalog_id(catalog_id: &str) -> Option<Self>`
- **Request (operator, 2026-12-26):** "Review those aluminium plants I shared to understand and improve." Reference, as supplied (search-engine estimates; check each against a second source before fixing figures):

  | Plant | Main building | Site | Pots and layout | Output |
  |:---|:---|:---|:---|:---|
  | A | 1200 m by 250 m | 80 ha | 432 large pots, two parallel lines, billet casting centre | about 475 000 t a year |
  | B | 750 m by 150 m | 35 ha inside a 200 ha complex | 134 very large pots; 38 at first, 96 added later as old potrooms closed | about 225 000 t |
  | C | 900 m by 220 m | 65 ha | 432 mid-size pots, four halls in an H with a central passage | about 255 000 t |
  | D | 850 m by 240 m | 60 ha | 384 mid-size pots, three lines, anode baking plant (375 000 anodes a year) | about 232 000 t |
  | E | 160 m by 80 m | 4.5 ha | no pots: remelt and casting of small ingots only | about 60 000 t |

- **What the reference shows, and what ours lacks:** (1) A smelter is long parallel halls: 800 to 1200 m of hall per line of 200 or more pots. Ours is one hall drawn 12 m by 40 m, modelled on a 400 m original. (2) Output follows pot count and pot size, not floor area: about 0.6 thousand tonnes a year per mid-size pot, 1.1 per large pot, 1.7 per very large pot. So the newest plant makes as much as an older one in under two thirds of the length. Ours has one fixed rate. (3) Every primary smelter has sections ours has no piece for: anode plant, casting house, gas treatment, alumina silos, a large rectifier substation. (4) Buildings cover about a third of the site; the rest is yards, substation, rail and buffer. (5) Plants grow by adding a line beside the old one and closing old potrooms (plant B). (6) Casting alone is a separate, small plant (plant E); ours, the fabrication plant, takes Aluminum and makes Aluminum. (7) Our smelter lists two products, Metal and Aluminum, uses no anodes, and is named "Aluminum Smelter1".
- **Hard Constraints (Bevy 0.20):** Data and art only, through the kit pipeline; supply chain changes wait for ALU-CHAIN. New pieces at about 0.7 of real size with the source beside each: potroom hall as a module of about 100 m that repeats end to end (so a line is as long as the player builds it), casting house, anode plant, gas treatment centre, alumina silo, rectifier substation. Recipe: two halls at least, one rectifier substation per pair, one gas treatment centre per pair, a casting house; anode plant optional until ALU-CHAIN. Lot in the catalogue row: about 850 m by 450 m for a two-hall plant. Rename the smelter's display name to "Aluminium smelter". The fabrication plant becomes the small casting and rolling plant (about 110 m by 56 m) with its own recipe. Keep piece ids already used by published packages.
- **Design review:** Agency: the player chooses how many halls to build and whether to add a line later; each hall, the substation and the casting house are separate things to guard and repair, and losing the one substation stops a pair of halls. Room: two 700 m halls with a passage between make a wall across the land, so the lot names where a road may cross and which side the next line goes on. Readability: nothing else in the game is that long and narrow, so a smelter is known at once; the substation beside it shows why it needs so much power. Trade-off: a very long building is hard to site on hills and near towns, which is true to life and should be shown in the placement preview, not hidden.
- **Acceptance & Verification Gate:** Table of new pieces with real size, source, game size and factor. The smelter recipe drafts with `studio_batch` at its lot and passes both checks; the review sheet shows two parallel halls, substation, casting house and silos, signed off before promotion. Bays used are recorded against the limit. Catalogue power, workers and output unchanged. Play check: place the smelter, see it read as a smelter at play zoom, strike the rectifier substation and see both halls stop.
- **Progress (2026-12-26):** Six pieces added (`potroom_hall` as a 96 m by 20 m length, `casting_house`, `anode_plant`, `gas_treatment_centre`, `alumina_silo`, `rectifier_substation`) and the recipe widened; old `potline_hall` and `rectifier_yard` stay valid. Drafted: two lines of seven hall lengths (672 m), one substation, two gas treatment centres, casting house, anode plant, four silos; both checks pass. Not done: display name, the fabrication plant, sign-off, game run.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib equipment_kits
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

### [ALU-CHAIN] Decide anodes, pot technology and casting in the aluminium chain
- **Track:** A | **Wave:** 121 | **Status:** [PROPOSED] | **Depends On:** None
- **Decision needed:** The reference smelters (ALU-PLANTS) show three things the chain does not model. (a) **Output per pot depends on pot technology**: about 0.6, 1.1 and 1.7 thousand tonnes a year per pot across three generations. Recommend: smelter output is pots installed times a rate set by a researched pot tier, so research gives more metal from the same hall and a retrofit of an old line is worth ordering (uses the line retrofit of VUP-KITS and the production lines of PROD-MODEL). (b) **Anodes**: pots consume carbon anodes made in an on-site baking plant from coke and pitch. Recommend: not a traded good yet; the anode plant is a required unit whose loss slows the pots after a stock runs down, so it is a target without a new resource. (c) **Casting**: molten metal is cast on site or in a separate small plant. Recommend: the smelter makes Aluminum only (drop the second product, Metal, after checking who consumes it) and the fabrication plant turns Aluminum into a finished good it does not make today. Alternative for all three: leave the chain as it is and change looks only. Sources: `construction/supply_chain_role.rs`, `economy/supply_chain.rs`, `economy/resource_flow.rs`, `assets/configs/buildings/aluminum_smelter1.json`, `aluminum_fabrication_plant.json`, `research/engineering.rs`.
- **Subsystem Scope:** `src/construction/supply_chain_role.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/supply_chain_role.rs`, `src/economy/supply_chain.rs`, `src/economy/resource_flow.rs`, `src/research/engineering.rs`, `assets/configs/buildings/aluminum_smelter1.json` → `pub fn from_catalog_id(catalog_id: &str) -> Option<Self>`
- **Design review:** Agency: the player chooses between building more hall and researching better pots, and between repairing an old line and replacing it. Room: better pots give the same metal from less land. Readability: the plant card shows pots installed, pot tier and tonnes per pot, and names the anode plant or substation when one of them is holding output down. Trade-off: one more thing to balance, and existing saves change output unless the first tier equals today's rate.
- **Hard Constraints (Bevy 0.20):** Design gate. The economy owns rates; construction owns what is installed; research owns tiers. The first tier with the reference layout gives exactly today's smelter output. Old saves load. Computer players follow the same rules.
- **Acceptance & Verification Gate:** Record the three answers, who consumes Metal from the smelter today, the tier rates and what unlocks them, how anode stock is held without a new resource, and the slices with a parity proof each. Smallest test: a two-hall smelter at tier one makes today's tonnes; at tier two, more, from the same pots.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib supply_chain
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 125

### [PLOT-LOD-HEIGHT] Verify loaded reference and rendered package height separately
- **Track:** B | **Wave:** 125 | **Status:** [PARTIAL] | **Depends On:** None
- **Integration review 2026-12-28:** debug_runs/studio_game_test/smelter_actual_height_1227/run_7n0r2q59 shows two facade bands and 23 drawn, zero skipped. Export has 416 single and 280 double storey cells (6 m nominal maximum). Earlier memory guard triggered at 8.79 GB against 8 GB. Preserve guard. Independent renderer shell vertex height remains unmeasured. Record shell-only bounds separately from equipment in a focused renderer follow-up before another capture.
- **Subsystem Scope:** `src/dev/sim_run_dump_massing.rs` | **Edit Scope:** `src/dev/sim_run_dump_massing.rs`, `tools/mcp/python/rust_engine_mcp/game_test.py`, `tools/mcp/python/tests/test_game_test.py`
- **Contract / Entry Points:** `src/dev/sim_run_dump_massing.rs`, `src/construction/voxel_massing.rs` → `pub fn sample_presentation_series(`
- **Evidence (2026-12-26):** eight grown-pad captures yielded 40/40 placement identities and 134/134 equipment loaded; reference height all one at overview LOD (smelter 5.3 px/tile vs 24 threshold), not proof of art mismatch. Added pre-LOD raw counts to existing debug reporter; legacy low-zoom captures now report missing evidence instead of false failure. Python focused tests 31 passed. Rendered package height is not independently measured; do not claim it is.
- **Hard Constraints (Bevy 0.20):** Preserve render LOD and sole massing authority; dump raw counts only, no verdicts. Scorer must distinguish loaded source, displayed massing and committed package height. Do not change gameplay or zoom thresholds. A separate renderer-owned measurement slice if necessary.
- **Acceptance & Verification Gate:** Focused Rust test and one fresh smelter capture: 69 reference columns, max 2 floors, floor sum 91, while overview display may be 1. Verify all five slots, package loaded, equipment parity. Independently review actual building/package height before visual acceptance; avoid a repeat full eight-plant run for this diagnostic-only fix.
- **Review 2026-12-27:** Focused capture exit 0: 5/5 placements, 23/23 units, 69 pre-LOD columns/max 2/sum 91, overview max 1 at 5.3 px/tile. Focused Rust 2 pass. Independent rendered package height still missing; keep partial. [Batch evidence](handoff/batch_1227_abc_v1.md).
- **Live blocker 2026-12-27:** Both smelter attempts, including the built office at 48 px/tile (`smelter_actual_height_1227/run_cupvmii0`), stopped on memory guard before simulation. No new facade-height evidence. Preserve prior capture and rerun only targeted view after startup repair.
- **Live rerun 2026-12-27:** `smelter_actual_height_1227/run_7n0r2q59` completed with 5/5 placements, 23/23 equipment and 0 panics; screenshot reviewed, two facade window bands visible at the requested 48 px/tile focus. Actual mesh height is still not independently measured; keep partial rather than equating massing reference with rendered height.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib sim_run_dump_massing::
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 129

### [QUALITY-HARNESS-SCOPE] Run registered harnesses in the narrowest correct Cargo target
- **Track:** B | **Wave:** 129 | **Status:** [PARTIAL] | **Depends On:** QUALITY-HARNESS-PILOT
- **Subsystem Scope:** `src/construction/supply_chain_role.rs` | **Edit Scope:** `tools/quality`, `.github/workflows/quality.yml`
- **Contract / Entry Points:** `src/construction/supply_chain_role.rs`, `tools/quality/sweep.mjs`, `tools/quality/targets.json` → `pub fn from_catalog_id(catalog_id: &str) -> Option<Self>`
- **Evidence:** Full production round passed in 9m23s; engine Cargo test build alone 9m07s, one matched library harness passed in 0.03s and three unrelated binary harnesses ran zero tests. Small Studio coverage cold collector took 11 s. Scope reduction should avoid unnecessary binary builds, not suppress failing tests.
- **Hard Constraints (Bevy 0.20):** Explicit target metadata, verify each named filter actually executes, preserve independent pass/fail checkpoints and deterministic order. No silent skip on source or dependency changes; one heavy job. Keep wider engine checks in their own lane.
- **Acceptance & Verification Gate:** Compare cold/warm elapsed and matching test counts before/after for the registered engine library and package integration harness. Report actual failing filter and no false passes; measure whether grouping package tests saves time before adopting it. Run quality tooling tests, no playcheck for tooling-only changes.
- **Progress 2026-12-27:** Explicit library/integration target and exact qualified test name in targets.json; run rejects unrelated passing tests. All five registered checks passed in 17 s overall; engine exact lib warm 8.35 s vs historical full-target cold 9m07s (not comparable cache state). Warm Studio comparison: broad 0.358 s (3 unrelated binaries with 0 matches), grouped integration 0.196 s (3 tests), three independent exact tests 0.532 s combined. Retain exact filters for independent checkpoints; grouping saves only 0.336 s here. 22 Node and 6 Python quality tests passed. Cold comparison outstanding.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib quality_fuzz_finish_response
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel
```

## Wave 130

### [QUALITY-MUTATION-QUEUE] Advance the full-file mutation backlog in bounded risk-ranked batches
- **Track:** B | **Wave:** 130 | **Status:** [PARTIAL] | **Depends On:** QUALITY-MUTATION-PILOT
- **Subsystem Scope:** `src/construction/supply_chain_role.rs` | **Edit Scope:** `tools/quality`
- **Contract / Entry Points:** `src/construction/supply_chain_role.rs`, `tools/quality/sweep.mjs`, `tools/quality/mutation_queue.mjs` → `pub fn from_catalog_id(catalog_id: &str) -> Option<Self>`
- **Evidence:** Deterministic queue implemented and reports 1,356 pending. Lane sizes: 3 pilot, 6 other Studio, 39 save/import, 183 construction, 23 grid, 70 transport/logistics, 22 economy, 545 other simulation, 465 presentation/tools. 20 Node tooling tests passed. Missing cargo-mutants preflight fails without changing source checkpoint state; install blocked.
- **Hard Constraints (Bevy 0.20):** One heavy job, viable pilot before widening scope, measured duration and artifacts per attempt, no false passes or unreviewed equivalent mutants. Respect invalidation and separate pending, below threshold, empty and infrastructure failures.
- **Acceptance & Verification Gate:** First pilot reviewed; two subsequent bounded runs advance distinct eligible files, preserve completed checkpoints and exact score provenance. Report per-lane throughput and survivor/retry queue, then use production's bounded automatic mutation lane. No claim of full-project fitness from subsets.
- **Progress 2026-12-27:** cargo-mutants 27.1.0. Isolated Studio workspace copies exact source/tests, lock, config and limits fixture with SHA256 provenance; no in-place mutations. bays.rs first 18 caught/10 missed/2 unviable (69.93s); after connector assertions 28 caught/0 missed/2 unviable (67.85s). Two subsequent files: check.rs 48/16/5 (142.2s) and manifest.rs 22/3/3 (65.63s); independent package checks added (14 passed). Strict rechecks: check.rs 64/0/5 (139.65s, mutation-RKcRvv), manifest.rs 25/0/3 (66.11s, mutation-Ug7DQI). Both 100% viable. Snapshot input invalidation automatically requeued bays.rs after common test changes. Current PQI: 2/1356 files measured, 89 caught/0 missed, 1354 pending; 6 files LLVM measured, 74.14% region and 79.77% line coverage. Missing coverage is not failure. Bounded production lane still to exercise; engine copy blocker tracked separately.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib quality_fuzz_finish_response
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio
```

## Wave 131

### [QUALITY-MUTATION-WORKSPACE] Verify isolated full engine mutation workspace
- **Track:** B | **Wave:** 131 | **Status:** [OPEN] | **Depends On:** QUALITY-MUTATION-PILOT
- **Subsystem Scope:** `src/construction/supply_chain_role.rs` | **Edit Scope:** `tools/quality`, `.gitignore`
- **Contract / Entry Points:** `src/construction/supply_chain_role.rs`, `tools/quality/mutation.mjs` → `pub fn from_catalog_id(catalog_id: &str) -> Option<Self>`
- **Evidence:** Full workspace copy attempted by cargo-mutants hit inaccessible `.pytest_cache`; Studio leaf snapshot bypasses unrelated assets legitimately but cannot measure engine callers.
- **Hard Constraints (Bevy 0.20):** One heavy job, canonical master never mutated, no permission bypass, full relevant engine dependencies and tests, deterministic input manifest and checkpoint provenance. Do not silently exclude required files or equate isolated probe with full-file mutation.
- **Acceptance & Verification Gate:** Readable scratch workspace with exact required inputs, reproducible baseline, one risk-ranked engine source file measured with viable mutant counts and elapsed time; invalidate after relevant dependency/test changes. Explicitly report any excluded data or timeouts.
- **Progress 2026-12-27:** Added standard `**/.pytest_cache/` ignore rule; `git check-ignore -v` verifies all four previously inaccessible local cache directories are ignored. Actual engine copy/baseline still to verify.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib supply_chain_role
powershell -NoProfile -File tools/heavy.ps1 node tools/quality/sweep.mjs mutate 1 src/construction/supply_chain_role.rs
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio # only if production changes
```

## Wave 133

### [HAZ-CONTENTS] Connect damaged storage, cargo and magazines to secondary fires
- **Track:** A | **Wave:** 133 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/studio_equipment_blast.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/studio_equipment_blast.rs`, `src/economy/logistics/orders/plugin.rs`, `src/systems/fire/entity_exposure.rs` → `pub fn enqueue_studio_equipment_blast_damage_system(`, `pub fn bridge_plant_stock(`, `pub fn site_fire_exposure_tick(`. [Design and test matrix](plan_damage_contents_v1.md).
- **Decision (2026-12-28):** [Adopted ownership contract](plan_damage_contents_v1.md#adopted-ownership-contract). No further decision pending.
- **Resume when:** [Paired storage and freight tests](gpu_site_review_v1.md#damage-regression) passed. HAZ-SITE, HAZ-MAG and HAZ-HUD closed 2026-12-28 on unit evidence plus the studio voxel playcheck. Parent stays partial until play identifies the affected compartment and the player can intervene before spread.
- **Evidence (2026-12-29):** Strikes repeated in game with the reworked spills. Loaded truck: 60 diesel lost, spill burning. Empty truck: destroyed, no spill, no fire. Refinery results are under FUEL-SORT. Open: only rain puts out a spill fire. Fire against other tanks: HAZ-TILE.
- **Hit look (2026-12-29):** A hit has its own flash, burst, sparks, smoke and dust ring, and escaping fuel makes a fireball sized by its kind. Spills start when the tank breaks, at the tank, and grow between steps. Code: `src/render/fire_vfx/blast_burst.rs`. Stills every 1/15 s: `VFX_CAPTURE_SERIES` (see `docs/TESTING.md`). Lean, height, reach and pace differ by blast, and glancing hits do 0.7 to 1.3 of their damage by chance (repeatable per blast and unit).
- **Hard Constraints (Bevy 0.20):** No second stock writer, mirrored fuel, new damage path from VFX, recursive chain or auto-filled decorative tank. Keep approval separate from implementation. No live component integration until the corresponding equipment contracts are ready.
- **Acceptance & Verification Gate:** Use the adopted record. Compare loaded versus empty storage and carrier, partial shipment loss, exhausted magazine, sibling process capacity, suppression and reload. Separation costs usable yard space but can preserve service. In play identify the affected compartment and intervene before spread. Commands below are baseline filters and a future capture, not evidence of the proposed feature.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- studio_equipment_blast:: refinery_operation:: vehicle_fire:: entity_exposure:: reconcile_plant_stock
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```


### [HAZ-TILE] Equipment on a burnt or blasted tile shows its own condition
- **Track:** B | **Wave:** 133 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/construction/studio_equipment_fire.rs` | **Edit Scope:** `src/construction/studio_equipment_fire.rs`
- **Contract / Entry Points:** `src/construction/studio_equipment_fire.rs`, `src/render/pixel_world/studio_facade.rs`, `src/systems/fire/contents_spill.rs` → `pub fn warm_equipment_system(`. [Contents contract](plan_damage_contents_v1.md#adopted-ownership-contract).
- **Decision (2026-12-29, user):** Nothing vanishes because its ground tile burns. Fire damages each unit by its condition, its contents and how much of it burns. Temperature plays a part, and each substance catches at its own point.
- **Built:** `src/construction/studio_equipment_fire.rs`. `warm_equipment_system` is the sole writer of `EquipmentHeatBook`: flames cover a share of the unit, a full tank warms about twice as slowly as an empty one, flames close by count for up to 0.8 of standing in them, and it cools without fire. Above 450 °C (350 for gasoline) the shell loses health through the equipment request queue, faster when worn. A shell that fails tears open and spills as after a hit. Spilled liquid waits until it reaches its flash point (`SpillLaw::flash_point_c`). `Facade::piece_stands` draws units from their own health. The refinery card names the hottest unit before it fails and says how much spilled fuel is left and when it burns out. The fire overlay saves temperatures by site and unit. A hit throws liquid to its far side, by its force and the wind; a tank that splits from heat pours through its tear. The fuel on the ground follows the spill, and a cold site shows no flames.
- **Evidence (2026-12-30):** Gasoline tank struck on the tank farm. The loading rack beside it fell to 18 % after 90 s, the jet fuel tank tore open after about two minutes and burned in its own pool, and the other tanks stayed whole. Crude caught 5 s after the hit, gasoline at once. Focused tests: 1457 passed, 2 older failures (vehicle_atlas spg_01, second refit).
- **Remaining:** The save-the-next-tank play check, and close against wide tank spacing. Players cool a hot tank with fire engines: [FIRE-DEPT](#wave-147).
- **Hard Constraints (Bevy 0.20):** One equipment health writer. A chain of tank fires must stay slow enough to see and stop. No unit may be drawn gone while it still holds stock.
- **Design trade-off:** Tank spacing starts to matter and one hit can grow into a plant fire. The player needs time and a means to cut it off.
- **Acceptance & Verification Gate:** Burn a tank farm with close and with wide spacing. Every unit is drawn as its record says, and stock lost equals stock spilled. Play check: see which tank will fail next and save it.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- studio_equipment entity_exposure contents_ pixel_world::layers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```


## Wave 141

### [GPU-SITE-LIGHT] Relight indexed site instances with one daylight uniform
- **Track:** B | **Wave:** 141 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/layers.rs` | **Edit Scope:** `src/render/pixel_world/layers.rs`
- **Contract / Entry Points:** `src/render/pixel_world/layers.rs` → `fn submit_site_visibility`. [GPU review](gpu_site_review_v1.md).
- **Hard Constraints (Bevy 0.20):** Preserve player inspection, sightlines and outage cues. No distance cutoff or simulation writeback.
- **Acceptance & Verification Gate:** Compare powered, dark and restored windows at dusk with adjacent mesh lamps.
- **Resume when:** A close camera route supports the remaining visual checks. 15 focused tests passed and gpu_site_1024_resident completed at 20.82 ms mean and 35.58 ms P95.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- gpu_pixel_world_sites pixel_world::site_submit site_dirty_pages site_diag
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000
```

### [GPU-SITE-RESIDENT] Upload changed geometry pages only
- **Track:** B | **Wave:** 141 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/core/gpu_buffer_registry.rs` | **Edit Scope:** `src/render/core/gpu_buffer_registry.rs`
- **Contract / Entry Points:** `src/render/core/gpu_buffer_registry.rs` → `fn write_changed`. [GPU review](gpu_site_review_v1.md).
- **Hard Constraints (Bevy 0.20):** Preserve player inspection, sightlines and outage cues. No distance cutoff or simulation writeback.
- **Acceptance & Verification Gate:** Verify unchanged geometry during pan, growth and removal without stale rows.
- **Resume when:** A close camera route supports the remaining visual checks. 15 focused tests passed and gpu_site_1024_resident completed at 20.82 ms mean and 35.58 ms P95.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- gpu_pixel_world_sites pixel_world::site_submit site_dirty_pages site_diag
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000
```

### [GPU-SITE-CULL] Compact visible architecture in compute
- **Track:** B | **Wave:** 141 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/pipelines/site_visibility.rs` | **Edit Scope:** `src/render/pipelines/site_visibility.rs`
- **Contract / Entry Points:** `src/render/pipelines/site_visibility.rs` → `fn encode`. [GPU review](gpu_site_review_v1.md).
- **Hard Constraints (Bevy 0.20):** Preserve player inspection, sightlines and outage cues. No distance cutoff or simulation writeback.
- **Acceptance & Verification Gate:** Pan across a tall stack, grazing windows and an empty view, keeping visible detail.
- **Resume when:** A close camera route supports the remaining visual checks. 15 focused tests passed and gpu_site_1024_resident completed at 20.82 ms mean and 35.58 ms P95.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- gpu_pixel_world_sites pixel_world::site_submit site_dirty_pages site_diag
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000
```

### [GPU-SITE-INDIRECT] Consume the compacted count directly on the GPU
- **Track:** B | **Wave:** 141 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/render/pipelines/gpu_pixel_world_sites.rs` | **Edit Scope:** `src/render/pipelines/gpu_pixel_world_sites.rs`
- **Contract / Entry Points:** `src/render/pipelines/gpu_pixel_world_sites.rs` → `fn pixel_world_site_draw_pass`. [GPU review](gpu_site_review_v1.md).
- **Hard Constraints (Bevy 0.20):** Preserve player inspection, sightlines and outage cues. No distance cutoff or simulation writeback.
- **Acceptance & Verification Gate:** Check zero survivors and camera changes for missing or stale draws.
- **Resume when:** A close camera route supports the remaining visual checks. 15 focused tests passed and gpu_site_1024_resident completed at 20.82 ms mean and 35.58 ms P95.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- gpu_pixel_world_sites pixel_world::site_submit site_dirty_pages site_diag
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000
```

### [GPU-OCCLUSION] Evaluate depth rejection on dense urban views
- **Track:** B | **Wave:** 141 | **Status:** [PROPOSED] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/site_diag.rs` | **Edit Scope:** `src/render/pixel_world/site_diag.rs`
- **Contract / Entry Points:** `src/render/pixel_world/site_diag.rs` → `fn instance_occluded`. [GPU review](gpu_site_review_v1.md).
- **Hard Constraints (Bevy 0.20):** Preserve player inspection, sightlines and outage cues. No distance cutoff or simulation writeback.
- **Acceptance & Verification Gate:** Compare street and overhead paths with occlusion enabled and disabled. Only implement depth rejection for a repeatable net benefit and no missing edges.
- **Resume when:** A conservative candidate can preserve partially visible windows and demonstrate a repeatable benefit. The dense urban close probe removed visible windows (13202 rejected rows). See [captures](gpu_site_review_v1.md#follow-up-runs-29-december).

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- gpu_pixel_world_sites pixel_world::site_submit site_dirty_pages site_diag
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000
```

## Wave 142

### [FUEL-SORT] Every fuel use names its real fuel
- **Track:** A | **Wave:** 142 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/economy/resource_flow.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/resource_flow.rs`, `src/entities/production/power/systems.rs`, `src/economy/logistics/orders/model.rs` → `pub fn storage_role_for_piece(`, `pub fn resource_type_from_tag(`.
- **Request (operator, 2026-12-29):** A generic "fuel" may mean gasoline, diesel, oil or natural gas. Check each use. Never convert "fuel" to LNG as a group.
- **Audit:** [Fuel audit](fuel_audit_v1.md) lists every user, source and tank with its fuel.
- **Decision (operator, 2026-12-29):** Each product tank holds one product. A new tank takes the product with the fewest tanks so far and keeps it. `Fuel` means Diesel in older saves only. Oil plants also burn Residue. A gas plant burns LNG and never its backup diesel.
- **Done (2026-12-29):** Product per tank in `PlantContentsBook::assigned`, saved with the contents. Later production now reaches open tanks; before, a tank filled only once, when its plant first appeared. The plant card names the product in its tanks. `industrial_fuel_refinery.tank_farm` published for testing, layout not yet reviewed by the operator.
- **Done (2026-12-29, tanks):** (1) The player picks a product per tank on the plant card. The tank is pumped empty at 1 unit a second, its stock goes to the plant's other tanks of that product or waits unplaced, and only then it takes the new product. Picking the present product stops the change. (2) A repaired tank reopens, refills and can spill again.
- **Evidence (2026-12-29):** All five tanks of the tank farm refinery struck in one step, in game. Units burned after 21 s of 200 each: gasoline 38, jet fuel 15, diesel 8, crude 2.5, residue 2.5. Empty tanks break without spill or fire. Pictures in `debug_runs/live_strikes/tank_all_*`, local only.
- **Found and fixed (2026-12-29):** Every first rupture at a site used the same incident number, so tanks that burst together gave one spill and the rest of the stock vanished. Truck 1 and plant 1 also shared a number. Numbers are now unique per site, and vehicles have their own range.
- **Not checked in play:** A person has not yet clicked the product buttons in a running game. The press, the change, the repair and the refill are covered by tests.
- **Left:** (1) Trucks and trains burn no fuel, planned as VEH-FUEL. (2) Towns have no gasoline demand. (3) The geopolymer kiln asks for no fuel.
- **Hard Constraints (Bevy 0.20):** One stock owner. Keep the `Fuel` to Diesel alias for old saves only, and reject it in new configs. Present tank stock keeps its product after loading.
- **Design trade-off:** Assigned tanks make layout and losses matter: a hit on gasoline is a different event from a hit on diesel. They also add one setting to understand.
- **Acceptance & Verification Gate:** The same strike on a gasoline tank and a diesel tank gives the matching spill colour and fire. Totals per product match before and after. Play check: tell what each tank holds without opening a debug view.
- **Review 2026-12-31:** Read-only trace. Check resource_flow.rs and orders/model.rs for generic Fuel accepted outside legacy save decoding. Verify rejection in new configs, vehicle and town consumers, and tank switching. Confirm whether existing electricity supplies geopolymer kiln heat before assigning another fuel.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- resource_flow contents_spill logistics::orders
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

### [LNG-CHAIN] Add LNG as a stored, shipped and burning product
- **Track:** A | **Wave:** 142 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/economy/resource_flow.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/resource_flow.rs`, `src/systems/fire/contents_spill.rs`, `src/entities/production/power/systems.rs`, `assets/configs/economy/cargo_kinds_v1.ron` → `pub fn storage_role_for_piece(`, `pub fn slot_feeds_fire(`, `pub fn from_slot(`. [Ownership contract](plan_damage_contents_v1.md#adopted-ownership-contract).
- **Request (operator, 2026-12-29):** Oil and gas must look, spread and burn differently. Add LNG.
- **Present gap:** `gas_turbine_cc` consumes `Gas`, but no cargo row has that tag, so logistics cannot deliver it. `pressure_sphere` and `bullet_tank` hold Diesel. A struck pressure vessel therefore spills a diesel pool.
- **Decision (operator, 2026-12-29):** One product, tag `LNG`. Anything that needs gas as fuel uses LNG: `gas_turbine_cc` and the backup gas generator. It arrives by import first, with home production later. No separate `Gas` stock.
- **Naming rule:** Only a use that asks for `Gas` becomes LNG. A generic "fuel" is sorted case by case under FUEL-SORT. `Gasoline` is always written in full and is never LNG. `Gas` stays only for a plant type (`PowerPlantType::Gas`, `utility_role`), a physical state, or process and waste gas (`acid_gas`, `top_gas`, fume treatment). Sweep 2026-12-29 of code, configs, tools and notes found no gasoline labelled as gas.
- **Still to settle here:** The storage slot, the cryogenic tank piece, and the save migration that moves `pressure_sphere` and `bullet_tank` off Diesel while keeping their stock.
- **Hard Constraints (Bevy 0.20):** One stock owner, no second fuel balance, no damage from particle effects. The cloud is simulation state that fire owns; rendering reads it. Keep Diesel saves loading.
- **Design trade-off:** Gas gives power without smoke, but its tanks need open ground downwind. The player chooses tank spacing and siting, sees the cloud before it lights and has time to respond.
- **Acceptance & Verification Gate:** Record the adopted stock tag, storage slot, owner, save migration and failure behaviour once, then release LNG-STOCK and LNG-KITS. A synthetic 100-unit LNG balance survives release and reload without a second debit.
- **Review 2026-12-31:** Read-only trace supersedes the Gas premise above. gas_turbine_cc.json, common.ron and resource_flow.rs already reference LNG. Check cargo registration, finite backup draw, cryogenic storage and release handling. Proposed migration preserves incompatible Diesel as unassigned Diesel under its original owner. Test mixed old stock alongside the 100-unit release and reload before adoption.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- contents_spill resource_flow cargo_registry
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

## Wave 143

### [LNG-STOCK] Store, count and deliver LNG
- **Track:** B | **Wave:** 143 | **Status:** [OPEN] | **Depends On:** LNG-CHAIN
- **Subsystem Scope:** `src/economy/resource_flow.rs` | **Edit Scope:** `src/economy/resource_flow.rs`, `src/entities/types/p_enumz.rs`, `src/entities/production/power/systems.rs`, `src/economy/backup_power.rs`, `src/io/save/facility_buffers_overlay.rs`, `assets/configs/economy/cargo_kinds_v1.ron`, `assets/configs/buildings/gas_turbine_cc.json`
- **Contract / Entry Points:** `src/economy/resource_flow.rs` → `pub fn storage_role_for_piece(`, `pub fn resource_type_from_tag(`. Use the contract adopted in LNG-CHAIN.
- **Note:** A gas plant with no fuel stock runs at full power today (`thermal_fuel_cover`), and the backup gas generator never runs short. Both start to depend on LNG here. Check the dam and power scenarios for new outages first.
- **Already done (2026-12-29, FUEL-SORT):** `LNG` is the tag the gas plant and backup gas set ask for, `Gas` and `NaturalGas` load as LNG, and `pressure_sphere` and `bullet_tank` hold LNG. Left here: the cargo row, a source, deliveries, and the alumina calciner as a user.
- **Hard Constraints (Bevy 0.20):** One stock owner. Tanker trucks carry LNG through existing orders. Older saves keep their Diesel balances.
- **Acceptance & Verification Gate:** A gas plant runs on delivered LNG and reports a shortage without it. Tank, order and truck totals match before and after a reload. A struck LNG tank releases LNG, never Diesel.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- resource_flow cargo_registry facility_buffers
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

### [LNG-KITS] Author the equipment and building kits for gas
- **Track:** C | **Wave:** 143 | **Status:** [OPEN] | **Depends On:** LNG-CHAIN
- **Subsystem Scope:** `src/render/pixel_world/equipment_kits.rs` | **Edit Scope:** `assets/configs/buildings/process_kits`
- **Contract / Entry Points:** `src/render/pixel_world/equipment_kits.rs` → `pub(crate) fn box_finish<`. [Process kits](plan_studio_process_kits_v1.md).
- **Request (operator, 2026-12-29):** Include equipment and building kits for refineries, ports, heating and shipping.
- **Kits:** Gas processing at a refinery (gas treating, cooling train, compressor house, cold box). Storage (large cryogenic tank with a full spill basin, bullet tanks, sphere). Port (jetty, loading arms, boil-off compressor, vaporisers). Delivery (truck loading bay, small satellite tank and vaporiser). Heating (boiler house, heat exchanger). Reuse `pressure_sphere`, `bullet_tank` and the flare pieces.
- **Hard Constraints (Bevy 0.20):** Seeded, deterministic pieces on the kit grid, no generated images. Each storage piece names its contents and capacity. Decorative tanks hold nothing.
- **Acceptance & Verification Gate:** Every piece passes the kit review at human and truck scale. A spill basin holds its tank's full release. Compare a compact and a separated layout for clear ground downwind. Play check: tell a gas tank from an oil tank at normal zoom.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- equipment_kits studio_package
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

## Wave 144

### [LNG-FIRE] Vapour cloud, flash back and jet fire
- **Track:** B | **Wave:** 144 | **Status:** [OPEN] | **Depends On:** LNG-STOCK
- **Subsystem Scope:** `src/systems/fire/contents_spill.rs` | **Edit Scope:** `src/systems/fire/contents_spill.rs`, `src/render/fire_vfx/spill_fire.rs`, `src/render/pixel_world/spill_pool.rs`
- **Contract / Entry Points:** `src/systems/fire/contents_spill.rs` → `pub fn from_slot(`, `pub fn patches(`, `pub fn consume_accepted_releases_system(`. [Ownership contract](plan_damage_contents_v1.md#adopted-ownership-contract).
- **Behaviour wanted:** LNG boils off as a low white cloud that drifts downwind and thins out. It may disperse unlit. If the cloud meets a flame, the fire runs back along it to the leak, then burns as a tall, bright pool fire with little smoke. A pressurised vessel burns as a narrow jet that shortens as it empties. Game balance numbers only.
- **Hard Constraints (Bevy 0.20):** The cloud is simulation state owned by fire and saved with the spill. Rendering reads it. No damage from particle effects. Boil-off and burning both spend the one spill balance.
- **Acceptance & Verification Gate:** Capture equal amounts of LNG, gasoline, diesel and crude at equal ages. One cloud disperses unlit and one flashes back. Reload during both. Play check: point to the ground the cloud threatens before it lights.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- contents_spill spill_fire spill_pool fire_overlay
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

### [LNG-PROCESS] Gas processing at refineries and plants
- **Track:** A | **Wave:** 144 | **Status:** [OPEN] | **Depends On:** LNG-STOCK, LNG-KITS
- **Subsystem Scope:** `src/economy/refinery_operation.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/refinery_operation.rs`, `src/economy/refinery_forecast.rs` → `pub fn preview_without(`.
- **Present gap:** A refinery makes Gasoline, Diesel, JetFuel and Residue. Its light gas is not counted, and the flare burns whether or not gas is wasted.
- **Decision needed:** Recommend a separate gas-processing plant with its own feed and LNG output, leaving the four refinery shares unchanged. A later card can recover refinery light gas to feed it. Alternative: add gas as a fifth refinery share now, which changes every forecast, fixture and save. Sources: `src/economy/refinery_operation.rs`, `src/economy/refinery_forecast.rs`.
- **Hard Constraints (Bevy 0.20):** Forecast shares are not tank contents. Mass in equals mass out plus reported loss.
- **Design trade-off:** Making LNG at home avoids the port but needs power, space and one more target.
- **Acceptance & Verification Gate:** Stop the cooling train and output stops while stored LNG remains. The plant card names the failed unit. Play check: tell from the card why LNG output fell.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- refinery_operation refinery_forecast
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

### [PORT-BASE] Ports: berths, quays and cargo handling
- **Track:** A | **Wave:** 144 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/model.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/model.rs`, `assets/configs/buildings/materials_import_terminal.json` → `pub fn new(`.
- **Request (operator, 2026-12-29):** Ports get their own card, for every cargo and not only LNG.
- **Present gap:** There is no port. `materials_import_terminal` creates goods at a capped rate and works anywhere on the map, inland too.
- **Decision needed:** Recommend a port as a shoreline site with numbered berths, a handling rate per berth and cargo class (bulk, liquid, general), and its own yard stock in the existing order system. The import terminal stays for maps without navigable water. Alternative: turn the import terminal into the port, which breaks inland maps. Sources: `assets/configs/buildings/materials_import_terminal.json`, `src/economy/logistics/orders/model.rs`.
- **Kits:** Quay wall, jetty, mooring points, gantry and mobile cranes, bulk unloader, liquid loading arms, warehouse, tank farm, gatehouse, rail and truck loading.
- **Hard Constraints (Bevy 0.20):** Use the existing stock and order owner. Water depth and shoreline come from the terrain and water owners, read only.
- **Design trade-off:** A port moves far more than trucks but takes shoreline, blocks waterfront views and access, and is one valuable target. The player picks the shore, berth count and what stays open to the public.
- **Acceptance & Verification Gate:** Placement explains a bad shore (too shallow, too steep, no road). One berth serves one ship at a time and shows its queue. Goods leave by truck through normal orders. Play check: tell from the map which berth is the bottleneck.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- logistics::orders
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 145

### [SHIP-FREIGHT] Ships: routes, loading, damage and sinking
- **Track:** A | **Wave:** 145 | **Status:** [OPEN] | **Depends On:** PORT-BASE
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/vehicle_cargo_release.rs` → `pub fn apply(`.
- **Request (operator, 2026-12-29):** Ships get their own card, for every cargo and not only LNG.
- **Present gap:** No ship exists. Trucks and trains are the only carriers.
- **Decision needed:** Recommend ships as another carrier in the existing order system, sailing authored or found water routes between ports and the map edge. Start with one coastal freighter and one tanker. Alternative: scheduled deliveries without a visible ship, which is quicker but gives nothing to see, protect or attack. Sources: `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/vehicle_cargo_release.rs`.
- **Kits:** Bulk carrier, general freighter, product and crude tanker, LNG carrier, barge and tug, each with empty and loaded waterline.
- **Hard Constraints (Bevy 0.20):** Cargo is counted once: aboard, on the quay or on a truck. A hit ship releases only what it carries, through the existing release path. No second movement owner.
- **Design trade-off:** Ships carry a lot at once, so losing one hurts. The player chooses fewer large ships or more small ones, and which route to guard. Channels and bridges must leave room to pass.
- **Acceptance & Verification Gate:** A ship arrives, waits, unloads and leaves with matching totals. A blocked channel is reported. A loaded tanker spills when hit and an empty one does not. Play check: follow one cargo from ship to customer.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- logistics::orders vehicle_
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [LNG-HEAT] Let buildings and towns use gas for heating
- **Track:** A | **Wave:** 145 | **Status:** [OPEN] | **Depends On:** LNG-STOCK, LNG-KITS
- **Subsystem Scope:** `src/economy/resource_flow.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/resource_flow.rs`, `src/systems/weather/chunk_weather.rs` → `pub fn resource_type_from_tag(`. [Town growth](plan_town_growth_v1.md).
- **Present gap:** Buildings have no heat demand. Backup power is the only fuel use a building can switch on by itself.
- **Decision needed:** Recommend heating as an optional demand per district that rises in cold weather and is met by a gas boiler house, with electric heating as the fallback on the power grid. Alternative: a fuel choice per building, which gives finer control but many more orders and controls. Sources: `src/economy/resource_flow.rs`, `src/systems/weather/chunk_weather.rs`.
- **Hard Constraints (Bevy 0.20):** One demand writer. No heating demand in saves or maps that do not enable it. Respect pause and time scaling.
- **Design trade-off:** Gas heating relieves the power grid in winter but needs a supply line and a boiler site in town. The player can leave districts on electric heating.
- **Acceptance & Verification Gate:** Compare one cold week on gas, on electric and with gas cut off. Show the demand, the cause of a shortfall and the fallback load. Play check: name which districts are cold and why.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- resource_flow weather
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

## Wave 146

### [LNG-PORT] Land LNG from ships at a port
- **Track:** A | **Wave:** 146 | **Status:** [OPEN] | **Depends On:** LNG-STOCK, LNG-KITS, PORT-BASE, SHIP-FREIGHT
- **Subsystem Scope:** `src/economy/logistics/orders/model.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/model.rs`, `assets/configs/buildings/materials_import_terminal.json` → `pub fn new(`. [Ownership contract](plan_damage_contents_v1.md#adopted-ownership-contract).
- **Present gap:** Needs a liquid berth from PORT-BASE and an LNG carrier from SHIP-FREIGHT. This card adds only what LNG needs on top.
- **Decision needed:** Recommend that an LNG berth needs cryogenic tanks, loading arms and open ground downwind, and hands LNG to trucks as liquid. Gas plants turn it back to gas on site. Alternative: turn it to gas at the port and pipe it out, which needs a gas pipe network the game lacks. Sources: `src/economy/logistics/orders/model.rs`, `assets/configs/buildings/materials_import_terminal.json`.
- **Hard Constraints (Bevy 0.20):** A parcel is counted once: aboard, in the tank or on a truck. Use the existing order owner. Rail and pipeline delivery stay out of the first slice.
- **Design trade-off:** A port brings large cheap parcels but takes shoreline and open ground, and makes one valuable target. The player chooses the berth, the tank spacing and how much stock to hold.
- **Acceptance & Verification Gate:** One call fills a tank, trucks deliver it and a gas plant runs on it with matching totals. Block the berth and show why supply stops. Play check: find the reason for a gas shortage from the map.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- logistics::orders resource_flow
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

### [VEH-FUEL] Trucks and trains burn fuel
- **Track:** A | **Wave:** 146 | **Status:** [PLANNING] | **Depends On:** FUEL-SORT
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/model.rs` → `pub fn apply(`. [Fuel audit](fuel_audit_v1.md).
- **Request (operator, 2026-12-29):** Keep this planned. Do not build it yet.
- **Present gap:** Trucks and trains drive for free. No vehicle has a tank, so fuel shortages never slow deliveries.
- **Decision needed:** Recommend that trucks and trains draw Diesel at their home yard by distance driven, with a reserve so that a dry yard slows trips before it stops them. Alternative: fuel stations along the roads, which adds places to build and defend but also detours and queues. Sources: `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/orders/fleet_growth.rs`.
- **Hard Constraints (Bevy 0.20):** One stock owner. Fuel deliveries must still run when a yard is dry, or the shortage can never end. Old saves start with full tanks.
- **Design trade-off:** Fuel makes distance and yard placement matter. It also adds a way for the whole economy to stall, so the player needs an early warning and a choice of which loads go first.
- **Acceptance & Verification Gate:** Fuel used matches distance driven. Cut a yard's supply and show slower trips, the reason and the recovery. Play check: find which yard is short of fuel and why.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- logistics::orders resource_flow
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 147

### [FIRE-DEPT] A fire department the player can send out
- **Track:** A | **Wave:** 147 | **Status:** [PARTIAL] | **Depends On:** HAZ-TILE
- **Subsystem Scope:** `src/economy/logistics/orders/machines.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/machines.rs`, `src/economy/logistics/orders/model.rs`, `src/construction/ground_jobs.rs` → `pub fn load_machine_specs_system(`
- **Request (operator, 2026-12-30):** Players need a way to cool tanks: send a fire department that sprays water. Plan it as cards.
- **Decided (operator, 2026-12-30):** A building the player places, engines that belong to it, and an Emergency panel, as in SimCity 2000. The player picks how many engines go and how wide an area they cover. They drive there by road and fight every fire in it.
- **Built:** Fire station with four engines (`fire_station.rs`), calls and hoses (`src/systems/fire/fire_department.rs`), panel (`src/gui/hud/emergency_panel.rs`), the edge of a call on the ground (`src/render/pixel_world/call_ring.rs`).
- **Station look (operator, 2026-12-30):** Public buildings keep a classic brutalist style with real detail. No English words on them: use a symbol. The station's flame sign glows red with power, most at night, and only a few windows are lit (`src/render/pixel_world/fire_station_look.rs`). The hose tower carries four small red lights and a beacon that turns while an engine is out on a call, holds still otherwise and is dark without power (`push_tower_lights`, `turn_beacons` in `power_lights.rs`).
- **Station drive (operator, 2026-12-30):** The hall faces the road behind a paved apron (`StationHall`, `StationBays` in `orders/fire_station.rs`). Each engine parks behind a door that rolls up while it drives through (`fire_station_doors.rs`, `PadGate::of_station` in `truck_view.rs`). Yards and aprons are firm ground in any weather (`PavedTiles` in `offroad_speed.rs`), and street lamps stay out of the drive. Play check: send engines and watch the doors open one by one and shut behind them.
- **Parts:** FIRE-WATER (what water does), FIRE-ENGINE (vehicle, station, water supply), FIRE-ORDER (how the player sends and aims it).
- **Evidence 2026-12-30:** 4431 library tests pass. Tank farm run with four engines sent: the first tank burst, the blast opened the gasoline and jet fuel tanks beside it, and a crude tank went later. Four engines came by road, worked from both sides of a burning road, all stayed in sight, none was lost and all three pools were out within 100 seconds.
- **Hard Constraints (Bevy 0.20):** The order simulation owns the engine, fire owns spills, `warm_equipment_system` owns temperatures. Water reaches them as a published list of sprayed areas. No fire goes out because an order was given: the engine has to be there with water in it.
- **Design trade-off:** Agency: with few engines the player chooses between putting out the fire and saving the next tank. Room: stations need a road, a plot and a short way to the plants, and wide tank spacing buys time. Readability: hose reach, water left and each tank's temperature are visible while choosing.
- **Acceptance & Verification Gate:** The three parts are closed. Play check: strike one tank on the tank farm, send an engine, and keep the jet fuel tank whole that fails after two minutes without help.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- logistics::orders studio_equipment_fire contents_spill
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

## Wave 148

### [FIRE-WATER] Water cools equipment and holds back fire
- **Track:** A | **Wave:** 148 | **Status:** [PARTIAL] | **Depends On:** FIRE-DEPT
- **Subsystem Scope:** `src/construction/studio_equipment_fire.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/studio_equipment_fire.rs`, `src/systems/fire/contents_spill.rs`, `src/systems/fire/chunk_fire_overlay.rs` → `pub fn warm_equipment_system(`
- **Built:** `FireHoses` is one published list of streams. A stream cools a tank and keeps most of the heat off it, soaks burning ground until it is out, and lays foam on burning fuel. The fuel left under a full blanket is cleared away.
- **Remaining:** Compare a sprayed and an unsprayed tank beside the same pool in play. Fires inside ordinary buildings are only reached through the ground they stand on.
- **Hard Constraints (Bevy 0.20):** Keep each sole writer. Water used equals water taken from the engine. Fuel left over after foam stays on the ground and can be lit again by heat. Runoff stays out of the first slice.
- **Design trade-off:** Cooling and putting out are different jobs, so one engine has to choose. Foam is scarce and strong, water is plentiful and defensive.
- **Acceptance & Verification Gate:** A tank beside a pool fire stays under its weak temperature while sprayed and fails without it. Foam ends a gasoline pool with the same fuel balance before and after. Play check: tell from the card whether the water is winning.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- studio_equipment_fire contents_spill chunk_fire
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

### [FIRE-ENGINE] Fire engine, fire station and water supply
- **Track:** A | **Wave:** 148 | **Status:** [PARTIAL] | **Depends On:** FIRE-DEPT
- **Subsystem Scope:** `src/economy/logistics/orders/machines.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/machines.rs`, `src/economy/logistics/orders/model.rs`, `assets/configs/vehicles/grammar/tanker_01.ron` → `pub fn load_machine_specs_system(`
- **Built:** Fire engine role and model (`fire_engine_01.ron`), 8000 litres, refills at its station. A lost engine is replaced after ten minutes. Engines come with the station.
- **Remaining:** Hydrants and open water as nearer refills, a Studio design for the station, a drive across a cut road, and a save and load in play while a call is open.
- **Art:** Engine from the vehicle file format: cab, water body, roof monitor that turns to its target, lamps. Station and hydrant as Studio kit pieces in the existing scale. Every picture comes from the art tools.
- **Fixed with it:** Any truck that set out from a place between two road nodes crawled at off-road speed; it now drives at road speed. Engines stop short of flames on the road, put them out and drive on. Machines at work no longer go out of sight as if parked at home.
- **Hard Constraints (Bevy 0.20):** Use the machine yard, purchase and road trip that exist. Saved engines keep place, water and order. An engine in the flames is damaged like any truck.
- **Design trade-off:** A station near the plants answers fast but takes valuable frontage and can be hit in the same strike. Hydrants inside a plant take open ground between tanks.
- **Acceptance & Verification Gate:** Buy an engine, send it, empty it, refill it and call it back, across a save. Cut the road and show the reason it waits. Play check: guess the arrival time from the map before sending.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- logistics::orders vehicle_grammar
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 149

### [FIRE-ORDER] Send and aim fire engines
- **Track:** A | **Wave:** 149 | **Status:** [PARTIAL] | **Depends On:** FIRE-WATER, FIRE-ENGINE
- **Subsystem Scope:** `src/gui/hud/refinery_ops_card.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/gui/hud/refinery_ops_card.rs`, `src/gui/hud/yard_card_section.rs` → `pub fn hazard_line_for_site(`
- **Built:** Emergency button on the build rail. The panel sets the number of engines and the radius, arms the map click and lists open calls with a Recall button.
- **Remaining:** Click through the panel by hand in play. A shortcut from the refinery card and from fire alerts, picking one target by hand, and AI sides sending their engines (`src/ai/faction/`).
- **Asked for (operator, 2026-12-30):** Only the edge of the area is drawn, solid and flat on the ground, and the panel can be dragged like the other cards. Both built. Dragging is covered by a test, not yet tried by hand.
- **Hard Constraints (Bevy 0.20):** The button sends an existing order and never writes fire state. Keyboard access, a disabled state with its reason, and no map click through the card. An alert takes the player to the fire.
- **Design trade-off:** Crews that act by themselves keep a busy player safe, and a chosen target beats them. The card stays in one short section so the fire remains visible.
- **Acceptance & Verification Gate:** Send, retarget and call back from the card and from the map. No engine, no road and no water each give their own reason. Play check: a new player finds the button within ten seconds of the first hot tank warning.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- refinery_ops_card yard_card_section
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --view voxel --ticks 1000 --min-secs 20
```

## Wave 150

### [TRUCK-WRECK] Burnt-out vehicles stay on the road as wrecks
- **Track:** A | **Wave:** 150 | **Status:** [PARTIAL] | **Depends On:** FIRE-ENGINE
- **Subsystem Scope:** `src/economy/logistics/orders/sim.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/economy/logistics/orders/sim.rs`, `src/economy/logistics/debris_block.rs`, `src/construction/ground_jobs.rs` → `fn remove_destroyed_vehicle(`
- **Request (operator, 2026-12-30):** A vehicle lost to fire, a second strike on the same place or a secondary explosion leaves a burnt husk. It blocks the road until it is removed, or traffic goes around it.
- **Decided (operator, 2026-12-30):** A wreck blocks only its own lane on most roads. Traffic squeezes past slowly in the lane that is left, and the two directions take turns. Where no lane is left, trucks leave the road for a short way round the wreck, very slowly. Only where the ground beside the road is closed too (bridge, water, buildings, trees) do they take another road or wait.
- **Adopted contract:** `orders/wrecks.rs` owns the rules. The order simulation keeps and saves the wrecks. Each place with wrecks is wide enough, passed in turns, driven round, or closed. Only a closed one goes into the route block book, like rubble.
- **Built:** Wrecks of road vehicles from fire, blast and flood, with their lane; turns and slow passing; the way round over open ground; closed roads; clearing by the nearest free excavator, loader or bulldozer, or slowly by hand (`src/construction/wreck_clearing.rs`); charred husks with smoke; the reason on the vehicle card.
- **Evidence 2026-12-30:** 4436 library tests pass. In the tank farm run one engine was destroyed on the road and a second beside it. Before the second loss the others passed in the free lane; after it two engines drove round over the grass, returned to their lane and reached the fire. The engines were taken out by the test fixture, not by a strike. Clearing by a machine is covered by unit tests only.
- **Remaining:** Routes do not yet prefer another road over a slow place. No scrap steel is won. A vehicle lost inside a site and a lost train leave no wreck.
- **Art:** The wreck state every vehicle model already has (`VehicleMeshState::Wreck` in `src/presentation/vehicle_voxel_mesher.rs`), charred, so a tanker, a flatbed and a fire engine are told apart. It smokes for a while.
- **Hard Constraints (Bevy 0.20):** The order simulation owns the loss, one book owns wrecks, and drawing only reads it. No truck drives through a wreck. Turns are fair: neither direction waits for ever, and two trucks never meet head on in the one lane. A truck that cannot pass waits and says why. Wrecks are saved. Losses to flood leave a wreck when the water is gone.
- **Design trade-off:** Agency: the player clears the wreck, builds a way round or takes another road, and a second strike on the crews becomes a real threat. Room: wide roads, open verges and second approaches to a plant become worth their land. Readability: the husk shows what was lost, where and why the traffic stopped.
- **Acceptance & Verification Gate:** Lose a truck on a two-lane road, then a second one beside it, then one on a bridge. With one wreck, trucks from both directions pass in turns and slowly. With both lanes shut they drive round over open ground, and on a bridge they wait with their reason. Clear the wreck and traffic runs again, across a save. Play check: strike a tank, strike again when the fire engines are there, and tell from the map why the next engines are late.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- logistics::orders debris_block ground_jobs
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 151

### [WORKS-YARD] Work yards fit their job and the player runs them
- **Track:** A | **Wave:** 151 | **Status:** [PARTIAL] | **Depends On:** TY-5
- **Subsystem Scope:** `src/construction/corridor_works/yard_slots.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/corridor_works/yard_slots.rs`, `src/construction/corridor_works/road_tip.rs`, `src/gui/hud/yard_search_card.rs`, `src/economy/logistics/orders/yard_surface.rs` → `pub fn assign_works_yards_system(`
- **Request (operator, 2026-12-30):** The 80 x 48 m gravel square beside every new road was too big and said nothing. Yards need the right size, markings, material and the road crew's vehicles, in every game. Players set a yard before or after building and add vehicles to it.
- **Built:** Roads are built from depots: rules in [Roads are built from depots](plan_truck_yards_v1.md#roads-are-built-from-depots). The older evidence below is about yards beside a road, which are gone since 2026-12-31.
- **Evidence 2026-12-30:** On `--scene roads` the lines got small, medium and large yards beside their roads, and bins filled as trucks unloaded. The refinery scene got a medium one. Size, place, resize, move and loaders are covered by unit tests only.
- **Evidence 2026-12-30, lights:** The same yard at 09:00 and 22:00 (`--scene roads`): the mast lights the bays, the beacon rests yellow, and it turns and pulses yellow to blue from the moment a truck pulls in. All lamps that turn or blink now keep real time at any game speed (`LampClock`).
- **Decided (operator, 2026-12-30):** Few small yards that swap, plus a road depot, and roads built in stages by real graders and rollers. Rules: [yard slots](plan_truck_yards_v1.md#yard-slots-and-road-depots), [road stages](plan_truck_yards_v1.md#road-stages).
- **Evidence 2026-12-31:** Played on the road lab map with 12 trucks. Of four far roads three got yards and the fourth waited. The grader went ahead along the road, trucks unloaded, the roller followed, and both drove home. A road depot was built, opened with 26 bays and served the roads drawn after it.
- **Decided (operator, 2026-12-31):** Each yard and depot finds its work automatically within a radius of 250 m to 50 km, or manually, and roads can be given to it by hand. Rules, trade-off and play check: [how a yard finds its work](plan_truck_yards_v1.md#how-a-yard-finds-its-work).
- **Evidence 2026-12-31, search:** By script on the road lab map, a depot set to 500 m showed its circle and card and served a road given to it from 913 m away. A computer side with two waiting roads built one road depot and both moved to it. Trucks drive a depot's lanes and stand in its bays, also those of roads it serves.
- **Remaining:** Use the road sheet's depot row, the depot card (search radius, giving and dropping roads) and the road card's stage line by hand in play. Trucks on the road itself do not wait for one that is pulling in or out.
- **Evidence 2026-12-31, lanes:** Trucks go one way round every yard and wait for each other, also at the pad of a building under construction. By script, eight trucks took the bays of a building site in turn and left by the lane in front of the storage row, and a depot's trucks queued nose to tail. A test runs 13 trucks in and out of six layouts of yard and road without one touching another.
- **Evidence 2026-12-31, driveways (operator request):** Wherever trucks cross ground between a road and a yard, depot, truck lot or building site, a driveway is drawn in the yard's own surface, wider at the road, and the barriers are open there. It comes from the way the trucks drive, so the two cannot differ. Seen on the road lab map at a building site, a road yard and a depot. The placing preview does not show driveways yet.
- **Decided (operator, 2026-12-31):** R3. Trucks tip where the road ends and depots are the only yards, in several sizes. Bridges and rail are planned with it. Follow-up cards: DEPOT-JOBS, DEPOT-SHARE, DEPOT-GROW, DEPOT-LANE, DEPOT-RAIL.
- **Hard Constraints (Bevy 0.20):** Construction owns the yard's ground, the order simulation owns unloading time and machines, the interface only asks. The preview changes nothing in the game.
- **Design trade-off:** Agency: fewer settings, each of which changes how long a road takes. Room: road fronts stay free. Readability: the road grows from where trucks tip, and the card says what is missing instead of bins.
- **Acceptance & Verification Gate:** A road without a depot is built from the nearest stock, and one near a depot from that depot. The tipping place moves with the laid end and never past a missing bridge. A road moved to another depot keeps what it got. An old save with yards finishes. Play check: a new player draws a short and a long road and says where the material comes from and what would make the long one faster.
- **Evidence 2026-12-31, four sizes:** On the road lab map by day and night, all four depots were built, the smallest without any material. Tinted ground no longer glows at night. A gravel stub in front of the smallest depot came from the check that every yard has a way in, which missed a straight road running past. `yard_is_reached` now counts it, covered by a test and not yet seen in play.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- corridor_works yard_surface yard_look road_crews
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 152

### [DEPOT-JOBS] A depot shows its jobs in order, and the player reorders, pauses and stops them
- **Track:** B | **Wave:** 152 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/construction/corridor_works/yard_reach.rs` | **Edit Scope:** `src/construction/corridor_works`
- **Contract / Entry Points:** `src/construction/corridor_works/yard_reach.rs` → `pub fn apply_yard_search_commands_system(`
- **Request (operator, 2026-12-31):** Queued work can be removed or moved, and a mistake can be corrected.
- **Adopted contract:** [Roads are built from depots](plan_truck_yards_v1.md#roads-are-built-from-depots).
- **Hard Constraints (Bevy 0.20):** Construction owns the job list; the card only sends `YardSearchCommand`. Reuse `built_by` and `recall`. Computer sides use the same commands.
- **Notes:** Moving a road to another depot is built (`AddLine`). Today only the road drawn first decides what is built first.
- **Acceptance & Verification Gate:** A test each for order, pause and stop. A paused road gets no new order, its loaded trucks finish, and its crew takes the next road. A stopped road keeps what is laid and the rest goes back to the nearest depot. Play check: a player stops a wrong road and starts another without losing material.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- corridor_works road_crews
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [DEPOT-GROW] Extend a depot in place to the next size
- **Track:** B | **Wave:** 152 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/economy/logistics/orders/road_depot.rs` | **Edit Scope:** `src/economy/logistics/orders`
- **Contract / Entry Points:** `src/economy/logistics/orders/road_depot.rs` → `pub fn lay_out_road_depots_system(`
- **Request (operator, 2026-12-31):** A variety of depots, from cheap and rough to large.
- **Adopted contract:** [Roads are built from depots](plan_truck_yards_v1.md#roads-are-built-from-depots).
- **Hard Constraints (Bevy 0.20):** Execute through the construction funnel, as `lots.rs` does for a truck yard. The preview changes nothing.
- **Acceptance & Verification Gate:** A roadside depot with free ground beside it becomes a road depot and keeps its stock, trucks, jobs and radius set by the player. Without ground the button says why. A demolished depot sends its stock to the nearest one.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- corridor_works road_crews
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [DEPOT-RAIL] A work train builds railways from the end of the track
- **Track:** A | **Wave:** 152 | **Status:** [OPEN] | **Depends On:** RL-1
- **Subsystem Scope:** `src/construction/corridor_works/road_tip.rs` | **Edit Scope:** `Architecture review`
- **Contract / Entry Points:** `src/construction/corridor_works/road_tip.rs` → `pub fn move_road_tips_system(`
- **Request (operator, 2026-12-31):** Rail may need a special system that helps to build it.
- **Proposal:** [Work train](plan_truck_yards_v1.md#work-train-proposal).
- **Hard Constraints (Bevy 0.20):** The rail plan owns trains and track occupancy. Construction owns the tipping place. No train moves over track that is not laid.
- **Today:** Trucks bring everything for a railway to one place beside it, for a bridge to its near bank.
- **Decision needed:** How are railways built? Recommended: B, a work train from the nearest rail yard, trucks for bootstrap and unreserved crossing demand. Options: [railways](plan_truck_yards_v1.md#work-train-proposal).
- **Design trade-off:** Yard choice and pause spare frontage but share blocks with freight. Show the waiting cause. Test opposing traffic, interrupted access and cargo conservation on resume.
- **Acceptance & Verification Gate:** A line drawn from a rail yard grows from the yard: the train loads, drives to the laid end, unloads and returns. The first line of a map is laid by trucks from a road that touches it. Bridges are built from the near bank with material from the same train.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- corridor_works road_crews
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 153

### [DEPOT-SHARE] Up to three depots work on one road
- **Track:** B | **Wave:** 153 | **Status:** [OPEN] | **Depends On:** DEPOT-JOBS
- **Subsystem Scope:** `src/construction/corridor_works/yard_reach.rs` | **Edit Scope:** `src/construction/corridor_works`
- **Contract / Entry Points:** `src/construction/corridor_works/yard_reach.rs` → `pub fn apply_yard_search_commands_system(`
- **Request (operator, 2026-12-31):** Depots share work to speed it up.
- **Adopted contract:** [Roads are built from depots](plan_truck_yards_v1.md#roads-are-built-from-depots).
- **Hard Constraints (Bevy 0.20):** One bill per road: a load is asked for once, whichever depot sends it. Helpers are listed in the slot beside its depot and saved.
- **Acceptance & Verification Gate:** With a helper of equal stock and trucks a long road is done sooner than with one depot. The card names every helper and gives each back with one click. If the helper can reach the other end, it builds from there and the two parts meet: `road_stages` then holds two laid ends.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- corridor_works road_crews
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 154

### [DEPOT-LANE] Repairs and widening close only the lane being worked on
- **Track:** B | **Wave:** 154 | **Status:** [OPEN] | **Depends On:** DEPOT-SHARE
- **Subsystem Scope:** `src/construction/corridor_works/road_repair.rs` | **Edit Scope:** `src/construction/corridor_works`
- **Contract / Entry Points:** `src/construction/corridor_works/road_repair.rs` → `pub fn is_road_repair_works(`
- **Request (operator, 2026-12-31):** Trucks take turns past work on a road, as they do at a wreck.
- **Adopted contract:** [Roads are built from depots](plan_truck_yards_v1.md#roads-are-built-from-depots).
- **Hard Constraints (Bevy 0.20):** Reuse the turn taking of a wreck in `road_queue.rs`. Construction names the lane; the order simulation queues.
- **Acceptance & Verification Gate:** Two trucks from opposite sides pass a repair one after the other. A road being paved stays open one lane at a time. Trucks for the repair stand on the closed lane.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- corridor_works road_crews
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 155

### [LIGHT-FIX] Street lamps keep their colour, dim when power is short, and stand at even gaps
- **Track:** B | **Wave:** 155 | **Status:** [OPEN] | **Depends On:** None
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs` → `pub(crate) fn sync_pixel_world_power_lights(`
- **Request (operator, 2026-12-31):** A total review of lighting in buildings and along roads, with more options, many more kinds and better quality. This part: F2, F3 and F7 of the review. F1 (lamps missing after moving the map) is fixed on 2026-12-31.
- **Adopted contract:** [Lighting plan](plan_lighting_v1.md).
- **Hard Constraints (Bevy 0.20):** Lamps read power and never write it. One writer per resource, systems with at most 8 parameters, settings in RON. Lights without real light stay unlimited.
- **Acceptance & Verification Gate:** Styles differ in colour in the game. A short supply dims a street and does not blacken it. Spacing runs on over road pieces.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- pixel_world::power_lights street_lamps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [LIGHT-OPTIONS] Street light options say what they do and are remembered
- **Track:** B | **Wave:** 155 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/gui/options_street_lights_ui.rs` | **Edit Scope:** `src/gui`
- **Contract / Entry Points:** `src/gui/options_street_lights_ui.rs` → `pub fn nudge_spacing(`
- **Request (operator, 2026-12-31):** A total review of lighting in buildings and along roads, with more options, many more kinds and better quality. This part: F4, F5 and F6 of the review.
- **Adopted contract:** [Lighting plan](plan_lighting_v1.md).
- **Hard Constraints (Bevy 0.20):** Lamps read power and never write it. One writer per resource, systems with at most 8 parameters, settings in RON. Lights without real light stay unlimited.
- **Review check:** Check Reduced motion persists after restart. With LIGHT-LOAD, verify steady dimming and identical power totals.
- **Acceptance & Verification Gate:** The legend is true, 30 m means 30 m, and the choice survives a restart.
- **Review 2026-12-31:** Options load and save street_lights.ron. The legend describes the master switch, entrances and dark lamps. Range, corrupt-file and round-trip tests added. F5 still waits on the picture hold.
- **Evidence 2026-12-31, spacing:** `own_spacing_m` is empty while each road style keeps its own spacing, and any set distance, 30 m included, is used as it is. A button returns to the road style. Tests cover both. Left: see the options panel in play and check that reduced motion survives a restart.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- pixel_world::power_lights street_lamps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [GRID-FREQ] Each island of the grid has a frequency
- **Track:** B | **Wave:** 155 | **Status:** [PARTIAL] | **Depends On:** None
- **Subsystem Scope:** `src/entities/production/power/flow.rs` | **Edit Scope:** `src/entities/production/power`
- **Contract / Entry Points:** `src/entities/production/power/flow.rs` → `pub fn island(`
- **Request (operator, 2026-12-31):** The game does not track voltage or frequency. Add them, as in the original concepts.
- **Found:** `plant_definitions.json` gives every plant an inertia, a ramp speed and a least stable output, and nothing reads them. Solar has an inertia of 2.0 s, which is wrong.
- **Build:** 1. A frequency per island from generation, demand and turning mass. 2. Plants change output at their own ramp speed. 3. Correct solar to no inertia; check wind. 4. Save it; an old save starts at 50 Hz. 5. Island frequency and reserve in the power view, dump and charts.
- **Adopted contract:** [Grid dynamics](plan_grid_dynamics_v1.md#frequency).
- **Hard Constraints (Bevy 0.20):** The power domain is the only writer. Fixed simulation steps, same result at every game speed and for the same seed. Same rules for player and computer sides. Numbers in RON. Systems with at most 8 parameters.
- **Design trade-off:** Agency: the mix of plants matters, not only the sum. Room: reserves need land. Readability: one number per island, with a plain word beside it.
- **Acceptance & Verification Gate:** Losing one plant dips a large grid and recovers; the same loss drops a small island. Steps at 1x and 8x give the same curve.
- **Review 2026-12-31:** Fixed-step governor in frequency.rs uses plant ramps, running inertia and a frequency-sensitive demand curve. Solar and converter wind have zero inertia. A faster unit can take the shortfall left by a ramp-limited one. Added tests for 1x/8x, reserve, recovery, inverter-only balance and state decoding. The grid_frequency.ron overlay restores governor state by construction site ID. Unsited plants lack a persistent key. The power dropdown and selected line show frequency and reserve. power_flow feeds chain_history and power_frequency_chart.py. Verify a live split, ramp and reload before closure. Keep GRID-SHED and GRID-VOLT waiting.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- production::power dispatch
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 156

### [LIGHT-POOL] Better choice of the 24 real lights, without popping
- **Track:** B | **Wave:** 156 | **Status:** [OPEN] | **Depends On:** LIGHT-FIX
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `src/render/pixel_world`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs` → `pub(crate) fn sync_pixel_world_power_lights(`
- **Request (operator, 2026-12-31):** A total review of lighting in buildings and along roads, with more options, many more kinds and better quality. This part: Section 5, Q2. Move the pool to a file of its own and split the system with 9 parameters.
- **Adopted contract:** [Lighting plan](plan_lighting_v1.md).
- **Hard Constraints (Bevy 0.20):** Lamps read power and never write it. One writer per resource, systems with at most 8 parameters, settings in RON. Lights without real light stay unlimited.
- **Acceptance & Verification Gate:** On a fixed camera path at least 8 of 24 real lights are street lamps in a town, and none changes by more than 10% in one frame.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- pixel_world::power_lights street_lamps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [GRID-SHED] The grid protects itself by frequency
- **Track:** B | **Wave:** 156 | **Status:** [OPEN] | **Depends On:** GRID-FREQ
- **Subsystem Scope:** `src/entities/production/power/trips.rs` | **Edit Scope:** `src/entities/production/power`
- **Contract / Entry Points:** `src/entities/production/power/trips.rs` → `pub fn step(`
- **Request (operator, 2026-12-31):** The game does not track voltage or frequency. Add them, as in the original concepts.
- **Found:** Shedding by rank and overload trips work today, from supply and line loading only.
- **Build:** 1. Cut loads by rank in steps below 49.0 Hz and bring them back slowly. 2. Plants disconnect below 47.5 and above 51.5 Hz. 3. Islands join only within 0.2 Hz; a waiting switch says why. 4. Events for each.
- **Adopted contract:** [Grid dynamics](plan_grid_dynamics_v1.md#frequency).
- **Hard Constraints (Bevy 0.20):** The power domain is the only writer. Fixed simulation steps, same result at every game speed and for the same seed. Same rules for player and computer sides. Numbers in RON. Systems with at most 8 parameters.
- **Design trade-off:** Agency: the player ranks what stays lit. Room: no change. Readability: a few dark blocks tell of a saved grid, a black town of a lost one.
- **Acceptance & Verification Gate:** After a line is cut, an island short by 20% saves itself by cutting a few loads. An island short by 80% goes black.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- production::power trips
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 157

### [LIGHT-KINDS] More kinds of lamp, with real shapes, from a RON table
- **Track:** B | **Wave:** 157 | **Status:** [OPEN] | **Depends On:** LIGHT-POOL
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `src/render/pixel_world`, `assets/configs`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs` → `pub(crate) fn sync_pixel_world_power_lights(`
- **Request (operator, 2026-12-31):** A total review of lighting in buildings and along roads, with more options, many more kinds and better quality. This part: Sections 3 and 5, Q3: door buttons, step strips, bulkheads, wall washers, soffits, path, town, main road and motorway lamps, bridge lamps.
- **Adopted contract:** [Lighting plan](plan_lighting_v1.md).
- **Hard Constraints (Bevy 0.20):** Lamps read power and never write it. One writer per resource, systems with at most 8 parameters, settings in RON. Lights without real light stay unlimited.
- **Review check:** Use the [fixture presets](plan_lighting_v1.md#first-fixture-presets). Verify a RON-only addition, independent geometry and reach, and technology-specific recovery settings.
- **Acceptance & Verification Gate:** A new kind needs no Rust. Close and far captures of each kind by day and night.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- pixel_world::power_lights street_lamps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [GRID-VOLT] Voltage drops along lines and can be cured
- **Track:** B | **Wave:** 157 | **Status:** [OPEN] | **Depends On:** GRID-FREQ
- **Subsystem Scope:** `src/entities/production/power/ratings.rs` | **Edit Scope:** `src/entities/production/power`
- **Contract / Entry Points:** `src/entities/production/power/ratings.rs` → `pub fn line_mw(`
- **Request (operator, 2026-12-31):** The game does not track voltage or frequency. Add them, as in the original concepts.
- **Found:** Voltage classes limit MW and decide what may join. A line of any length delivers in full.
- **Build:** 1. A voltage share at each node from load, length and class. 2. Brownout below 0.90: dim lamps, slower work. Motors stop below 0.80. 3. Tools: higher class, second line, nearer substation, self-adjusting transformer, capacitor yard. 4. The line tool shows the voltage at the far end before building. 5. The card names the cause.
- **Adopted contract:** [Grid dynamics](plan_grid_dynamics_v1.md#voltage).
- **Hard Constraints (Bevy 0.20):** The power domain is the only writer. Fixed simulation steps, same result at every game speed and for the same seed. Same rules for player and computer sides. Numbers in RON. Systems with at most 8 parameters.
- **Design trade-off:** Agency: several cures with different costs. Room: substations and yards take land near the load. Readability: lines are coloured by voltage and the end of the line dims first.
- **Acceptance & Verification Gate:** A long low voltage line browns out its end, the card says why, and a new player cures it. The power town scenario does not brown out without a cause.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- production::power ratings
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 158

### [LIGHT-BEAM] Beam angle, tilt and height for each light
- **Track:** B | **Wave:** 158 | **Status:** [OPEN] | **Depends On:** LIGHT-KINDS
- **Subsystem Scope:** `src/render/pixel_world/power_lights.rs` | **Edit Scope:** `src/render/pixel_world`, `tools/mcp`
- **Contract / Entry Points:** `src/render/pixel_world/power_lights.rs` → `pub(crate) fn sync_pixel_world_power_lights(`
- **Request (operator, 2026-12-31):** A total review of lighting in buildings and along roads, with more options, many more kinds and better quality. This part: Section 4: direction and beam angle for artists, also for wall lamps.
- **Adopted contract:** [Lighting plan](plan_lighting_v1.md).
- **Hard Constraints (Bevy 0.20):** Lamps read power and never write it. One writer per resource, systems with at most 8 parameters, settings in RON. Lights without real light stay unlimited.
- **Acceptance & Verification Gate:** The Studio and the game show the same beam. Older buildings look as before.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- pixel_world::power_lights street_lamps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [GRID-START] Bringing a dark grid back, and stores of power
- **Track:** B | **Wave:** 158 | **Status:** [OPEN] | **Depends On:** GRID-SHED
- **Subsystem Scope:** `src/entities/production/power/flow.rs` | **Edit Scope:** `src/entities/production/power`
- **Contract / Entry Points:** `src/entities/production/power/flow.rs` → `pub fn island(`
- **Request (operator, 2026-12-31):** The game does not track voltage or frequency. Add them, as in the original concepts.
- **Found:** `allow_black_start` is set for plants and never read. The game has no battery, flywheel or pumped water store.
- **Build:** 1. A dark island needs a plant that can start alone, or a store. 2. Load comes back in steps by rank. 3. Battery, flywheel and pumped water as buildings, each with its own role. 4. The card says what the island waits for.
- **Adopted contract:** [Grid dynamics](plan_grid_dynamics_v1.md#starting-again-and-stores).
- **Hard Constraints (Bevy 0.20):** The power domain is the only writer. Fixed simulation steps, same result at every game speed and for the same seed. Same rules for player and computer sides. Numbers in RON. Systems with at most 8 parameters.
- **Design trade-off:** Agency: the player picks where the restart begins. Room: stores need a site. Readability: blocks light up one after another.
- **Acceptance & Verification Gate:** A black island with a hydro plant comes back in steps. One with only steam plants waits, and says for what.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- production::power dispatch
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 159

### [LIGHT-STREET-STUDIO] The street lamp page of the artist tool shows and shapes real lamps
- **Track:** B | **Wave:** 159 | **Status:** [OPEN] | **Depends On:** LIGHT-KINDS
- **Subsystem Scope:** `src/render/pixel_world/street_lamps.rs` | **Edit Scope:** `tools/mcp`
- **Contract / Entry Points:** `src/render/pixel_world/street_lamps.rs`, `tools/mcp/art_pipeline_suite/lamp_panel.py`, `tools/mcp/python/rust_engine_mcp/street_lamp_preview.py` → `pub fn label(`
- **Request (operator, 2026-12-31):** The street light tool in the artist studio is lame, not very good or dynamic. Fix it.
- **Found:** The picture is a flat strip of 640 x 180 px with sticks and dots. Artists can set only height, bulb, spacing, night level and colour, and the game ignores the colour (LIGHT-FIX). Every change of state draws the page again, nothing moves, and a publish shows only after the game starts again.
- **Build:** 1. A street in the game's own view that can be turned and zoomed: road, kerb, junction, bridge, a building and a passing truck. 2. A slider from day to night, power on, short and off, rain and flood, all live. 3. Lamps can be clicked, dragged and knocked down in the picture. 4. Kind of lamp, arm, head, side of the road, tilt, beam angle, size, brightness, reach, glow and colour, for each kind of road, for junctions and for bridges. 5. Two looks side by side. 6. Publish into a running game.
- **Adopted contract:** [Lighting plan](plan_lighting_v1.md#4-how-to-adjust).
- **Hard Constraints (Bevy 0.20):** The style file stays the only source for tool and game, and every setting in the tool changes the game. Reuse the field page, undo and drafts of `lamp_panel.py`. The preview uses the numbers of the game's lamp table.
- **Review check:** Preview full supply, brownout, instability and recovery without saving transient effects into the shared style.
- **Acceptance & Verification Gate:** A style made in the tool looks the same in a game capture at the same hour. A slider moves the picture at 20 frames a second or better. An artist makes a junction lamp and a bridge lamp without help.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- street_lamps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [LIGHT-ROADS] Lamps in towns, at junctions, bridges and drives
- **Track:** B | **Wave:** 159 | **Status:** [OPEN] | **Depends On:** LIGHT-FIX
- **Subsystem Scope:** `src/render/pixel_world/street_lamps.rs` | **Edit Scope:** `src/infrastructure`
- **Contract / Entry Points:** `src/render/pixel_world/street_lamps.rs` → `pub fn label(`
- **Request (operator, 2026-12-31):** It depends on the road. A country road maybe gets lamps at junctions or where a house or building connects to it, and lamps can be added.
- **Build:** 1. A rule chooses the starting lamps: town streets in full; junctions, bridges, crossings and the drives of buildings on every better road; the rest dark. 2. The simulation owns the lamps of each road, with a list of lamps the player added, removed or moved, and saves them. The renderer reads it. 3. The rule leaves the player's own lamps alone. 4. The road card says why a road is dark.
- **Adopted contract:** [Which roads get lamps](plan_lighting_v1.md#6-which-roads-get-lamps).
- **Hard Constraints (Bevy 0.20):** Same rule for player and computer sides. Lamps read power and never write it; the power domain adds their load in LIGHT-LOAD. One writer per resource, systems with at most 8 parameters, settings in RON.
- **Design trade-off:** Agency: a good start that can be changed lamp by lamp. Room: lit streets show where the town ends. Readability: a lone lamp in the country marks a junction or a drive.
- **Acceptance & Verification Gate:** At night a new player sees a dark street in a lit town, finds the cause on the road card, runs a power line and sees the lamps come on. A house built on a country road gets one lamp at its drive.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- pixel_world::power_lights street_lamps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 160

### [LIGHT-TOOL] Add, remove, move, space out and restyle lamps in the game
- **Track:** B | **Wave:** 160 | **Status:** [OPEN] | **Depends On:** LIGHT-ROADS, LIGHT-KINDS
- **Subsystem Scope:** `src/render/pixel_world/street_lamps.rs` | **Edit Scope:** `src/gui/hud`
- **Contract / Entry Points:** `src/render/pixel_world/street_lamps.rs`, `src/gui/hud/road_info_card.rs` → `pub fn label(`
- **Request (operator, 2026-12-31):** Players need ways to customize, remove and space out lamps. That is the point of the lamp artist page and the tool in the game: variety and choice in looks.
- **Build:** 1. Add one lamp or a row, remove, move, change side, with undo. 2. A slider for the gap, 10 to 80 m, that moves the lamps live. 3. Style list with pictures; colour, brightness, height, arm and aim for one lamp, a stretch or all roads of a kind. 4. Copy a look onto other lamps; save a look under a name. 5. Show where light will fall, also by day, and mark lamps without a feed. 6. A button gives a stretch back to the rule.
- **Adopted contract:** [Lamp tool in the game](plan_lighting_v1.md#lamp-tool-in-the-game).
- **Hard Constraints (Bevy 0.20):** The tool sends requests; the owner of LIGHT-ROADS writes. Preview never changes the game. One style file for this tool and the artist tool. Reuse the strokes and road card that exist.
- **Design trade-off:** Agency: every lamp can be changed, none has to be. Room: the player decides which land stays dark. Readability: the light is shown before it is built.
- **Review check:** Run the bend check in section 6. Preserve pinned lamps and cleared gaps across spacing edits and reload. Test cancel, class-wide counts and one-step undo of reset. Show kW and protection when LIGHT-LOAD lands.
- **Acceptance & Verification Gate:** A new player lights a dark country road, doubles the gap, moves one lamp and gives the row another look, without help. All of it is the same after saving and loading.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- street_lamps lamp_tool
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

### [GRID-ACDC] One and three phases, and DC links
- **Track:** B | **Wave:** 160 | **Status:** [OPEN] | **Depends On:** GRID-VOLT
- **Subsystem Scope:** `src/entities/production/power/flow.rs` | **Edit Scope:** `src/entities/production/power`, `src/infrastructure`
- **Contract / Entry Points:** `src/entities/production/power/flow.rs` → `pub fn island(`
- **Request (operator, 2026-12-31):** The game does not track voltage or frequency. Add them, as in the original concepts.
- **Found:** The original design ties phases and DC to technology and cost. An unused `PowerDistributionType` exists in `components.rs`.
- **Build:** 1. A cheap one-phase line for farms, houses and country lamps. 2. Three phases stay the ordinary line, also for old saves. 3. A DC link with a converter yard at each end for long distance, sea crossings and islands that do not run in step. 4. Technology order and cost. 5. Line shapes that tell them apart: two, three or two thick wires.
- **Adopted contract:** [Grid dynamics](plan_grid_dynamics_v1.md#phases-and-dc).
- **Hard Constraints (Bevy 0.20):** The power domain is the only writer. Fixed simulation steps, same result at every game speed and for the same seed. Same rules for player and computer sides. Numbers in RON. Systems with at most 8 parameters.
- **Design trade-off:** Agency: cheap and limited, ordinary, or far and costly. Room: converter yards take land. Readability: wires show the kind.
- **Acceptance & Verification Gate:** A DC link joins two islands that keep their own frequency. A factory on a one-phase line is refused with the reason.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- production::power switches
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```

## Wave 161

### [LIGHT-LOAD] Street lamps draw a little power and show brownouts, islands and instability
- **Track:** B | **Wave:** 161 | **Status:** [OPEN] | **Depends On:** LIGHT-ROADS, GRID-VOLT
- **Subsystem Scope:** `src/render/pixel_world/street_lamps.rs` | **Edit Scope:** `src/entities/production/power`
- **Contract / Entry Points:** `src/render/pixel_world/street_lamps.rs` → `pub fn label(`
- **Request (operator, 2026-12-31):** Yes, lamps draw a little power. This way they should be affected by brownouts, islanding and instability, with flicker.
- **Found:** `PowerFlowBook` has served share per island, shed loads and line loading, and `PowerEventKind` has trips, recloses, splits and merges. GRID-FREQ and GRID-VOLT add frequency and voltage. Street lamps are only on or off today; a flicker for studio lights exists in `power_lights.rs`.
- **Build:** 1. The power domain adds one load per road from the lamps LIGHT-ROADS owns: 100 W a street lamp, 250 W a motorway or junction lamp, only while they burn. 2. In a shortage street lamps dim first, then go off, before homes and works are cut. 3. The player can protect a road. 4. The road card shows the kilowatts and names the cause of trouble. 5. The power domain publishes one supply state per island: level, steadiness and last event. 6. Street lamps, windows, yard lights and signs follow it: dim and warm in a brownout, a dip on a split or merge, a stutter on reclose, uneven flicker when unstable. Lamps on one feed waver together.
- **Adopted contract:** [Do lamps draw power](plan_lighting_v1.md#do-lamps-draw-power), [Lamps show the state of the grid](plan_lighting_v1.md#lamps-show-the-state-of-the-grid), [Grid dynamics](plan_grid_dynamics_v1.md).
- **Hard Constraints (Bevy 0.20):** The power domain is the only writer of loads and reads the lamps from the simulation, never from the renderer. Same rule for player and computer sides. Watts and flicker in RON. Flicker is a look only, repeats for the same seed, stays under three flashes a second, and holds still under Reduced motion.
- **Design trade-off:** Agency: the player picks which roads stay lit. Room: no change. Readability: dimming streets warn of a shortage before homes go dark, and the area that wavers together shows which feed has the trouble.
- **Review check:** Run the fixed-seed supply check in section 6. Compare feeds, LED and discharge recovery, Reduced motion and off-camera totals. Verify shared timing across windows, yards, lamps and signs.
- **Acceptance & Verification Gate:** A shortage dims streets before homes; a protected road stays lit; the card shows kW. Cutting a line splits a town, and at night a new player points at the half with the weak supply without opening a panel.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib -- production::power street_lamps
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene roads --view voxel --ticks 1000 --min-secs 20
```
