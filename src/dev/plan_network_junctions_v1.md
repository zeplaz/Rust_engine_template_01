# PLAN-NETWORK-JUNCTIONS-v1 — automatic junctions for roads, rail and power lines, shown in the ghost

| Field | Value |
|:---|:---|
| **Id** | **PLAN-NETWORK-JUNCTIONS-v1** |
| **Status** | **ADOPTED** 2026-12-01 (J-0…J-2, J-4, J-5) · residual **J-3** → #37 PG-1 · **J-6** later |
| **Builds on** | [`plan_roads_v1.md`](plan_roads_v1.md) (l.137 nodes at every crossing, l.186–187 auto-works + snap highlight, R-6 crossing rules) · [`plan_corridor_link_intent_v1.md`](plan_corridor_link_intent_v1.md) |
| **Used by** | [`plan_power_grid_v2.md`](plan_power_grid_v2.md) PG-1 |
| **Sequence** | [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) **#38** |

## 0. What exists (survey 2026-11-30)

- **Roads and rail already join on commit.** `CorridorNetwork::add_segment` puts a shared node where:
  - a new line ends on a span (`JOIN_SNAP_TILES` 0.75), or an old line ends on the new one;
  - two lines of the same class properly cross (skipped for limited access, so a motorway crossing gets an overpass deck).

  Trucks can turn at those nodes. Road and rail never share nodes; a road over rail is a level crossing (a delay only). Tests exist.
- **The ghost does not show any of it.** `check_corridor_path` labels level crossings, overpasses and rail junctions, but a plain road/road crossing hits `_ => continue`: no label, no marker. The preview never computes the nodes `add_segment` will make. The only hint is the cursor turning amber when `cursor_joins_line`.
- **Nothing draws a junction.** Each span is its own strip, so crossings render as overlapping strips. The only junction geometry is the overpass/bridge deck. Interchange art is an open residual.
- **Dead registries.** `roads/intersections.rs` `IntersectionRegistry` (head/tail markers only, read by tests), `rail/junction.rs` `RailJunctionAuthority::register_switch` (never called), and `infrastructure/transport/junction.rs` (authoring only).
- **Power lines have no junctions.** They snap only to the grid; a connection happens only when an endpoint floors to the same `pwr_x_z` key. There's no tee, no edge split, and crossing lines just overlap.

## 1. Design — one kernel, typed adapters (anti-clone rule)

`network_junction` kernel (pure functions, no ECS) shared by every line tool:

```
plan_joins(existing_spans, new_polyline, class_rules) -> Vec<PlannedJoin { at, kind, on_existing, on_new }>
   kind: EndOnSpan (T) · SpanCrossSpan (X) · EndOnEnd (L/continue) · GradeSeparated (overpass) · LevelCrossing · Tee (power)
```

- **Class rules per adapter:**
  - road: X/T joins except limited access, which is grade separated;
  - rail: switches at joins, level crossing with road;
  - power: tee only when the voltage matches, otherwise a "needs transformer" warning; crossing lines of different circuits overlap with no join.
- **Preview** calls `plan_joins` on the ghost every time the path changes and draws a marker per join (junction disc, overpass glyph, level-crossing glyph, tee dot, warning).
- **Commit** uses the same planned joins. The road adapter feeds `add_segment` (it already does the same maths; the logic moves into the kernel and `add_segment` calls it, so preview and commit cannot disagree). The power adapter splits the existing utility link and adds a node.

## 2. Phases

| Phase | Scope | Accept |
|:---|:---|:---|
| **J-0 kernel** | extract join maths from `add_segment` into `network_junction`; `add_segment` calls it; existing corridor tests unchanged | **DONE** — callers `corridor_network.rs` `add_segment` + kernel tests T/X/motorway/level-crossing |
| **J-1 ghost markers** | preview runs `plan_joins`; markers for junction / overpass / level crossing / rail switch; road/road crossing labelled "junction" in the per-stretch check; snap target highlighted before click (roads l.187) | **DONE** — `visual_authority::push_planned_join_markers`; `check_corridor_path` labels `junction` |
| **J-2 junction look** | road junction geometry: intersection pad/cap at nodes with degree ≥3 (flat + PixelWorld), lane paint stops at the pad; rail switch glyph; replaces overlapping strips | **DONE (flat)** — pads via `road_junction_tiles` in `sync_executed_road_paths`; PixelWorld/lane-stop residual |
| **J-3 power tees** | power adapter: snap to mid-span, split link, tee node; voltage mismatch warning; crossing circuits do not join | **DEFER → #37 PG-1** (`JoinKind::Tee` reserved) |
| **J-4 junction cost (roads)** | per-junction delay for non-motorway tiers (roads l.101) in road flow; junction count in the corridor check readout | **DONE** — `RoadFlowBook.junction_mul` + dump `junction_edges` / `junction_delay_mul_max`; sheet `jN` |
| **J-5 cleanup** | delete or wire `IntersectionRegistry`, `RailJunctionAuthority`; one junction book derived from the corridor graph | **DONE** — `sync_junction_books_from_corridor_system` after execute |
| **J-6 interchange (later)** | motorway interchanges/ramps (RD-9 residual) | — |
