# Artist Studio · authoring and game parity

Operator priority P0, 2026-12-17. Source review and proposed work. No live UI results. Follow [authoring](plan_studio_authoring_pass_v1.md#ordered-work), [process kits](plan_studio_process_kits_v1.md#pk-0-decision-adopted-by-operator-2026-12-17) and [parity](plan_engine_studio_parity_v1.md) for existing ownership. Attach evidence to existing cards before opening overlapping work.

## Pickup order

Start P0.1, P0.6 and P0.8 together. Numbers identify workstreams, not a queue. Serialize shared shell writes. Use the [game parity trace](plan_artist_parity_v2.md) for construction, occupancy, save and runtime readers.

| Order | Work and owner | Dependency and exit check |
|---|---|---|
| P0.1 | Plan geometry, resize and generation, Studio model | First. Expand a populated refinery twice and reopen it. Existing cells and metadata compare equal. |
| P0.8 | Surface editing, Studio materials | Start now with surface selection, facade library and local overrides. Integrate rotated picking after P0.4. Prove section identity on stepped walls and inner courts before extending package data. |
| P0.2 | Pointer and keyboard routing, Plan canvas | Can develop hit tests alongside P0.1. Integrate after geometry. Ten successive edits with misses keep Height active. |
| P0.3 | Navigation and production routes, Studio shell | Audit destinations independently. Serialize all DesignLab edits after P0.2. All 15 destinations pass return tests. |
| P0.4 | Draft camera and yard coverage, preview renderer | After hit tests. Four turns preserve every editable target, screenshot alignment and source hash. |
| P0.5 | Equipment inspector and finishes, PK-2/4/9 | After P0.2–4. Select an occupied non-origin bay, edit, move, undo, reload and compare against export. |
| P0.6 | Role workflow and derived dimensions, LIB-0/PAR-0 | Trace game readers immediately in parallel. Integrate after P0.3. No silent fit, crop or catalogue rewrite. |
| P0.7 | Damage consistency, PK-5 and preview | Start origin regression now. Introduce new tier data only after the package decision. |

Paths below use UI = `tools/mcp/art_pipeline_suite/`, model = `tools/mcp/python/rust_engine_mcp/`. Each change needs a reproducible failing case first. Work from temporary fixture copies. Preserve artist projects and concurrent Rust work.

## Geometry before controls

UI `design_lab.py:flush` replaces fields and validates heights. Model `design_study.py:Study.heights` evaluates the base shape against current dimensions before applying edits. This explains apparent rerolls even without a random generator call. `study_shapes.py:base_heights` already supports an empty Custom base. `use_shape` currently replaces dimensions and edits together. `study_variants.py:generate_design` resets equipment and finishes before placing units. Its existing candidate review is useful.

1. Split Resize lot, Generate shape, Apply saved shape, Generate complete design and Generate details. Buffer dimension typing until a valid committed pair. Capture the old resolved heights before changing either dimension. Materialize as Custom edits, preserve original recipe for explicit reuse, retain inactive records separately where representable. Verify edit limits and project round-trip before adoption. Refuse a lossy conversion. Preserve the local origin, street direction, camera scale, doors, tags, yard paint, lights, equipment, finishes, links and seed. Newly exposed bays start empty. No automatic detail placement on expansion.
2. On shrink outline every clipped object including full rotated spans, yard cells, attachments and inactive edits. Default Cancel. Offer reposition or explicit crop with a removal list and one undo record. Reject split pieces, dangling endpoints and empty buildings under current Study validation. Never resurrect clipped rows on regrowth.
3. Build a candidate on a copy. Reserve all `study_equipment.cells`, mount support heights, clearance, doors, tagged uses, yard openings and user locks. Ground units need open space, roof units require compatible support. Share `PlacementLayout`, `placement_problem` and `review` with manual edits. Respect existing defaults on. Replacement mode lists removals by object and preserves hard locks. Never accept overlapping output. Report the first blocked bay and action to repair it. Fit saved shapes to the current lot only by explicit alignment, never implicit scale. Compare added, removed and blocked cells before Apply. Cancel changes neither history nor seed.
4. Test non-square, offset, stepped and hollow lots, rotated tanks, roof vents, clipped connections, repeated seeds, zero-change apply and undo/redo. Verify generated details and custom shapes obey identical exclusions.

## Targeting and rotation

`plan_canvas.py:click` only grabs placed units under an equipment brush. `DesignLab.paint` reserves Select for lights and calls `drop_tool` on ineffective removal. `PlanCanvas.key` routes keys separately. Use one hit resolver for hover, press, keyboard and context commands.

| Gesture | Expected behavior |
|---|---|
| Hover or Tab | Label the next action and highlight the full target. Cycle overlapping targets in order of equipment, attachment/opening, explicit use tag or yard/shape, height. Allow explicit layer selection beneath an object. |
| Select or click equipment under any Plan brush | Inspect without mutation. Drag only past a threshold. Retain the original grab offset. A dedicated paint-through modifier targets a compatible lower layer with preview. Reject support-breaking changes. |
| RMB or Delete | Remove only the highlighted target. Clear a tag before lowering a floor. Height decreases one storey per gesture. Never fall through after a failed operation. A miss leaves the brush active. Esc cancels drag, then selection, then brush. |
| Brush stroke | Visit a bay once per stroke, record one undo action and keep the tool. Show blocked cells. Do not erase a whole courtyard or multi-part group without explicit group selection. |
| Space or Enter | Inspect at cursor or apply the visible tool. Keep shortcuts out of text fields. Lighting and Strikes retain their own explicit modes. |

Add labelled View left/right and Reset view to every Building draft host including Plan, Materials, Lighting, damage, comparison and Review. Keep yaw per workspace outside Study. Start with quarter turns for grid fidelity. Rotate the scene before projection, transform depth order, normals, facings, doors, lights and strike markers consistently, inverse-map pointer positions and cursor travel. Swap display dimensions on odd turns. Include yaw in preview cache keys, reject stale async frames, synchronize comparison cameras and preserve authorship, packaging and hashes. Label R as Rotate next piece or Rotate selected piece, never camera. Authored site orientation is a separate placement command.

Replace yard dots with connected-region contours, holes and restrained patterned fills derived from `yard_fills`. Show boundaries and material in both map and draft, hold blocked cells apart, expose area and reason on hover. Test diagonal contact, interior voids, narrow passages and occlusion.

## Workspace and menu audit

The current Tk shell uses named destinations in `design_lab.py` and `app.py`. Preserve the existing draft when switching frames. The 15 tool destinations below require individual usability review even when routing tests pass.

## Toolboxes and layout

Follow the [four responsibilities](plan_artist_review_v2.md#building-design-direction). Keep Plan → Role & Game Link → Materials → Lighting → Review & export as shortcuts. Allow direct return to any step. Equipment stays accessible from Plan and from a missing requirement in Role. Operations appears as a labelled projection in Studio review and as measured state in the game. Keep administrative catalog editing behind Tools.

| Region | Content and behavior |
|---|---|
| Top strip | Draft name, unsaved state, undo/redo, workspace shortcuts, Tools and the current review action. Collapse secondary actions into a labelled overflow menu before clipping the draft name or hiding Save. |
| Left toolbox | Select, Shape and height, Openings, Use tags, Courtyard, Process equipment. One active brush with visible name and shortcut. Expand one group by default. Preserve pins, group scroll and last brush per workspace. Keep section headers reachable while scrolling long libraries. |
| Center | Plan and draft share selection. Preserve independent zoom and pan. Label camera turns separately from rotating an installed part. Offer split, Plan only and Draft only. Keep a selected bay visible when a dock opens. |
| Inspector | Selection drives properties. Show dimensions, support, ports, finish, conflicts and valid actions. Distinguish a library default from a placed instance. Multi-selection shows mixed values and the affected count before applying. |
| Bottom line | Bay coordinates, physical units, active action, right-click target and validation summary. Keep errors visible until resolved or dismissed. Selecting an issue frames the affected element and offers a return to the originating review. |

## Studio UX signifiers and polish

Operator request 2026-12-18: Plan selection and clicks feel unreliable; improve interaction polish, language and affordances across Artist Studio, including Game/Test, Role, Equipment, Materials, Lighting and Operations. Keep the work area visible; use visible, consistent signifiers rather than explanatory clutter.

| Problem / current first divergence | Design and implementation requirement |
|---|---|
| PlanCanvas click branch lets Door consume Ctrl+click before selection | Modifier priority is consistent across click, drag, hover and release. Explicit Select mode, selection source, outline and count. No accidental edit while selecting. |
| Hover/describe fires repeatedly within one bay | Coalesce unchanged target/modifiers, update on actual change and preserve hover vs selected distinction. Ghost and status identify exact affected face, span, bay or equipment. |
| StudioShell selected_cells prefers picked equipment over multi-selection then cursor | Define visible selection precedence; incompatible tool switch clears transient selection only, not draft. Distinguish persistent selection, current cursor and potential edit. |
| Plan, draft preview and inspector can desynchronize | One draft selection authority; preserve active target across page switch/resize; frame it on return. Drag preview is non-mutating; Escape cancels without losing committed object. |
| GameTestSection fill mixes preflight and last-run findings | Separate **Design capability** from **Last game run**. Mark stale snapshot and unavailable fields. Loader read is not measured behavior; run success is not parity success. |
| Game-test Run and show_bay | Expose progress, subprocess failure/return code, partial and unmeasured counts; label time/facing independently. Clicking an issue navigates and frames its exact target. |
| Cross-page native/default styling and inconsistent terms | Shared semantic control colors and focus; distinguish primary action, toggle, selection, destructive action and disabled with reason. Use verbs for actions, stable nouns for authored/placed/operating concepts. |
| Context and review | Role = intended function, Plan = physical geometry, Equipment = installed capability, Operations = measured or clearly marked projected behavior. Don't call a forecast “production” or raw package load “game parity”. |

Signifiers: hover and selected states differ in outline/contrast, active brush name and icon, keyboard focus ring, drag handles and snap/rotate hints, unavailable options disabled with reason, warning tied to exact object, persistent unsaved indicator, clear cancel/back behavior. Tooltips complement visible labels, never replace essential state. Controls must stay reachable at 1280x720/150% and 1920x1080, with predictable focus and no layout jumping. Check rapid click sequences, multi-select, mode switches, right-click, Escape, undo/redo, change pages, resize and return. Measure responsiveness with existing studio_timing rather than adding new dev panels. Review each page with the refinery draft and verify keyboard and mouse use.

Dispatch: ART-UX-PAGES owns workspace shell, Role, Equipment, Materials, Operations and Game-test wording/presentation. ART-UX-PLAN owns PlanCanvas/DesignLab interaction and controls after access authoring; no concurrent shared-file editing. ART-DOOR-UX and ART-ACCESS-STUDIO handle functional door/access authoring. Full visual acceptance remains on ART-AUTHOR. User requested code first, combined tests afterwards.
### Artist workflows

- **Plan.** Hover outlines the exact edit. Select temporarily suspends painting. Tab cycles overlapping targets while the canvas owns focus. Escape cancels the active gesture before clearing selection. Right-click removes one highlighted layer. A miss leaves the brush armed. A continuous stroke is one undo step.
- **Role.** Compare current and candidate recipes beside the same plan. Show required inputs, outputs, power, staffing, buffer, footprint conflicts and missing stages. Offer Preview, Apply, Unlink and Return to plan. Keep a missing requirement actionable even when the draft can still be saved.
- **Equipment.** Start with required, installed and optional filters. Search by function or kit. Cards show a consistent scale reference, dimensions, connection types, capacity with units when known, mounting restrictions and finish. Preview the occupied area and connectors before placing. Selecting a placed unit opens the same controls in instance mode. Show lost connections before replacement.
- **Materials.** Pick the wall in the plan or draft, then choose section, brush, elevation or building scope. Highlight all affected faces before applying. Keep library, generator, local texture and sign editing reachable from the same inspector. Offer a before/after view under fixed lighting. Explain Studio-only features before export and preserve the original when preparing a compatible copy.
- **Operations.** Show a dated projection or a measured simulation tick. Selecting a bottleneck highlights its machine, port or access route. Returning to Plan keeps the same selection. Hide predictions that lack an authoritative model and explain which input is missing.

### Quality and refresh checks

Proposed acceptance targets for the next design pass. Record measured results separately. Preserve the Studio palette, type hierarchy and existing game resource symbols.

| Check | Acceptance evidence |
|---|---|
| Layout | Capture 1280×720, 1600×900 and 2560×1440 at 100%, 125% and 150% scaling. Use logical dimensions to collapse first the auxiliary inspector, then the secondary view. Offer one dock at a time on narrow layouts. No clipped actions, hidden keyboard focus, overlapping popups or forced horizontal form scrolling. |
| Readability | Use a 4 px spacing grid, consistent field alignment, tabular numeric columns and explicit metric units. Target 4.5:1 normal text contrast and 3:1 control boundaries. Pair every severity color with text or a symbol. Show the reason for disabled commands on focus as well as hover. |
| Refresh | Update selection outlines immediately. Coalesce pointer motion per frame. Recompute affected geometry, texture or role summaries only when their inputs change. Key asynchronous previews by draft revision and view settings. Drop obsolete results and never let an old result replace a new selection. Preserve the last valid render with a visible updating or error state. |
| Interaction cost | On the reference machine measure cold open separately from warm p50 and p95 across 30 edits. Aim for p95 under 50 ms to visible selection and 100 ms to a placement ghost. Record full preview time separately. During a slow rebuild switch drafts, undo and change material. Zero stale frames may be accepted as current. |
| Recovery | Walk every named destination below with unsaved edits. Confirm the right asset, explicit scope, Cancel, Back, focus, zoom, selection and undo history. Repeat with a missing asset and a failed import. A successful route alone does not count as a completed editor review. |

### Production destinations

| Destination group | Required landing and return behavior |
|---|---|
| Browse building kits, Edit an assembly, Edit variants | Filter by current asset and family. Show compatible kit previews, assembly tree and variant comparison. Apply to a copy with a change list. |
| Browse material profiles, Edit effects | Preserve selected surface and channel. Preview and return a material reference or cancel. |
| Edit parameter frames, Edit massing | Label scope and units. Show conversion losses. Never substitute a small legacy grid for the authored plan. |
| Build landscapes, Landscape rules, Landscape states, Pack landscape atlas | Keep in landscape context with preset, validation, state comparison and output destination. |
| Browse vehicle families, Inspect vehicle sheets | Preserve selected vehicle, sheet frame and metadata. Keep vehicle and texture flows independent. |
| Pack a building atlas, Review jobs & handoffs | Show revision, output, progress, failure and retry. Keep staging explicit. |

For every route test empty library, missing prerequisites, dirty form, Cancel, Apply, Back and keyboard focus restoration. Return to the same draft, step, brush, zoom, selection and undo stack. Explain unavailable commands inline. Retire the old frame only when all destinations have parity.

## Equipment and game meaning

Reuse `study_equipment.py` library, summary, footprint, move, finish_for, set_finish, export_rows and export_outlets. Separate what a site does from what artists place. Group by family, required/optional recipe slot, compatible model and variant. Cards show scale, mount, clearance, ports, missing dependencies, available geometry and finish. Preview actual material on the ghost before placement. A placed inspector supports swap, add compatible attachment, turn, move, finish, reset and remove. Validate the whole candidate with self excluded, preserve connected endpoints or explain incompatibility, remap coordinate-keyed finishes atomically and reselect after sorting. Distinguish a cosmetic choice from a simulation change. PK-7 owns production effects.

Insert Role & Game Link between Plan and Materials. Keep a compact link summary in Process. Permit unlinked art drafts. UI `game_buildings.py` currently edits catalogue tile dimensions and build fields. Retain catalogue administration separately. Display plan-derived occupied area, envelope, access, heights, yard, utility sockets and recipe coverage against role requirements. Allow change role, revise plan or save a variant. Highlight discrepancies spatially and block only unsupported game exports with actionable reasons.

Proposed game boundary for review with LIB-0, PAR-SCHEMA and PAR-PIN. Anchor keeps site identity and pinned revision. Variant supplies local solid mask, open yards, exclusive reservations, traversable gaps, entrance spans and socket transforms. Compute envelope for broad queries only. Convert 4 m bays to game cells with explicit origin, rounding and mixed-cell rules agreed by construction and pathing owners. Never silently fill holes. Preview and execute must use the same transformed footprint. Test an L wing against a road, an accessible central court and adjacent anchors at four rotations. Verify save/load, demolition, AI siting and old rectangular assets. Stage incremental wing or equipment edits only after atomic placement passes. Revalidate affected neighbors and utilities, preserve unrelated health and production, and reject a failed change without partial occupation.

## Damage and Materials

Model `design_study.py:equipment_preview` skips a piece when any covered bay breaks. PK-0 specifies origin-based removal. First compare origin and distal impacts on a multi-bay piece in Studio and game, including `review` filtering and support loss. Restore the adopted rule across previews. Separately propose intact, impaired, wrecked and removed representations keyed to existing damage stages. Include scorch, deformation, exposed internals, disconnected outlets and bounded fallback for missing art. Test every kit family, finish and orientation. Simulation owns health, incidents and service loss. Preview strikes never write gameplay state.

Move facade styling into Materials. Leave door position, span and access in Plan. Current `FACADES` offers Loft, Arcade, Ribbon and Workshop at building scale. Add a surface picker keyed by local bay, face and storey, with whole building, elevation, section and brush scopes. Highlight the exact face in 2D and draft. Preview blank wall, single, paired, divided, ribbon, gabled opening and infill variants. Preserve structural openings. Resolve base profile, local override and reset predictably. Show orphaned overrides after geometry changes.

The picker offers compatible styles, library, generator, map editing and local assets. Add signs as anchored overlays with text, drawing or pixel grid tools. Check bounds, layering, readability, missing fonts, atlas references and damage visibility. Share Lit and map-channel previews. Require round-trip identity, runtime reader coverage and fallback evidence before claiming parity. Disable unsupported export explicitly.

## Verification and design review

Run focused tests under `tools/mcp/python/tests/` for design_study, study_shapes, study_plan, study_yard, study_equipment, study_geometry, study_damage and study_preview. Add Tk event tests for focus, missed clicks, rapid drags, delayed redraws and route return. Check at 1280×720 and 1920×1080 with display scaling. Capture matching plan, draft and game views with revision and orientation. Use the repository heavy wrapper for engine tests. Record results and gaps per card. Revert one slice at a time while retaining readable legacy drafts.

The extra role step costs a click but lets artists compare compatibility before committing. A collapsible toolbox preserves work area while keeping tools discoverable. Explicit reservations protect street access without turning all open land into blocked tiles. Observable check — expand a refinery around an existing tank, preserve a walkable court, inspect its role, change one wall section and compare a distal strike in game. The artist should be able to identify every changed cell before applying and undo each authoring operation independently.

**Left from the 2026-12-18 code pass.** Still to confirm: kit clearance and keep-out data, capacity and attachments in kit data, far-zoom detail collapse, fire or flood as a damage cause, and 125 % / 150 % scaling captures.
Human judgement of the pages stays on STU-FLOW.
