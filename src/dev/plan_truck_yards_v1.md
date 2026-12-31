# PLAN-TRUCK-YARDS-v1 — parking lots and truck yards

**Why:** trucks waiting at a depot stood on the junction its roads start from, stacked on each
other. Depots need yards: paved lots with bays, joined to the road by a real road, where trucks
park and queue. Players must be able to build and extend them.

**Product stance (operator):** lots are paint-built like zones (drag tiles), cost materials like
any works, show in 3D (paving, painted bays, kerb), and their way in is a real road, not an
off-road ramp.

## Status

| Row | What | Status |
|-----|------|--------|
| **TY-1** | Automatic depot yard: pad beside each HQ, off the junction and its roads (`site_staging::attach_depot_yard_system`, `DepotYard` bays); legs start/end in it; Gravel driveway to the road through the link book (`CorridorLinkCommand::Driveway`); voxel layer `render/pixel_world/yards.rs` (slab, kerb, bay lines); standing trucks parked in bays (`truck_view::park_trucks_in_yard_bays`, `ParkedHeading`) | **IN CODE** — eye check on dam playcheck |
| **TY-2** | **Lot paint tool**: `BuildTool::Lot` (build picker Roads → Yards, road sheet list). Drag a box (`construction/lots.rs`: `lot_paint_input_system`, `check_lot_ghost_system`); ghost in the yard layer (bays + lit kerb when it fits, red slab when not); rules: ≤ 12 tiles a side, not on water / road + verge / footprint / pad / yard; release → `LotPlanQueue` → `site_staging::lay_lot_plans_system` | **IN CODE** — no materials bill yet (lots are free); eye check open |
| **TY-3** | **Extend a yard**: a plan that squares off a yard (same span, touching edge; `grown_box`) grows it — pad tiles and `DepotYard` re-laid over the union, levelled again; any other free plan is a standalone `TruckLot` with its own Gravel driveway | **IN CODE** |
| **TY-4** | **Lots in logistics**: a depot parks trucks in its bays plus those of `TruckLot`s touching its yard (`site_bays`; truck view + yard card). Over capacity: idle trucks wait in the depot shed, hidden (`InDepotShed`; operator call 12-11, replaces the drawn shoulder queue). AI depots over capacity for 120 sim steps ask for one more row / column, a side per try (`ai_extend_full_yards_system`) | **IN CODE** |
| **TY-5** | Works sites' laydown pads drawn as gravel lots with bays (`yards::yard_tris`), material bins and a crew hut (`yard_look`); see [Work yards](#work-yards) | **IN CODE** |

## Rules

- Construction owns lot tiles and bays (`src/construction/`, one writer: `site_staging`); rendering
  and presentation read them, never write.
- Roads into lots enter through the plan queue (construction invariant 3) — the driveway link.
- Narrow systems (≤ 8 params): tool input, validation, commit, bay layout and drawing are separate
  systems.

## Yard tiers

Proposed 2026-12-23 at the user's request; numbers are a first pass and not yet confirmed.

| Tier | Price | What it gives |
|---|---|---|
| Gravel | 10 Gravel a tile, the same as a gravel road. The base's own yard is free | Parking bays |
| Paved | 13 Gravel and 2 Cement a tile, the same as a paved road; an upgrade pays the difference | Trucks pull in and out faster, and rain does not slow them in the yard |
| Yard buildings | Each its own bill | Workshop: faster truck repairs. Shed: trucks under cover. A fuel point only makes sense once trucks use fuel; today they do not |

- Buildings are placed one by one inside a paved lot and take bay space, so a player trades parking
  for service.
- The base yard keeps basic repairs, so nobody is locked out without a workshop.
- Agency: players choose which yard to improve. Room: buildings use the yard's own ground.
  Readability: surface and buildings show the tier without opening a card.
- Build order: gravel price (TY-LOTS), paved surface, workshop, then the others if they earn a place.

### Workshop

Planned 2026-12-24 from the code; not built. Numbers wait for the user's answer.

- **Today** (`orders/truck_parts.rs`): repairs cost no goods and have no queue. Engine 600 s, each tyre
  side 240 s, 300 s more for a truck stopped on the road.
- **Size and bill:** 2 x 1 tiles inside a paved yard, covering 5 to 6 bays. 20 Cement, 10 Steel,
  4 Machinery. One per depot, clear of the storage row and the entrance.
- **Effect:** trucks standing at that depot repair twice as fast. Trucks stopped on the road get no bonus.
- **Owner:** construction. A `YardWorkshop` entity; covered bays leave `DepotYard`, so readers of bays
  stay as they are. Finished and waiting workshops are saved.
- **Player:** a tool under Yards with ghost and price; the card removes it. Removal is immediate, no refund.
- **AI:** with two or more damaged trucks, pave the yard, then build if it can pay and keeps enough bays.
- **Trade-off:** Agency: which depot trades parking for repairs. Room: uses the yard's own ground.
  Readability: a shed stands where bay lines were, and the card counts trucks in repair.
- **Order:** repair rate; core and restore (`construction/yard_workshops.rs`); then sync, tool, card,
  drawing, save and AI.
- **Play check:** damage two trucks at a paved depot and place a workshop; the bays drop and an engine is
  repaired in half the time.
- **Not in this version:** blast damage to the workshop.

## Work yards

Asked for by the operator on 2026-12-30: a yard is as big as its use needs, shows what it is for, and the player can set it before and after building. The rules hold for every side and every map.

| Yard | Size | What stands in it |
|------|------|-------------------|
| Road and railway works | By the material the line needs: 2x2 tiles up to 250 units, 3x2 up to 1,000, 4x3 beyond | Bays, a bin per cargo (empty while awaited), crew hut, roller, grader, sign without words, barriers |
| Building site | 2 tiles deep for a building of up to 12 tiles, deeper for large ones | Bays, a bin per cargo there, crew hut, barriers |
| Depot | Unchanged | Bays, stock piles |
| Truck lot | Drawn by the player | Bays, tyres, fuel point |

- **Before building:** the road sheet has Yard size (auto, small, medium, large) and Place yard (within 12 tiles of the line). The map shows the yard while the line is drawn.
- **After building:** the yard's card makes it smaller or larger, moves it while no truck stands in it, and sends, buys or calls back front end loaders.
- **Why it matters:** trucks beyond the bays share the unloading time. Up to three loaders each take a share of the work (2, 3 or 4 times as fast).
- **Lights:** every works yard, building site and truck lot has a lighting mast with its own generator, lit without town power. The crew's hut carries a beacon: still and yellow while the yard waits, turning and pulsing from yellow to blue while a truck is handled there. Turning and blinking lamps keep real time at any game speed, so they never flash fast, and stop while the game is paused (`LampClock`). Beacons keep real time at any game speed, so they never flash fast, and stop when the game is paused. With reduced motion it holds blue instead (`yard_lights`).
- **Drawn only:** the hut, the roller and the grader are not vehicles of the game.
- **Limits:** a truck already on its way when the yard moves ends its trip at the old ground first. A shared yard serves lines within 48 tiles, unless the player chose a size or a place.

### Options for yards and road machines

Open: the operator asked for this comparison on 2026-12-30 and has not chosen yet. Today a yard jumps to its new ground at once with its material, and trucks on the way drive to the old ground first. Road work itself takes almost no time once the material is there.

| Yard option | How it works | For | Against |
|-------------|--------------|-----|---------|
| Y1 Fixed | Placed before building, never moves | Simplest | A bad spot stays until the road is done |
| Y2 Swap (recommended) | A new yard opens and new trips go there; the old one empties, then closes | No jumping, every truck has a real destination | Two yards take land for a while |
| Y3 Follows the work | A small camp shifts along the road as it is built | Lively, no clicks | Little to decide; needs roads built from one end to the other |
| Y4 Roadside | Trucks unload on the verge or a lane | Takes no land | Blocks traffic, no place for loaders |
| Y5 Road depot | A permanent building serves all roads in reach | Long-term planning, home for crews | Long trips; a first road needs a depot first |

| Machine option | How it works | For | Against |
|----------------|--------------|-----|---------|
| M1 Remove | No roller or grader in the yard | Honest at once | Yards look emptier |
| M2 Bonus | Owning one makes roads quicker | Little work | Cause is hard to see |
| M3 Real stages (recommended) | The grader levels, trucks bring material, the roller finishes; they go by themselves, and a hand crew does it slowly without them | Uses the grader depots already sell; the work is seen on the road | Largest change: needs a roller and road work that takes time |
| M4 By order | The player sends each machine to each road | Most control | Much clicking |

## Still open

- [Truck continuity](plan_roads_v1.md#truck-continuity-and-surface-contact) at arrival, bay assignment and departure. Preserve the existing idle overflow policy. Verify a truck waits at an identifiable access point or is accounted for in the shed. The bay card must reconcile occupied, waiting and on-road counts even when actors are hidden.
- [Urban rooms](plan_town_growth_v1.md#urban-rooms) at yard edges. Compare an extension with a separate lot. Keep an entrance visible, space for circulation, and a useful choice about which neighbouring land to leave open.

- Lot materials bill (gravel / concrete) through the works funnel; lots are laid at once today.
- Freehand (non-box) lots; bays only run along x.

## Related fixes landed with TY-1

- Yard driveways start on the yard's own edge tile (`yard_way_in`): from the verge tile the link
  counted as already joined and no driveway was ever laid.

- Road search runs both ways along every edge (`routes::dijkstra_path_between_nodes`): return
  legs used to miss sibling edges at junctions and drive a staircase beside the road.
- Road vs cross-country is decided on the road's free-flow time with a 1.3× road preference
  (`road_vehicles_motion::road_wins`, `TruckRoadNetwork::free_flow_time_s`): traffic chooses
  between road routes, it never sends trucks into the trees.
- Trucks on the same leg keep 13 m nose to nose; standing trucks at a site without a yard park in a
  grid (`truck_view::space_out`).
