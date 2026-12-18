# PLAN-ENGINE-STUDIO-PARITY-v1 — get the engine and the Studio ready for Command Studio

| Field | Value |
|:---|:---|
| **Id** | **PLAN-ENGINE-STUDIO-PARITY-v1** |
| **Status** | **ADOPTED** by operator 2026-12-17 (limits rule and crate track included) · PAR-NUM DONE 2026-12-18 UTC · PAR-0, PAR-PKG, PAR-READY OPEN in wave order · PAR-REV ADOPTED 2026-12-17 (pinned revisions, refit), split 2026-12-17 into PAR-REVDIR (wave 4), PAR-PIN (A, wave 6, ADOPTED 2026-12-17: split simulation profile), CSP-SAVE-REV (wave 9), PAR-REVDRAW (wave 13) so revisions do not wait for PAR-PKG · PAR-SCHEMA ADOPTED 2026-12-17 · PAR-CRATE awaits its Track A decision and CS-0 |
| **Gate for** | [PLAN-COMMAND-STUDIO-v1](plan_command_studio_v1.md): every CSP build card depends on **PAR-READY** |
| **Builds on** | [Studio ingest](plan_studio_engine_ingest_v1.md) (SEI-*, top priority) — this plan does not duplicate SEI cards |
| **Board** | PAR-* cards in waves 4–15 (moved earlier 2026-12-17 by operator: PAR-0, CS-0 wave 5; PAR-SCHEMA, PAR-CRATE wave 7; PAR-NUM 10; PAR-PKG 14; PAR-READY 15); PAR-REV in [wave 29](coder_todos_v1.md#wave-29) |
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
| **PAR-0** Loop and capability map | C, read-only | 5 | None | One table in this plan: each Studio-authored field → export key → engine reader → dump row → status (Reads / Partly / Not in engine). Each path gets its writer and direction, with any reverse flow marked for removal. |
| **PAR-SCHEMA** One package schema and limits | A | 7 | None | **Adopted 2026-12-17.** `tools/mcp/schemas/artist_bays_v1.schema.json`, one limits file `assets/configs/buildings/studio_package_limits_v1.json` enforced only by the package crate, stable verdict ids, unknown versions rejected. See [PAR-SCHEMA decision](#par-schema-decision-adopted-by-operator-2026-12-17). |
| **PAR-REV** Revisions and content hash | A | 29 | None | Decision: on-disk revision layout under `assets/buildings/studio/<catalog_id>/`, SHA-256 via `sha2` over the package files, `revision` and `parent_sha256` in a manifest. Promote writes a new revision instead of refusing. No machine paths. Absorbs the former CSP-HASH. |
| **PAR-NUM** Shared numbers fixture | C | 10 | None | One golden fixture of tag shares → engine numbers, tested by Rust (`building_definitions::`) and Python (Studio promote tags). The Studio displays the resulting power demand, workers and buffer. |
| **PAR-CRATE** Studio seam crate boundary | A | 7 | CS-0 | Decision: inventory of the 31 files, the `studio_package` leaf crate contents and dependencies, the check binary interface the Studio calls, shim strategy, and which back-edges go to CS-3. |
| **PAR-REVDIR** Load revision folders | B | 4 | SEI-1 | Split from PAR-PKG. `refresh_packages` reads `rev_<n>/`, verifies the manifest SHA-256 (existing `sha2`), reads `revisions.json` status, adds `get_revision` with the withdrawn fallback; a flat folder is legacy revision 1. Two revisions report both hashes. |
| **PAR-PIN** Pinned simulation inputs | A | 6 | None | **Adopted 2026-12-17:** each revision is split into looks and a hashed simulation profile; one derived definition per distinct profile (`<definition_id>-p<k>`), computed from the current role row plus the profile's inputs. See [PAR-PIN decision](#par-pin-decision-adopted-by-operator-2026-12-17). |
| **PAR-REVDRAW** Draw the pinned revision | B | 13 | PAR-REVDIR, CSP-SAVE-REV | Each placed site draws its pinned revision; a withdrawn one draws the nearest working art (rule 7). |
| **PAR-PKG** Build the package leaf crate | B | 14 | PAR-CRATE, PAR-SCHEMA | `crates/studio_package/` holds DTOs, limits, verdicts, manifest and hash (moving PAR-REVDIR's hash code behind a shim). Render, construction and the catalog read it. `studio_promote.py` calls `studio_package_check`. The limits fixture passes in Rust and Python. |
| **PAR-READY** Readiness gate | C, read-only | 15 | PAR-0, PAR-NUM, PAR-PKG | One Studio comparison round on `--test studio`: every SEI feature row reads **Reads**, no **Problem** rows. The PAR-0 map has no Partly or Not-in-engine row unless a card owns it. Record the run ID. |

## PAR-SCHEMA decision (adopted by operator, 2026-12-17)

Adopted as recommended. Scope: the package layout file (`building_bays.json`) and the limits. Revision folders, `manifest.json`, `revisions.json`, the hash recipe and `sim_profile.json` are already fixed by PAR-REV and PAR-PIN.

1. **Schema file.** `tools/mcp/schemas/artist_bays_v1.schema.json` (JSON Schema, beside the other Studio schemas) describes `building_bays.json`. The version field is the existing top-level `"schema": "artist_bays_v1"`. A future incompatible change is a new file and a new value (`artist_bays_v2`); additive optional fields stay in v1.
2. **Limits file.** One file, `assets/configs/buildings/studio_package_limits_v1.json`: storeys (12), light pool (24), spot slots (4, of which 2 shadowed), mask rules, footprint bounds and the accepted schema versions. JSON, not RON, because the Studio also reads it to *show* the caps; only the package crate (PAR-PKG) *enforces* it. Cost bounds join it later (CSP-PRICE).
3. **Owner.** The `studio_package` crate loads and enforces the limits. The Studio calls its `studio_package_check` binary for verdicts instead of re-implementing checks (limits rule 3); it may read the file only for display.
4. **Verdicts.** Each failure has one stable id and one reason sentence, for example `limit.storeys`, `limit.light_pool`, `limit.spot_slots`, `limit.masks`, `limit.footprint`, `schema.version`. Every surface shows the same id and reason (limits rule 2).
5. **Unknown version.** A package whose `schema` is not listed in the limits file is rejected with `schema.version` and the value it found; it never loads by "whatever parses".
6. **Until PAR-PKG lands,** today's literals in `studio_package.rs` and the Python export checks stay; PAR-PKG moves them into the limits file in one change. A limit literal left outside the file afterwards is a parity bug (limits rule 4).

**Invariant.** One limits file; one enforcing validator; one verdict id and reason per failure on every surface.

**Failure behaviour.** A rejected package is logged once with its verdict, the building draws engine geometry, and the `studio_package` dump lists the verdict; the Studio shows the same verdict on export and on *Test in game*.

**Verification.** In PAR-PKG: the crate loads one valid package and rejects one with `schema: "artist_bays_v9"` (`schema.version`) and one over the light pool (`limit.light_pool`); the Python test runs the same fixture through `studio_package_check`. Play check: the [limits play check](#rule-limits-bubble-up-together).

## PAR-REV decision (adopted by operator, 2026-12-17)

**Options weighed.** (A) placed buildings keep the revision they were built with; (B) every placed building redraws with the newest revision on load; (C) looks-only revisions follow the newest while sim-relevant ones pin; (D) a player toggle. B was refused: a revision carries use tags (power, workers, storage), doors and frontage (road access) and, with PK, equipment layout (truck lanes, flare ring), so following the newest would change simulation state on load with no cause the player can see, and would break lockstep later. C needs separate simulation and look hashes and stays a later extension once PAR-SCHEMA splits them. D pushes a technical choice onto players.

**Decision: A, pinned revisions with a player refit.**
1. **Layout.** `assets/buildings/studio/<definition_id>/rev_<n>/` (the definition id is the catalog id for a role row and `<role>.<variant>` for a LIB-0 variant) plus a `manifest.json` per revision: `package_id`, `revision`, `sha256`, `parent_sha256`, `author`, rights `{use, source, trade}`. SHA-256 through the existing `sha2` dependency, over every package file in a fixed order. No machine paths.
2. **Immutable.** Promote writes `rev_<n+1>` and never edits an existing revision. It no longer refuses an existing folder.
3. **Pinned.** A placed site records its revision and hash (CSP-SAVE overlay) and keeps drawing and simulating that revision after save and load. New placements use the newest revision.
4. **Refit.** A player (or AI faction) can order a placed site to the newest revision of its variant, or to a sibling variant of the same role with identical footprint cells (a restyle). The order goes through the construction funnel as a works order in the style of `site_upgrade.rs` (bill, delivery, completion), and the info card shows what changes (looks, power, workers, doors) before the player commits. Issued as CAT-9.
5. **Publish choice.** Publishing asks the artist: *new revision* of an existing variant (same footprint; it replaces the variant in the build menu for new placements), *new variant* (a sibling card under the same role; the old one stays), or *new variant that replaces* (the old variant is marked `retired` with `replaced_by`, leaves the menu, keeps working where placed, and offers a refit to its successor). A changed footprint allows only the two *new variant* choices (CAT-0 rule 4).
6. **Pruning.** A revision stays on disk while any save or placed site draws its files; CSP-SAVE owns pruning.
7. **Withdraw broken art.** The artist can mark a revision `withdrawn` with a reason (broken mesh, bad masks, wrong scale); it is for broken art, not taste. A placed site on a withdrawn revision **draws** the nearest working revision of the same variant (newest earlier one first, else the newest), which always fits because a variant's footprint never changes. Its **simulation stays pinned**: power, workers, storage and doors still come from the saved revision and catalog snapshot, so load changes nothing in play. The info card says "art updated: revision n withdrawn (reason)". A withdrawn revision is never offered for placement or refit. Once no save draws its files, pruning may delete them; its manifest stays so old saves can still name it.
8. **Recall faulty simulation data.** For a fault in what a revision does, not how it looks (a door against a wall or off the road, a missing required unit, a wrong or forgotten use tag), the artist marks the revision `recalled` with a reason and names a **fix revision** of the same variant. On load, placed sites on a recalled revision move fully to the fix, art and simulation, at no cost. A one-time load notice lists what changed by variant (for example "12 workshops: primary door moved, +8 kW"), each building's card notes it, and the save records that the recall was applied. Recall is for faults only; balance or taste changes go through a normal revision and a paid refit. It never crosses variants, so the footprint always fits. A recalled revision is never offered for placement or refit.

**Invariant.** Loading a save never changes a placed building's simulation inputs; only a refit order does, and it is visible and paid for. Withdrawal changes only what is drawn, and says so on the card. Recall (rule 8) is the one exception to this invariant: it is always named in the load notice, on the card and in the save. Saves stay historical: what was built, when, what it did, and which fixes were applied.

**Failure behaviour.** A save naming a missing revision draws the newest revision of the same variant if its footprint matches, else the base role with its recorded cells (LIB-0); either way it is logged once and flagged on the info card. A revision whose files do not match its `sha256` is skipped with a reason and engine geometry draws.

**Verification.** Rust: two revisions of one variant load side by side, a placed site keeps revision 1 after save and load, a new placement uses revision 2, a refit moves the site to revision 2. Rust: a site on a withdrawn revision draws the nearest working revision and keeps its pinned power and workers. Play check: place a workshop at revision 1, publish revision 2 with a Utility room, reload: the placed workshop keeps revision 1's power and look and its card offers a refit; after the refit its power changes by the amount the card showed. Withdraw revision 1 and reload a second workshop still on it: it draws revision 2's art, keeps revision 1's power, and its card names the withdrawal. Recall revision 2 with fix revision 3 (door moved): on load the workshop uses revision 3's door and power, the load notice lists it, and a save after that load keeps revision 3.

**Implementation notes (2026-12-17, no new decision).** Revision folders are immutable (rule 2), so `withdrawn` and `recalled` live in a variant-level `assets/buildings/studio/<definition_id>/revisions.json` written only by promote (CAT-4): `revision`, `sha256`, `status`, `reason`, `fix_revision`, `published_at`. The hash is SHA-256 over every file in `rev_<n>/` except `manifest.json`, sorted by `/`-separated relative path, each fed as the path bytes, one 0 byte, then the file bytes; CAT-4 and PAR-REVDIR share it and PAR-PKG moves it into the crate unchanged. A flat package folder from before revisions loads as revision 1 and becomes `rev_1/` on its next publish. Where a pinned revision's simulation numbers live is the [PAR-PIN decision](#par-pin-decision-adopted-by-operator-2026-12-17).

## PAR-PIN decision (adopted by operator, 2026-12-17)

**Gap.** PAR-REV rule 3 pins a placed site's simulation to its revision, but promote writes use tags into the shared role row, so a new revision would change every placed site's power on load.

**Options weighed.** (a) one derived definition per revision: works, but every art-only iteration adds a definition and copies finished numbers, so later role balance patches never reach old revisions. (b) a per-site snapshot of numbers in the save: two sources of truth, saves carry opaque numbers, refit and recall rewrite numbers. (c) leave tags on the role row: breaks rule 3. **(d) split each revision into looks and a simulation profile** was adopted: about the same work as (a) now, far fewer definitions, balance patches still flow, and it already has a place for PK-7 units, Command Studio packages and multiplayer checks.

**Decision: (d), split simulation profile.**
1. **Profile file.** Promote writes `rev_<n>/sim_profile.json` (`schema: "sim_profile_v1"`): the revision's simulation **inputs**, not results: use-tag shares (`utility`, `workshop`, `storage`, `reinforced`), the frontage (doors and primary door, today's `frontage.json` content) and, once PK-7 is signed, installed optional units. Canonical JSON (sorted keys, no insignificant whitespace), so equal content gives equal bytes.
2. **Profile identity.** `profile_sha256` is SHA-256 over the canonical file. Publish reuses an existing profile when the hash matches; otherwise the variant gets the next profile number `p<k>`. `revisions.json` rows gain `profile` and `profile_sha256`. Ten art-only revisions keep one profile.
3. **One definition per distinct profile.** Construction registers `<definition_id>-p<k>` per non-pruned profile (LIB-0 derived-definition pattern): the **current** role row, plus the variant's footprint (LIB-1), plus the profile inputs folded through the existing `studio_*` functions. A role balance patch reaches every profile; the artist-made differences stay pinned. Menus, the AI and new placements resolve the bare id to the newest `published` revision and its profile.
4. **Looks pin on the render side.** A placed site saves its package revision beside its definition id (`package_revision`, serde default). The definition id pins the simulation; the revision pins the look.
5. **Promote stops writing `studio_tags` into the role row** for variants. Role rows that already carry `studio_tags` from earlier promotes keep them; for those, the existing flat package is profile `p1`.
6. **Legacy saves.** A bare id loads as profile `p1` and package revision 1.
7. **Rules 4, 7, 8 under (d).** Refit to a revision with the **same profile** is a look update: free and immediate, no works. Refit to a **different profile** is the paid works order (CAT-9). Withdraw changes looks only. Recall remaps both the profile id and the revision to the fix.
8. **Later, no redesign.** A render-side looks policy (`Pinned` default, later `FollowNewestSameProfile`) can let looks-only revisions follow the newest automatically: the parked option C of PAR-REV. Multiplayer compares `profile_sha256`.

**Invariant.** A placed site's simulation inputs are exactly its role row plus its pinned profile; nothing else in a package reaches the simulation.

**Failure behaviour.** A revision whose `sim_profile.json` is missing or fails its hash is not published (promote) or is skipped with a reason (engine); a site naming a missing profile loads on the newest profile of its variant if the footprint matches, else the base role with its recorded cells, logged once and flagged on the card.

**Verification.** Rust: two revisions with the same profile register one definition; two with different tags register two with different power; a site saved on `p1` keeps `p1`'s power after `p2` is published; a role row power change reaches both profiles; a bare legacy id loads as `p1`. Python: publish dedupes equal profiles and writes canonical bytes. Play check: the [refit play check](plan_building_catalog_v1.md#design-review), plus an art-only revision that the card offers as a free look update.

**Issued into:** CAT-4 (profile file, dedupe, stop role-row write), CSP-SAVE-REV (profile definitions, `package_revision`, recall remap), CAT-9 (free look update vs paid refit), PAR-REVDRAW (draw by `package_revision`).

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
