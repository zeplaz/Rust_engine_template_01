# PLAN-BUILDING-CATALOG-v1 · What a building catalog is, in the Studio and in the game

**Status:** CAT-0 ADOPTED 2026-12-17; B/C slices open · **Owner:** construction (`construction/building_definitions.rs`, roles and the library snapshot), Studio tools (`tools/mcp/art_pipeline_suite/`, `rust_engine_mcp/`), build UI (`gui/hud/sim_build_picker_*`) · **Extends:** [LIB-0](plan_studio_process_kits_v1.md#lib-0-decision-adopted-by-operator-2026-12-17) (adopted, unchanged here), [SEI-0](plan_studio_engine_ingest_v1.md#sei-0-decision-adopted-by-operator-2026-12-17), [PAR-REV](plan_engine_studio_parity_v1.md#slices) · **Board:** CAT-*

## Why this plan

The catalog has value: one registry already feeds placement, cost, power, workers, supply chains, the AI and the Studio's *Game buildings* page. The trouble is explanation. Today the word "catalog" names six different things, "library" names four, and "variant" names four. Nobody can say in one sentence where a new building goes, how it reaches a menu, or what happens when an artist changes it. This plan fixes the vocabulary first, then the path from Studio design to the player's build menu and back.

LIB-0 already decided the hard engine part (a variant is a derived definition with `base_catalog_id`, a taxonomy file, one `BuildingLibrary` snapshot). This plan places LIB-0 inside a whole lifecycle and fills the gaps around it: menu hygiene, revisions, lineage, Studio browsing, new roles and player-made variants.

## Where it stands (2026-12-17 trace)

### Engine

| Finding | Evidence |
|---|---|
| One real registry, four id spaces merged into one map: JSON stem, `builtin:`, `mock:`, `pilot:` | `BuildingDefinitionRegistry` `building_definitions.rs:222`; `load_building_definitions_from_dir` :676 |
| Menu placement is **guessed** from names, flags and size; no row declares its category | `infer_archetype` :343, `infer_family` :383 |
| Five overlapping classifications | `BuildingFamily`, `SiteArchetype`, `BuildingArchetypeId`, `BuildingType` (`s_flagz.rs`), `BuildPickerCategory`/`ToolContext` |
| Two menus with different category sets over the same registry | sim picker `sim_build_picker_sheet.rs:20`; editor toolbox `build_toolbox.rs:121` |
| `infer_family` never returns Logistics, Extraction, Fuel, Research, Agriculture or Rail, so the Logistics section is always empty and warehouses land in Industry | `infer_family` |
| SAM and radar rows land in Industry → Other; Defense lists only hardcoded `DefenseKind` | `utility_role` not parsed; `placement_preview.rs:26` |
| The "Shapes" slot is titled Ecology but lists Commercial and Logistics | `PICKER_TITLE_SHAPES` |
| QA and draft rows reach players: `pilot:*` in Industry, `new_building.json`, `concrete_production_plant_copy.json` | Industrial filter skips only `builtin:`/`mock:` |
| Research does not gate menus or the AI's choice of building; it only blocks activation | `bridge.rs:99`; `ai/faction/economy.rs:61` `catalog_rows` |
| One footprint per row; size variants are separate rows by naming convention (`dam_X_hydro_v1`, `_geopolymer`) | `site_upgrade.rs:116` |
| Loaded but unused: `BuildingSetManifest` (archived by CAT-8), `PaletteCatalogRegistry` outside `procedural/` (kept for FEAT-9), `_building_types_index.json` (kept, asset_tools only) | [MOVED_LOG](../../docs/archive/2026-12-17-catalog-cleanup/MOVED_LOG.json) |

### Studio

| Finding | Evidence |
|---|---|
| The *Library* page is a flat "Your designs" list: no search, filter, category or thumbnail | `design_lab.py:1371` |
| A design's link to the game is a soft `Study.catalog_id`, often `new_building` | `design_study.py:30` |
| Design folders and exports use random suffixes, not content hashes; exports carry no revision and no back-pointer to the design | `studio_projects.py:16`, `design_study.stage()` :755 |
| *Save copy* and *Copy into a new design* fork, but record no `forked_from` | `design_lab.py:1571`, `:1680` |
| Promote is CLI-only, requires an existing catalog row, writes one package per row and refuses an existing folder, so a building can be reskinned once and never revised | `studio_promote.py install` :133 |
| Promote writes `studio_tags` back into the catalog row; the engine gets no design name, export id, hash or revision | `CATALOG_TAG_KEYS` :68 |
| No Studio screen says where a building will appear in the game menu | LIB-3 unbuilt |

## The vocabulary (one word per thing)

| Word | What it is | Owner | Key | Where it lives |
|---|---|---|---|---|
| **Role** (was "catalog row") | What a building *does*: inputs, outputs, power, workers, supply chain step, research needed, category placement. No looks, no footprint beyond a fallback | construction + economy | `role_id` = today's catalog id (`industrial_fuel_refinery`) | `assets/configs/buildings/<role_id>.json` |
| **Design** | An artist's editable working file in the Studio. Never read by the game | Studio | `design_id` (folder) | `assets/staging/artist_studio/Building/<slug>-<id>/project.json` |
| **Export** | A frozen snapshot of a design, ready to publish | Studio | content hash | `…/exports/study_<seed>_<hash>/` |
| **Variant** | A published design that fulfils one role: footprint, height, layout, doors, equipment, looks. Many variants per role | promote tool writes; construction reads | `variant_id` = `<role_id>.<name>` (LIB-0) | `assets/buildings/studio/<variant_id>/library.json` + package |
| **Building Library** | The player-facing index: taxonomy → roles → variants, with cost, power, workers, outputs, thumbnail, locked reason | construction publishes one snapshot | — | `BuildingLibrary` resource (LIB-0); taxonomy `assets/configs/buildings/library_taxonomy.ron` |
| **Parts** (was "module library", APS "Catalog" panel) | GLB pieces: walls, roofs, doors, props | MCP art lane | `module_id` | `_module_index.ron` |
| **Kit** | Equipment pieces and the recipe a role needs (PK-0) | Studio tools | `piece_id`, recipe per role | `process_kits/*.ron` |
| **Simulation profile** | The part of a published revision the simulation reads: use-tag shares, doors and frontage, later optional units. Hashed; art-only revisions share one profile | promote writes; construction reads | `<variant_id>-p<k>`, `profile_sha256` | `rev_<n>/sim_profile.json` ([PAR-PIN](plan_engine_studio_parity_v1.md#par-pin-decision-adopted-by-operator-2026-12-17)) |
| **Style pack** | A coherent look family (palette, materials) a variant declares | art lane | `style_pack_id` | palettes, `_palette_catalog_index.ron` |
| **Tile state** (was "variant" in `VariantCatalog`) | Condition of a drawn tile: clean, burning, under construction | render | state key | `_variant_catalog.ron` |

Rules for words:

- "Catalog" survives only as the name of the whole system (this plan) and in code names that are too costly to rename. New UI copy, docs and tickets say **role**, **variant**, **library**, **parts**.
- "Library" with no qualifier means the **Building Library** the player sees. The Studio's list of working files becomes **Designs**. The APS module browser becomes **Parts**.
- "Variant" means a building variant. Tile conditions are **states**; vegetation variants keep their own word inside ecology only.

## The lifecycle

```mermaid
flowchart LR
  subgraph Studio
    D[Design<br/>project.json] -->|Export| E[Export<br/>content hash]
    R0[Role row<br/>Game buildings page] -.links.-> D
  end
  E -->|Publish = promote<br/>revision n+1, lineage| V[Variant<br/>library.json + package]
  subgraph Engine
    RR[Role rows] --> REG[BuildingDefinitionRegistry<br/>role + derived variant defs]
    V --> REG
    TAX[library_taxonomy.ron] --> LIB[BuildingLibrary snapshot]
    REG --> LIB
    RES[Research, stock, space] --> LIB
    LIB --> MENU[Library window + rail]
    LIB --> AI[Faction AI picks role, then variant]
  end
  MENU -->|place| SITE[PlannedSite<br/>definition id + cells]
  MENU -.Open in Studio.-> D
```

1. **Role.** A role exists before any art. It declares its place in the taxonomy (`library_subcategory`) and its visibility. Its footprint is only the fallback for when it has no variant.
2. **Design.** The artist starts blank, from a role ("Copy into a new design"), or from another design ("Save copy"). The design records `role_id` and `forked_from`.
3. **Export.** An export is immutable and named by content hash, so two identical exports dedupe and a published variant can always name its exact source.
4. **Publish.** Publish is promote with a button. The artist chooses new revision, new variant, or new variant that replaces (see the revision rule). It writes the variant record and package, sets `revision` (1, 2, 3…) and records `design_id`, `export_hash` and `forked_from`. It never fails because the folder exists.
5. **Register.** Construction registers each variant as a derived definition (LIB-0) and publishes `BuildingLibrary` from role rows, variants, taxonomy and the player's state (research, stock, space).
6. **Menu.** The library window and the rail read only `BuildingLibrary`. The editor toolbox reads the same snapshot, with dev rows shown.
7. **Place.** The player places a variant. The site saves the definition id and its cells (already true).
8. **Back to Studio.** A dev build offers *Open in Studio* on a placed variant: the library record names its design. Players get this later through Command Studio (CAT-7).

### Revision rule

- A revision may change looks, doors, equipment and lights. Placed buildings keep the revision they were built with; new placements use the newest ([PAR-REV decision](plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17), option A).
- **Profiles.** Each revision splits into looks and a simulation profile. A placed building's definition id pins its profile (its numbers, from the current role row plus the profile); its saved revision pins its look. Art-only revisions share a profile ([PAR-PIN](plan_engine_studio_parity_v1.md#par-pin-decision-adopted-by-operator-2026-12-17)).
- **Refit** updates an old building: the player orders a placed site to the newest revision of its variant, or to a sibling variant of the same role with identical footprint cells. It is a works order through the construction funnel, and the info card shows what changes before the player commits (CAT-9).
- **Publish choice.** The artist picks *new revision* (same footprint; replaces the variant for new placements), *new variant* (a sibling card under the same role; the old one stays), or *new variant that replaces* (the old variant is `retired` with `replaced_by`: it leaves the menu, keeps working where placed, and offers a refit to its successor). A changed footprint allows only the two *new variant* choices.
- **Withdraw** removes broken art without rewriting history: a `withdrawn` revision is never placed or refitted again, and placed sites on it draw the nearest working revision of the same variant while their simulation stays pinned. The info card names the withdrawal ([PAR-REV](plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17) rule 7).
- **Recall** fixes faulty simulation data (a blocked door, a missing required unit, a wrong use tag): the artist names a fix revision of the same variant, and on load placed sites move to it fully and at no cost, with a load notice, a card note and a record in the save. It is for faults only and the one exception to pinned simulation ([PAR-REV](plan_engine_studio_parity_v1.md#par-rev-decision-adopted-by-operator-2026-12-17) rule 8).
- A revision may **not** change the footprint. A new footprint is a new variant id (`…refinery.cracking_6x5` → `…refinery.cracking_7x5`). That keeps every existing site, reservation and save valid without migration.
- A variant that is removed keeps the LIB-0 fallback: saves load as the base role with their recorded cells.

## Organising the menus

- **Category placement is declared, not guessed.** Each role row gets `library_subcategory` (LIB-0 rule 5). `infer_family` stays for simulation code that needs it, but no menu reads it. A one-off migration fills the field for every current row from today's inference and fixes the known misplacements: warehouses → Logistics, SAM and radar → Defense, extraction rows → Industry → Extraction.
- **Visibility is declared.** New row field `library_visibility: player | dev | hidden` (default `player`). `pilot:`, `mock:`, `builtin:` test forms, `new_building` and `*_copy` rows become `dev` or are deleted after review. The player menu shows only `player`; the editor toolbox shows `player` and `dev` with a dev badge.
- **One taxonomy, two views.** The rail slots map to taxonomy categories (`BuildPickerCategory` stays as rail slot → category, LIB-0 rule 6). The Shapes/Ecology slot is renamed to match what it lists, or its rows move to their real categories.
- **Roles group variants.** The card grid shows one card per variant. Variants of one role sit together under the role's name, so "Refinery" reads as one thing in three sizes, not three unrelated buildings.
- **Locked, not hidden.** A role whose research is missing shows as locked with the reason (LIB-0 snapshot field). The AI uses the same lock, so players and factions play by the same rules.
- **Player shortcuts.** Recent, pinned and search stay one click from the rail (LIB-0). Pins are player settings, not save data.

## How the Studio shows the library

- **Designs page** (today's *Library*): search, filter by role, category, style pack and status (draft, exported, published, out of date), thumbnails from the last export. Each row shows its role and, once published, its variant id and revision.
- **"Appears in game as"** on every design: *Industry → Refineries → Cracking refinery 6×5 · revision 3*, from the same `library_taxonomy.ron` the engine reads (LIB-3). A design whose role is `dev` or has no subcategory says so before publish.
- **Publish button** in *Review & export*: asks *new revision*, *new variant* or *new variant that replaces*, runs the same validators as the CLI, shows the revision or variant id it will write and how many placed buildings could refit, and refuses only real conflicts (footprint change under an existing variant id).
- **Lineage** on a design: forked from, published as, revisions. One line, detail on demand.
- **Roles page** (today's *Game buildings*): role rows with their subcategory, visibility and how many variants each has. A new role created here starts as `library_visibility: dev` and stays out of player menus until the construction and economy owners sign its numbers (CAT-6). The Studio can propose a role; it cannot ship one alone.

## Design review

- **Player agency.** Players compare variants of one role side by side (size, cost, outputs, units) before they place, and see why a locked role is locked. Trade-off: more variants mean more cards; grouping by role and filters keep the grid scannable. Artists keep agency too: revisions never break placed buildings, and forks record where they came from.
- **Room in the world.** Footprint belongs to the variant, so players choose how much ground a plant takes. A small topping refinery leaves room for the street, while a large complex closes it off on purpose. Trade-off: a footprint change needs a new variant id, which costs the artist one extra step but keeps every placed site's space unchanged.
- **Simulation readability.** The menu stops guessing. A building sits where its role says, cards state "same output as the base" until PK-7, and a locked card names its missing research. Trade-off: a declared field per row is more data to maintain; the CAT-2 check fails on a row with no subcategory.

**Refit play check:** place a workshop at revision 1, publish revision 2 with a Utility room, reload: the placed workshop keeps revision 1's power and look, its card offers a refit, and after the refit its power changes by the amount the card showed. Withdraw revision 1 and reload a second workshop still on it: it draws revision 2's art, keeps revision 1's power, and its card names the withdrawal. Recall revision 2 with fix revision 3 (door moved): on load the workshop uses revision 3's door and power, and the load notice lists it.

**Play check:** from the rail, open Logistics and find the rail warehouse, open Defense and find the SAM site, and confirm no `pilot:` or `_copy` row appears anywhere in the player menu. Publish the same refinery design twice: both revisions load, a new placement uses revision 2, and its footprint equals revision 1's.

## CAT-0 decision (adopted by operator, 2026-12-17)

1. **Vocabulary** as in the table above, applied to UI copy, docs and new tickets. Code renames only where cheap (labels, page titles); type names stay.
2. **`library_visibility`** on role rows: `player | dev | hidden`, default `player`. CAT-2 migrates current rows.
3. **Declared subcategory is required** for `player` rows (the LIB-0 optional field becomes required for them), with a validator. Inference becomes a migration aid only.
4. **Revision rule:** publish bumps `revision`; looks may change, footprint may not; a new footprint needs a new variant id. Folder layout and hashing stay with PAR-REV, which pins placed sites to their revision and adds refit (adopted 2026-12-17).
5. **Lineage fields** in `library.json`: `design_id`, `forked_from` and `published_at`, beside PAR-REV's `revision`, `sha256` and `parent_sha256` (the export hash is that `sha256`). No machine paths (CI `no_machine_paths.py`).
6. **Studio-proposed roles** start as `dev` and need construction and economy sign-off to become `player`.

**Invariant.** The role owns the process; the variant owns the space and the look; the taxonomy owns menu placement; `BuildingLibrary` is the only thing menus and the AI's building choice read. The Studio and the engine read the same taxonomy file.

**Failure behaviour.** A `player` row with no subcategory is listed under *Uncategorised* in dev builds and fails the validator in CI. A variant record whose revision goes backwards or whose footprint differs from the same id's previous revision is refused at publish. Everything else follows LIB-0 (skip, log once, base stays placeable).

**Issued:** CAT-1, CAT-2, CAT-3, CAT-4, CAT-5, CAT-6, CAT-7, CAT-8; CAT-9 from the PAR-REV decision.

## Slices

Waves are board waves ([board](coder_todos_v1.md#wave-directory)). Children of the adopted CAT-0, LIB-0 and PAR-REV decisions do not list those cards as dependencies (2026-12-17), so they show as ready as soon as their real blockers land.

| ID | Track | Wave | What | Depends on |
|---|---|---|---|---|
| **CAT-0** | A | 6 | Decide the vocabulary, visibility, required subcategory, revision and lineage rules above | LIB-0 (adopted) |
| **CAT-1** | C | — | **Done 2026-12-17.** Studio copy (*Designs*, *Roles*, *Parts*) and glossary. The rail remainder is RAIL-SHOPS: Shops and logistics get their own slot; Ecology keeps firebreak and future land tools (tree planting, earthworks) | CAT-0 |
| **CAT-2** | B | 7 | **In code 2026-12-17.** Menu hygiene: `library_visibility` and `library_subcategory` on every row; migrate from inference; Logistics, Extraction and Defense placement; drop or hide QA and copy rows; validator in `tools/validators/` | CAT-0, LIB-0 |
| **CAT-3** | B | 9 | Publish the `BuildingLibrary` snapshot (construction, beside the taxonomy loader; no card owned this writer before 2026-12-17), then point the editor toolbox, the sim picker (LIB-2's adapter) and `ai/faction/economy.rs` `catalog_rows` at it; research lock shown in menus and used by the AI | LIB-2, CAT-2 |
| **CAT-4** | B | 8 | Publish backend (Python): content-hash exports, `rev_<n>/` with manifest, `revisions.json` status, `revision` and lineage in `library.json`, the new revision / new variant / replaces choice, `retired` and `replaced_by`, withdraw, recall to a named fix, `forked_from` helper | LIB-3 |
| **CAT-5** | B | 13 | Studio *Designs* page: search, filters, thumbnails, status, *Appears in game as*, lineage line, plus the Publish button, *Withdraw*/*Recall* actions and fork buttons (moved from CAT-4) | CAT-4, LIB-3 |
| **CAT-6** | B | 8 | Roles page creates `dev` roles; no flip to `player` before CSP-PRICE is adopted (the CSP-PRICE dependency was dropped: a `dev` role never reaches players) | CAT-2 |
| **CAT-7** | A (later) | 33 | Player-made variants through Command Studio: user library folder, quarantine and validation before a variant enters `BuildingLibrary` | CAT-4, CSP-LIVE, CSP-RIGHTS |
| **CAT-8** | C | — | **Done 2026-12-17.** `BuildingSetManifest` archived; palette registry and types index kept with named consumers; PILOT-RES issued | CAT-0 |
| **CAT-9** | B | 12 | Refit: order a placed site to the newest revision or a same-footprint sibling variant through the `site_upgrade.rs` works path; info card shows the change, the bill, withdrawn and recall notes | CAT-4, CSP-SAVE-REV |

Revision slices split from the parity and Command Studio tracks (2026-12-17), so refit does not wait for the package crate or the parity gate:

| ID | Track | Wave | What | Depends on |
|---|---|---|---|---|
| **PAR-REVDIR** | B | 4 | `refresh_packages` reads `rev_<n>/` folders, verifies the manifest SHA-256, skips withdrawn revisions for new placements, adds `get_revision`; legacy flat folders are revision 1. PAR-PKG later moves the hash code into the crate | SEI-1 |
| **PAR-PIN** | A | 6 | Decide where a pinned revision's simulation inputs live (recommended: one derived definition per revision, `<definition_id>-r<n>`) | None |
| **CSP-SAVE-REV** | B | 9 | Register revision definitions, pin committed sites to a revision id through save and load, apply recalls on load with a note (carved out of CSP-SAVE) | PAR-PIN, LIB-1 |
| **PAR-REVDRAW** | B | 13 | The package book draws each site's pinned revision; a withdrawn revision draws the nearest working art | PAR-REVDIR, CSP-SAVE-REV |

## Pickup order

1. **Now:** LIB-1 (wave 6, construction only; rebase onto CAT-2's `building_definitions.rs` edits) unblocks CSP-SAVE-REV. CAT-2 is in progress and unblocks LIB-2, CAT-3 and CAT-6.
2. **Decided:** PAR-PIN adopted 2026-12-17 (split simulation profile); CSP-SAVE-REV, then CAT-9 and PAR-REVDRAW are unblocked in wave order.
3. **After SEI-1:** PAR-REVDIR (wave 4) and LIB-3 (wave 6). LIB-3 unblocks CAT-4; PAR-REVDIR unblocks PAR-REVDRAW and gives PAR-READY its two-hash evidence.
4. **After CAT-2:** LIB-2 (wave 6, remove its *Resume when*), CAT-6 (wave 8). LIB-2 plus CAT-2 unblock CAT-3 (wave 9).
5. **After LIB-3:** CAT-4 (wave 8, Python) unblocks CAT-5 (wave 13) and, with CSP-SAVE-REV, CAT-9 (wave 12).
6. **After PAR-PIN and LIB-1:** CSP-SAVE-REV (wave 9) unblocks CAT-9 (wave 12) and PAR-REVDRAW (wave 13).
7. **Later, unchanged:** PAR-PKG (30, needs PAR-SCHEMA and PAR-CRATE), PAR-READY (31), CSP-SAVE (32: hash, rights, pruning), CAT-7 (33, needs CSP-LIVE and CSP-RIGHTS). Pulling these earlier needs PAR-SCHEMA and PAR-CRATE moved out of third-path wave 29, which is an operator sequencing call.

## Out of scope

The simulation meaning of roles (owned by economy and PK-7), per-unit simulation, and art production rules (seeded primitives and Blender jobs only).

## Risks

- **Rename churn.** Renaming types across ~27 readers is costly. Mitigation: rename copy and docs, keep type names; LIB-1's `base_catalog_id` rename is the only code-level move.
- **Migration misplacement.** Filling `library_subcategory` from inference copies its mistakes. Mitigation: CAT-2 reviews the generated table once by hand, and the play check covers the known misplacements.
- **Two sources of truth for taxonomy.** Mitigation: the Studio and the engine read one `library_taxonomy.ron`, checked by the [limits bubble up together](plan_engine_studio_parity_v1.md#rule-limits-bubble-up-together) rule.
