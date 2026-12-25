# Artist Studio · seven task reviews

Use the [workflow](artist_studio_workflow.md) for operation and the [game asset audit](artist_studio_workflow.md#map-and-bake-contract) for source evidence. The example **Foundry courtyard** in Library has two warehouse entries, two stacks, a tank, lamps, a vent, a transformer and four use tags.

## 1 · Plan, shape and scale

**Finding** — A numeric paint brush in a separate tab hid the relationship between floor count and the silhouette. A fixed grid also made the true width difficult to judge.

**Change** — The Plan page shows the plan and building together. Expand plan for small squares. Lots start at 2 bays a side, up to 4,096 bays in total. One left click adds one storey, starting at one on an empty bay. Right click removes one down to empty. Heights stop at 12. The main editor preserves the last bay. Clear the outline in the shape editor to start from scratch. The grid shows metre dimensions, height numbers, entrance edges and dashed 16 m intervals. Arrow keys move the cursor. Space and Delete edit the height.

**Check** — Paint a hole, restore it, edit a high bay, shrink and restore the grid, and undo. The plan and building must agree. Hidden manual features receive a review warning.

## 2 · Shape library

**Finding** — Fixed silhouettes could not be reused after manual edits.

**Change** — Fourteen built-in rules plus named shapes. Edit shape / save preset opens a copy. Save & apply stores the template under `assets/staging/artist_studio/shapes` and embeds occupied heights in the project. Cancel leaves the original alone. The template contains no equipment or materials.

**Check** — Reuse a saved shape in two projects and edit one. Verify independent heights and the unchanged template.

## 3 · Entrances, equipment and generation

**Finding** — Two door slots can resolve to the same underlying module. Previously the study entrance looked like a tall window. Utility positions could not be authored.

**Change** — The Plan page offers eight visual entrance styles, visible threshold edges and a mandatory street entrance. Paint additional doors on exposed edges. Six equipment choices include AC, vent, tank, transformer, smokestack and lamp. A second layer holds utility room, workshop, storage and reinforcement tags. Density and detail seed affect unpainted bays. Clear suppresses generated equipment. Right click removes the manual override.

**Check** — Regenerate with several seeds. Confirm the manual lamp stays. Review reports the real indexed door span and warns about inadequate contiguous exposed wall width. The Plan page can mark the primary street door. Production reserves the span and the approach tile. The study mesh still uses door proxies.

## 4 · Lighting and power

**Finding** — Fixed sunlight conflicts with simulation time. A nearby powered neighbour could also make a disconnected site's windows appear lit. Warning lamps, window glow and actual light sources have different jobs.

**Change** — The building editor previews Day, Dusk and Night. Only the texture swatch offers an angle. Window and exterior lamp materials have separate intensity controls. Three lookup textures preserve occupancy across power changes. A supplied consumer uses full output, short supply uses 35%, and shed or disconnected consumers go dark. The warning light remains an independent indicator. The engine's own time and phase gating still apply. The 35% setting is a visual choice.

**Check** — Compare one camera with identical occupancy at powered, reduced and off settings. Inspect window strips on high ground, after damage and when day changes. The engine renders its own proxy strips and does not yet sample exported bay masks.

## 5 · Actual game assets

**Finding** — The registered module set contains 58 GLBs and no emissive texture bindings. A gameplay tile is four bays across. A transformer marker does not establish electrical demand.

**Change** — The staged layout stores local coordinates, tile and intra-tile offsets, door and prop references, use tags, emission lookup indices and inactive edits. The coordinate frame is local before site rotation. The [asset review](artist_studio_workflow.md#map-and-bake-contract) traces construction, damage and presentation.

**Check** — Compare the saved layout against the module catalog. A separate validated placement adapter is still required for runtime utility endpoints, damage roles and exact painted geometry.

## 6 · Editing through export

**Finding** — Starting on a catalog and a long menu hid the distinction between editable projects, reusable templates and baked output.

**Change** — Library creates, saves and reopens projects. Create owns the live working copy. Toolboxes groups specialist editors and exposes related actions at each step. Review & export saves first, then writes a separate package. A copy of a texture can be applied to a building or vehicle. The Blender window labels stale renders when the draft changes.

**Check** — Return from production tools without losing the design. Review one package's plan, recipe, bay data and maps. Reopen an exported design, change the layout and export again. The original folder must remain intact. Promotion into the game is separate.

## 7 · Bring studio and grammar ideas into the game

**Finding** — Studio and grammar work keeps turning up things the game does not have yet: supply-scaled window light, exact door spans, bay masks and use tags. The reviews end at "promotion into the game is separate", so good ideas stay in staging. Game needs such as electrical demand and damage also do not reach the studio.

**Rule** — Every task review answers two questions in its **Check**:

- **Promote down.** Would this idea improve how the game renders, or how it shows a simulation need or outcome? If so, open a board ticket. Name the engine owner, the existing contract it attaches to (for example `RepresentationResult` or the power-light presentation), and one observable play check.
- **Bubble up.** Is there a game need, such as demand, supply, damage or circulation, that artists cannot see or control in the studio? If so, add a preview, a control or a review warning to the studio.

**Balance** — Promote an idea when players can read the cause and the outcome in play, and the render or simulation cost is bounded. Keep studio-only conveniences in the studio. Bubble up a game need when artists would otherwise guess it. Weigh both directions against the three [player-facing questions](../AGENTS.md#player-facing-design-decisions). A good idea can go both ways: a studio control that the game also shows. Record the trade-off and the decision (promote, bubble up, both or keep) in the table below.

| Idea | Source | Direction | Game gain | Gap before it lands | Decision |
|---|---|---|---|---|---|
| Supply-scaled window light: full, 35% and dark | §4 | Promote | Players see a shortage per building, not just on the grid | Night still at the overload stage. Judge 35% at play zoom | Promoted · [APS-PROMO-LIGHT](../src/dev/coder_todos_v1.md#wave-18), code ready. Tests pin studio brownout to the engine's 0.35 |
| Exported bay masks and emission lookups | §4, §5 | Promote | Lit windows follow the real facade | `studio_package.rs` reads the bay masks; one test on a broken tile is left | Promote · APS-PROMO-MASK, Track A design gate |
| Door spans and street entrances | §3 | Promote | Entrances and frontage match circulation in [urban rooms](../src/dev/plan_town_growth_v1.md#urban-rooms) | Play check in the next Studio comparison round | Done · APS-PROMO-DOOR |
| Grammar rule chain and seed per building | [Grammar plan](../src/dev/plan_aps_grammar_evolution_v1.md) | Promote | Towns gain variety the player can notice between districts | Two districts still to be judged at play zoom. Tags, weathering and materials change no silhouette | Review · APS-PROMO-GRAM. `grammar-variety` finds 41 rule chains over 120 buildings. 23 of 24 massing pairs differ in footprint, size or height. Play takes only the footprint from the grammar and draws the roof from the style pack, so grammar roofs never reach play. Only IndustrialWarehouse is used by a catalog building |
| CivicBlock `stepped_block` vs `row_infill` | APS-PROMO-GRAM sweep | Promote | Two civic massings a player can tell apart | Same width, depth, height and solid footprint in metres. A roof change would not show: play ignores grammar roofs, `roof_flat_parapet` and `roof_terrace` are not slots in either civic style pack, and no catalog building uses CivicBlock | Candidate · separate them by footprint or setback once CivicBlock reaches play. Letting grammar roofs reach play is a Track A extraction change |
| Electrical demand from use tags | §5 | Bubble up | A transformer or workshop tag reflects real load | An artist has not yet used the panel | Bubbled up · APS-BUB-LOAD. Automated Tk walk passes. The Plan page picks the game row and shows its MW and transformer share. Export carries `power_review` |
| Damage roles | §5 | Bubble up | Artists see how a design breaks and burns | Compare a studio ruin with a blast in play | Bubbled up · APS-BUB-DMG. Automated Tk walk passes. The Plan page previews the engine's four stages with floors lost per tile |
| Loaded and night vehicle sheets | Vehicle workspace | Bubble up | Ural and bus read differently when loaded or at night, as the game already tracks | Military sheets were installed on 2026-12-22. Ural and bus have no loaded or night sheets | Flagged in the workspace promotion checks (APS-S2). Sheets still to author |
| Sprite proportion vs grammar metres | Vehicle families | Promote | A `truck_view` play check that sprites keep the grammar's length to width | Per-facing art proportions remain the studio's massing QC | Promoted · APS-PROMO-SCALE, code ready. `catalog_sprites_keep_grammar_metres` checks square cells, sheet grids and no clamp rescale |
| Painted stacks and vents as emitters | Plan page | Promote | Operating buildings smoke and steam from the stack the artist placed | Play check in the next Studio comparison round with FB-4 | Promote · [FB-5](../src/dev/coder_todos_v1.md#wave-2), in code |
| Day, Dusk and Night preview | §4 | Both, landed | Studio matches the engine's time and phase gating | — | Keep |
| Use tags drive demand, jobs, storage and strength | Operator play notes 2026-12-17 | Promote | A Workshop-heavy plant asks its town for more workers, a Reinforced one survives a blast longer | Play check in the next Studio comparison round | Promote · [APS-TAG-SIM](../src/dev/coder_todos_v1.md#wave-2), in code. Promotion writes `studio_tags`; the catalog row drives demand, workers, storage cap and Reinforced |
| Operating states in the studio | Operator play notes | Bubble up | Artists see lamps, warning lamp, smoke and fans per sim state | FB-4 plume play check still open | Bubbled up · [APS-STUDIO-PREVIEW](../src/dev/coder_todos_v1.md#wave-27). States reuse `PowerState`, `PowerLightState`, `VisualActionPhase` and `output_full` |
| Paused reads differently from idle | APS-STUDIO-PREVIEW | Promote | A player sees that output is full without opening the card | Both are `VisualActionPhase::Idle` today | Candidate · FB-3 now publishes the operating level; paused still shares Idle with a full yard |
| Authored lights with colour and rhythm | Operator play notes | Promote | A beacon or sign the artist placed blinks in play | Needs the APS-PROMO-MASK adapter; the game has only the building lamp, entrance lamp and red warning lamp | Keep in studio · export `lights` in `building_bays.json`; promote with APS-PROMO-MASK |
| Street lamp states and Studio art requests | Operator 2026-12-17 | Both | Players read washout, flood and leftover burnt-out posts, and can strip or relight a picked run; artists see queued lamp or building work on Library | Night playcheck still open. Authored lamp meshes still use the style pack | Both · [SL-LAMP](../src/dev/coder_todos_v1.md) and [ART-REQ](../src/dev/coder_todos_v1.md). Studio preview and engine share `street_lamp_styles_v1.json` |

### Preview state and Lighting (2026-12-17)

The operator found that damage did nothing: the stage reached only the plan, never the shaded view, and a small footprint could miss every hit. The view now draws the game's rubble and the scorched walls it exposes, and Another placement rolls the world seed. A preview-state bar under every building view adds the simulation's operating states with animated lights, the warning lamp, symbolic smoke and steam, and fans. Lamps moved from Openings to the Lighting step, which now paints any number of typed lights, each with its own colour, rhythm and irregularity. Game checks became **Link to a game building**, and the Library import became **Start from a game building**. Both have tooltips. One catalog row (`….example`) could not be linked because of a validation bug, now fixed. `test_study_preview.py` and `test_design_lab_walk.py` cover the round.

### Plan page (2026-12-16)

Plan & shape and Doors & details are now one Plan page. A brush bar above the plan groups shape, openings, equipment and use tags. The right panel folds into Shape, Entrance & façade, Equipment & tags and Game checks. Use tags tint and outline their cells, equipment draws as an icon with the floor count in the corner, and a legend lists what the plan holds. `test_design_lab_walk.py` covers the merged page.

### Library import (2026-12-16)

Library has a **From the game** picker. Import to library copies a catalog row's footprint (16 m tiles as 4 m bays) and storeys into a new design linked to that row, saves it and opens it on the Plan page. Saved designs show their game row and which one is open. Footprints over 24 bays import at the limit with a note.

### Moving open content to the long-term goals

Three open items move from "wait" to work aligned with [urban rooms](../src/dev/plan_town_growth_v1.md#urban-rooms) and the [player-facing questions](../AGENTS.md#player-facing-design-decisions).

- **Civic blocks enter play through town growth, not the catalog.** Colonial block recipes already place `CivicBlock` lots. They lose the grammar on the way: the recipe district `colonial` is not a CivicBlock district, growth files the lot as `CivilHousing` and the footprint becomes 1×1. TOWN-CIVIC defines that path. A test scenario then grows one civic street and square for the play check (CIVIC-SCENE).
- **Civic massings differ by frontage, not roof.** `row_infill` should hold a continuous street wall. `stepped_block` should step back to open a forecourt. Players read that difference as street versus square edge. The current grammar gives both the same size and footprint, and play draws roofs from the style pack. TOWN-CIVIC carries the setback rule. Civic roof slots that no pack defines either gain modules through the art pipeline or switch to pack slots. That change updates the CivicBlock golden hashes.
- **Vehicle sheets show load and time of day.** Simulation readability asks that a loaded truck, an empty one and a night convoy read differently. Ural and bus need loaded and night sheets. The five military families have their own sheets since 2026-12-22. APS-VEH-SHEETS runs them through the art pipeline with seeded batches and the studio's massing QC.

Review this table at the end of each studio round. A promoted idea gets a board card and moves to the done log with its play check. A rejected one keeps one line saying why.

### Representative activity

**December 16 baseline · `68c0172e`.** Reuse the Plan page, linked game import, entrance review, equipment tags, load and damage checks, vehicle family QC and promotion results. Studio preview demonstrates authoring. Only an in-game observation can establish that activity matches a real order.

**FB-8 · Proposed Studio exercise.** Import a working facility from the game. Mark a door, a loading position and a short walkable apron using the existing bay layout. Preview idle, working, loading and interrupted states with a representative figure and truck silhouette. Rotate the building, block the entrance, then remove the painted bay. Flag unreachable or invalid positions and omit the figure. Preserve the draft and show which preview inputs are illustrative.

Reuse the FB-5 local coordinates for placement where appropriate. An exhaust anchor does not establish a walkable point. Keep authoring inside the Studio package until the FB-6 contract identifies the game consumer. Return gaps in access, scale or visibility to that owner. Compare the same facility in [the terrarium review](../src/dev/plan_slice_c_sensory_v1.md#the-terrarium-effect) before promoting artwork.

### Separate checks for the other workflows

| Task | What the artist can test | Where the result stops |
|---|---|---|
| Procedural textures | Save a brick recipe. Pin it, change the joint width, compare the 3 × 3 repeat, then inspect relief under a grazing light. Check that mortar recesses in height and rises in depth. Reuse the saved finish on a building. | The nine procedural maps include albedo, height, depth, bump, normal, roughness, metallic, AO and packed ORM. The oblique swatch approximates parallax. Check the target shader and UV scale before promotion. |
| Vehicle styles | Change the body, bays, axles and stripe. Compare two finishes on the same silhouette. Export a side view and compare the proportions against the fleet atlas. | The study cannot certify wheel clearance or produce the full directional sprite set. |
| Blender and manual edits | Render a street view, edit the plan while the render runs, then refresh the stale frame. Inspect the rear and roof. Import the staged recipe in Blender for mesh edits. | The preview uses a temporary scene. Save manual mesh work separately in Blender. Regenerating a recipe does not merge those changes. |
| Production panels and performance | Check [all 15 windows](../src/dev/handoff/studio_links_v1.md). Switch to a related specialist tool and back, then close Studio. Check keyboard focus, clipping and whether the draft survived. | The shell shares one main window. The older specialist editors own separate production files. Manual display-scale and close-animation checks are still open. |

## Automated coverage

The core tests are `test_study_plan.py`, `test_study_geometry.py`, `test_study_shapes.py` and `test_design_study.py` in `tools/mcp/python/tests`. Set `APS_TEST_BLENDER=1` to run `test_studio_live.py` with Tk and background Blender. It exercises the actual widgets against temporary projects, including rapid edits while rendering. Automated checks do not cover every display density, contrast preference or artist workflow.
