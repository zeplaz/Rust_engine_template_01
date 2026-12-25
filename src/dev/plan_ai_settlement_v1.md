# PLAN-AI-SETTLEMENT-v1: how an AI faction builds up a town

**Status 2026-12-22:** Proposed. Direction from the operator the same day: towns have roads; build a road where one is possible; power lines may run very far; a town short of power buys from a willing ally over its own line, or builds a road to the place where it wants its power station; the build order should follow from what is available.

This plan covers the **faction**: which big thing comes next, and where. [AI town growth](plan_ai_town_growth_v1.md) covers homes, shops and streets **inside** a town. [Power grid](plan_power_grid_v2.md) owns wiring and shedding. [Faction relations](plan_faction_relations_v1.md) owns who may trade with whom.

## What happens today

Read from the code and from the 30 minute dam run `dam77_perf` on 2026-12-22.

| # | Finding | Where | Effect |
|:--|:--|:--|:--|
| 1 | Three AI planners (economy, infrastructure, power) each choose their next step alone. None waits for another | `src/ai/faction/{economy,infrastructure,power}.rs` | Power asks for a plant that needs the road infrastructure has not built |
| 2 | A new site needs a road within 16 tiles. The power planner does not check that | `strategic/site/validation.rs`, `power.rs` | The same plant tile was refused 401 times |
| 3 | The AI did ask for a road to its town. It aims at one point on the network and gave up after 10 tries: *no legal assist corridor (grade/cut/water)* | `construction/corridor_link.rs` | The town and its truck yard never got a road |
| 4 | Buildings are placed within 10 tiles of the depot | `economy.rs` `PLACEMENT_RADIUS_TILES` | A depot without a road stops the whole economy. The run shows 1 build order in 181 decisions |
| 5 | A power line between two factions exists only as a scenario step. Nobody agrees to it, meters it or pays | `scenario/tie_grids.rs` | An AI can never ask an ally for power |
| 6 | Relations hold posture and trust. They have no permission to sell yet (R1 is open) | `strategic/relations/book.rs` | "Willing to sell" cannot be asked |
| 7 | The only plant the AI builds is the coal plant | `power.rs` `AI_PLANT_CATALOG` | It needs coal and water by truck, so it is the worst choice for a town without a road. Wind, solar, gas and hydro are in the catalog |
| 8 | No ore or coal deposits were found in the code. A mine works anywhere | search of `src/` | "Near resources" can mean water, existing producers and roads for now, not ore |

Not known yet: which obstacle stopped the road in finding 3. SETTLE-ROAD starts by measuring it.

## The idea: one project at a time, with its needs first

The faction keeps a short list of **projects**. A project is a goal with the things it needs in front of it:

```text
Goal: power for the town, 23 MW short
  way A  buy from ally      needs: ally sells + spare MW -> line -> done
  way B  plant near town    needs: road to town -> plant -> fuel route -> line
  way C  plant by the road  needs: spot on the network -> plant -> long line
  way D  wind or solar      needs: spot a road can reach -> plant -> line, no fuel
```

1. **Survey.** What is there: roads that can be reached, water, own and allied producers, spare power, stock, trucks, threats.
2. **Compare the ways.** Each way lists its missing needs. Cost is materials, time until it works, and risk. A way with a need that cannot be met is dropped, with the reason kept.
3. **Commit to the best.** Work on the first missing need only. Do not start the plant until the road is open.
4. **Learn from a refusal.** A refused spot or a failed road is remembered until something it depends on changes. Then the next way is tried. The same request is never sent twice for the same reason.
5. **Show it.** The current project, step and reason go to the AI explain panel: *Power for the town: building a road to the plant site, 40%*.

### Build order for a new town

Order comes from needs, not from a fixed script. With nothing built, the needs lead to this:

| Step | Need | Ways, usual best first |
|:--|:--|:--|
| 1 | **Road** to the network | Any reachable road, not only the nearest. Lower class or longer way round. Bridge. Short mud road as the last resort |
| 2 | **Depot and truck yard** on that road | The existing headquarters if it gets a road, else a depot by the road |
| 3 | **Construction materials** | Allied or own stock, import terminal, then own producer near its inputs |
| 4 | **Power** | Buy, then the cheapest plant that can be supplied (see below) |
| 5 | **Industry** for what is short | Near inputs, water, road and power. Not beside homes |
| 6 | **Growth**: homes, shops, streets | [Town growth plan](plan_ai_town_growth_v1.md) steps 3 to 7 |
| 7 | **Safety**: a second road, a spare feed, repairs | When the first of each is loaded or gets cut |

A town that cannot get a road at all stays a small outpost. It does not order heavy buildings and says why.

### Choosing where power comes from

| Way | Good when | Needs | Main cost |
|:--|:--|:--|:--|
| **Buy from an ally** | An ally sells and has spare power | Agreement, a line from its yard to ours | Line material, price, dependence on the ally |
| **More from own grid** | An own plant elsewhere has spare power | A line, however long | Line material |
| **Wind or solar** | Fuel would be hard to bring | A spot a road reaches, a line | Large area, output changes |
| **Coal or gas plant** | Demand is high and fuel can arrive | Road, water, fuel route, line | Trucks and fuel for ever |
| **Hydro** | An own dam can take a powerhouse, or a river near has a spot where a dam holds | The dam, and before it a road to its spot | Slow, flood risk |

**Lines may be long.** Distance adds material and exposure. It never rules a way out. The code sets no longest line, and this plan adds none. **Roads are the hard part**, so moving the plant to the road and running a long line is often better than forcing a road through a gorge.

Towns still get a road first. A long line replaces the road to the *plant*, not the road to the *town*.

### Buying and selling power

- **Who sells.** A faction offers power to another when its relation allows it and it has spare capacity after its own demand and a reserve (first value 15%). Hostile factions never trade. This is a transfer permission from the alliance level, with electricity as one class.
- **Agreement.** Buyer, seller, most MW, price, and the line that carries it. The seller can end it with notice of one game day. War ends it at once and the seller's switch opens.
- **Who builds.** The buyer builds and pays for the line up to the seller's yard. The seller must accept the end point.
- **When power is short.** The seller's own loads come first. The buyer is shed before the seller's homes.
- **Payment** is the seller's choice each time: a gift, other goods, credit or a loan. See [trade and deals](plan_trade_deals_v1.md).
- **The player is a normal partner.** An AI ally asks the player first. The player sees MW, price and the line's route, and can accept, change the limit or refuse. The player can also buy.

## Tickets

| Order | Ticket | Track | What it delivers | Smallest proof |
|:--|:--|:--|:--|:--|
| 1 | SETTLE-SPOT | B | Power planner proposes only spots the site check accepts, and remembers refusals | A town off the road asks for no plant and names the missing road. No request is repeated |
| 2 | SETTLE-ROAD | B | Measure why the dam town's road fails. Then try several points on the network, and report the obstacle met | The dam town gets a road, or the report names the obstacle on every way |
| 3 | SETTLE-PROJECT | A | The project list: needs, ways, commitment, reasons. The three planners take their next step from it | Plant waits for the road, then is built. Same seed gives the same order |
| 4 | SETTLE-SOURCE | B | Compare all plant types and own spare power, with long lines allowed | Without fuel access wind wins. With a coal mine by the road coal wins |
| 5 | SETTLE-SELL | A | Power as a transfer class, spare power per faction, the agreement and its save data | Ally with spare power sells, a hostile one never does, war opens the switch |
| 6 | SETTLE-BUY | B | AI asks an ally, agrees terms and builds the line | The dark town is lit from an ally's grid with no plant of its own |
| 7 | SETTLE-VIEW | B | Project line in the explain panel, and the offer card for the player | A player can say what the AI is building towards, and refuse a sale |

1 and 2 are independent and fix what the dam run shows. 3 comes before 4 to 7. 5 waits for the deal record (TRADE-DEALS).

**Owners.** The project list belongs to the faction AI and only sends requests. Site, road and line construction keep their own funnels. Relations is the only writer of permissions and agreements. The power solver is the only writer of flows.

## Design check

| Question | Answer |
|:--|:--|
| **Player agency** | The player can sell or refuse power, cut a road or line to stop a project, or help by building the missing road |
| **Room in the world** | Plants move to where roads, water and space already are. Long lines take a corridor across open land and should avoid town streets |
| **Simulation readability** | Each project has a goal, a current step and a reason. A stopped town says what it is missing |
| **Trade-off** | AI towns start slower because the road comes first. In return they do not stall, and their lines and ally links become things to protect or attack |

## Decisions for the operator

1. **Payment for power.** Decided 2026-12-22: the seller chooses the terms of each deal.
2. **Player as seller.** Recommended: ask the player every time, with an *always allow up to N MW* choice.
3. **Ore and coal deposits.** Recommended: leave out of this plan. They would make "near resources" matter much more, but they change world generation and the player's economy.

## Checking the whole plan

Run the dam scene and one generated map with three AI towns for three game days, no player input:

1. Every town has a road, or says which obstacle stops it.
2. No construction request is refused twice for the same reason.
3. Every town with a road serves more than 80% of its power demand.
4. At least one town buys power when an ally has spare capacity.
5. The same seed gives the same projects in the same order.
