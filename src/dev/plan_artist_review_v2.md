# Artist Studio and simulation graphics | 17 December 2026

## Building design direction

Adopted 18 December 2026 for Studio and game planning. These are four responsibilities. They need no mandatory sequence of four screens. Implementation remains partial. Keep the existing P0 priority for editing, game parity and Materials.

| Layer | Owns | Question the interface must answer |
|---|---|---|
| Plan | Physical structure, occupied space, courtyards, floors and entrances | What fits, where can people or goods enter, and what space remains usable? |
| Role | Intended economic function and compatible production recipes | Which processes could this site support and what would each require? |
| Equipment | Installed processing capabilities, connections and rated capacity | Which stages are installed, connected, missing or interchangeable? |
| Operations | Actual production, workforce, power, maintenance and damage | What is running now, what limits output, and what can the player change? |

A player may sketch first, start from a role template or adapt a saved building. A template proposes a new draft. Applying a role to existing work preserves that work. Keep Materials and Lighting as authoring workspaces across all four responsibilities. Use [workspace rules](plan_artist_workflow_v2.md#toolboxes-and-layout) and [simulation boundaries](plan_artist_parity_v2.md#operating-roles-after-placement) for implementation.

## Pickup order

**Operator priority P0 (17 December 2026) — Studio Plan, game buildings and Materials together.** Start all three immediately. Order below sequences integration only. Defer chart implementation until all three pass the shared scenario. Preserve existing board dependencies and decisions. This review opens no new schema, game schedule or placement writer. Existing work on master includes construction, Studio rendering and a staged refinery. Recheck diffs before assigning edits. Use disposable copies for tests.

| Order | Who works together | First reviewable result | Stop condition |
|---|---|---|---|
| 0 | Studio editor + parity reviewer, independent | In parallel, Materials owns a facade section and window override round trip on the same fixture. Capture a failing edit sequence and trace one asymmetric refinery from project to game under PAR-0. Record which values are authored, derived, lost or rejected. | No destructive migration of the user's draft. |
| 1 | Studio model then canvas, one integrator for PK-2 | Expand, shrink with conflicts, regenerate explicitly, undo. Select through a tag, remove one layer and keep painting. Rotate view in each workspace. | A view edit changes serialized geometry, or a resize changes an existing bay. |
| 2 | Game placement owner + Studio exporter | Compare plan mask to placed occupied cells, entrances, paths and equipment at all four turns. Role assignment displays derived geometry and actionable conflicts. | Any consumer silently fills holes, snaps to a different size or drops a part. |
| 3 | Studio interaction owner then equipment and material authors | Compact navigation and toolbox, equipment browser and inspector, facade sections, signs, finish and damage previews. Integrate PK-9 after PK-2 changes land. | A selection, local override or uncommitted edit disappears across pages. |
| 4 | Construction, save and rendering owners in sequence | Place and reload a pinned authored revision. Separately prototype a validated incremental change on a copy. | An unrelated part changes or the saved site changes with a newer package. |
| Deferred | Review graphics owner | Compare identical data, apply the preferred prototype to one real report and one spatial chart, check keyboard, scale and performance before wider rollout. | A missing sample becomes zero, a threshold changes or a debug control enters play. |

Read the [Studio workflow](plan_artist_workflow_v2.md), [game parity map](plan_artist_parity_v2.md) and [visualization inventory](plan_artist_charts_v2.md) before splitting implementation. Keep the existing authoring, package and process-kit plans authoritative for adopted decisions. These are review recommendations. Board closure requires separate evidence.

## One acceptance scenario

Use an L-shaped refinery with an empty courtyard, asymmetric entrance, two-bay machine with off-centre port, overlapping use tag, painted window and local sign. Record IDs, dimensions, seed, occupied cells, support, ports and materials before editing.

1. Orbit the draft and return. Pick the same part in every workspace. Rotate the machine separately. Verify the port turns with it. Cancel and compare the saved model.
2. Grow one axis by two. Diff every original cell and verify both strips are empty. Shrink across the machine and cancel. Preview a generated alternative, inspect exclusions and undo acceptance.
3. Keep the height brush active. Inspect the tagged machine, change its finish, undo, then remove a highlighted layer. Verify no accidental height change. Compare courtyard outline and free area in plan and draft.
4. Assign a role, inspect derived access and validate at a constrained street corner. The player should see which cells obstruct the entrance before committing. Verify a courtyard remains usable where rules allow.
5. Compare damage away from the origin and at the origin against PK-0. Compare preview, exported package and placed site. Test reload and rollback. Treat richer per-part health as a separate decision.
6. Verify a failed edit reports the affected part and leaves the last valid revision playable. Record first divergence, owner, before/after images and focused test command.

## Chart comparison

![Same saved debug frame times in four layouts](artist_chart_study.png)

Run `python tools/sim_review/artist_chart_study.py` from the repository with Matplotlib and a scored debug matrix. The first panel uses the existing ranked bar helper on these readings. It is a baseline rendering, not a captured game panel. The other three are prototypes. Source run 1797561838-s77-t23378 had 82 pass, 1 fail and 26 skip. Keep the underlying precision for scoring.

Prefer **01** for investigating magnitude, **03** for the first dashboard row and **02** for printable comparisons. The mean is 6.52 ms under budget while p95 exceeds budget by 1.32 ms. A single mean obscures the failure. The dark variants borrow foreground, warning and background values from UiPalette. Hatching and explicit status preserve meaning without hue. First rendering overlapped value labels with the longest marks. The second reserves a numeric column. Test longer translations and larger values before adoption. No production renderer or scoring changes in this pass.
