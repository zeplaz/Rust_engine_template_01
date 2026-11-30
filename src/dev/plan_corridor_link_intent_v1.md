# PLAN-CORRIDOR-LINK-INTENT-v1 — reconnect gaps, don’t nudge waypoints

| Field | Value |
|:---|:---|
| **Id** | **PLAN-CORRIDOR-LINK-INTENT-v1** |
| **Status** | **ADOPTED L0–L4** — 2026-11-30 · tip = closest-to-goal inside from→to band · near-goal skip only when linked · dam dump: gravel+rail `connected` (tick≈4478) |
| **Parent** | [`plan_roads_v1.md`](plan_roads_v1.md) (RD-6 / RD-8 follow-on) |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §0a |
| **Authority** | Corridor tool kernel stays sole judge (`check_corridor_path` / `assist_route` / `commit_*`). This plan owns **link intent + gap loop + rebuild**, not new grade physics. |

## Problem

`StretchVerdict::Blocked` is correct (grade / cut / water). Today commit **skips** blocked stretches → silent **partial lines**. Player/AI/scenario then look “built” while logistics runs stubs / cross-country. Scenario waypoint nudges paper over DamFlood; that must not be the play model.

After flood / blast / rubble, segments die; trucks/trains idle unless something **re-owns** the missing link.

## Non-goals

- Softening grade limits or auto-accepting Blocked stretches into the network.
- Hand-authored RON bend lists as the production path (fixtures may still use known-good corridors).
- Cloverleaf / interchange art (stays RD-9 residual).

## Design

```text
LinkIntent { owner, kind, from_site|tile, to_site|tile, tier|rail }
  → assist_route(from, to)
  → check_corridor_path
  → commit buildable only
  → GapReport { blocked[], open_ends[], connected? }
  → if !connected: retry from last open node / alternate corridor (budget N)
  → if lost segment on intent path: re-queue repair or new assist detour
```

Single book sole writer (e.g. `CorridorLinkBook`); AI `PaveLeg` / `RailLink` and player “link sites” / scenario step feed **intents**, not raw polylines (raw line tool remains for freehand draw).

## Phases

| # | Slice | Who | Exit |
|:---|:---|:---|:---|
| **L0** | Spec + dump: after any commit, record blocked stretches + whether network path exists between ends | coder | dump `corridor_links` / extend `roads.placements` with `gaps[]`; unit test partial path |
| **L1** | `CorridorLinkBook` + retry loop (assist → commit → recheck, max attempts / sim budget) | coder | AI `PaveLeg` goes through intent; disconnected ends leave open intent not silent success |
| **L2** | Player surface: sheet/tray shows gap reason + “retry assist” / remaining blocked count | designer + coder | blocked stretch never looks “done” |
| **L3** | Rebuild on loss: segment destroy / bridge fall / rubble on intent path re-arms intent (repair queue or detour) | coder | dam burst or blast on link → intent active until connected or abandoned |
| **L4** | Scenario: optional `LinkCorridor` step (sites/tiles + kind) replaces brittle multi-`PlaceCorridor` for DamFlood HQ→dam | coder | DF dump: `connected=true`, `leg_road_share` mid-build > 0 without hand bends |

## Invariants

1. One writer per book / queue; ≤8-param systems; no cross-domain god-system.
2. Blocked never becomes network geometry.
3. Logistics remains consumer of network stamp — no UI→sim shortcut.
4. Honest exits: ADOPTED only with production caller `file:line`.

## Proof

- Unit: assist fails → intent open + gap reason; assist succeeds → connected + works queued.
- Dam playcheck: HQ↔dam (or yards) `connected`; rail StandingHaul still optional.
- AI faction scene: one `PaveLeg` that would partial-commit today leaves a visible open intent.

## Related

- Tool: `src/construction/corridor_tool.rs`
- AI: `src/ai/faction/infrastructure.rs` (`build_line`)
- Scenario: `PlaceCorridor` / future `LinkCorridor`
- Board finish: DamFlood logistics visibility residual
