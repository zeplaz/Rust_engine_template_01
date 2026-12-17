# Command Studio, live packages, diplomacy and feedback — designer brief

| Field | Value |
|:---|:---|
| **Status** | **PROPOSED** · operator notes 2026-12-17, checked against `master` the same day |
| **Readiness** | [Engine ↔ Studio parity](../../src/dev/plan_engine_studio_parity_v1.md) (PAR-0…PAR-READY) comes first |
| **Plan** | [Third path — player features](../../src/dev/plan_program_sequence_v1.md#third-path--player-features-and-gameplay-needs) · slices in [`plan_command_studio_v1.md`](../../src/dev/plan_command_studio_v1.md) |
| **Keywords** | [keyword index](../../src/dev/keyword_index_v1.md#command-studio-and-packages) — Command Studio · package · manifest · content hash · grant · quarantine · live load · blueprint provenance · request · transfer gate · tariff · multiplayer · determinism · SEAD loop · control vs entropy · feedback cycles |
| **File name** | Kept as filed (`command_stduio_dplomfeed.md`) so existing links hold. Search the keyword index for the subject names. |

Legend used below: **Shipped** · **In code** (waits for a play check) · **Proposed** (a plan exists) · **Missing** (nothing in the repo). **Correction** marks a claim in the original notes that does not match the repo.

---

## 1. Operator intent (cleaned up from the notes)

1. **Rename and release.** The Artist Studio gets a public, player-facing version called **Command Studio**, framed in game lore and shaped around the player's experience.
2. **Live packages.** While both are running, the engine can receive a package from the Studio. The engine tests it on a background screen, then adds it to the player's build menu as a live-loaded mod.
3. **Requests between players.** A lighter in-game message lets one player ask another to make something they need. Someone uses the editor to make it and sends it within the same match.
4. **Integrity before use.** The package streams over the dedicated server to every client. It is not available until every client has verified its integrity. Clients without rights to it cannot read or use it until the server authorises them, for example after a gift or an author's permission.
5. **Market and diplomacy.** Orders can be outsourced to allies, other players or AI, including the enemy of your enemy. Better relations mean lower costs and smaller tariffs at exchange points. Goods ship across the border or are delivered outright, depending on position. Blueprints of buildings and units can be traded the same way. The editor tracks what each player owns.
6. **One Studio and one engine per human player.** AI factions get no Studio or engine instance. Their orders go through one central, headless, non-visual queue.
7. **Start simple.** Begin with basic locks and checksums and grow toward feature parity. Consolidate today's Studio ↔ engine feedback loops along the way, and put everything in save and load.
8. **Gameplay feel.** Affordances and signifiers. Control versus entropy. A saturation → recon → hunter → advance loop. Animations that carry information, such as smoke from working factories. Feedback cycles of increasing length.

## 2. What already exists (so the work attaches, not duplicates)

| Subject | State | Where |
|:---|:---|:---|
| Studio → engine package | **In code**, file-based, buildings only | `assets/buildings/studio/<catalog_id>/building_bays.json` by convention ([SEI-0](../../src/dev/plan_studio_engine_ingest_v1.md#sei-0-decision-adopted-by-operator-2026-12-17)). `StudioPackageBook` (`src/render/pixel_world/studio_package.rs`) loads once per catalog revision. A missing or invalid package falls back to engine geometry. |
| Engine test of a package | **In code** | Studio *Review & export → Test in game* runs the real game with `--test studio` on the Studio plot (`src/scenario/studio_plot.rs`, `tools/mcp/python/rust_engine_mcp/game_test.py`). The `studio_package` dump reports what loaded or was ignored. |
| Studio use tags in the sim | **In code** | APS-TAG-SIM: catalog-level multipliers only (power, workers, storage, reinforced). Package data never enters the sim. |
| Requests to the Studio | **In code** | [Art requests](../../src/dev/plan_street_lamps_art_requests_v1.md) are filed by agents and debuggers through the MCP CLI onto the Studio Library. The running game writes dumps and captures only. |
| Blueprints | **Shipped** (local) | `src/construction/blueprint_preset.rs`: RON blueprint presets with no placement authority. Placement still goes through the construction funnel. |
| Content hashing | **Shipped** dependency | `sha2` 0.10 is used in `construction/procedural/assembly_snapshot.rs` and `strategic/settlement/seed_chain.rs`. |
| Save bundle | **Shipped** | `SaveWorldManifest` (`src/io/save/manifest.rs`, schema 1) with RON overlays under `overlays/*.ron`; artifact envelope `WRST` (`wire_format.rs`). |
| Diplomacy and trade terms | **R0 adopted, R1–R5 open** | [Faction relations](../../src/dev/plan_faction_relations_v1.md): directed relation per pair with **transfer permissions** `Allow · Licensed { quota, price_mul } · Embargo` and a `TransferGate`. |
| AI faction orders | **Shipped**, in-process | `src/ai/faction/` (`decide`, `orders`, `logistics`, `economy`) already runs without UI inside the sim. |
| Determinism | **Proposed, required early** | [Physics at scale](../../src/dev/plan_physics_scale_v1.md): same seed and inputs give the same dump at 1× and 10×. Lockstep multiplayer is listed as later and depends on it. |
| Crate split | **Proposed** | [Crate split](../../src/dev/plan_crate_split_v1.md): `engine_core` → `engine_terrain` → `engine_sim` → `engine_client`. |
| Factory smoke | **In code** | FB-3/FB-4/FB-5: exhaust particles from Studio `outlets` (`src/render/particle_domains/exhaust.rs`). |
| Control vs entropy, feedback cycles | **Proposed** | [Player feedback across time](../../src/dev/plan_program_sequence_v1.md#player-feedback-across-time) (2026-12-16). |
| Saturation, recon, hunter loop | **Proposed** (presentation) | [REV-FRONT](../../src/dev/plan_military_presentation_v1.md#reading-a-contested-front); radars in `src/combat/air_defense/`; SEAD priority in `combat/fire_mission/adapters.rs`. |

## 3. Corrections to the original notes

| # | Original claim | Correction | Evidence |
|:---|:---|:---|:---|
| C1 | Add `crates/command_studio_proto`, `mod_pkg_crypto`, `engine_mod_host`, `command_studio_app`, `server_pkg_broker`. | The workspace is one crate (`proc_A_dine01`) plus `experiments/hanabi_validation`. There is no `crates/` folder. Five new crates now would run ahead of the crate split. Put package types in one module first (`src/io/studio_package/` or beside `studio_package.rs`). Move them into a leaf crate only after CS-1 creates `engine_core`. The Studio is Python (`tools/mcp/art_pipeline_suite/`), not a Rust app crate. | `Cargo.toml` members; `plan_crate_split_v1.md` |
| C2 | The manifest declares hooks and queues (`FlightLaunchQueue`, `BlastIntentQueue`, `FlightKillQueue`) and footprint or power bounds. | Those are engine-internal combat request queues drained by their owners. A package is data: it can never declare or hook a system or queue. SEI-0 keeps package data out of the sim. Sim effects come only from catalog-level fields and tags that the engine validates and maps. | SEI-0 §2 and §6; AGENTS "one writer per domain" |
| C3 | `engine_mod_host` injects into the build menu and construction funnel hooks. | A package can add a **catalog row** and render data. Placement, cost and build still run through the single construction execute funnel. The build menu reads the catalog and does not accept injected entries. | `src/dev/construction_invariants.md` |
| C4 | Checksums use `blake3`/`sha256`. | Use SHA-256 through the existing `sha2` dependency. `blake3` is not a dependency and buys nothing at package sizes. | `Cargo.toml` |
| C5 | "Deterministic RON/JSON grammar snapshot." | The interchange files are JSON, written by Python. Any engine-derived cache is RON. Engine-owned serde assets prefer RON. | SEI-0 §2; AGENTS "Serialization" |
| C6 | "We already have the ability to make tickets from the engine." | The running game does not file tickets. Art requests are filed by agents and debuggers through the MCP CLI. A player-to-player request in a match is **new** work. | `plan_street_lamps_art_requests_v1.md` |
| C7 | The package streams across the dedicated server and all clients. | **Missing.** The repo has no networking, dedicated server or net crate. Multiplayer needs deterministic simulation first (PH plan), then a net-layer decision. Every multiplayer step is gated behind both. | grep: no `renet`/`lightyear`/server code; `plan_physics_scale_v1.md` §determinism |
| C8 | Payloads stay encrypted to non-privileged clients until authorised. | This doesn't fit the game. If a player sees an enemy unit built from someone else's blueprint, their client must render it. In lockstep, every client must also simulate its stats. Sim-relevant data and visible geometry therefore reach every client in the clear. What can be gated is the **right to build** and the **source**: grammar and `.blend` files, which never ship. Integrity comes from hashes plus server-held grants. Encryption only matters for unreleased content, so it moves to the last phase or drops. | reasoning; see §5 Q4 |
| C9 | Unpackaged engine caches "can be derived on arrival." | Only if the bake is deterministic, which the vehicle grammar requires (U-1) but the Blender GLB path does not guarantee. A package must carry either the grammar spec **or** the validated GLB plus sockets, never both. | `plan_3d_units_v1.md`; MCP production rules |
| C10 | Match saves store manifests, checksums and grants. | Saves are a `SaveWorldManifest` bundle with RON overlays. Add one overlay (`overlays/studio_packages.ron`: package id, revision, SHA-256, grants) rather than a new save format. On a missing or mismatched package, render falls back to engine geometry. Sim fields come from the saved catalog snapshot. | `src/io/save/` |
| C11 | A separate market with tariffs at exchange points. | Tariffs are the `Licensed { price_mul }` term of a transfer permission in faction relations. Exchange points don't exist. The nearest owners are logistics orders and the `TransferGate`. A blueprint becomes a **transfer class**. | `plan_faction_relations_v1.md` §1 |
| C12 | A central headless server queue for AI orders. | AI factions already run headless inside the sim (`src/ai/faction/`). They choose from the existing catalog and never author packages. An AI "fulfilling" a request means an AI faction building or shipping a catalog item under a transfer permission. | `src/ai/faction/` |
| C13 | "Systems should visually drift toward entropy unless stabilised." | The adopted wording: pressure comes from simulated delays, queues, damage and recovery. There is no hidden timer or invented entropy score. | [Control versus entropy](../../src/dev/plan_program_sequence_v1.md#control-versus-entropy) |
| C14 | "Recon: knock out radars and disable jammers." | Radars exist (`combat/air_defense/`). **Jammers are not simulated.** They appear only in presentation proposals. The SEAD loop needs a jammer state before it can be shown. | grep `jammer` in `src/**/*.rs`: none |
| C15 | Studio packages cover units, buildings and blueprints. | `studio_package` covers **buildings** only. Units come from the vehicle grammar (#44: U-1 voxel, U-6 Blender `module_vehicle`). Unit packages wait for U-1 and U-6. | `plan_3d_units_v1.md` |

## 4. Corrected layering

| Layer | Contents | Where | Leaves the machine? |
|:---|:---|:---|:---|
| **Draft** | Grammar specs, `.blend` sources, unbaked graphs, notes, history, seeds, unverified variants | Studio workspace and staging (local) | Never |
| **Package** | Manifest (id, revision, parent hash, SHA-256, author, rights bits), validated GLB plus socket table **or** grammar spec, optional 2D sheets, catalog fields and tags | `assets/buildings/studio/<catalog_id>/` today; package store later | Yes, when shared |
| **Catalog row** | Footprint, power demand, workers, cost, tags as multipliers | Building catalog, validated by the engine | The engine owns it and the sim reads it |
| **Grant** | Who may build, fork or trade this revision | Save overlay; server-held in multiplayer | Yes (server-authoritative) |

The flow runs one way: **Studio → package → engine validation (off-screen) → catalog row → build menu → construction funnel → dump → Studio *Test in game***.

Rights stay separate:
- `use`: may build it.
- `source`: may fork the grammar.
- `trade`: may pass it on.

The simple pipeline ships with `use` only. `source` and `trade` come later without a format change.

## 5. Missing information (decisions needed)

| # | Question | Recommendation | Owner |
|:---|:---|:---|:---|
| Q1 | Who prices a player-authored building or unit? Cost and power must not be free choices. | The engine derives cost from footprint, storeys, bays and tags with a published formula. The Studio shows the derived cost before export. | economy (A) |
| Q2 | Does the public Command Studio need Blender? | Ship the grammar/voxel path first (no Blender). Blender stays an optional "advanced" lane, run as a separate process. Check the licence before bundling. | operator |
| Q3 | What may change while a package is live? | Revisions are immutable. Placed sites keep their revision. Upgrading a site is a player order through the funnel. | construction (A) |
| Q4 | What does a non-privileged client see? | The full runtime package (needed to render and simulate). Source files never ship. The grant only controls building and forking. | net (A, later) |
| Q5 | Moderation and limits on shared content? | Validate bounds (size, triangle and light budgets, footprint, storeys ≤ 12) off-screen. Reject with a reason. Production rules forbid AI-generated final art. | Studio + engine validation |
| Q6 | What happens to a save when its package is gone? | Render uses engine geometry. The sim reads the saved catalog snapshot. Show "package missing" on the info card. | save (B) |
| Q7 | How does a request reach an AI faction? | A request becomes a logistics order under the AI's transfer permission. AI factions never author packages. | faction AI (B) |
| Q8 | Lock model for co-editing? | Not needed until multiplayer. Single-player uses immutable revisions (Q3). Multiplayer gets a server lease per `(match, blueprint)` plus a revision counter. | net (later) |

## 6. Design review (AGENTS three questions)

- **Player agency.** The player decides what to author, whom to ask, what to accept and whom to share with. They can inspect a package's footprint, cost and tags before it enters the build menu. Automation never adds an item to the menu silently.
- **Room in the world.** Authored buildings take the same plots and frontage as catalog ones. Heights are capped at 12 storeys, and doors must face a street through the funnel. Trade moves goods along real borders and routes, so access rights shape where help can arrive.
- **Simulation readability.** Each package shows its state: received, validating, rejected with a reason, available. A placed authored building reads its power and load through lights and smoke like any other. A request shows asked → accepted → in production → delivered, with the cause when stalled.

**Play check.** Author a small workshop in the Studio and export it. Without restarting the game, the workshop appears in the build menu with its derived cost. Place it and power it, then save and reload. It keeps its revision and looks the same, and deleting the package falls back to engine geometry with a visible notice.

## 7. Gameplay notes carried to the plan

- **Multi-cadence feedback:** keep tick, seconds and minutes cues. Already tracked as [increasing feedback cycles](../../src/dev/plan_program_sequence_v1.md#increasing-feedback-cycles) and FB-1…5.
- **Saturation → recon → hunter → advance:** tracked as REV-FRONT. Simulated jamming is the missing piece (C14).
- **Animations that carry information:** factory smoke scales with output (FB-4). Package-authored emitters come from FB-5.
- **Diplomatic outsourcing:** an ally fills your order at its `price_mul`. "Enemy of my enemy" emerges from directed relations, not a special rule.
