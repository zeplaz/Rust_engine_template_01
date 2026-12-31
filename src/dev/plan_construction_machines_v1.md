# PLAN-CONSTRUCTION-MACHINES-v1: machines that open the way

| Field | Value |
|:---|:---|
| **Status** | **ADOPTED** 2026-12-24 in outline, at the operator's request. Prices and rates are a first pass and not confirmed. |
| **Request** | Operator, 2026-12-24: detect or prevent a work site that trucks cannot reach. The repair job then sends construction equipment that slowly grades the ground until trucks can get in. Diggers, a front end loader, a grader and a bulldozer come from the vehicle pipeline as its test. Yards store them; the depot buys and sends them. |
| **Why** | `batch_1224r`, dam map: a repair stopped at 6 of 104 tiles with 8,349 concrete in the depot, because no truck could reach the drop point. Nothing told the player. |
| **Builds on** | [Yard tiers](plan_truck_yards_v1.md#yard-tiers) · [Vehicle parts](plan_vehicle_parts_v1.md) · ground orders (`terrain/ground_deform.rs`) · shared works bill (`construction/corridor_works.rs`) |

## What happens when a site is cut off

1. **Prevent.** Material is unloaded beside the building, never in the gap. A repair does not close the last way to its own drop point.
2. **Detect.** A site that waits for material without a way in says so on its card, on the map and in the event list, with the tile and the cause: rubble, crater, slope, deep water or a missing road.
3. **Try the cheap answer.** Another drop point on reachable dry ground beside the site is used if there is one.
4. **Open a way.** Otherwise the game plans the least work from the nearest reachable road to the drop point: tiles, height to cut and fill, and time. Deep water is never filled by itself; the card says that a bridge or lower water is needed.
5. **Do it.** Machines work from the reachable end inward, tile by tile. Trucks follow as soon as the way is open.

The same rule holds for repairs, new buildings and road works, and for every side.

## Machines

| Machine | Work | First pass |
|:---|:---|:---|
| Bulldozer | Pushes rubble and soil, fills craters, rough levelling | Fastest at short moves; tracks; slow on the road |
| Excavator (digger) | Cuts slopes, digs, loads rubble | The only one that cuts a steep slope |
| Front end loader | Carries loose material, loads trucks | Faster on the road; weak at cutting |
| Grader | Finishes the surface, mends worn road | No bulk earth; makes the way faster to drive |
| Road roller | Rolls the surface of a new road ([road stages](plan_truck_yards_v1.md#road-stages)) | Moves no earth |

- Work is measured in cubic metres. Each machine has a rate per kind of work; several share a job.
- A crew with hand tools does the same work at about a tenth of a machine's rate, so no side can be stuck for good.
- Rates, prices and speeds sit in one data file.

## Land orders from the player

The Ecology menu has a submenu for each machine. Bulldozer: level ground, clear rubble, fill craters. Front loader: move loose rubble, raise ground.

- A drag marks a box of up to 20 x 20 tiles. The preview shows what is dug and what is raised, the earth in m³ and the time. Nothing changes before the button is let go.
- Roads, rails, buildings, yards, ruins and water are left out. An order that cannot be done says why.
- The ground jobs do the work, with a machine or a hand crew. Pointing at open work with a tool in hand shows how far it is; Delete stops it, and the work done so far stays.

## Who owns what

- **Order simulation:** a machine is a vehicle there, with a machine kind and no cargo. It keeps roads, floods, damage, repair and saves, and stays the only writer of vehicle positions.
- **Construction:** owns the ground jobs. It asks the order simulation to send a machine and pushes ground orders in small steps. `drain_ground_deform_system` stays the only writer of the ground.
- **Display:** reads both. Blades, arms and buckets move for show only.
- **Failure:** a machine that is lost or called away leaves the job open with the work done so far. A save keeps the job and its progress.

| Alternative | Why not |
|:---|:---|
| A second system that moves machines | Would copy roads, floods, damage and yards |
| Open the way at once for a price | Hides the cause, and leaves nothing to decide |
| Never let a site be cut off | A blast or a flood must be able to cut a road |

## Yards and purchase

- A depot buys a machine from its own stock (steel and machinery) and parks it in a bay. It takes the space of two trucks.
- By default the depot sends the nearest free machine. The player can choose, send, call back or switch this off for a yard.
- A workshop in a paved yard repairs machines sooner (TY-TIERS).

## Art

- The vehicle format gets **implements**: named parts with a pivot, a rest angle, a range and an optional parent, so a stick hangs on a boom and a bucket on a stick.
- Five families: `dozer_01`, `excavator_01`, `loader_01`, `grader_01`, `roller_01`, true to size in metres. Same input, same shape.
- Artists edit implements and give a machine its role in the Studio: [vehicle workflow](plan_studio_editors_v1.md#vehicle-workflow).
- Review before use: every family in eight directions, at rest and working, beside a truck. The operator accepts the look.

## Design review

- **Player agency.** Buy machines early or make do with slow hand work; choose which site comes first. Trade-off: machines take bays and steel from trucks.
- **Room in the world.** The way in is real ground: it can cross a yard or open land and stays as a track. Trade-off: it is planned round buildings and lots and shown before work begins.
- **Simulation readability.** The blocked tile, the planned way and the machine at work are all on the map. Trade-off: detail is on the card, not on the map at far zoom.
- **Play check.** Break the dam road. The site says what blocks it, a bulldozer leaves the yard, the ground levels tile by tile, and trucks follow.

## Slices

| Id | Track | Slice | Needs |
|:---|:---|:---|:---|
| MACH-WAY | B | Plan the way in and say what blocks a site | — |
| MACH-ART | C | Implements in the vehicle format, four families, review sheets | — |
| MACH-MESH | B | The game reads and draws implements | — |
| MACH-FLEET | B | Machine kind on vehicles: buy, park, send, call back, save | MACH-MESH |
| MACH-JOB | B | Ground jobs that machines or a hand crew work off | MACH-WAY, MACH-FLEET |
| MACH-LOOK | B | Machines at work in 3D and on the 2D map | MACH-JOB, MACH-ART |
| MACH-CARD | B | Yard card: buy and send; site card: blocked, planned way, progress | MACH-JOB |
| MACH-LAND | B | Ecology menu: the player marks land for the bulldozer or the front loader | MACH-JOB |
