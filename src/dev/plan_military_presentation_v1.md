# PLAN-MILITARY-PRESENTATION-v1 — fronts, control and combat you can read and want to watch

| Field | Value |
|:---|:---|
| **Id** | **PLAN-MILITARY-PRESENTATION-v1** |
| **Status** | **PROPOSED** 2026-11-30 |
| **Builds on** | [`plan_front_combat_v1.md`](plan_front_combat_v1.md) (sim; graphics row l.204, `UnitSymbol` l.168) · [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) · archived `plan_unit_member_v1` ("members not visible", operator choice pending) and `minimap_unit_marker_visual_spec_v1` |
| **Couples** | [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) (who is hostile → tint/colour) · [`plan_voxel_damage_v2.md`](plan_voxel_damage_v2.md) VD-8 (wrecks) · board §5c #5 FoW/real force markers |
| **Sequence** | [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md) **#39** |

## 0. What exists (survey 2026-11-30)

- **Sim data is decent:**
  - `Formation` carries kind (7 unit kinds), strength, morale, supply, posture, tile, target, **`engaged`**, fortify and dug-in.
  - Members (`FormationMember`, 2–4 per formation) have slots, steering and overwatch.
  - Fronts (`FrontSegment` cells + polylines) and per-cell `CellOwnership` exist, and so does a per-slot control grid.
- **Combat leaves no trace.**
  - `resolve.rs` throws away each step's `Outcome` (fired_at, hit_from, broke, rallied, destroyed).
  - A destroyed formation despawns with no event.
  - There are no VFX, no sound and no log entry for ground combat. `ShotPulseBook` tracers exist but only a dev module feeds them. `push_combat` audio exists but only ballistics, warheads and drones call it.
- **Fronts look flat.** `world_map_front_mesh.rs` draws one unlit vertex-colour mesh: flat quads (contested orange, firm two-faction mix), with no glow, dash, smoothing or pulse.
- **No territory or zone-of-control tint anywhere.** No renderer reads `CellOwnership` or the control grid.
- **Units are placeholders.**
  - Flat view: a fixed 20 px APP-6-style frame with bars; nothing shows `engaged`.
  - PixelWorld: greybox coloured box columns (the "voxel guys" placeholder).
  - Members are never drawn, and the minimap "units" layer plots logistics freight.
- **Vehicle pipeline is reusable.**
  - `VehicleAtlasCatalog` is family-generic (8 facings, empty/full × day/night). `truck_view.rs` is tied to logistics ids.
  - `ural_01` military truck art is on disk.
  - There's no tank, APC or artillery art.

## 1. Target read

At a glance: who owns what (soft territory tint with a crisp, animated front line), where fighting is happening (pulsing
contact, tracers, impacts, smoke, sound), and what the forces are (real vehicles and squads moving on the map, not boxes). Zoomed
out: clean symbols and front ribbons. Zoomed in: actual tanks, APCs, trucks and infantry squads.

## 2. Phases

| Phase | Scope | Accept |
|:---|:---|:---|
| **MP-0 combat event stream (sim)** | `CombatEvent` messages from `resolve.rs` per step (shot: from→to, weapon class; hit; broke; rallied; destroyed with position/kind); `FormationDestroyed` before despawn; `engaged` kept. One writer (combat), consumers read | test: a fight emits shots + hits; destroyed emits before despawn |
| **MP-1 territory + ZoC tint** | control overlay channel: soft per-faction territory tint from the control grid (blurred edges, alpha by control strength), contested cells hatched; zone-of-control halo per formation (faint ring by kind range); toggle in front controls; colours from faction palette, hostility from relations | eye: ownership readable at every zoom; no flat block colours |
| **MP-2 front line look** | smoothed front polyline (Chaikin/spline), two-tone ribbon (each side's colour) with a soft glow; contested stretches animate (flowing dashes / pulse); thickness by pressure; arrows for active pushes; same geometry draped in PixelWorld | eye: line reads as a front, not tile edges |
| **MP-3 fight feedback** | from `CombatEvent`: tracers + muzzle flashes + impact puffs (feed `ShotPulseBook` for flat, GPU particles for PixelWorld), artillery impacts reuse blast dust, engaged formations pulse their symbol/halo, combat audio by weapon class through `push_combat` (distance + zoom attenuation), event-log entries ("3rd Mech engaged at …", "unit destroyed"), minimap contact flashes | eye + audio: a fight is visible and audible from far zoom |
| **MP-4 symbols cleanup** | `UnitSymbol` shared by flat + PixelWorld billboards (front_combat l.168); size scales with zoom band; engaged/suppressed/broken states; selection and order lines; delete the greybox box columns and DamFlood test-harness "dry formations" once scenarios spawn real forces (DamFlood promote P3) | grep: no greybox unit columns; symbols identical in both views |
| **MP-5 units as vehicles** | military vehicle families in the atlas catalog (MBT, IFV/APC, SP artillery, AA, recon car, military truck = `ural_01`); a `formation_view` that spawns member proxies from `FormationMember` (like `truck_view` does from logistics) with facing from movement/target, firing pose, wrecks on destroy; infantry as small squad sprites; zoom band switch: symbols far, vehicles near | play: armour moves as tanks with facing, fires, leaves wrecks |
| **MP-6 military art** | AssetSpecs + MCP bake for the military families (8 facings, damaged/wreck states, night) | validate-report green; families promoted |
| **MP-7 minimap forces** | real formation markers on the minimap (clusters far, individuals near; board §5c #5), filtered by FoW once recon exists | eye |

Sim stays authoritative; presentation reads `Formation`, members, control grid, fronts and `CombatEvent` and never writes back.

## 3. Open questions

1. Infantry: draw individual soldiers or squad sprites? (archived `plan_unit_member_v1` left this open). Proposed: squad sprites per member slot.
2. How many vehicles per formation on screen: one per member slot (2–4) or more for show? Proposed: members only (honest).
3. Combat audio budget at high sim speed: cap concurrent voices, aggregate distant fights into one "battle ambience" bed.
