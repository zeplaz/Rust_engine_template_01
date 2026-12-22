# PLAN-AI-TOWN-GROWTH-v1: towns that grow for a reason

**Status 2026-12-22:** Steps 1 and 2 approved by the operator and in code. Steps 3 to 9 proposed. This plan follows the closed [town growth plan](plan_town_growth_v1.md), which gave towns limits, land and one commit path. It keeps those contracts.

## Goal

A town should build because it lacks something, on land that suits the building, at a pace a player can follow. When the need is met it should stop. The player should be able to read why each building was chosen and change the outcome.

## What is wrong today

Each point was read from the code on 2026-12-22.

| # | Problem | Where | Effect in play |
|:--|:--|:--|:--|
| 1 | Every source proposed a fixed tile, and archetypes without a catalog row held no land | `growth.rs`, `execute.rs` | Three or four shops on one tile, one more warehouse every frame on Portland |
| 2 | Decisions ran every frame | `growth_proposal_tick_system`, `faction_growth_step_system` | No pace. On Manual the faction step added a row every frame |
| 3 | Block lots never started once a block held a building | `block_rollout.rs` | The only growth that knows the street was dead |
| 4 | Population, homes and jobs never change. `town_rollup.rs` is not in the module tree | `settlement/mod.rs` | A housing shortage lasts for ever, so the town builds houses for ever |
| 5 | Homes are compared with people as if one home held one person | `need_utility.rs` `housing_need` | The shortage is overstated about three times |
| 6 | Every building in a district counts as a shop. Warehouses and industry count as zero and have no limit | `market.rs` | Three houses stop shops. Nothing stops warehouses |
| 7 | The first town in name order wins every faction step | `select_faction_growth` | Later towns wait for ever behind one with a lasting need |
| 8 | Missing power is answered with a warehouse | `rank_town_need` | The need can never be met |
| 9 | A threatened tile gets a warehouse on that tile | `defend_town` | Towns build under fire |
| 10 | `house`, `corner_shop`, `grocery`, `warehouse` and `civic_hall` have no catalog row | `assets/configs/buildings` | No art, no material bill, no workers. Growth is free |
| 11 | Reject only removes the row. The same proposal returns next frame | `growth_approve_panel.rs` | The player's no has no effect |
| 12 | Roads are laid once at the start | `enqueue_settlement_roads_once_system` | The town fills its first ring and cannot open new streets |

## The growth loop

```text
finished buildings ─▶ town counts (homes, jobs, shops, storage)
                       ─▶ needs, each 0 to 1 with a reason
                            ─▶ one choice per district ─▶ a lot on a street
                                 ─▶ waits visibly ─▶ policy and pace ─▶ commit funnel
                                      ─▶ trucks deliver ─▶ finished building ─┐
                       ◀──────────────────────────────────────────────────────┘
```

One owner per arrow. Only the site commit writes land. Only the policy step spends the pace. UI reads a published summary.

## Steps

Each step can ship and be played alone. Order matters: 3 before 4, 4 before 5, 6 before 7.

### Step 1: free land and a pace (GROW-STACK)

**In code.** `growth_site.rs` `GrowthLand::place` moves every growth building to the nearest free land inside its district. It asks the same questions as the site commit: buildings, roads, ruins, water, slope, road access and door approaches. A footprint without a catalog row is solid. `GrowthPace` lets a district start two buildings per game day. Waiting proposals stay visible. Player approval is not limited.

**Not covered.** The pace is not saved, so a loaded town may start one building early.

### Step 2: block lots (CIVIC-FIT)

**In code.** A block now owns its whole 8 × 8 cell inside the district, so lots can use the land beside the first building. One lot per district waits at a time. A lot already built on is skipped. A lot keeps its place on the street or is dropped. The footprint follows the lot, so a row house has its full depth on all four street sides. Lots go before other growth. Manual districts wait for the player.

**Left for TOWN-CIVIC.** Civic lots still build as housing. Choosing the civic building and its forecourt stays gated there.

### Step 3: count what the town has (GROW-COUNT)

Replace `town_rollup.rs` with one narrow system that publishes `TownCounts` from finished buildings. Buildings under construction are counted apart as *coming*, so a town does not order the same thing twice.

| Building | Homes | People per home | Jobs | Serves |
|:--|--:|--:|--:|:--|
| House | 1 | 3 | 0 | |
| Row house lot | 4 | 3 | 0 | |
| Shop | 0 | | 4 | 60 people |
| Grocery | 0 | | 8 | 150 people |
| Warehouse | 0 | | 10 | 200 t of storage |
| Catalog building | | | its worker count | its own profile |

These are first values for balance. They belong in one RON table, not in code.

People move in slowly: at most 5% of free homes per game day, only while there are jobs and power. They leave at the same rate when homes burn, power fails for a day or jobs fall below half the workforce. A generated town starts with the counts of its starting buildings instead of a fixed 8,000 people.

Saturation then counts each use separately. This fixes problems 4, 5 and 6.

**Proof.** A test town with a shortage builds homes, fills them and stops. Destroying homes starts it again.

### Step 4: choose by need (GROW-NEED)

One score per need, 0 to 1. The town builds the highest one above 0.15. A need already being built counts as met. A choice stays until it is built or its need falls below 0.10, so a town does not swing between two answers.

| Need | Score | Answer |
|:--|:--|:--|
| Homes | people without a home ÷ people | Row house lot, else house |
| Food and shops | people not served ÷ people | Grocery, then shop |
| Work | workforce without a job ÷ workforce | Shop or workshop, by zoning |
| Storage | how empty the town stores run, only with a road | Warehouse |
| Power | share of buildings without power | No building. Shows *Needs power* and asks the faction |
| Civic | one hall per 500 people | Civic lot (TOWN-CIVIC) |

Every town takes its own turn, so problem 7 goes away. Homes stop while power or work is missing. That keeps the town from growing past what it can feed.

**Proof.** Table tests for each need, plus one test that three towns with needs all build.

### Step 5: real buildings with real costs (GROW-CATALOG)

Give each growth building a catalog row with art, workers, storage and a material bill. `warehouse` can use `logistics_storage_warehouse` at once. House, row house, shop, grocery and hall need Studio designs, filed as art requests.

Materials come through the existing delivery system. The bill goes to the faction that owns the town. A district does not start a new building while an earlier one lacks materials. The player sees *Waiting for concrete*, and a cut road slows the town.

**Decision needed.** Should a town pay from its faction's stock or have its own? Recommended: the faction's stock, with a priority below military and repair orders. It needs no new economy, and players feel the choice.

### Step 6: suit the land to the building (GROW-PLACE)

Score free lots instead of taking the nearest tile.

| Rule | Homes | Shops | Industry and storage |
|:--|:--|:--|:--|
| Street frontage | required | required, corners preferred | required, with room for a truck |
| Centre of town | near | nearest | edge |
| Industry | at least 4 tiles away | neutral | beside other industry |
| Rail or main road | away | on it | on it |
| Flood depth, slope | avoid | avoid | avoid |

Keep two things open in every block: a way in and one shared open space. Refuse a lot that closes the last approach. Follow the [urban rooms](plan_town_growth_v1.md#urban-rooms) guidance.

### Step 7: new streets when the town is full (GROW-STREETS)

When fewer than a fifth of the lots in a district are free and a need is above 0.4, propose one new block next to the built area: one street and its lots. It goes through the corridor funnel like a player's road. One block at a time, never over water, a front line, player land or a drawn limit. In a Manual district it waits for approval with the street shown.

### Step 8: war (GROW-WAR)

- Stop new starts within 16 tiles of an active threat, and within 32 for homes. Resume after one quiet game day.
- Clear ruins and repair before building new.
- Remove the warehouse on the threatened tile. A town near the front may add storage behind its centre, on the side away from the threat.
- Helping an ally sends materials for that town's own first need. It no longer places a warehouse by itself.

The AI faction sets one focus per town: *Front supply*, *Industry* or *Homes*. The focus multiplies matching needs by 1.5. It changes at most once per game day.

### Step 9: what the player sees and controls (GROW-CONTROL)

- Each waiting building shows its reason in a line: *Homes: 24 people without one*.
- The town card shows the top three needs, what is coming and what blocks it.
- Reject holds that building type in that district for one game day.
- The player can set a town focus with the same three choices the AI uses, and mark land to keep clear. Kept land needs a save field.

## Design check

| Question | Answer |
|:--|:--|
| **Player agency** | Automatic towns stay understandable. The player can approve, reject for a day, set a focus, draw limits and keep land clear. Cutting or feeding supplies changes a town as well |
| **Room in the world** | Buildings line streets, blocks keep a way in and an open space, and industry sits apart from homes. New streets come one block at a time |
| **Simulation readability** | Need, reason, wait and result are all visible. A stopped town says why |
| **Trade-off** | Towns fill more ground and grow slower than now. Some will stop until the player brings power or materials |

## Order, size and risk

| Step | Ticket | Track | Risk | Smallest proof |
|:--|:--|:--|:--|:--|
| 1 | GROW-STACK | B | Low | No two buildings share a tile |
| 2 | CIVIC-FIT | B | Low | A built block offers its next free lot |
| 3 | GROW-COUNT | B | Medium: town numbers show in the HUD and saves | Shortage builds, fills, stops |
| 4 | GROW-NEED | B | Medium: replaces two choosers with one | Three towns all build |
| 5 | GROW-CATALOG | A | High: draws on faction stock, needs art | A cut road stops the site and says so |
| 6 | GROW-PLACE | B | Medium: search cost per start | No home beside industry |
| 7 | GROW-STREETS | A | High: roads are shared with players | One new block, never on player land |
| 8 | GROW-WAR | B | Medium | No start under fire, restart after a quiet day |
| 9 | GROW-CONTROL | B | Low | A rejected type stays away for a day |

## Checking the whole plan

Run one generated map for three game days with no player input, then check:

1. No shared tiles and no refused commits.
2. Homes hold everyone, give or take 10%, by the end of day three.
3. Every town with a need built something.
4. No district started more than two buildings in a day.
5. A town without power stopped adding homes and said why.
6. The same seed gives the same town twice.

A person should then look at one town from above and from the street, and say what it needs next without opening a panel.
