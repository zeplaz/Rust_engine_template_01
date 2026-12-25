# Artist v2 plans — point-by-point coverage

Sources: W = plan_artist_workflow_v2.md (primary spec), R = plan_artist_review_v2.md (guide + acceptance), P = plan_artist_parity_v2.md.
Passes: A = Studio model+canvas (running), B1 = Studio shell/view/refresh/nav, B2 = Studio workspaces (Role, Equipment, Materials, Operations), C = Studio export/parity (studio_promote, game_test, PAR-0 fixture), G = Rust placement (running), D = Rust package/pose/damage/roles, S = refinery acceptance scenario tests, X = decision-gated (not coded without operator decision).

## Geometry (W "Geometry before controls") — pass A
- A1 Separate commands: Resize lot, Generate shape, Apply saved shape, Generate complete design, Generate details.
- A2 Buffer dimension typing until a valid committed pair (no half-typed width resize).
- A3 Capture old resolved heights before changing a dimension; materialize as Custom edits; keep original recipe for explicit reuse; keep inactive records; refuse lossy conversion; check edit limits + project round trip.
- A4 Preserve origin, street direction, camera scale, doors, tags, yard, lights, equipment, finishes, links, seed. New bays empty; no automatic detail on expansion.
- A5 Shrink: outline every clipped object (full rotated spans, yard, attachments, inactive edits); default Cancel; offer reposition or explicit crop with removal list as one undo; reject split pieces, dangling endpoints, empty building; never resurrect on regrow.
- A6 Generate on a copy: reserve equipment cells, mount support heights, clearance, doors, tags, yard openings, user locks; ground needs open space, roof needs support; share PlacementLayout/placement_problem/review with manual edits; replacement mode lists removals per object and keeps hard locks; never overlapping; report first blocked bay + repair action; saved shapes fit only by explicit alignment; compare added/removed/blocked before Apply; Cancel changes neither history nor seed.
- A7 Test matrix: non-square, offset, stepped, hollow lots; rotated tanks; roof vents; clipped connections; repeated seeds; zero-change apply; undo/redo; generated and custom shapes obey identical exclusions.

## Targeting (W "Targeting and rotation") — pass A
- A8 One hit resolver for hover, press, keyboard, context commands.
- A9 Hover/Tab labels next action, highlights full target; cycle order equipment → attachment/opening → use tag → yard/shape → height; explicit layer selection beneath an object.
- A10 Click equipment under any Plan brush = inspect, no mutation; drag past threshold, keep grab offset; paint-through modifier targets compatible lower layer with preview; reject support-breaking change.
- A11 RMB/Delete removes only highlighted target; tag cleared before floor lowered; one storey per gesture; no fall-through after failure; miss leaves brush; Esc = drag → selection → brush.
- A12 Stroke visits a bay once, one undo, keeps tool; shows blocked cells; no whole-courtyard/multi-part erase without explicit group selection.
- A13 Space/Enter inspect or apply; shortcuts never fire in text fields; Lighting and Strikes keep their explicit modes.
- A14 Yard: connected-region contours with holes, restrained patterned fills from yard_fills, in map AND draft; blocked cells held apart; area + reason on hover; tests diagonal contact, interior voids, narrow passages, occlusion.

## View rotation (W) — pass B1
- B1.1 View left / right / Reset view on every Building draft host: Plan, Materials, Lighting, damage, comparison, Review. Yaw per workspace, outside Study.
- B1.2 Quarter turns; rotate scene before projection; depth order, normals, facings, doors, lights, strike markers consistent; inverse-map pointer and cursor travel; swap display dims on odd turns.
- B1.3 Yaw in preview cache key; reject stale async frames; sync comparison cameras; authorship/packaging/hashes unchanged by view.
- B1.4 R labelled "Rotate next piece" / "Rotate selected piece", never camera; authored site orientation is a separate placement command.

## Shell, layout, refresh (W "Toolboxes and layout", "Quality and refresh") — pass B1
- B1.5 Step shortcuts Plan → Role & Game Link → Materials → Lighting → Review & export; direct return to any step; catalog admin behind Tools.
- B1.6 Top strip: draft name, unsaved state, undo/redo, step shortcuts, Tools, current review action; labelled overflow menu before clipping name or hiding Save.
- B1.7 Left toolbox groups: Select, Shape and height, Openings, Use tags, Courtyard, Process equipment; one active brush with name + shortcut; one group expanded; pins, group scroll and last brush per workspace; reachable section headers.
- B1.8 Center: shared selection plan/draft; independent zoom/pan; Split / Plan only / Draft only; selected bay stays visible when a dock opens.
- B1.9 Inspector: selection-driven properties (dims, support, ports, finish, conflicts, valid actions); library default vs placed instance; multi-select mixed values + affected count.
- B1.10 Bottom line: bay coords, metric units, active action, RMB target, validation summary; errors persist until resolved/dismissed; selecting issue frames element and offers return.
- B1.11 Layout collapse order by logical size: inspector first, then secondary view; one dock at a time when narrow; no clipped actions/hidden focus/overlapping popups/horizontal form scroll (test at 1280×720, 1600×900, 2560×1440 logical sizes).
- B1.12 Readability: 4 px grid, aligned fields, tabular numeric columns, metric units, severity colour paired with text/symbol, disabled-command reason on focus and hover.
- B1.13 Refresh: outlines immediate; pointer motion coalesced per frame; recompute only on input change; async previews keyed by draft revision + view; drop obsolete; old result never replaces new selection; last valid render kept with visible updating/error state.
- B1.14 Interaction cost harness: cold open vs warm p50/p95 over 30 edits; targets p95 < 50 ms selection, < 100 ms ghost; full preview timed separately; during slow rebuild switch drafts/undo/change material with zero stale frames accepted.
- B1.15 15 production destinations (W table) each with landing/return behaviour; route tests for empty library, missing prerequisites, dirty form, Cancel, Apply, Back, focus restoration; return to same draft, step, brush, zoom, selection, undo stack; unavailable commands explained inline; repeat with missing asset and failed import.
- B1.16 Tk event tests: focus, missed clicks, rapid drags, delayed redraws, route return.

## Workspaces (W "Artist workflows", "Equipment and game meaning", "Damage and Materials") — pass B2
- B2.1 Role & Game Link step between Plan and Materials; compact link summary in Process; unlinked drafts allowed.
- B2.2 Role: compare current and candidate recipes beside the same plan; inputs, outputs, power, staffing, buffer, footprint conflicts, missing stages; Preview / Apply / Unlink / Return to plan; missing requirement actionable (opens Equipment) even when saveable.
- B2.3 Role shows plan-derived occupied area, envelope, access, heights, yard, utility sockets, recipe coverage vs requirements; change role / revise plan / save variant; discrepancies highlighted spatially; block only unsupported game export with reason. Applying a role preserves work; a template proposes a new draft (R).
- B2.4 Resolved profile values (power, workers, buffer) and deltas beside role selection; inherited vs recomputed; hide duplicate geometry inputs (P Roles).
- B2.5 Equipment browser: required / installed / optional filters; search by function or kit; group by family, recipe slot, model, variant; cards with scale reference, dims, connection types, capacity with units, mount, clearance, ports, missing deps, available geometry, finish; ghost previews actual material, occupied area and connectors.
- B2.6 Placed inspector (instance mode): swap, add compatible attachment, turn, move, finish, reset, remove; show lost connections before replacement; cosmetic vs simulation change labelled; reachable from Plan and from Role missing requirement.
- B2.7 Materials: pick wall in plan or draft; scope section / brush / elevation / building; highlight all affected faces before apply (2D and draft); facade styling moves here (door position/span stay in Plan).
- B2.8 Facade variants: blank, single, paired, divided, ribbon, gabled opening, infill; preserve structural openings; base → local override → reset resolution; orphaned overrides listed after geometry change.
- B2.9 Library, generator, local texture, sign editing reachable from same inspector; signs as anchored overlays (text, drawing, pixel grid) with bounds, layering, readability, missing fonts, atlas refs, damage visibility; Lit and map-channel previews; before/after under fixed lighting.
- B2.10 Explain Studio-only features before export; prepare compatible copy preserving original; disable unsupported export explicitly.
- B2.11 Operations projection in Review: dated projection label; selecting a bottleneck highlights machine/port/route; return to Plan keeps selection; predictions without an authoritative model hidden with the missing input named.

## Damage (W, P) — A + D
- A15 Preview uses PK-0 origin rule (not any-bay); review filtering and support loss compared origin vs distal.
- D1 Rust tests: intact, partial, origin destroyed, non-origin destroyed, repaired; camera/finish/LOD cannot trigger an incident; preview strikes never write gameplay.
- X1 Intact/impaired/wrecked/removed tiers, scorch, exposed internals → needs PK-0 amendment.

## Export and parity (P) — pass C (Python) + D (Rust) + G (Rust placement)
- C1 Export distinguishes editable lot, occupied bays, reserved open areas, playable tile mask; enlarged empty margin leaves cost, IDs, doors unchanged; show exported origin and padding; canonical export extent with explicit lot offset, padded once.
- C2 Show exact game limits (tiles per axis, bays per tile) in Studio before export; invalid equipment placements shown before export.
- C3 Equipment instance identity separate from coordinate keys (stable ids survive move).
- C4 Every facade/sign slot traced; unsupported marked Studio-only with location + preview; explicit fallback required before publish.
- C5/D2 PAR-0 asymmetric refinery fixture: empty interior tile, mixed courtyard tile, primary door, rotated tank crossing tile boundary, second identical tank, finish, outlet, blank margin; assertion table source → promotion → catalog → placement → draw; locate first divergent reader.
- D3 Pose: quarter turns; area corners, directions and ports transformed once; asymmetric partial tiles tested separately from exact-size variants.
- D4 Rotated multibay exclusion, mounts, keep-outs, finish IDs, outlets agree between Studio and engine.
- G1 One resolved footprint for player, AI, scenario; holes never filled; mismatch rejected with coordinates; frontage, reserved space, ports, equipment bounds validated before mutation.
- G2 Commit/demolish/undo occupy and release exactly the mask; courtyard usable; save/reload of hollow asymmetric at non-zero turn; pinned revision; catalog copies report variant size.
- G3 Tests: L wing against a road, accessible central court, adjacent anchors at four rotations; old rectangular assets unchanged.

## Acceptance (R "One acceptance scenario") — pass S
- S1 Automated refinery scenario: L-shape, empty courtyard, asymmetric entrance, two-bay machine with off-centre port, overlapping use tag, painted window, local sign; record IDs, dims, seed, cells, support, ports, materials before editing.
- S2 Steps 1–3 and 6 in Studio tests (orbit/return/pick per workspace/rotate machine with port/cancel; grow by two with diff; shrink cancel; generate preview/undo; height brush stays active; finish change/undo; remove highlighted layer; courtyard area plan vs draft; failed edit names part and keeps last valid revision).
- S3 Steps 4–5 split between Role/placement (blocked entrance cells before commit, usable courtyard) and damage parity (origin vs distal; preview vs package vs placed; reload/rollback).

## Decision-gated (X) — not coded without operator decision
- X1 Damage tiers beyond origin rule (PK-0 amendment).
- X2 Modular refit via site_upgrade.rs (P2; needs stable IDs, revision pinning, migrations).
- X3 Runtime limiting-stage equations / per-stage capacity, part health ownership, save migration (P "Operating roles").
- X4 Raising the 6×6 tile limit (audit first).
- X5 Runtime wall-finish/sign reader in package (needs package data extension under PAR-SCHEMA).
- X6 Charts (R: deferred until Plan, game buildings and Materials pass the scenario).
- X7 4 m bay → game cell rounding for mixed tiles (construction + pathing owners agree).
