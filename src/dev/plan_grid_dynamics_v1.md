# Grid dynamics: frequency, voltage, phases and DC

| Item | Value |
|---|---|
| Status | Planned 2026-12-31, at the operator's request |
| Origin | [Legacy question C13.a](../../docs/archive/2026-06-prompts-guides/designer_domains/designer_questions/_legacy/_legacy_designer_questions_v1.md): include frequency, AC and DC, one and three phases, in the model and in technology and cost. [Power reference](../../docs/reference/designer_questions/production_economy/power_damage_ui_persistence_v1.md) |
| Builds on | [Power grid v2](plan_power_grid_v2.md): islands, merit order, shedding, trips and recloses all work today |
| Read by | [Lamps show the state of the grid](plan_lighting_v1.md#lamps-show-the-state-of-the-grid) |

## What exists

| Part | State |
|---|---|
| Islands, supply and demand, shedding by rank, overload trips, reclose, cascades | Working |
| Low, medium and high voltage lines | Limit MW and decide what may join. No drop along the line |
| Inertia and ramp speed | GRID-FREQ reads plant ratings and ramp limits from `plant_definitions.json`. Least stable output and black start remain separate work. |
| Solar and wind | Both are modelled as converter-connected with zero synchronous inertia. |
| Frequency | Implemented for review. Voltage drop, phases, DC and storage remain separate work. |

## How deep

| | A: labels only | B: one frequency per island, a voltage at each node | C: full AC load flow |
|---|---|---|---|
| Player sees | Dim or not | Why it is dim, and which tool fixes it | The same, with more numbers |
| Agency | Build more plants | Mix of plants, reserves, stores, thicker or higher lines, transformers | As B, plus reactive power by hand |
| Cost per step | None | Small: one value per island, one pass along the lines | Large, and can fail to settle |
| Risk | Lamps flicker without a reason | Numbers to tune | Hard to explain and to test |

**Chosen: B.** It covers what the original design asked for, and every effect has a tool the player owns. C stays out until B shows a gap in play. The trade-off: reactive power is folded into one voltage figure.

## Frequency

One value per island, 50 Hz at rest, in fixed simulation steps.

| Rule | Detail |
|---|---|
| Change | `df/dt = 50 x (generation - demand) / (2 x stored energy)`, stored energy = sum of `inertia_constant_h x rating` of running plants |
| Plants answer | Each plant with room raises or lowers output by its `ramp` speed, more the farther from 50 Hz |
| Demand answers | Falls by about 1% for each 1% of frequency |
| 49.5 Hz | Warning; lamps waver |
| 49.0 Hz | Loads are cut by rank, in steps, until it holds |
| 47.5 Hz or 51.5 Hz | Plants disconnect to save themselves; the island may go black |
| No inertia | An island of wind and solar alone is jumpy unless it has a store or a flywheel |
| Joining islands | Allowed when both are within 0.2 Hz; otherwise the switch waits and says so |

Large grids forgive the loss of a plant; small islands do not. This is the point of the feature: a cut line makes a small, nervous grid.

### Reading a frequency event

The power dropdown shows up to four grids, with abnormal readings first. Select a line to inspect both ends after a split. Reserve is available capacity less current generation. A plant with slow ramps can have spare capacity while frequency falls. This keeps the map clear and lets the player compare where a faster plant would help.

The power dump records Hz, state, reserve, generation and stored energy per island. The power charts in `charts_all.py` plot sampled frequency and reserve against simulation tick. Each series follows the lowest node ID in its island because numeric grid IDs can change. When two islands merge, one series ends. Gaps denote missing samples and crosses denote lost supply. The bounded chain history may miss short dips between dumps.

On save, `overlays/grid_frequency.ron` stores frequency and output by construction site ID. Unsited plants have no persistent key. A missing overlay starts from nominal frequency. Check a save during a ramp, restore it and compare the next steps against uninterrupted play.

**Play check.** Disconnect a plant and compare the two line endpoints with the chart at the same tick. Check that the smaller grid is flagged even if demand is still met. Frequency-based trips and synchronization remain GRID-SHED.

## Voltage

A share of the rated value at each node (1.0 = rated).

| Rule | Detail |
|---|---|
| Drop | Grows with MW and length, and falls steeply with the voltage class. Numbers in `power_ratings.ron` |
| 0.95 to 1.05 | Normal |
| Below 0.90 | Brownout: lamps dim, machines run slower |
| Below 0.80 | Motors stop, equipment protects itself |
| Above 1.10 | Lamps too bright and short-lived; seen when load is cut at the end of a long line |
| Tools | Higher voltage class, a second line, a substation nearer the load, a transformer that adjusts itself, a capacitor yard |

## Phases and DC

| Kind | Use | Cost |
|---|---|---|
| One phase | Farms, houses and lamps on country roads, up to about 1 MW | Cheapest line, two wires |
| Three phases | Towns and industry; the ordinary line today | Ordinary |
| DC link | Long distance, sea crossings, and joining two islands that do not run in step | Cheap line, costly converter yard at each end |

Existing lines count as three phase, so no save changes. Technology order: one phase, three phase, DC.

## Starting again and stores

A dark island needs a plant with `allow_black_start` (hydro, gas, diesel) or a store. It lights in steps, since taking all load at once drops the frequency again. Stores: battery (minutes, instant), flywheel (seconds, adds inertia), pumped water (hours).

## What the player sees

| Place | Shows |
|---|---|
| Building card | Supply share, voltage, and one cause in plain words, such as "low voltage: long line" |
| Power view | Lines coloured by voltage; each island with its frequency and reserve |
| World | Lamps, windows, signs and motors follow the state |
| Alerts | One per island, with the cause and the tool that helps |

It runs itself. A player who ignores it keeps a working grid as long as supply and lines are ample. Same rules for computer sides, who plan a reserve as well as supply.

## Tickets in build order

| Id | Work | Needs | Accepted when |
|---|---|---|---|
| GRID-FREQ | Frequency, inertia, ramps | None | Losing one plant dips a large grid and drops a small one |
| GRID-SHED | Cuts by frequency, plants that disconnect, joining in step | GRID-FREQ | An island saves itself by cutting a few loads |
| GRID-VOLT | Voltage at each node, drop, tools | GRID-FREQ | A long low line browns out its end; a substation cures it |
| GRID-START | Black start and stores | GRID-SHED | A black island comes back in steps |
| GRID-ACDC | Phases, DC link, technology and cost | GRID-VOLT | A DC link joins two islands with different frequencies |
| LIGHT-LOAD | Lamps, windows and signs follow frequency and voltage | GRID-VOLT, LIGHT-ROADS | The weak half of a split town can be seen at night |

## Open risks

- At high game speed a step must stay stable: solve a step exactly, or in small parts, and test at every speed.
- Towns are tuned to trip a transformer at about 12 MW. New drops may brown out towns in old saves; measure on the power town scenario before choosing numbers.
- No run time was measured. Target: under 0.5 ms a step at 2,000 nodes.
