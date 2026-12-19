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

## New tickets (W35–W37)

| ID | Wave | Depends on | Scope (primary) |
|---|---|---|---|
| `GLB-SPAWN` | 35 | PK-5, SEI-6P | `src/construction/procedural_build_spawn.rs` + `src/render/extraction` + `studio_facade.rs` |
| `ACCESS-PROX` | 35 | ART-ACCESS-ROADS/RESERVE | `src/strategic/site/validation.rs` + `driveway.rs` |
| `ART-SIGN` | 36 | ART-WALL-WRITE/GAME | `studio_facade.rs` + `studio_package.rs` + `study_wall_finish.py` |
| `ACCESS-ROAD-WRITE` | 36 | ART-ACCESS-RESERVE | `driveway.rs` + `corridor_link.rs` + `validation.rs` |
| `AI-MASK-PLACE` | 37 | ART-PLACE | `src/ai/faction` + `src/strategic/settlement` |
| `CAT-9-SIBLING` | 37 | CAT-9, CAT-4 | `site_upgrade.rs` + `plant_info_card.rs` + `studio_promote.py` |

Priority notes are recorded on the cards (`HIGH` for GLB-SPAWN, ACCESS-PROX, ART-KIT-EDITOR).

## PK-7 remaining follow-ups (post sign-off)

These are implementation items left on the done-log note, not part of the sign-off:

- Big-map `refinery_outage.scenario.ron` reaches no power island.
- `industrial_fuel_refinery.pk7_twin_hc` is hand-built and fails to load ("incorrect roof row") — re-export from Studio.
- Building lamps on open-yard-edge designs.
- `tools/sim_review/expected/baseline_dam_v1.json` still records `Fuel` — re-baseline.

## ART-AUTHOR visual acceptance plan (hand to another agent)

**Objective:** close ART-AUTHOR's visual acceptance gate without a human-in-the-loop first pass.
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

**Evidence to produce:** a per-workstream pass/fail table with the first divergent function
(file:line), and a short list of items that can only be confirmed by a human (visual polish,
contrast, layout) for the operator to sign off.

**Hard constraints:** Studio Tk/Python only; no Rust, no board edits, no simulation commits.
Verify with the existing Studio pytest set (`test_design_lab_*`, `test_studio_*`, `test_study_*`).

## Housekeeping left open

- `assets/staging/artist_studio/Building/Fuel-refinery-hydro-*` (2 untracked scratch dirs) — left in place.
- Board A-decisions (SEI-CLEAR, PAR-CRATE, CSP-NAME) — still "Ready Astra decisions", not addressed here.
