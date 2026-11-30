# PLAN-FIRE-TRAY-STYLE-CARD-v1 — CRAFT RECOVERY

| Field | Value |
|:---|:---|
| **Id** | **PLAN-FIRE-TRAY-STYLE-CARD-v1** |
| **Status** | **CRAFT RECOVERY** — polish + flow; not a recolor |
| **Authority** | Hybrid tokens + jewel grammar + columns/dividers/info flow |

## Color (hybrid)

**Primary chrome** (ops strip, tray, Fire, WorldGen sheet, selection):
- Void / chassis: `#000000` / `#060808` / `#0A0C0A` / `#0C1212` — **no gray slate, no brown**
- Cyan ink `#5EE0DC` — live readouts, body / stage text
- Muted cyan-teal `#4A7878`
- Purple wire `#D946EF` — primary rules, selection, panel outline (not gold)
- Terminal green `#5DCA31` — Primary jewel fill (dark punched text), progress, ACT / READY

**Sub-panel accents** (WorldGen group labels / section rules, Fire chips, WX):
- Magenta `#E11D74`
- Phosphor `#10B981`
- Amber WX `#E9C46A` / hot `#DC38B8` — hold/warn only, not primary chrome

## Craft grammar (required)

### Jewel button
- **Unlit:** recessed deep fill, muted stencil text, darker rim (shadowed-off glass)
- **Lit:** backlit accent fill, dark punched text (`#060808`), bright rim
- **Fade:** ~80ms filament lerp on state change
- **WX hold:** ~1.25 Hz blink while held (duty ~65% on)

### Layout / flow
- Fire: registry column | vertical purple divider | editor; grab 30px; rows left-align labels, right-align actions
- Tray: `[OBJ] [VIEW]` | purple wire | tabs; Peek feeds 1–3 lines
- Operator path: idle → FIRE open → **NEW +domain** (auto-select + arm targeting) → click map → (WX confirm) → Stage/Execute · Esc exits targeting then panel

### Symbols
Status dual-coded: glyph + color (`●ACT` green, `◆QUE`, `▲WX!` amber flash) — never color-only.

## Layout constants (kept)

Fire default **520×300** (min **480×280**; resize **L/R/bottom + corners**; **fixed** fonts; drag from 30px grab — bar never wraps; NEW chips in registry), bottom `tray_h+10`, registry ~**148–220px**, tray **30/64/136**, OBJ card ~**280px**. One-shot Completed/Aborted packages auto-delete.

## Deferred

NATO map splines, APP-6 frames, mechanical audio — after console chrome feels polished.
