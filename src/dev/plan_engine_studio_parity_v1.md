# PLAN-ENGINE-STUDIO-PARITY-v1 — get the engine and the Studio ready for Command Studio

| Field | Value |
|:---|:---|
| **Id** | **PLAN-ENGINE-STUDIO-PARITY-v1** |
| **Status** | **ADOPTED** by operator 2026-12-17 (limits rule and crate track included) · PAR-0, PAR-NUM, PAR-PKG, PAR-READY OPEN in wave order · PAR-SCHEMA, PAR-REV, PAR-CRATE await their Track A decisions (PAR-CRATE also CS-0) |
| **Gate for** | [PLAN-COMMAND-STUDIO-v1](plan_command_studio_v1.md): every CSP build card depends on **PAR-READY** |
| **Builds on** | [Studio ingest](plan_studio_engine_ingest_v1.md) (SEI-*, top priority) — this plan does not duplicate SEI cards |
| **Board** | [Waves 29–31](coder_todos_v1.md#wave-29) · PAR-* cards |
| **Crates** | Pilot leaf crate for [crate split](plan_crate_split_v1.md) (PAR-CRATE, PAR-PKG) |
| **Keywords** | [keyword index](keyword_index_v1.md#engine--studio-parity) |

## Product stance (operator)

Before players get a Command Studio, the in-house Studio and the engine must agree on what was authored, which limits apply, which numbers result and which revision is in play. Today they agree feature by feature through SEI, but the agreement lives in three places: the Studio capability table, the `studio_package` dump and the Rust loader. Parity means one source for each of those, checked by tests, so a live package (CSP-LIVE) cannot ship a feature only one side understands.

## Where parity breaks today (2026-12-17 trace)

| Gap | Evidence | Closed by |
|:---|:---|:---|
| Studio ↔ engine paths are spread across promote, *Test in game*, dumps, art requests and previews with no single map | `studio_promote.py`, `game_test.py`, `art_request.py`, `studio_package.rs`, `exhaust.rs` | PAR-0 |
| Limits are written twice: 12 storeys, 24-light pool with 4 spot slots, mask rules (Rust `StudioPackage::load`, Python export checks) | SEI-0 §3 and §5; `studio_package.rs` → `fn load(` | PAR-SCHEMA |
| `artist_bays_v1` has no schema file or version check on the engine side; an unknown version silently uses whatever parses | `study_plan.py`, `studio_promote.py` | PAR-SCHEMA |
| Promotion refuses an existing destination, so a row cannot get a second revision | `studio_promote.py:173` | PAR-REV |
| No content hash links the promoted package, the catalog row and a save | SEI-0 §2 (no catalog key by design) | PAR-REV |
| Tag numbers (power, workers, storage) are computed in Rust; the Studio shows shares, not the resulting numbers | `building_definitions.rs` → `studio_power_consumption`, `studio_workers_required`, `studio_output_buffer_cap` | PAR-NUM |
| Package data is parsed three ways: render reads `building_bays.json` as untyped JSON, construction has private `frontage.json` DTOs, the catalog applies tag shares, and Python repeats the limits | `studio_package.rs`, `construction/studio_entrance.rs` (`Frontage`), `building_definitions.rs`, `studio_promote.py` | PAR-CRATE, PAR-PKG |
| Studio code crosses 31 source files across construction, render, scenario, strategic, systems, engine and gui with no boundary | grep `studio` in `src/**/*.rs` (2026-12-17) | PAR-CRATE |
| SEI cards in code wait on one Studio comparison round | [ingest status](plan_studio_engine_ingest_v1.md#priority-todo) | PAR-READY (verifies, never re-implements) |
| No live link: the game reads packages once per catalog revision at load | `refresh_packages` | Out of scope here → CSP-LIVE |

## Rule: limits bubble up together

A limit is defined **once** and every layer above it reports the same thing. No layer keeps its own number or its own wording.

1. **One source.** Storeys, light pool and spot slots, masks, footprint, schema version and later cost bounds live in one limits file, loaded only by the package crate (PAR-PKG).
2. **Same verdict upward.** A limit hit carries one id and reason from the validator through every surface: package validator → Studio export and *Test in game* → engine `studio_package` dump → build-menu state (CSP-MENU) → player info card. Each layer may add context, never a different threshold or message.
3. **Change together.** Raising a limit is one change that moves the engine and the Studio at once. The Studio asks the engine's validator (a small check binary from the package crate) instead of re-implementing it.
4. **Tested together.** One fixture holds the limit cases. The Rust test and the Python test both run it. A limit literal found outside the limits file is a parity bug.

**Play check:** raise the storey cap in the limits file only. The Studio export, the dump and the build menu all accept the taller package with no other edit. Lower it again and all three reject it with the same reason.

## Crate reorganization along the way

Parity work touches every place where the Studio and the engine meet, so use it to give that seam a proper crate boundary. Follow the [crate split](plan_crate_split_v1.md) direction (core → sim → client, one way down) and its rules. Each step lands green on its own, with `pub use` shims so call sites move gradually. Large moves still wait for CS-0 measurement.

| Step | What moves | Where | Why now |
|:---|:---|:---|:---|
| Inventory (PAR-CRATE) | Classify the 31 Studio-touching files: pure package data, sim reader, presentation reader, harness | Decision record | Feeds the CS-1 leaf-type list with real evidence |
| Package leaf (PAR-PKG) | Package DTOs (`artist_bays_v1`, frontage, outlets, yard), limits, validation verdicts, manifest, SHA-256, rights | `crates/studio_package/` (serde, serde_json, ron, sha2; **no Bevy**) plus a `studio_package_check` binary | Removes the three parsers and the Python limit copy; first leaf crate proves workspace, `heavy.ps1`, tests and CI before CS-1 |
| Sim readers | Construction frontage and catalog tags read the crate's typed DTOs | stays in `construction/` → `engine_sim` later | No sim → render edge for package data |
| Presentation readers | `StudioPackageBook`, facade, lights, exhaust read the same DTOs | stays in `render/pixel_world/` → `engine_client` later | Render keeps only drawing |
| Harness | Studio plot and `--test studio` | `scenario/`, `engine/test_harness.rs` | Unchanged until CS-6 |

Not in this plan: moving `construction`, `render` or `gui` wholesale (CS-3…CS-5). If the inventory finds a sim → presentation back-edge on the Studio seam, it goes to CS-3 as a named item.

## Slices

| Slice | Track | Wave | Depends on | What done looks like |
|:---|:---|:---|:---|:---|
| **PAR-0** Loop and capability map | C, read-only | 29 | None | One table in this plan: each Studio-authored field → export key → engine reader → dump row → status (Reads / Partly / Not in engine). Each path gets its writer and direction, with any reverse flow marked for removal. |
| **PAR-SCHEMA** One package schema and limits | A | 29 | None | Decision: versioned `artist_bays_v1` JSON schema under `tools/mcp/schemas/` and one limits file both sides read (storeys, lights, spot slots, masks, footprint). The engine validates, the Studio shows the engine verdict, and an unknown version is rejected with a reason. |
| **PAR-REV** Revisions and content hash | A | 29 | None | Decision: on-disk revision layout under `assets/buildings/studio/<catalog_id>/`, SHA-256 via `sha2` over the package files, `revision` and `parent_sha256` in a manifest. Promote writes a new revision instead of refusing. No machine paths. Absorbs the former CSP-HASH. |
| **PAR-NUM** Shared numbers fixture | C | 29 | None | One golden fixture of tag shares → engine numbers, tested by Rust (`building_definitions::`) and Python (Studio promote tags). The Studio displays the resulting power demand, workers and buffer. |
| **PAR-CRATE** Studio seam crate boundary | A | 29 | CS-0 | Decision: inventory of the 31 files, the `studio_package` leaf crate contents and dependencies, the check binary interface the Studio calls, shim strategy, and which back-edges go to CS-3. |
| **PAR-PKG** Build the package leaf crate | B | 30 | PAR-CRATE, PAR-SCHEMA, PAR-REV | `crates/studio_package/` holds DTOs, limits, verdicts, manifest and hash. Render, construction and the catalog read it. `studio_promote.py` calls `studio_package_check`. The limits fixture passes in Rust and Python. |
| **PAR-READY** Readiness gate | C, read-only | 31 | PAR-0, PAR-NUM, PAR-PKG | One Studio comparison round on `--test studio`: every SEI feature row reads **Reads**, no **Problem** rows. The PAR-0 map has no Partly or Not-in-engine row unless a card owns it. Record the run ID. |

## Design review

- **Player agency:** artists see the engine's verdict and numbers before export, so choices are made on real consequences.
- **Room in the world:** limits (height, footprint, doors) are the same in both tools, so authored buildings fit the plots and frontage the game allows.
- **Simulation readability:** one capability map tells artists, agents and players what an authored feature does in play.

**Play check (whole plan):** promote two revisions of one workshop. The second has a Utility room. *Test in game* shows both hashes, and the Studio's power number matches the engine dump.

## Risks

- **Second validator drift** if the Studio keeps its own copies of limits after PAR-SCHEMA.
- **Revision churn in `assets/`:** keep old revisions only while a save references them (CSP-SAVE decides pruning).
- **Crate churn:** a crate move mixed with a behaviour change is hard to review. PAR-PKG moves code and shims first, then switches readers in separate commits.
- **Running ahead of the crate split:** PAR-CRATE depends on CS-0 and only creates the leaf. Every other crate stays with CS-1…CS-7.
- **Duplicating SEI:** PAR-READY verifies SEI output; fixes go back to the owning SEI card.
