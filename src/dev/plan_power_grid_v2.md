# PLAN-POWER-GRID-v2 — one power grid, easy to build, decent to look at

| Field | Value |
|:---|:---|
| **Id** | **PLAN-POWER-GRID-v2** |
| **Status** | **PROPOSED** 2026-11-30 |
| **Builds on** | archived `plan_power_grid_construction_ux_v1`, `plan_power_grid_art_assets_v1`, `design_power_line_construction_ux_v1`, `design_power_targeting_v1` (all in `docs/archive/2026-11-repo-cleanup/src-dev/`); live design notes `design_power_voltage_picker_v1.md`, `design_power_map_overlay_v1.md`, `design_power_tier_bands_v1.md` |
| **Uses** | [`plan_network_junctions_v1.md`](plan_network_junctions_v1.md) (shared snap + junction kernel for lines) |
| **Sequence** | [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) **#37** |

## 0. What exists (survey 2026-11-30)

- **Two grid models that never meet.**
  - (A) ECS `ElectricalGrid` (`entities/production/power/`) does load, shedding, hydro output and the nuclear failure ladder. Its membership is "any building within 48 tiles of a transformer or line host", not topology.
  - (B) `UtilityGraph` (`infrastructure/utility/`) is what player-drawn lines feed. Its BFS starts from nodes whose key contains "plant", but placing a plant adds no node, so the first node becomes the source. A facility counts as connected only if a node sits on its exact origin tile. `VoltageClass` only changes stroke colour.
- **Placement:**
  - Plants and substations use the generic building placement, with no grid hint and no auto-connect.
  - Lines take N clicks plus Shift-click. The rubber-band only shows with Ctrl held.
  - There is no snap to poles, nodes, plants or substations, no collision checks and no cost or bill.
  - `ghost.rs` is a stub.
- **Damage:** only lines can be damaged; transformers and substations have no damage path (board §5c #7).
- **Visuals:**
  - Flat view: gold ribbons only, with no poles or pylons.
  - PixelWorld: no power lines at all. A power plant is one grey mast; transformers and substations have no distinct look.
  - Production GLBs exist for the substation yard, transformer, PWR kit, cooling tower and stack, but nothing turns them into atlas tiles or voxel massing.
  - There are no hydro, solar, wind or gas building configs. `hydro_plant_v1` and `nuclear_plant_v1` are DamFlood stub ids.

## 1. Target

A player picks a plant, drops it, drags a line from it toward a town; the line snaps to the plant, follows terrain with poles
every span, tees into the existing line it touches, shows what it will connect and what it costs, and the town lights up when the
hauled works finish. On the map you see pylons and sagging cables; at night lit towns vs dark islands.

## 2. Phases

| Phase | Scope | Accept |
|:---|:---|:---|
| **PG-0 one grid** | `UtilityGraph` becomes the topology truth; plants, substations, transformers are graph nodes placed with the building (node on footprint port, not exact origin tile); ECS grid reads membership from the graph (delete 48-tile radius); source = real plant nodes; voltage classes connect only through a transformer/substation | tests: line from plant to factory powers it; HV line into a town without a substation does not; island cut still shown |
| **PG-1 easy placement** | line tool: drag with live rubber-band (no Ctrl), click-to-add bends, double-click/Enter to finish; **snap** to plant/substation ports, poles and mid-span (tee) via the junction kernel; "connects A → B, N poles, cost X, voltage HV" readout; terrain/water/building collision → Risky/Invalid; plant/substation ghost shows nearest grid + "auto-connect" offer (one click lays the short spur) | operator: plant → town in ≤ 3 actions; no Shift/Ctrl needed |
| **PG-2 works + cost** | lines and poles get a works bill (steel/concrete/cable) hauled by trucks, like roads; build stages visible (poles first, then cable) | play: line energises when its works complete |
| **PG-3 look — lines** | pole/pylon glyphs at spans in flat view; PixelWorld: instanced pole (MV) / lattice tower (HV) voxel props + cable segments with sag; voltage class reads by structure size, not only colour; damaged span = dropped cable | eye check both views |
| **PG-4 look — buildings** | atlas tiles + voxel massing for substation yard, distribution transformer, coal/gas plant, hydro powerhouse, nuclear (from the existing GLBs through the MCP bake → promote pipeline); cooling tower / stack props; lit/unlit night variant | eye check; no placeholder masts left for shipped plant types |
| **PG-5 plant roster** | building configs for hydro powerhouse (replaces `hydro_plant_v1` stub), gas turbine, solar field, wind turbine; real outputs (replace `variable_renewable_placeholder`, `steam_system_placeholder`) | each type buildable and producing in a sandbox |
| **PG-6 targeting + damage** | transformer/substation damage + repair (board §5c #7): blast/fire damage, "knockout darkens {district}" preview, repair queue; nuclear manual SCRAM + direct-hit SCRAM; transformer loss → LOOP | test: one transformer kill darkens its district; repair restores |
| **PG-7 night read** | lit vs dark districts at night from island state; outage toast already exists | eye |

## 3. Rules

- One topology writer (utility graph). The ECS electrical side reads membership; it does not keep a second radius graph.
- Line commit goes through the construction funnel like roads (works bill, stages).
- Visuals read graph + damage snapshots; they never write back.
