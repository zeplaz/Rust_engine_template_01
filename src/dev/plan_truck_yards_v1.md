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
| Road and railway works | By the material the line needs: 2x2 tiles up to 250 units, 3x2 beyond | Bays, a bin per cargo (empty while awaited), crew hut, sign without words, barriers |
| Road depot | 5x4 tiles: a garage hall and a paved yard with 26 bays | Its stock, trucks, graders, rollers and loaders |
| Building site | 2 tiles deep for a building of up to 12 tiles, deeper for large ones | Bays, a bin per cargo there, crew hut, barriers |
| Depot | Unchanged | Bays, stock piles |
| Truck lot | Drawn by the player | Bays, tyres, fuel point |

- **Before building:** the road sheet has Yard size (auto, small, medium) and Place yard (within 12 tiles of the line). The map shows the yard while the line is drawn.
- **After building:** the yard's card makes it smaller or larger, swaps it for one elsewhere, closes it, and sends, buys or calls back front end loaders.
- **Why it matters:** trucks beyond the bays share the unloading time. Up to three loaders each take a share of the work (2, 3 or 4 times as fast).
- **Lights:** every works yard, building site and truck lot has a lighting mast with its own generator, lit without town power. The crew's hut carries a beacon: still and yellow while the yard waits, turning and pulsing from yellow to blue while a truck is handled there. Turning and blinking lamps keep real time at any game speed, so they never flash fast, and stop while the game is paused (`LampClock`). With reduced motion it holds blue instead (`yard_lights`).
- **Off the road:** a building site's yard picks a side without road tiles, or slides along its side until the road is free.
- **Drawn only:** the hut. Graders, rollers and loaders are vehicles of the game.
- **Limits:** loads still on the way to a closing yard are ordered again after a load. A shared yard serves lines within its [search radius](#how-a-yard-finds-its-work), unless the player chose a size or a place.

### Yard slots and road depots

Chosen by the operator on 2026-12-30: Y5 with Y2, after *Workers & Resources: Soviet Republic*. Numbers are a first pass in `assets/configs/construction/road_works.ron`.

- **Few small yards.** A side has 3 at once and pays nothing for them. A line that finds none waits, in the order lines were drawn, and says so on its card.
- **Swap, not move.** A new yard opens for the lines at once. The old one takes trucks already loaded for it and goes after the last. Closing a yard sends its lines to the back of the queue, so the next line gets a place.
- **Road depot** (`road_depot_v1`). Lines within its search radius unload in its yard and use no slot. It unloads three times as fast with its own two loaders, keeps stock, parks trucks and road machines, and adds one small yard, up to 6. Knocked out, it serves nobody and its lines queue again.
- **Computer sides** follow the same limits. A yard of theirs without a run for 300 s makes room for a waiting line. When lines still wait, they build a road depot beside the road nearest the line that has waited longest, one at a time and at most three. That road must be in use: open, or being built from a yard. Without ground for a depot they build other things first and look again later.

| Trade-off | |
|-----------|--|
| Agency | Which lines come first is a choice, and a depot trades money and land for freedom from it. Without a click the queue still works itself off |
| Room | At most a few gravel lots at once. One planned depot replaces many of them |
| Readability | The road sheet says "yard 2 of 3" or that the line will wait. The card shows yards in use and waiting lines |

Play check: draw five roads far apart. Three start, the card names the two that wait, and closing one yard starts the next.

### How a yard finds its work

Chosen by the operator on 2026-12-31, after the construction offices of *Workers & Resources: Soviet Republic*. Every small yard and road depot has its own setting (`corridor_works/yard_reach.rs`), on its card under "Finding work".

- **Automatic** (the ordinary setting). It takes every road of its side that needs a yard within its search radius: 250 m to 50 km on a slider whose steps are equal factors. New yards search 750 m and depots 1.5 km. A yellow circle shows the edge on the map. The radius counts when the slider is let go.
- **Manual.** It works only on roads given to it.
- **Add roads by hand** works in both modes and at any distance: click roads under construction one after another, Esc ends it. The card lists them, each with a button to drop it. A road that already had a yard brings along what it got there.
- **A smaller radius or manual mode drops nobody.** Roads it already serves are finished first.
- **Distance costs time.** Material carried more than 1.5 km from the yard is laid more slowly, at 3 km half as fast. The road card says how far it is carried. Without this the widest radius would always be best.

| Trade-off | |
|-----------|--|
| Agency | One wide depot saves yards but builds slowly far away; several tight ones build fast. By hand the player overrules both |
| Room | A wide radius keeps far places free of gravel lots |
| Readability | The circle shows what is searched, the card what is served, and the road card why it is slow |

Play check: set a depot to 500 m, draw a road 1 km away, and give it to the depot by hand. It is listed on the card and no small yard opens.

### Road stages

Chosen on 2026-12-30: M3. A road or railway is built from its first point to its last in stages that follow each other (`road_crews`).

| Stage | Done by | By hand | Seen as |
|-------|---------|---------|---------|
| Pegged out | - | - | Pale strip |
| Levelled | Grader 8 m/s, bulldozer 5 m/s | 2 m/s | Bare earth |
| Laid | Trucks' material, up to the share delivered | - | Loose gravel, no markings |
| Rolled | Road roller 6 m/s | 1.5 m/s | The finished road |

- The nearest free machine that does the stage best goes by itself, follows it along the line and drives home when the stage is done or waits for material for two minutes. Sending one by hand, or switching a depot to manual, leaves it to the player.
- Until it is rolled, a road is driven at the speed of a track, and bridges and railways stay shut.
- Railway track is tamped by its crew at 3 m/s. Lots and repairs have no stages.
- Computer sides buy a grader or roller for a stage they do by hand.

Play check: watch a road without machines, then buy a roller. The rolled part visibly catches up with the loose gravel.

### Roads are built from depots

Chosen by the operator on 2026-12-31: R3 of the [comparison below](#do-roads-need-yards-of-their-own). *Workers & Resources* stays a baseline, not the model: here nothing is stuck without an office, and the road itself shows how the work goes. Tickets: WORKS-YARD for what is in the code, and DEPOT-JOBS, DEPOT-SHARE, DEPOT-GROW, DEPOT-LANE and DEPOT-RAIL for what is planned. The sections on work yards and yard slots above are history, except that a depot still finds its work as described there.

**The loop**

1. Draw a road. Material comes from the depot in reach that has it, otherwise from the nearest stock such as the headquarters. Nothing waits for a yard.
2. Watch it grow. Trucks drive over the laid part and tip where it ends. Grader ahead, roller behind.
3. See what holds it up. The road card names one thing: material, trucks, a machine, or the way there.
4. Speed it up: a depot nearer by, more trucks or a machine, a second depot that helps, or another road put on hold.
5. Change your mind at any time. Orders move, pause and stop, and material is never lost.

**Rules**

| Subject | Rule |
|---------|------|
| Where trucks tip | At the end of the laid part, two trucks side by side. More queue behind them |
| Which end first | The end that joins a road already open. With both or neither joined, the first point drawn |
| Which depot | The nearest whose search finds the road, or the one the player picks. Without one the nearest stock supplies it |
| Depot without the material | What it lacks comes straight from the nearest stock that has it |
| Stretches in a row | Each waits for the one that leads to it, so trucks always drive over finished road |
| What a depot keeps in stock | Material for 400 m of road, gravel or paved, topped up at half with trucks that have nothing better to do |
| Moving a road | Click it with the depot's "Give it a road". Loaded trucks finish, orders nobody has loaded are called off |
| Distance | Costs real driving time. The rule that far material is laid more slowly goes |
| Bridge on the way | Trucks tip on the near bank until the deck stands, or on the far bank if only that can be reached |
| Repairs and widening | Trucks tip on the lane being worked on. Trucks of the other direction take turns, as at a wreck |
| Building sites | Keep their pad, which the game lays out by itself |

**Depots come in sizes**

| | Works yard | Roadside depot | Road depot | Main road depot |
|--|------------|----------------|------------|-----------------|
| Look | Graded earth, marker posts, a sign | Gravel, container office, tarpaulin shelter, patched fence | Workshop with two doors, paved yard | Garage hall with silos, paved yard (the depot of today) |
| Ground (tiles) | 2x2 | 3x2 | 4x3 | 5x4 |
| Cost | Almost free, but a machine or a crew must grade the ground first | Cheap, about 250 | About 700 | 1,600 |
| Trucks and machines | 2 or 3, no own loader | Few bays, no own loader | One own loader | 26 bays, two own loaders |
| Takes | Roads up to 400 m without a bridge | Any road | Any road | Any road |
| Radius to start with | 500 m | 750 m | 1.5 km | 3 km |
| Good for | One short road, now | A far road, soon and cheap | A growing town | The centre of a region |

A depot is extended in place to the next size where there is ground. A small one that is no longer needed is demolished, and its stock goes to the nearest depot.

**Jobs can be moved and shared**

- Each depot's card lists its jobs in order, with progress and what they wait for. Buttons: up, down, pause, move to another depot, stop.
- **Move:** loaded trucks finish their trip, orders nobody has loaded go to the new depot.
- **Share:** up to three depots work on one road. Each brings what it has. If the second can reach the other end, it builds from there and the two meet.
- **Pause:** trucks and machines go to the next job. What has been laid stays.
- **Stop or undo:** material not yet laid goes back to the nearest depot.
- Computer sides use the same actions: they share the job that has waited longest and pause those out of reach.

**Railways**

| Option | For | Against |
|--------|-----|---------|
| A trucks bring everything, as for a road | One rule | Trucks cannot drive on track, so a long line needs a road beside it |
| **B work train** (recommended) | It is how railways are built, and looks like it. A line grows from the network it joins | Needs a rail yard or an open line at one end |
| C a depot for railways only | Clear | One more building that does what a rail yard can |

For now trucks bring everything to one place beside the line. With B a rail yard is the depot of a railway. A work train loads rails, sleepers and ballast there, drives to the end of the laid track, unloads and returns for more. The first line has no network to start from, so trucks lay it from wherever a road touches it. Trucks also help where a road crosses the line. Bridges are built from the near bank, with the material brought by the same train.

| Trade-off | |
|-----------|--|
| Agency | Fewer settings, each of which changes the time a road takes: where depots stand, who works on what, in which order |
| Room | Road fronts stay free. A small depot takes 6 tiles for as long as it is wanted |
| Readability | The road grows visibly from where trucks tip. The bins that showed missing material go, so the road card says it |

Play check: a new player draws a short and a long road, and without help says where the material comes from and what would make the long one faster. Then they move the long one to another depot and it goes on without losing material.

**Depot entrances and lights** (asked for by the operator on 2026-12-31). The driveway of a depot has a clean kerb, a stop line, a sign with a symbol and no words, and small lamps at the gate. Lights have a size: marker, small, normal, large and flood, which sets the lamp, its glow and pool, how bright it is and how far it reaches. Lights that throw real light are limited to 24, so a marker only glows. The artist tool sets size, glow, brightness and reach for each light of a building.

### Work train proposal

DEPOT-RAIL remains a decision after RL-1. Option B uses an existing rail yard. Truck-only supply needs a parallel road on long extensions. A dedicated construction depot consumes another site. A work train leaves that frontage free but competes with freight for track.

1. Preview the starting end and nearest reachable yard by laid route length. Let the player change yard or pause. Bootstrap the first line by truck from a touching road.
2. Load rails, sleepers and ballast against outstanding demand. Trucks at crossings may claim only the remainder after reservations. Count each delivery once.
3. Rail dispatch owns movement and block reservations in both directions. Unload at the last open point and return for more. Construction advances the unloading point only after crews finish and the next track opens. Keep it on the near bank until both bridge deck and track open.
4. On pause stop new dispatches. On lost access preserve cargo and reservations for reconciliation. Show the blocked segment, waiting freight or missing material on the job card.

**Play check.** Start by truck, extend from a yard across a bridge and meet opposing freight on single track. Pause and interrupt access with cargo in transit. Verify waiting, no advance over unfinished track, no duplicate crossing deliveries and conserved material on resume.

### Do roads need yards of their own

**Chosen by the operator on 2026-12-31: R3**, as in [Roads are built from depots](#roads-are-built-from-depots). The comparison is kept for the reasons.

What a player meets today:

| | Road yard | Building site's pad | Road depot |
|--|-----------|---------------------|------------|
| Comes from | The game, with a road; can be placed first | The game, with a building | The player builds it |
| How many | 3 at once, up to 6 with depots | One for each site, no limit | No limit |
| Controls | Size, place, swap, close, loaders, search radius, roads by hand | None | Search radius, roads by hand, trucks, machines, stock |
| Effect of size and loaders | Shorter unloading | None | Two loaders of its own |
| Goes when | Its roads have their material | The building stands | Never |

What the controls are worth. A truck loads for 20 s, unloads for 20 s and drives at 12 m/s:

| Material lies | Whole trip | With one loader | With three | Material brought 1 km nearer |
|---------------|-----------|-----------------|------------|------------------------------|
| 1.5 km away | 290 s | 280 s (3% less) | 275 s (5% less) | 123 s (58% less) |
| 5 km away | 873 s | 863 s (1% less) | 858 s (2% less) | 707 s (19% less) |

- Size decides little: a small yard has 5 bays. A sixth truck in a convoy makes unloading take 20 s longer, against a trip of 290 s or more.
- The limit of three is the only strong effect. Usually trucks are short before yards are: in the run with a computer side 12 orders waited for a truck.
- What does shorten a job is where the material lies and how many trucks there are. The yard card speaks of neither.
- The player sees two lots that look alike and follow different rules for no reason the game shows.

| Option | What changes | For | Against |
|--------|--------------|-----|---------|
| R0 as it is, radius in the road sheet too | One more control before building | Little work | Adds to controls that hardly matter; two kinds of yard stay |
| R1 one kind of pad | Every road and building gets a free pad by itself. No limit, size, swap or loaders | One rule to learn. Pads still show what is missing | Many gravel lots with many roads; a depot is worth less without the limit |
| R2 offices only | Trucks and machines belong to depots. A road without a depot in reach is not built | Clear and strategic, nearest to *Workers & Resources* | A new game is stuck until a depot stands; every truck needs a depot; computer sides need it too |
| R3 trucks tip at the end of the road, depots are the only yards | No road yards. Trucks drive over the finished part and tip where the road ends. Depots hold material, machines and a radius; without one the headquarters supplies. Building pads stay, by themselves | As real roads are built. Nothing to manage on a short road, a real choice (where to put depots) on a long one. No lots beside roads | Most work to draw. Repairs and widening of an open road close a lane. Bridges and railways need a rule for the far bank |
| R4 yards only for large jobs | Short roads as R3, a yard from a set length on | Fits scale | Two rules again, and a limit nobody can see coming |

Y4 (unloading at the roadside) was turned down on 2026-12-30 because it blocks traffic. For a new road that does not hold: nobody drives there until it is rolled. It does hold for repairs.

With R3 the road sheet has one line, "Built from: Road depot #1, 1.2 km, about 6 min", and a click on it picks another depot. The radius belongs to the depot and is set while placing it. Search, roads by hand, stages and depots are kept. Yard size, place, swap, close, loaders at road yards and the limit go.

| Trade-off of R3 | |
|-----------------|--|
| Agency | Fewer choices, but each one changes the time a road takes |
| Room | Road fronts stay free. Depots are few and planned |
| Readability | The road visibly grows from the end where trucks tip. The bins that showed missing material go, so the road card has to say it |

Play check for R3: a new player draws a short and a long road, and without help says where the material comes from and what would make the long one faster.

### Options that were compared

| Option | Verdict |
|--------|---------|
| Y1 fixed yards | A bad spot stays until the road is done |
| Y3 a camp that follows the work | Lively, but nothing to decide |
| Y4 unloading at the roadside | Blocks traffic, no place for loaders |
| M1 no machines, M2 a bonus for owning one, M4 each sent by order | Empty yards, a cause nobody sees, much clicking |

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
