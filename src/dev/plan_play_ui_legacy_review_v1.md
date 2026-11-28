# PLAN-PLAY-UI-LEGACY-REVIEW-v1 — play chrome triage

| Field | Value |
|:---|:---|
| **Id** | **PLAN-PLAY-UI-LEGACY-REVIEW-v1** |
| **Status** | **P0 SHIPPED** (hotkeys + time + tray/OBJ + fire drag/Z) · **P0 residual** drag on logistics/AI/front · **P1 OPEN** |
| **Trigger** | Operator: F7/F8 dead, no FIRE button, time controls missing, left OBJ jank, bottom bar gone, undraggable windows |
| **Designer packet** | [Legacy HUD review](eb464090-9f91-4f31-87ab-3ba2e2eda475) — confirms P0 causes; we claimed F7/F8 for fire (packet suggested F5) |

## Root causes (P0)

| Symptom | Cause | Fix |
|:---|:---|:---|
| F7/F8 “do nothing” | Hardcoded fire keys collided with `InputBindings` F7=tile labels, F8=world gen; panel `ZIndex(40)` under HUD 750+ | Fire owns F7/F8 via bindings; world gen→F2, labels→F3; ZIndex 960 + drag |
| No FIRE UI | Ops strip had no open affordance | **FIRE** button on ops strip |
| Slow/pause/speed missing | Time zone click was empty; no transport buttons | « / ❚❚ / » + `[`/`]` + click readout = 1× |
| Left objectives jank | Tall emoji rail always in collapsed chrome | Rail retired; **OBJ** on bottom tray |
| Bottom bar “janked” | Collapsed tray set **root** `Visibility::Hidden` | Tab strip always visible; body only peeks/expands |
| Fire window not draggable | Missing `HudPanelDrag` | Added + Close chip |

## Inventory (play UI)

| Piece | File | Verdict |
|:---|:---|:---|
| Ops strip | `in_game_hud` + `simulation_shell_phase2` | **keep** — time + FIRE added |
| Build rail | same | **keep** |
| Context tray | same | **rework** — always show tabs (done); body copy still thin |
| Left narrative stack | `LeftContextStackBody` | **combine** — open via OBJ / `` ` ``; retire tall rail (done) |
| Fire Control drawer | `gui/fire_control` | **keep** — bindings + chrome button |
| Logistics targets / orders | `logistics_*_panel` | **keep** — F6 / Shift+F6; confirm drag in P1 |
| AI explain | `ai_explainability_ui` | **keep** — Insert |
| Keybindings options | `options_keybindings_ui` | **keep** |
| Minimap chrome | minimap Bevy | **keep** — already titled/draggable |
| SHADE / HEIGHT ops chips | ops strip | **review P1** — overlap risk on narrow widths |
| World gen drawer | editor | **keep** — rebound F2 (not play chrome) |
| Scenario script F10 | editor | **retire from play defaults** if still reachable |

## P0 residual (designer P0-8)

| Item | Note |
|:---|:---|
| `HudPanelDrag` on logistics orders/targets, AI explain, front selection | Fire done; these still hotkey-only / undraggable |
| Esc cascade closes Fire Control before pause | not wired yet |

## P1 (next)

1. Narrow ops strip: overflow / wrap when SHADE+HEIGHT+FIRE fight alerts.
2. Open logistics/AI from tray (not only hotkeys); shared floating-panel chrome kit.
3. Fold left-stack narrative into tray Alerts/Events body; despawn expanded left column.
4. Designer pass: bottom tray density + OBJ panel as floating card instead of 400px column.
5. Retire `ui_windows` stub / orphan `OpsStripOrdersPendingText`.

## Operator check

```text
cargo run -p proc_A_dine01
  F8 / FIRE  → Fire Control visible + draggable
  F7         → targeting ON, panel open
  « ❚❚ » / [ ] / P  → speed + pause
  OBJ / `    → objectives panel
  bottom tab strip always visible
```
