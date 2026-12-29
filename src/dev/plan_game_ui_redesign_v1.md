# Game UI redesign | Start with the operating plot

28 December 2026 · Proposed implementation sequence for [Play UI polish](plan_play_ui_polish_v1.md). [Active cards](coder_todos_v1.md) retain status, scope, dependencies and sign-off. Use this page to assign a complete player task. No card closes because it appears here.

## Review and next batch

The [four scoped cards](coder_todos_v1.md#wave-132) are the next implementation work. They improve the current shell while the broader redesign stays under review. Check file ownership first. The checkout includes concurrent uncommitted HUD changes.

**Evidence.** The 14:26 Studio window at 1280 × 720 shows the full labels Intelligence and Engineering, a wider rail, a mostly empty Petroleum row, both 0 and No alerts, and rain without units. The bottom still says queue 0 and shows modifiers. Later source and the 14:47–14:48 focused test commands already cover idle and armed copy. Do not reimplement the idle fix based on that earlier picture. The 14:57 frame 300 window from `debug_runs/studio_game_test/s1_compact_refinery_ui_play2/window_live.png` confirms “Choose a building from the rail”. The Petroleum row still consumes nearly the full width. No selected site, active placement or open comparison is shown. This is an idle-state check only. The tactical game_capture.png omits the HUD. Preserve debug_runs/captures/window_live.png and its capture metadata under a run-specific name before another run replaces them.

| Card | Source finding | Smallest useful test |
|---|---|---|
| UI-TRAY-HINTS | active_place_subject includes demolition and line tools. tray_build_status_line appends the same rotate and scale text for every subject. | Switch building → road → demolish without closing the tray. Inspect the active input handler and compare the displayed actions. |
| UI-LIB-COMPARE | The detail pane stores a comparison key and displays two sets of facts. The grid keyboard path handles Pin and Activate but has no dedicated Compare navigation action. | Select A as reference, inspect B, filter A out, then remove A from the model. Keep the reference across filtering and clear it on removal. Placement must stay idle. |
| UI-PLOT-ENTRY | sync_edit_plot_button_system checks the built phase only. The panel can invite a choice on a plot without a mask. | Compare an eligible owned site with foreign, unbuilt and no-yard controls. Preserve the ability to track existing work. |
| UI-STRIP-UNITS | weather_chip_view formats rain_mm_h without a unit. A test fixes the old string in place. | Verify measurement and unit together at 100% and 150% text, including unavailable data and long readings. |

### Follow-up design review

1. **Bottom bar.** The inert Petroleum row and its visibility system were removed after the 14:57 capture. The fixed-height tray gives that space to the current task. Building selection remains in Industry and refinery operations remain on the selected site. Check a compact tray separately for map height, pending works access and visible refusal text. Consolidate the zero alert badge and empty message only after verifying active alerts still reach their source.
2. **Left rail.** A wider strip alone cannot distinguish variants. Start with the existing catalog images. Compare the compact and scale refineries with identical viewpoint, visible footprint and entrance orientation. Check loading, missing thumbnail, keyboard focus and a changed revision. Avoid a second image cache until profiling identifies a need.
3. **Secondary panels.** The plot panel uses a fixed 96 px origin and 360 px width. Review effective map bounds with enlarged text, folded rail, minimap and long names. Back should restore focus and scroll. Verify that Escape does not also open pause or dismiss a second surface. Route a shared focus change to the HUD owner.
4. **Release boundary.** Registration of the additive works path is already present. Verify the actual runtime gate before a player-facing release. A board hold alone does not disable a button. Preserve the separate whole-refit flow and request a construction-owner decision if an eligible site can bypass the intended hold.

## First playable slice

### Integration audit (28 December)

The checkout already registers PlotEditorPlugin and schedules the construction addition chain after whole-site upgrades. Save restoration and equipment rendering have consumers. Do not add parallel plugins. The pilot below describes the intended workflow. Existing code does not establish play acceptance.

| Boundary | Connected in this sweep | Remaining proof or repair |
|---|---|---|
| Map → plot | Use the published pointer gate, top-down projection or voxel hit, and one tile-to-metre conversion. Refuse outside clicks. | Walk all eight poses with the panel open. Verify no click also changes map selection. A locked coordinate is still not a drawn ghost. |
| Kit → review | Page beyond eight choices, show actual turned dimensions and construction duration. Reuse a single placement verdict. Preserve unchanged button entities. | Compare net throughput under limited feed. Draw access, ports, aisles and setbacks. Test large text and focus across page changes. |
| Review → works | Capture the addition sequence on pick. Construction rejects a changed sequence and checks the cancellation requester. | Sequence alone cannot detect a same-count revision swap. Bind to the pinned revision, recheck at commissioning and verify refit cannot start over an active addition. Test partial-delivery cancellation and reload. |
| Scope | Keep the editable 112 × 76 draft separate from the 108 × 72 game fixture recorded on PLOT-INSTALL. | Verify the actual package ID and mask before comparing map results. Retain PLAY-UI-FLOW and PLOT-INSTALL holds. |

**Can I improve this refinery, where will it fit, and what will change?** Start at the compact refinery. Exercise the shell today with existing site inspection and paid whole-revision refit. Keep appearance, revision replacement and additive construction distinct. Prototype the additive flow with inert test data until the [fixed-pad contract](plan_artist_parity_v2.md#fixed-pad-modular-installation) and the queue check are satisfied. Never expose a dead Install button or pass an addition through the refit or damage request.

Evidence from `debug_runs/rounds/closure_studio_prior/window_live.png` at 1280 × 720. Industry stays highlighted while Build is selected below. Petroleum occupies a nearly empty full-width row. Shops and logistics wraps over three lines. The strip says both 0 and No alerts. Eng, WX and PWR rely on decoding. Map · On competes with a visible minimap. The view proves layout at one moment. It does not establish input behaviour, usefulness during a crisis or large-text fit.

| Player step | Left rail and secondary view | Map | Bottom bar and exit |
|---|---|---|---|
| Select the refinery | Keep the current category dormant. Site header shows its actual revision thumbnail, state, output and main constraint. | Outline the pinned lot, street gate and selected equipment. | Show Inspect, Edit plot and current works when available. Return to selection on Back. |
| Edit plot | Replace the category browser with site-compatible kit families, search and Back to site. | Keep the plant visible. Outline the permitted yard and explain protected space on focus. | Name the site and active task. Separate Change appearance and Refit revision from Add equipment. |
| Compare | Select up to two kit cards. Compare footprint, cost, material shortfall, build duration and net throughput in the same units. | Hover or keyboard focus highlights feasible space without arming a tool. | Show the binding limit. If feed is exhausted, show zero predicted gain with the reason, even when rated capacity increases. Missing estimate reads Unavailable. |
| Position | Fold the browser to the chosen thumbnail and Change piece. | Ghost follows valid map input. Show footprint, clearance, aisle, flare ring, ports and door approach. Highlight the particular conflicting cells and name the conflict. | Rotate, adjust and cancel. First placement locks the ghost for review. No order, debit or reservation. |
| Confirm | Show a compact before/after summary with price and delivery dependency. | Keep access, nearby equipment and handles clear. | Explicit Order works. Disable on conflict, explain why and retain position after rejection. Suppress repeat submit while awaiting an answer. |
| Track | Return to the same site with a linked works row. | Locate the delivery or construction area on request. | Waiting for materials → In transit → Building → Online. Open the blocked haul in one action. Keep actual output separate from the forecast. |

Back or Escape unwinds one level, from locked placement to positioning, picker, site, then map. Restore search, scroll, selection and focus at each return. After submission, Back only dismisses the view. Cancelling an accepted order is a separate explicit works action with its cost shown. Switching site during a draft must never retarget it. Offer discard or stay. If a site disappears, drop the ghost and explain the loss.

## Rebuild the two main surfaces together

**Bottom bar owns the current task.** Keep one compact row at rest. With nothing selected show the highest actionable incident and entry points to the existing work areas. With a selection show identity, state, primary action and More. During a tool show its target, immediate consequence, blocker and confirm/cancel. Keep the hotkey next to the actual action. Remove irrelevant rotation and scaling hints, empty queue totals and repeated site facts. Preserve direct access to orders during placement without committing or losing the draft.

| Current destination | Proposed treatment | What must survive |
|---|---|---|
| Alerts and Events | One activity view with Needs action and History. Group repeats by cause and site. | Severity, timestamp, count, locate, source action and a readable history. Resolving an incident must not reorder the focused row under the pointer. |
| Build | Browse on the left. Use the bottom for placement and active works. | Industry catalog, pinned items and queue access independent of the current tool. |
| Intel, Air, Eng | Label Intelligence, Air and Engineering in an expandable work-area list. Pin frequent destinations. | Existing shortcuts, urgent state and selected unit context. Measure discovery before hiding any frequent item. |
| Logistics | Keep direct Orders access and the docked logistics workspace. | One-step jump to a blocked order, then return to the originating site. |
| Objectives, View and map | Give each one persistent entry. Put map layers and legend together. | Show active layer and restore focus after closing. Keep alerts reachable while the map is hidden. |

Retain collapsed, Peek and expanded states. Peek gives the cause and next action, expanded gives the list or comparison. A background change updates a badge without opening a window. Keep time, pause and speed stable on the top strip. Show changing weather, power and air exceptions there only when they affect a decision. Their full readings remain available on demand.

**Left rail owns discovery.** Keep Roads, Rail, Power, Defense, Industry, Shops and logistics, Ecology and Zones reachable. Give each a distinct silhouette, readable short label and focus cue. Test a wider label mode and a compact icon mode with keyboard-accessible labels. Never truncate a category into ambiguity. Separate drawing tools from catalog families visually. One selection opens the anchored browser at that family. Selecting another replaces its contents in place. Clicking the same category collapses it. Do not add another permanent column.

- First row holds search and a clear-filter control. Offer Recent and Pinned from the existing saved library. Preserve the last subcategory per family. Show active filter count and a reset action on empty results.
- Each tile shows the real variant, name, footprint and cost. Use a focused detail area for power, labour, products, access and one decisive restriction. Comparison aligns units and highlights differences. Sort deliberately, never reshuffle from live price or stock changes while browsing.
- A building gets a normalized three-quarter thumbnail and an optional footprint view showing street orientation, doors, access and scale. Equipment gets a silhouette, footprint and port overlay. Road tools show a cross-section and a short map sample. Vehicles show the exact model and fit. Avoid generic lightning icons as substitutes for distinct variants.
- Reuse the catalog thumbnail handle and HUD icon atlases. Cache by design, revision, orientation and size. Load visible entries first, reserve image space and use a labeled family fallback for missing art. Ignore late results for a former selection. No per-frame scene renders. Check cold open, scrolling, revision swap and missing artwork.
- Era and fit filters require authoritative data. Distinguish unknown, incompatible, temporarily unaffordable and blocked at this position. Never infer a lot-wide refusal from a single rejected cursor position.

## Secondary menus and information audit

Use one consistent path from summary to cause to action. Keep one expanded task surface by default. A comparison can pin its reference. On narrow displays replace siblings in place and preserve Back. Modal confirmation is for consequential actions. Tooltips supplement persistent labels. Pointer, keyboard and controller-like focus must expose the same reasons. No click-through, wheel zoom through lists, hidden focus or destructive default on Enter.

| Surface | Always visible | On demand | Remove or consolidate |
|---|---|---|---|
| Plant | State, actual rate, limiting cause, next useful action | Buffers, workforce source, grid, equipment health, history | Repeated nominal stats and healthy subsystem prose |
| Repair and refit | Target, missing materials, time and queue status | Bill, delivery, component and cancellation effects | Parallel status text in three windows |
| Haul and yard | Source → destination, load, priority, blocker | Route, reservations, truck and bay details | Repeated IDs and idle counters |
| Production and retrofit | Model image, line fit, batch and predicted finish | Recipe, design revision, costs and differences | Long flat model lists and repeated fit explanations |
| Trade, settlement and town | Offer or proposal, consequence, expiry and decision | Terms, standing policy and history | Repeating the same offer as an alert and a separate prompt |
| Map and overlays | Active layer, scale, legend and selected cause | Contributors, exact readings and filters | Duplicate toggles and unlabelled colour-only states |
| Options, pause and world setup | Current value, changed state, Apply and Back | Defaults, bindings and world preview | Navigation dead ends and unexplained disabled controls |

Before removing a field, record the decision it serves, source, frequency, alternate route and a task that fails without it. Keep urgent failures and irreversible costs visible. Hide repeated healthy values first. Update changing facts in place from immutable views. Distinguish loading, empty, stale, paused, pending, rejected and complete. Never replace missing data with a zero. Keep text, shape and contrast meaningful at night and without colour.

## Delivery order and ownership

1. **Baseline and plot pilot.** Trace plant_info_card.rs, facility_report, repair_window.rs and the refit queue. Capture the current site → compare → queue → remove path, including stock for only one job. Prototype the six plot states above. Verify fixed footprint and intact access. This can progress while PLOT-INSTALL is deferred.
2. **Bottom bar.** Work in src/gui/hud/context_tray.rs, ops_strip.rs, ops_strip_chips.rs and dock_shell.rs. Inventory shortcuts and every destination before moving any. Reuse gui/style tokens. Test Peek, expand, interrupted input, incident resolution and return focus.
3. **Rail and visual library.** Work in src/gui/hud/build_rail.rs, sim_build_picker_sheet.rs, sim_build_picker_panel.rs and icon_atlas.rs. Reuse existing search, saved recent/pinned, keyboard handling and thumbnails. Verify both refinery variants remain distinguishable at a glance. Do not hardcode catalog membership.
4. **Live plot work.** Only after the construction gate. Construction owns atomic validation and works. Views publish results. UI sends requests. Verify contested placement, truck delivery, reload mid-build, cancellation, commissioning and real throughput with adequate feed. Keep a constrained-feed control.
5. **Spread proven patterns.** First logistics, repair and machines, then production, trade and town, then overlays, menus and setup. Share card, comparison, queue and focus behaviour. Keep domain-specific decisions with their owners.

Serialize changes to shared focus, viewport and dock state through the HUD owner. Check SimulationViewportSyncSet and the active input owner before changing any schedule. Reuse Bevy UI and the existing snapshot path. Keep the old entry reachable until its replacement passes the same task. Roll back one surface at a time without changing saves or simulation data.

## Verification and sign-off

- Use the [existing seven task budgets](plan_play_ui_polish_v1.md#2b-task-goals-play-ui-flow). Distinguish the three-click rail discovery check from the two-step armed placement check. Retain the historic 6 × 5 check separately from the compact 28 × 19 tile design.
- Proposed pilot targets from a selected site, with a visible compatible kit and valid location, are one action to open Edit plot and at most five total pointer actions to submit including a separate confirmation. Record keyboard actions independently. Test search and blocked recovery separately. Record elapsed time, wrong turns, obscured targets and unintended commits before and after.
- Review 1280 × 720, 1920 and 2560 wide by day and night. Repeat the narrow case at 150% text. Check every destination with long names, empty lists, missing images, unavailable actions, competing alerts and a large queue. Keep the target, neighbours, door and manipulation handles visible. Let detail scroll before shrinking text.
- At map scale identify the office, gate, both tank groups, flare and expansion pocket without opening the inspector. Follow one disabled reason to its cause. Repeat with keyboard only. Check focus after dismissal, resizing, pause and site loss.
- For each run record build, scene, width, scale, input sequence, expected and actual outcome, screenshot path and owning card. Use the wrapped commands on each card. Reuse one capture session for UI-7, F7-F8, REV-FRONT and AD-11. Sign off independently. No screenshot alone proves interaction or commissioning.

## Board inventory

After the review, 255 active cards include 38 core UI cards. These cards cover player controls, presentation checks and UI ownership. 58 related cards supply facts, assets or test conditions. These are cross-references, not additional implementation assignments. Links open the owning wave. Run `node tools/validators/ticket_board.mjs <ID> --brief` for current scope.

| Scope | Bundle | Active cards |
|---|---|---|
| Core | Scoped follow-ups | [UI-TRAY-HINTS, UI-LIB-COMPARE, UI-PLOT-ENTRY, UI-STRIP-UNITS](coder_todos_v1.md#wave-132) |
| Core | Plot and refit | [PLOT-INSTALL](coder_todos_v1.md#wave-99), [PLAY-UI-FLOW](coder_todos_v1.md#wave-99) |
| Core | Bottom bar and session | [F7-F8](coder_todos_v1.md#wave-7), [UI-7](coder_todos_v1.md#wave-1), [PG-17](coder_todos_v1.md#wave-4), [REV-FRONT](coder_todos_v1.md#wave-17) |
| Core | Rail and build library | [LIB-2](coder_todos_v1.md#wave-6), [CSP-MENU](coder_todos_v1.md#wave-31) |
| Core | Focus, interaction and scaling | [CLICK-OFFSET](coder_todos_v1.md#wave-79), [AD-6-8](coder_todos_v1.md#wave-5), [COVER-EDGE](coder_todos_v1.md#wave-79) |
| Core | Layers and minimap | [AD-11](coder_todos_v1.md#wave-2), [MINIMAP-FLOOD](coder_todos_v1.md#wave-79), [AD-MASK-VIEW](coder_todos_v1.md#wave-81), [PG-14](coder_todos_v1.md#wave-2), [PG-6](coder_todos_v1.md#wave-10), [FEAT-5](coder_todos_v1.md#wave-14) |
| Core | Drawing and yards | [RD-LINE](coder_todos_v1.md#wave-18), [TY-2](coder_todos_v1.md#wave-5), [TY-LOTS](coder_todos_v1.md#wave-8), [TY-TIERS](coder_todos_v1.md#wave-76) |
| Core | Logistics, works and repair | [MACH-CARD](coder_todos_v1.md#wave-88), [ROAD-REPAIR](coder_todos_v1.md#wave-76), [REPAIR-BILL](coder_todos_v1.md#wave-80), [CHECK-DAM-OPERATIONS](coder_todos_v1.md#wave-94), [EQ-REPAIR](coder_todos_v1.md#wave-115) |
| Core | Production and equipment | [PROD-LIB-UX](coder_todos_v1.md#wave-105), [VUP-RETROFIT](coder_todos_v1.md#wave-108) |
| Core | Economy and settlement | [SETTLE-VIEW](coder_todos_v1.md#wave-72), [TRADE-VIEW](coder_todos_v1.md#wave-73), [GROW-CONTROL](coder_todos_v1.md#wave-83), [CSP-REQ](coder_todos_v1.md#wave-32) |
| Core | UI boundary and cleanup | [UI-DEV-SWEEP](coder_todos_v1.md#wave-99), [CS-3](coder_todos_v1.md#wave-21) |
| Related | Selection, model clarity and rendering | [LOD-HALO](coder_todos_v1.md#wave-7), [PLOT-LOD-HEIGHT](coder_todos_v1.md#wave-125), [DR-4](coder_todos_v1.md#wave-5), [DR-5](coder_todos_v1.md#wave-19), [DR-8](coder_todos_v1.md#wave-20), [MACH-LOOK](coder_todos_v1.md#wave-88), [MACH-ART](coder_todos_v1.md#wave-85), [DMG-LOOKS](coder_todos_v1.md#wave-111), [REV-SENSORY](coder_todos_v1.md#wave-17), [REV-DAMAGE](coder_todos_v1.md#wave-17), [CHECK-HULL-LOOK](coder_todos_v1.md#wave-98), [CHECK-STUDIO-PARITY](coder_todos_v1.md#wave-94) |
| Related | Building offers and variant availability | [CAT-7](coder_todos_v1.md#wave-31), [CSP-PRICE](coder_todos_v1.md#wave-30), [CSP-LIVE](coder_todos_v1.md#wave-30), [CSP-SAVE](coder_todos_v1.md#wave-30), [CSP-RIGHTS](coder_todos_v1.md#wave-30), [CSP-TRADE](coder_todos_v1.md#wave-31), [ART-SPATIAL-SERVICE](coder_todos_v1.md#wave-57), [KIT-NUMBERS](coder_todos_v1.md#wave-118), [SCALE-PLANTS](coder_todos_v1.md#wave-120) |
| Related | Inputs for capacity, condition and production | [PROD-TRACE](coder_todos_v1.md#wave-103), [PROD-OWNER](coder_todos_v1.md#wave-104), [PROD-KEY](coder_todos_v1.md#wave-104), [PROD-LINES](coder_todos_v1.md#wave-105), [PROD-BATCH](coder_todos_v1.md#wave-106), [PROD-HULLS](coder_todos_v1.md#wave-107), [EQ-RULES](coder_todos_v1.md#wave-112), [EQ-DAMAGE](coder_todos_v1.md#wave-113), [EQ-EFFECTS](coder_todos_v1.md#wave-114), [FB-6](coder_todos_v1.md#wave-6), [FB-9](coder_todos_v1.md#wave-10) |
| Related | Travel, access and works feedback | [TY-1](coder_todos_v1.md#wave-7), [TY-3](coder_todos_v1.md#wave-6), [TY-4](coder_todos_v1.md#wave-7), [TY-5](coder_todos_v1.md#wave-7), [FIRST-YARD](coder_todos_v1.md#wave-77), [MACH-WAY](coder_todos_v1.md#wave-85), [CHECK-ROAD-RECOVERY](coder_todos_v1.md#wave-94), [ROAD-GAME-LAB](coder_todos_v1.md#wave-54), [BRIDGE-REWORK](coder_todos_v1.md#wave-57), [DAM-REPAIR](coder_todos_v1.md#wave-80) |
| Related | Grid, trade, settlement and town causes | [PG-20](coder_todos_v1.md#wave-1), [PG-SAMPLE](coder_todos_v1.md#wave-16), [TRADE-GATE](coder_todos_v1.md#wave-68), [TRADE-LEVELS](coder_todos_v1.md#wave-69), [TRADE-DEALS](coder_todos_v1.md#wave-70), [TRADE-AI](coder_todos_v1.md#wave-72), [TRADE-CURRENCY](coder_todos_v1.md#wave-74), [SETTLE-PROJECT](coder_todos_v1.md#wave-69), [SETTLE-SOURCE](coder_todos_v1.md#wave-70), [SETTLE-SELL](coder_todos_v1.md#wave-71), [SETTLE-BUY](coder_todos_v1.md#wave-72), [GROW-NEED](coder_todos_v1.md#wave-82), [GROW-PLACE](coder_todos_v1.md#wave-83), [GROW-WAR](coder_todos_v1.md#wave-83), [GROW-CATALOG](coder_todos_v1.md#wave-84), [GROW-STREETS](coder_todos_v1.md#wave-84) |

Merged checks remain with PLAY-UI-FLOW (EDIT-ROADS, REFIT-QUEUE and PLAY-UI-SCALE). Keep Python Artist Studio navigation, dashboards, debug panels and art tooling outside the game shell. Options, pause and world setup need a separate implementation scope if the audit finds gaps. Wave 132 covers the four named fixes only. Changing navigation, docking or the overall layout requires separate scopes. UI-7 and F7-F8 are review only.
