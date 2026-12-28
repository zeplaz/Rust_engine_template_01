# PLAN-PLAY-UI-POLISH-v1 — top strip, bottom tray, left rail, windows: one tidy look

| Field | Value |
|:---|:---|
| **Id** | **PLAN-PLAY-UI-POLISH-v1** |
| **Status** | **PROPOSED** 2026-12-01 — Fire Control frame fix landed same day (UI-0) |
| **Owner** | `designer` (layout / look) + `coder` (Bevy UI) — UI boundary guide [`prompts/guides/ui_boundary_guide_v1.md`](../../prompts/guides/ui_boundary_guide_v1.md) |
| **Couples** | [`plan_fire_tray_style_card_v1.md`](plan_fire_tray_style_card_v1.md) (palette, jewels) · [`plan_air_defense_v1.md`](plan_air_defense_v1.md) §10 (AIR pill, Air tab) · AGENTS "Play UI only" |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §3b — program **#41** (ids **UI-***); lanes / pickup order in board §3.0 · sequence wave **W7** ([`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)) |

## 0. Review (DamFlood play captures, 1296 × 759 window, 2026-12-01)

The play UI works but reads as a set of dev widgets, not one product. Concrete problems:

**Top ops strip** (`gui/hud/ops_strip.rs`)
1. **Codes instead of words**: `WX r0.0 s0.0` (rain / snow raw values — the compact format kicks in below 1920 px wide, so
   most windows see it), `INTEL routes off c 1.00` (a congestion proxy), `PWR —`, `◆0 ◆0 ALERTS 0` (two unlabeled counters
   next to a labelled one), `T+01472 RUN v=10.0x`.
2. **Uneven groups**: wide empty gaps between pills, different paddings, some pills outlined in magenta, some plain text,
   the `FIRE` pill a solid magenta block; no consistent height / baseline.
3. **Mixed glyph sets**: `«`, `▯▯`, `»`, `◆`, `⊞` from different fonts / sizes beside text buttons.

**Bottom tray** (`gui/hud/context_tray.rs`)
4. `OBJ` and `VIEW · Voxel` sit beside the tabs as if they were tabs; a lone `▲` far right; the tray bar spans the window
   but holds a few small outlined chips.
5. **`Diag` tab** in the play UI (breaks AGENTS "Play UI only").
6. Tabs are outlined chips with a green fill when active — a third button style next to the strip and the rail.

**Left build rail**
7. Labels overflow / clip (`Defense`, `Industry` wider than the button); dark boxes with no icon; no clear selected state.

**Floating text over the map**
8. `SEL All Buildings Civilian Military` filter strip and a gold `cursor -` box sit on the map near the minimap — the cursor
   readout is a debug widget (`debug_cursor_readout.rs`); the filter strip has no frame.
9. A thin magenta frame runs round the whole map viewport (map fill rect) — reads as a debug outline.

**Windows**
10. **Fire Control**: resize zones were painted — two filled magenta squares at the bottom corners and 35 % magenta strips
    down both sides and the bottom (a thick uneven second border) + a 2 px magenta column divider. **Fixed (UI-0)**: zones are
    invisible with a resize cursor on hover; divider 1 px subtle; one clean 1 px frame, same as the minimap window.
11. Window chrome differs per window (minimap title bar vs Fire Control top bar vs facility card).

## 1. Direction

One small design system applied everywhere (tokens in `gui/style/` — palette already exists):

- **Type**: one UI font + one mono for numbers; three sizes (title / body / small).
- **Spacing**: 4 px grid (4 / 8 / 12 / 16); one bar height (top 32 px, tray tab row 28 px).
- **Frames**: 1 px `border_subtle` for panels; magenta only as the **accent** (active tab underline, focused window
  title rule, alerts) — not on every edge; one corner radius (2 px) or none, everywhere the same.
- **Buttons**: one family with states (idle / hover / active / disabled), icon + label; pills = the same button in a
  compact form.
- **Words, not codes**: every strip value is a short readable label + value + unit, with a tooltip for detail
  (`Rain 0 mm/h · Wind 4 m/s`, `Power 120 / 180 MW`, `Routes: off`).
- **Icons**: one icon atlas (the power HUD icon atlas exists) for transport, alerts, weather, power, map, air.

### Affordances and signifiers

An **affordance** is an action the player can take. A **signifier** tells them where and how to take it. Every interactive element needs a discoverable cue before input and a legible result afterwards. Reserve button styling for actions.

| Affordance | Signifier before input | Result or blocked state |
|---|---|---|
| Expand or collapse a tray | Visible chevron, labelled tab and keyboard focus outline | Chevron and selected tab reflect the open state. Escape returns focus. |
| Move or resize a window | Title-bar grip, corner mark and matching pointer | Show bounds while dragging. An invisible hit area alone is insufficient. |
| Place or cancel a route | Endpoint handles, snap marker, confirm and cancel hints | Preview the affected tiles. Mark invalid segments with a pattern and reason. Confirm submits intent once. |
| Investigate a saturated route | Queue count and a labelled location link | Focus the affected location. If none is known, show plain text and preserve the camera. |

**UI-7 review.** At each scheduled width in daylight and darkness, ask a reviewer to identify an available action before hovering, explain a disabled action, and predict the result. Try pointer and keyboard. Check focus, selection, pending, rejected and completed states. Distinguish status by shape or text as well as colour. Pair screenshots with an interaction observation because stills cannot prove input or feedback timing.

Follow the [feedback cycles](plan_program_sequence_v1.md#increasing-feedback-cycles) for delayed outcomes. Keep confirmations visible long enough to inspect in the tray when the simulation is accelerated.

### Keep the work area visible

Show enough context to judge the [space being shaped](design_build_place_feel_v1.md#shaping-a-site). Keep the active handle, destination, affected neighbours and route visible together. Use compact labels near the action, with details in the existing tray. Let players dismiss or isolate overlays, pause to inspect and return to the same selection and zoom. Avoid automatic camera moves when an alert arrives.

In UI-7, try editing beside the tray and each screen edge at the narrowest width. A reviewer should be able to trace an entrance and compare two layouts without repeatedly moving panels. Check that hiding an overlay leaves the underlying street, square or yard legible.

## 2. Slices

| Id | Slice | Size | Accept |
|:---|:---|:---|:---|
| **UI-0** | Fire Control frame: invisible resize zones + resize cursor; 1 px subtle divider | S | **DONE** 12-01 (code; eye check pending) |
| **UI-1** | **Tokens**: type sizes, spacing, bar heights, frame / accent rules, button state colours in `gui/style/` (extend `UiPalette` / `widgets.rs`, no second style module) | S | **DONE** 12-02 — `UiSpacing` / `UiPalette` / `widgets` tokens; strip/tray/rail heights+fonts+borders alias tokens (rebuild still UI-2/UI-3) |
| **UI-2** | **Top strip rebuild**: groups left (time: pause / play / speed as icon buttons + `Day 3 · 14:20 · ×10`), centre (alerts with one counter + severity colour), right (Weather, Power, Intel, Air, Map pills — icon + short value, tooltip detail); no compact codes at any width (pills drop text before they show raw numbers) | M | **DONE** 12-02 — words not codes; Air pill deferred to AD-11 |
| **UI-3** | **Bottom tray rebuild**: tabs as one underlined tab row (accent underline on active), `View` and `Objectives` moved to the strip or the tray header right, collapse chevron in the header, consistent tray height; remove the `Diag` tab from play (dev builds only) | M | **DONE** 12-02 — underline tabs + header-right cluster; Diag already gone |
| **UI-4** | **Left rail**: icon + label buttons sized to fit (or icon-only with tooltip when narrow), clear selected state, same button family | S | **DONE** 12-02 — 72 px rail; gold accent selected |
| **UI-5** | **Map-overlay text**: give the selection filter a small frame and place it in the strip / tray; remove the `cursor -` debug readout from play (hover info goes to the tooltip); drop the magenta map-viewport outline (or make it the subtle border) | S | **DONE** 12-02 — framed Select strip; cursor readout off; subtle map frame |
| **UI-6** | **One window chrome**: shared title bar (title, drag, min / close), 1 px subtle frame, accent rule under the title when focused, invisible resize zones + cursor — used by minimap, Fire Control, facility card, logistics, AI explain, future Air console | M | **DONE** 12-02 — `window_chrome` metrics + frames on minimap / FC / facility; resize already invisible (UI-0) |
| **UI-7** | **Eye pass**: stills at 1280 / 1920 / 2560 wide, day and night, in DamFlood (strip, tray each tab, rail, each window) — `debug_runs/ui_polish/` | S | operator sign-off on the stills |

Order: UI-1 → UI-2 → UI-3 → UI-4 / UI-5 → UI-6 → UI-7. UI-2 / UI-3 should land before the AIR pill / Air tab (air-defence
AD-11) so those are built in the new style.

## 2b. Task goals (PLAY-UI-FLOW)

A step is one click, key press or panel action on the real input path. Goals are the counts the
headless walk must stay at or under. Pointer and keyboard are counted apart. The operator play
check at 1280 × 720 still has to agree with these counts.

| Task | Pointer goal | Keyboard goal | Disabled reason | Cancel | Pending state |
|:---|---:|---:|:---|:---|:---|
| Place a building | 2 | 2 | preview refuses commit | Esc / right click drops the ghost | ghost locked in Adjust |
| Draw and confirm a road | 3 | 1 | line tool ignores clicks off the map | Esc clears the path | rubber band and stretch checks |
| Give and re-prioritise a haul | 6 | 6 | submit without a source | close the draft | order row pending |
| Open a blocked haul and reach its cause | 1 | 1 | logistics data unavailable | prompt clears when hauls recover | tray line names the spot |
| Start a repair | 1 | 1 | whole building, or another side's | Stop | waiting for materials |
| Buy and send a machine | 2 | 4 | no machine on the card | Esc | tile mark before Enter |
| Change speed and pause | 2 | 2 | none | pause again resumes | paused clock |

Keyboard place locks with one click, then Enter commits.

## 3. Rules

Play UI only (AGENTS): no dev / debug panels or toggles in play builds. UI reads snapshots, never writes sim. Narrow
systems: the strip publishes from one snapshot per domain (weather, power, alerts) rather than one system reading all.

## 4. Production and library widgets

Added 2026-12-26 with PROD-MODEL (model, line, run, batch). These are the parts the production interface is built from. Each is one shared widget in `gui/style/`, used wherever it appears; the layout is set by PROD-LIB-UX and the data comes from the line summary of PROD-LINES. Entries follow the [catalogue entry standard](plan_studio_editors_v1.md#every-catalogue-entry).

| Widget | Where it appears | Shows | Signifier before input | Result or blocked state |
|---|---|---|---|---|
| **Library card** | Build library, run picker | Picture at play size, name, cost, time, what it needs | Whole card is one button with a focus ring; pinned and recent marked by a shape | Selected card keeps its mark. A disabled card says the one thing missing. |
| **Model entry** | Run picker | A library card plus fit chips, cost and time per unit, last batch quality | Same as the library card; quality as a word and a figure | Unresearched or unavailable models stay listed, disabled, with the reason. |
| **Fit chips** | Model entry, run order, unit card | One small labelled chip per upgrade part carried | Chips that can be toggled look like toggles; fixed ones are plain labels | A part not yet researched is shown crossed with "needs research". |
| **Run order** | Run picker, after a model is chosen | Model, fit, count, doctrine, expected cost, time and quality | Count by stepper and typed number; doctrine as three labelled choices with their effect in words | Confirm sends one request. Missing inputs are listed before confirming, not after. |
| **Line row** | Plant card | Line number, model picture and name, progress, rate per day, last batch quality | A chevron opens its queue; an empty line reads "Idle: choose a model" as a button | Paused shows the reason ("waiting for steel"). Retooling shows time left and makes nothing. |
| **Run queue** | Under a line row | Runs in order with count and state | Drag grip and move-up, move-down keys; a cancel mark per run | A started run can be stopped, not reordered. "Repeats" is shown on the last run when nothing follows. |
| **Batch badge** | Line row, delivery notice, unit card | Batch number, model, quality as word and figure | Plain label; a link when a batch record can be opened | Poor, average and good differ by word and shape as well as colour. |
| **Unit batch line** | Formation card | "From batch 14 · good" and the fit | Plain text beside the existing strength lines | A breakdown caused by a poor batch says so. |
| **Line mode switch** | Line row | Build or Retrofit, with the retool time a change costs | Two labelled choices; the cost is shown before confirming | A line with a run in progress says what will be lost or finished first. |
| **Retrofit order** | Run picker, when the line is in retrofit mode | Model, parts to fit as fit chips, hulls from stock or recalled from a named formation, count, parts needed and time | Source as two labelled choices; a formation is picked from a list or the map | Missing parts are listed before confirming. A formation in a fight is listed, disabled, with the reason. |
| **Hulls away line** | Formation card | "6 hulls at Plant 2 for retrofit · back in 3 days" | Plain text with a link to the plant; a cancel button | Cancel returns hulls unfitted. Strength shown counts only hulls present. |
| **Lines summary chip** | Top strip or tray, where plants are listed | "3 of 4 lines running" | Same pill family as the other strip values | Opens the first idle or paused line. Words drop before raw numbers show. |

Rules for all of them:

- Keyboard and pointer reach every action. A run can be ordered without the pointer.
- Nothing here writes the simulation; every action is a request, shown as pending until the owner answers.
- At 1280 × 720 with 150 percent text the plant card scrolls its lines; it does not grow over the work area.
- A line that needs the player (idle, paused, retool done) is findable from the strip without opening every plant.

| Id | Slice | Size | Accept |
|:---|:---|:---|:---|
| **UI-8** | **Library card as one shared widget**, used by the build library first (no new look), then by the run picker | S | Build library looks and behaves as before; one widget definition |
| **UI-9** | **Plant card lines section**: line rows, queue, pause and retool states, from the published line summary | M | After PROD-LINES. Step goals from PLAY-UI-FLOW |
| **UI-10** | **Run picker**: model entries, fit chips, run order | M | After PROD-LIB-UX. Order a run in the step goal it sets, by keyboard |
| **UI-11** | **Batch badge and unit batch line** on delivery notices and formation cards | S | After PROD-BATCH |
| **UI-13** | **Retrofit**: line mode switch, retrofit order, hulls away line | M | After VUP-RETROFIT slice 3. Recall, fit and return by keyboard |
| **UI-12** | **Lines summary chip** in the strip or tray | S | After UI-9 |

Order: UI-8 → UI-9 → UI-10 → UI-11 / UI-12. Cards are opened from the PROD-LIB-UX result.
