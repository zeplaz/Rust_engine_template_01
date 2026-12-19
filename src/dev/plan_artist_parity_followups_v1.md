# Artist parity follow-ups — operator decisions 2026-12-19

Companion to [`plan_artist_parity_v2.md`](plan_artist_parity_v2.md). Records the operator's
sign-offs and the follow-up tickets issued after the parity program closed. The main program
is committed (8 commits, `603ad210..f38ed936`) and the board validated at 0 errors.

## Decision record (operator, 2026-12-19)

| Item | Decision |
|---|---|
| PK-7 refinery economy | **SIGNED OFF.** Per-stage measured bounds + grade-aware products (Gasoline/Diesel/JetFuel/Residue) are production behavior. Card moved to the done log. |
| A2 ART-AUTHOR visual acceptance | **Delegated** — see the plan below; hand to another agent for the headless pass, then the operator does the visual sign-off. |
| B1 GLB scene-spawn | **New ticket, HIGH priority** → `GLB-SPAWN` (W35). |
| B2 baked sign rendering | **New ticket** → `ART-SIGN` (W36). |
| B3 >16-tile road proximity | **New ticket, HIGH priority** → `ACCESS-PROX` (W35); investigate tie-based connectivity + spread best practices. |
| B4 later road writes over reservations | **New ticket (investigate)** → `ACCESS-ROAD-WRITE` (W36); analyse for a possible larger ownership refactor. |
| PK-3 connector authoring | **Unblocked** (PK-5 reader landed) → PK-3 status `PROPOSED` → `OPEN`. |
| AI/settlement mask | **New ticket** → `AI-MASK-PLACE` (W37). |
| CAT-9 sibling/replaced_by + UI | **New ticket** → `CAT-9-SIBLING` (W37). |
| ART-KIT-EDITOR | **HIGH priority** (already a ticket, W13). |
| C2 push | **Done** — the 8 commits are pushed. |

## Adopted policy reconciliation (operator, 2026-12-19)

All eight option C policies are adopted. This section supersedes the earlier investigative wording, not verified implementation or the PK-7 sign-off. Preserve PK-0, ART-ACCESS-CONTRACT, CAT-0, PAR-REV and PAR-PIN. Plan owns space, Role economic intent, Equipment installed capabilities and Operations simulation truth.

| Policy | Earlier decision / conflict | Adopted invariant and delivery |
|---|---|---|
| P1 GLB | GLB-SPAWN and PK-0 already preserve fallback. | GLB → primitive → proxy; same instance identity, transform, damage visibility and selection across representations. Shared extraction/LOD; presentation reads operational condition, never derives health from mesh. |
| P2 Signs | ART-SIGN requires a baked atlas and no runtime fonts. | One shared atlas and exposed-face `sign_ref`; reusable semantic sign definitions, placement sockets and runtime selection of pre-baked content (facility identity, directions, branding). Arbitrary dynamic text needs a later owner decision; no per-sign material/font path. |
| P3 Access | Earlier card says tie-less sites keep radius, but authored drafts may intentionally lack a tie. | Only legacy sites without authored access retain 16-tile proximity. Authored sites use compatible tie/approach connectivity to the actual network; no radius exemption for invalid/disconnected ties. Distinguish planned, disconnected, connected and capacity-constrained service; planning and operational eligibility are distinct. |
| P4 Reservations | Earlier card investigates DoorApproachBook; adopted access design separates doors and ties. | Construction commit/release remains owner. Road preview/commit read the same compatibility verdict: hard conflicts reject, soft conflicts warn with explicit consent, compatible endpoints permit attachment. Redevelopment is an explicit owner transaction, not road overwrite. Where no type exists, reject incompatible overlap conservatively. |
| P5 Connectors | PK-5 reads five connector kinds; PK-3 authors runs. | Preserve run/port round trip, snap, routing, tier, conflict and compatibility validation. Full authoring adds port position/orientation/elevation, direction, resource/capacity, clearance and preview; richer schema/operational links require owner-approved extension. Decorative runs do not imply simulated transport. |
| P6 Placement | AI/settlements box-score; ART-PLACE resolves player occupancy. | Bbox broad phase only; exact occupied cells, terrain, reservations and access narrow phase shared with player construction. Rank valid candidates on urban frontage/courtyards, logistics, services and expansion; heuristic scoring is distinct from hard validity. One execute funnel, no new placement books. |
| P7 Refit | PAR-REV/PAR-PIN pin revision/profile; siblings have identical occupied cells. | Same-profile look update free; cross-profile paid works. Initial sibling/successor refit requires same role and identical cells plus access/compatibility. Distinguish repair, equipment replacement, upgrade, refit, repurpose and redevelopment. Different footprint is a new variant and redevelopment, not refit bypass. No silent migration except adopted recall. |
| P8 Kit editor | Current editor protects referenced IDs and RON/JSON pair. | Integrated geometry, footprint/clearance, ports, controls, undo, validation, dependency impact, revision compare, game preview and export. Publish a new variant or explicitly replace a proven unused/unpublished draft. Published replacement uses new ID/lineage and explicit reassignment; no silent override of saves. |

## Priority and dispatch

PG-20 grid recovery remains first globally; Studio work proceeds independently while its evidence is pending. **ART-TILE-LIMIT is the first Studio implementation priority (P0), through PAR-PKG.** Audit is complete; runtime removal and verification remain open. The fixed 6-tile and 24-bay restrictions and silent import clipping must disappear together. Keep four bays per tile, use checked dimensions/products and shared measured allocation budgets, reject explicitly instead of cropping. Stage the shared checker/leaf and authoring/runtime adapters together before releasing cap removal. Within Studio this priority lane takes precedence over treating W35-W37 as late backlog. Wave IDs remain stable for dependency validation. Use `ticket_board.mjs --next` for explicit pickup-priority ranked ready work, `--queue` for dependency status and each `--brief` for scope. Priority never overrides dependencies. Serialize overlapping edit scopes.

| Order | Priority | Work | Dependency / ownership boundary |
|---|---|---|---|
| 0 | P0 FIRST | ART-TILE-LIMIT / PAR-PKG | Shared checker/limits first; remove both caps and clipping in same integrated release. Validate 7x1, rotated sparse 7x3, old saves, far access, occupied area/cost and explicit budget rejection. Serialize overlapping Studio and runtime scopes. |
| 1 | P0 | ART-KIT-EDITOR, ART-AUTHOR recorded headless evidence + targeted regression audit, ACCESS-PROX | Kit owns its slice; parent audit read-only there. Access uses existing construction contract. |
| 2 | P0 | GLB-SPAWN, ACCESS-ROAD-WRITE | Separate render/access lanes; access after ACCESS-PROX. Render identity/fallback before signs. |
| 3 | P0 | PK-1 and PK-2 remaining verification, then PK-3 | PK-0 is adopted; do not block its own implementation children on parent closure. PK-2 still waits for PK-1; close PK-0 only with evidence. Serialize Studio edits. |
| 4 | P1 | AI-MASK-PLACE, CAT-9-SIBLING, ART-SIGN | AI after access; refit preserves pins; signs after GLB render slice; serialize promotion and kit publish writes. |
| 5 | P1 | ART-PARITY-SPATIAL, ART-KIT-CONTRACT, ART-REFIT-CONTRACT | Owner prep may start immediately in parallel with bounded work. Issue extension tickets once concrete schema/ownership choices are resolved. |
| 6 | P1 | ART-AUTHOR final integrated acceptance; PK-7 residuals | Revisit fifteen destinations after child fixes. Combine changed Rust slices into one Studio playcheck round; focused tests per slice. Human-only acceptance stays explicit. |

### Delivery phases and observable checks

| Work | First delivery | Follow-on under the adopted policy | Observable check / trade-off |
|---|---|---|---|
| ART-TILE-LIMIT | Remove both axis caps and silent clipping in Studio and game through one shared validator; preserve four bays per tile. | Budget measurement, dense/sparse resource scaling and all audited consumers. | Import/export beyond 24 bays without data loss; game accepts 7+ tile variants, or all surfaces report same explicit budget failure. |
| ART-KIT-EDITOR | Stable scale/origin, click/drag handles, numeric steppers, focus/hover/disabled reason, undo/redo/reset/cancel; separate mask and publish controls, atomic variant pair. | Integrated geometry/ports workspace, revision history/compare, dependency impact, placement/game preview, batch families. | Resize asymmetric kit, cancel, publish new variant; source/draft/other users unchanged. Explicit publish prevents global mutation. |
| ACCESS-PROX | Legacy vs authored topology; valid long approach not radius-rejected. | Typed access requirements, planned-site operational eligibility. | Compare a long legal approach with shorter obstructed one; only valid connectivity counts. |
| ACCESS-ROAD-WRITE | Shared read-only preview/commit conflict check for known reservations. | Hard/soft/connection classes and explicit redevelopment. | Connect compatible endpoint; reject obstructing approach without mutation, identify exact reservation. |
| GLB-SPAWN | Five starter pieces with missing GLB fallback under existing representation contract. | Shared selection/identity and condition cues at established LODs. | Rotate site, pick same instance, compare fallback and damage response; avoid duplicate draws. |
| PK-3 | Existing five run kinds, snap/validate ports, tier and clearance, export. | Port editor with direction/capacity/resource compatibility and run preview; actual network participation only through existing domain owners. | Valid run snaps; obstructed/incompatible route refuses atomically; exported layout matches game. |
| AI-MASK-PLACE | Broad phase then exact cells/access validity using shared rules. | Separate economic/urban scoring with explainable reasons and future expansion. | Sparse courtyard stays open, occupied cliff refuses, solid footprint unchanged across AI/player. |
| CAT-9-SIBLING | Same-role identical-cell sibling/successor; bill and change preview, atomic rejection. | Component compatibility and distinct repair/replacement/upgrade/refit/repurpose/redevelopment transactions with respective owners. | Compare free same-profile look change to paid cross-profile works; old site stays pinned until explicit commitment. |
| ART-SIGN | Bake current sign references into one atlas, exact exposed face/rotation/mirror/damage. | Reusable semantic definitions, sockets, selectable baked content and existing LOD visibility. | Sign survives export/rotation and disappears with wall damage; missing asset reports fallback. |

### Contract prep boundaries

- **ART-PARITY-SPATIAL:** trace construction reservation writer/readers, road validation, planning/operation eligibility and common exact-cell evaluator. Find the minimal typed compatibility contract, legacy defaults and safe rejection. No new writer, duplicate book or AI-specific validity rules.
- **ART-KIT-CONTRACT:** trace kit identity, package port/run schema, reference consumers and publish transaction. Separate compatible authoring metadata from changes to published identity or simulation connection ownership. Preserve RON/JSON mirror and package compatibility.
- **ART-REFIT-CONTRACT:** trace repair, equipment operations and upgrade/refit writers; define compatibility graph and previews without changing pins. Retired successor may be offered, never auto-applied. New footprint and role change need separate validated transactions.

Each A card records evidence, owner/readers, invariant, failure behaviour and smallest test; request a decision only for a concrete unresolved choice. Integrator issues scoped B/C cards and records its resume condition. Do not reopen the eight approved policies.

## New tickets (W35-W37)

| ID | Wave | Depends on | Scope (primary) |
|---|---|---|---|
| `GLB-SPAWN` | 35 | PK-5, SEI-6P | `src/construction/procedural_build_spawn.rs` + `src/render/extraction` + `studio_facade.rs` |
| `ACCESS-PROX` | 35 | ART-ACCESS-ROADS/RESERVE | `src/strategic/site/validation.rs` + `driveway.rs` |
| `ART-SIGN` | 36 | ART-WALL-WRITE/GAME | `studio_facade.rs` + `studio_package.rs` + `study_wall_finish.py` |
| `ACCESS-ROAD-WRITE` | 36 | ART-ACCESS-RESERVE | `driveway.rs` + `corridor_link.rs` + `validation.rs` |
| `AI-MASK-PLACE` | 37 | ART-PLACE | `src/ai/faction` + `src/strategic/settlement` |
| `CAT-9-SIBLING` | 37 | CAT-9, CAT-4 | `site_upgrade.rs` + `plant_info_card.rs` + `studio_promote.py` |

The priority lane above supersedes the original HIGH-only ranking.

## PK-7 remaining follow-ups (post sign-off)

These are independent implementation/evidence items, not a reopening of the sign-off. Triage against existing owners and issue scoped cards if no current card covers them:

- Big-map `refinery_outage.scenario.ron` reaches no power island.
- `industrial_fuel_refinery.pk7_twin_hc` is hand-built and fails to load ("incorrect roof row") — re-export from Studio.
- Building lamps on open-yard-edge designs.
- `tools/sim_review/expected/baseline_dam_v1.json` still records `Fuel` — re-baseline.

## ART-AUTHOR visual acceptance plan (hand to another agent)

**Objective:** use the recorded ART-AUTHOR headless pass as first-pass evidence, rerun targeted interaction regressions after child changes, and complete the outstanding operator visual acceptance.
The agent runs a **headless Tk walk** of all eight authoring workstreams and produces (a) a
pass/fail evidence table and (b) the remaining human-only checklist.

**The eight workstreams** (from `plan_artist_workflow_v2.md#pickup-order`): Plan, Role, Equipment,
Materials, Operations, Game Test, Promotion/export, and the landing/navigation shell.

**Per workstream the agent must verify (headless Tk):**
1. Selection survives: click/drag/release, undo/redo, resize, alternate brush, page change and return.
2. The active tool, hover target, focus and disabled state are visible and distinct.
3. Invalid actions give an explicit reason and cancel without mutation.
4. One selected object (bay/door/equipment/wall face) is preserved across pages.

**Scales and viewports** (capture where possible): 100 / 125 / 150 % at 1280×720 and 1920×1080;
keyboard + mouse walk for every tool.

**Evidence to produce:** a per-workstream and all-15-destination pass/fail table with the first divergent function
(file:line), and a short list of items that can only be confirmed by a human (visual polish,
contrast, layout) for the operator to sign off.

**Hard constraints:** acceptance worker Studio Tk/Python only; no Rust, no board edits, no simulation commits. Final integrator separately checks game parity; headless evidence cannot certify visual polish.
Verify with the existing Studio pytest set (`test_design_lab_*`, `test_studio_*`, `test_study_*`).

## Housekeeping left open

- `assets/staging/artist_studio/Building/Fuel-refinery-hydro-*` (2 untracked scratch dirs) — left in place.
- Board A-decisions (SEI-CLEAR, PAR-CRATE, CSP-NAME) — still "Ready Astra decisions", not addressed here.
