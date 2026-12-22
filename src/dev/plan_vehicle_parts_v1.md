# PLAN-VEHICLE-PARTS-v1: moving parts and part damage

| Field | Value |
|:---|:---|
| **Status** | **ADOPTED** 2026-12-22. The operator chose that [part damage changes play](#adopted-rules). |
| **Request** | Operator, 2026-12-22: vehicles need moving parts and components (engine, tyres) that can be damaged. A tank needs a turret that turns. |
| **Builds on** | [3D units](plan_3d_units_v1.md) (vehicle grammar, U-2 to U-6) · DX-7 (parked per-unit damage) |
| **Board** | Done: VPART-SPLIT, VPART-AIM · Wave 65: VPART-2D, VPART-3D, VPART-EDITOR, VPART-HITS · Wave 66: VPART-EFFECTS, VPART-TRUCKS · Wave 67: VPART-LOOK, VPART-CARD |

## What exists

| Needed | Today | Source |
|:---|:---|:---|
| Separate parts | Yes. Hull, turret with pivot, barrel with elevation pivot, wheels or tracks, attach points | `assets/configs/vehicles/grammar/*.ron` |
| Parts that move | Listed with pivots since VPART-SPLIT. Nothing draws them turned yet | `vehicle_voxel_mesher.rs` `mesh_vehicle_state` |
| Something to aim at | Yes, since VPART-AIM | `formation.rs` `Formation::aim` |
| Tanks in 3D | No. 3D draws trucks and trains. Military units are flat symbols there | `render/pixel_world/roads.rs` |
| Tanks on the 2D map | Yes, one sprite per living member, turret drawn into the hull | `formation_view.rs` |
| Engine or tyre damage | No. A formation has one strength number. A truck has none | `formation.rs` `Formation`, `orders/model.rs` `Vehicle` |

## Moving parts (display only)

1. **Split, do not re-model.** The vehicle mesh stays one shared mesh and lists which vertices belong to the turret, the gun and each wheel or track, with their pivots from the vehicle file. At rest it is today's shape. Wheels and tracks are listed by side, so a broken one can be shown on its own.
2. **Aim comes from combat.** The resolver publishes the tile each formation fires at. It is the only writer. Display turns turrets toward it at a set rate in sim time, so pause stops them. With no target the turret returns to the front.
3. **2D uses two layers.** The sheet baker already draws from the vehicle file, so it can bake hull and turret apart. The game puts the turret cell for the aim on top of the hull cell for the heading. The one-piece sheets installed on 2026-12-22 stay until then.
4. **3D bodies.** One body per living member, with the turret, a short gun recoil when firing, and turning wheels.

## Adopted rules

A damaged part changes what the vehicle can do.

| Part | When lost |
|:---|:---|
| Engine | The vehicle cannot move. Its guns still work |
| Track or tyres | One side slows it. Both sides, or any track, stops it |
| Turret | It cannot turn. The vehicle can only fire while standing still, and only straight ahead if it cannot move either |
| Gun | The vehicle cannot fire |
| Hull | The vehicle is lost, as today |

- **Owners.** Formation members: `combat_resolve_system`, which already owns strength. Trucks: the order simulation, which already owns `Vehicle`. Blasts send a request to each. Display and UI only read.
- **Rules file.** `front_balance_v1.ron` lists the parts of each unit kind, how tough each is and what it costs to lose. Combat must not read the drawing files, so a test checks that list against the vehicle files. Art edits cannot change balance.
- **Strength stays the total.** Part damage follows from losses and never takes strength itself. Each loss goes to a member and part in a seeded order.
- **No double counting.** Firepower uses the strength of members whose gun works. With no lost parts that equals strength, so today's numbers hold.
- **Movement.** A formation moves at the pace of its slowest vehicle that can still move. A stopped vehicle stays on its tile and does not fire once the formation leaves it behind. It rejoins after repair. If none can move, the formation stops.
- **Repair.** Formations repair in supply and out of contact. Trucks repair at a depot. Engine and gun take the longest. There is no spare parts cargo in the game, so repair costs time, not goods, until one exists.
- **Scale and saves.** Only damaged vehicles store a record. An older save loads as undamaged.

| Alternative | Why not |
|:---|:---|
| Show damage only | Cheap, but a smoking engine that still drives at full speed misleads the player |
| Test each shell against the 3D shape | Results would depend on drawing. DX-7 already rules it out, and it does not scale to thousands |
| Health per vehicle instead of strength | Rebalances all of combat and AI at once |

**Failure behaviour.** A unit kind with no parts listed keeps whole-vehicle losses. An unknown part name in the rules file is refused at load.

**Verification.** Same seed, same parts lost. With all effects off, the current combat tests give the same numbers. A truck that loses its engine stops, holds its load and reports why.

## Design review

- **Player agency.** Pull back a crippled tank, repair it, or fight on with what works. Trade-off: more to watch, so formations repair by default and orders stay per formation.
- **Room in the world.** A stopped truck takes up road until it is towed or repaired. Trade-off: one hit can block a street, so the first version pulls it to the verge where there is room.
- **Simulation readability.** The turret shows who is being fought, smoke marks the engine, a bare wheel marks the tyre. The unit card names the part and the effect. Trade-off: small parts vanish at far zoom, where the symbol carries one damaged mark.
- **Play check.** Two tank formations meet: turrets swing to each other before the first losses, one tank stops with a broken track while its turret keeps turning, and it moves again after repair.

## Slices

| Id | Track | Slice | Needs |
|:---|:---|:---|:---|
| VPART-SPLIT | B | Mesher returns moving groups with pivots | — |
| VPART-AIM | B | Combat publishes the tile fired at | — |
| VPART-2D | B | Hull and turret sheets, turret drawn by aim | VPART-AIM |
| VPART-3D | B | Military bodies in 3D with moving turrets, recoil, wheels | VPART-SPLIT, VPART-AIM, U-3 |
| VPART-EDITOR | C | Vehicles page: turn the turret, raise the gun, move pivots | VPART-SPLIT |
| VPART-HITS | B | Losses land on members and parts. No effects yet | VPART-AIM |
| VPART-EFFECTS | B | Lost parts limit speed and fire, formations repair | VPART-HITS |
| VPART-TRUCKS | B | Blasts stop or slow trucks, depots repair them | VPART-HITS |
| VPART-LOOK | B | Smoke, bare wheels, stuck turrets, drooping guns | VPART-EFFECTS, VPART-TRUCKS, VPART-3D |
| VPART-CARD | C | Unit card names the part, the effect and the repair | VPART-EFFECTS, VPART-TRUCKS |
