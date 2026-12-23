# PLAN-TRADE-DEALS-v1: alliance levels, deals and loans

**Status 2026-12-22:** Proposed. Operator direction the same day: whoever owns something decides the terms. An ally may give it away, ask for other goods in return, or lend it.

Builds on [faction relations](plan_faction_relations_v1.md), which stays the owner of how factions treat each other. Used by [AI settlement](plan_ai_settlement_v1.md) for power.

## Review of what exists

| Part | State on 2026-12-22 |
|:--|:--|
| Relation from A to B: posture, tension, trust, dependency | In code and saved. Set at the start; no gameplay writer was found for trust, tension or dependency |
| Permission to sell by class of goods, quota, price factor | Planned in relations R1. Not in code |
| Crossing land and air | Planned in R1. Not in code |
| Red lines and escalation | Planned in R2 |
| Alliance as a named level | Missing. "Friendly" means one side has the posture *DefendZone* |
| What is paid, when, and what happens if it is not | Missing in every plan. R1 has a price factor but nothing to pay with |
| Loans, credit, gifts | Missing |
| Haul order between two factions | `create_order` only checks that both sites exist. It does not check who owns them, so nothing there stops a faction taking stock from a foreign depot |

The relations plan replaced *Ally / Enemy / Neutral* with separate channels on purpose. That stays. Levels below are a **shortcut that fills in the channels**, not a second truth.

## Alliance levels

A level is a treaty both sides sign. It sets the starting value of each channel. Either side can still change a single channel afterwards, and the card then shows the level as *adjusted*.

| Level | Who signs | Goods allowed | Usual terms | Land and air | Military |
|:--|:--|:--|:--|:--|:--|
| **War** | One side | None. Deals freeze | | Closed | Fight |
| **Hostile** | One side | None (embargo) | | Closed | Warn, return fire |
| **Neutral** | Default | Food and civilian goods | Barter, paid on delivery | Ask each time | Ignore |
| **Trade partner** | Both | Also fuel, building materials, power | Barter, small credit | Trucks may cross on roads | No attack |
| **Partner** | Both | Also machines, electronics, blueprints, trucks | Larger credit, loans | Trucks and unarmed aircraft | No attack, warnings shared |
| **Ally** | Both | Also munitions | Loans, gifts in a crisis | Free passage | Defends agreed zones |
| **Close ally** | Both | Everything | Gifts, long loans, shared reserve | Shared bases | Joins the defence |

Rules:

1. **One step at a time up**, with enough trust and a quiet period at the present level. First values: trust 0.4, 0.55, 0.7 and 0.85, and three game days.
2. **Down may be quick.** Leaving takes a notice of one game day, or is immediate in war. Breaking a treaty without notice costs trust with everyone who can see it.
3. **A level opens doors. It does not force a deal.** A close ally may still refuse, and a neutral faction may still give a gift.
4. **Not symmetrical inside.** Both sign the same level, but trust and dependency stay separate for each side.
5. **Blocs** are the same treaty signed by more than two.

## Deals

A deal is a list of what each side gives. The terms follow from the list, so one record covers them all.

| Terms | A gives | B gives back | Example |
|:--|:--|:--|:--|
| **Gift** | Goods or power | Nothing | An ally lights a town after a dam breach |
| **Barter** | Goods or power | Other goods | 10 MW against 40 t of steel a day |
| **Credit** | Goods or power now | Other goods later, up to a limit | Power now, steel once the mill runs |
| **Loan** | Goods now | The same goods later, with something extra | 500 t of cement now, 550 t within five days |
| **Lending** | Trucks, engineers | The same back, plus their upkeep | Ten tankers for three days |
| **Favour** | Goods or power | Passage, a base, a promise not to attack, a treaty | Fuel in return for a road through |

What can be given: cargo, electricity, blueprints, vehicles for a time, building work, passage and treaties. Each good belongs to one transfer class, and the relation must allow that class.

Every deal has: both sides, what each gives (once or per day), start, end, notice, who carries the goods, a credit limit if something is owed, and which side wants what if it is broken.

### No money for now

Trade is barter, goods only (operator, 2026-12-23). Each country gets its own currency later: [currencies](plan_currencies_v1.md). So a deal keeps *what is given* as an open list of kinds, and currency can join it. To compare steel with electricity, each good gets a **reference value** in a data table. It is only a measuring stick: nobody owns or saves it. A faction then weighs a good by its own situation:

```text
what it is worth to me = reference value
                       × how short I am of it      (0.5 plenty … 3 starving)
                       × risk of bringing it here
```

So a town with no power gladly pays much steel, and a faction with idle turbines sells cheaply. Both can win, which is what makes trade happen. The player sees words with the numbers behind them: *generous*, *fair*, *poor*.

### Giving, charging or lending: how an AI decides

It never goes below its own **reserve**: its own demand plus 15%. From what is left:

| Question | Leans to |
|:--|:--|
| Is an ally in an emergency (dark, starving, flooded, under attack)? | Gift, or a loan without extra |
| Would losing them hurt me: common enemy, shared border, my own supplier? | Gift or cheap |
| Is it surplus I cannot store or use? | Cheap |
| Do I need something they have? | Barter for that |
| Can they not pay now, but soon? | Credit or a loan |
| Do I want them to depend on me? | Generous credit |
| Have they broken deals before? | Payment first, or refuse |
| Would it reach my enemy? | Refuse, or allow only goods I can track |

Character shifts the scales: a trader asks more and trades with nearly everyone, a guardian gives to allies, an opportunist lends to the weak and asks for bases. Same seed and situation, same answer. Every answer carries its reason.

**The player decides for themselves every time**: give, name a price, lend or refuse. Standing rules save clicks, such as *always give allies up to 5 MW*.

### Loans and what happens when they are not repaid

- A lender sets the limit by trust: first values are none below 0.4, about one day of the borrower's use at 0.55, and five days at 0.85.
- Extra is small for friends (0 to 5%) and higher for others (10 to 25%). It is agreed at the start and never grows by itself.
- **Late:** reminder, then one automatic extension of a game day if the borrower is in an emergency. Then the lender chooses: extend, take other goods, take a favour, forgive, or stop supply.
- **Not repaid:** trust falls sharply, credit closes, and others who can see it lend less. It never starts a war by itself.
- **Forgiven:** trust rises, and the lender may ask for a favour.
- **War** freezes what is owed. Peace talks can settle it.
- A borrower that loses its town does not lose its debt, but the lender sees the loss.

### Goods that never arrive

Trade uses real trucks, trains and lines. A lost convoy costs somebody:

- **Seller delivers:** the seller's loss until it reaches the buyer's yard.
- **Buyer collects:** the buyer's loss from the seller's yard on.
- A flood, a washed-out road or a cut line pauses that part of the deal. It is not a breach. The deal says why it is waiting.

Electricity is counted in MWh at the seller's meter. When the seller runs short, the buyer is cut before the seller's homes.

## Who owns what

| Owner | Writes | Reads |
|:--|:--|:--|
| Relations | Levels, permissions, trust, dependency, treaties | Events from deals and combat |
| Deals (new, beside relations) | Offers, deals, what is owed. All saved | Delivered cargo, metered power |
| Logistics | Trucks, stock, deliveries. Refuses a foreign haul with no deal behind it | Deals and permissions |
| Power | Flows and switches | The MW limit of a deal |
| AI and player | Send offers and answers only | Published deals and reasons |

A deal can never move stock by itself. It allows a haul or a line, and counts what arrives.

## Tickets

| Order | Ticket | Track | Delivers | Smallest proof |
|:--|:--|:--|:--|:--|
| 1 | TRADE-GATE | B | A haul to or from a foreign site needs permission | An order on an enemy depot is refused with a reason. Own hauls are unchanged |
| 2 | TRADE-LEVELS | A | Transfer permissions (relations R1) and the levels that fill them in | Signing *Trade partner* opens fuel both ways. One changed channel stays changed |
| 3 | TRADE-DEALS | A | One record for gift, barter, credit, loan, lending and favour, with a balance and save data | A loan of 500 t is repaid with 550 t across a save. A flood pauses it without a breach |
| 4 | SETTLE-SELL | A | Electricity as a good in a deal | An ally sells 10 MW and the buyer is cut first |
| 5 | TRADE-AI | B | AI offers, answers and reasons | The same request gets a gift from a trusted ally in a flood, a price from a neutral and a refusal from an enemy |
| 6 | SETTLE-BUY | B | A dark AI town buys power and builds the line | See the settlement plan |
| 7 | TRADE-VIEW | B | Offer card, deals list, standing rules | A player can tell what is owed, to whom and by when |

[CSP-TRADE](coder_todos_v1.md) (blueprints) becomes one kind of good here. CSP-REQ (asking an AI for something) uses the same offer record. Red lines (R2) can later react to who supplies whom.

## Design check

| Question | Answer |
|:--|:--|
| **Player agency** | Give, charge, lend or refuse each time, and set standing rules. Cutting off a debtor, or forgiving one, is a real choice |
| **Room in the world** | Deals travel on roads, rails and lines that can be guarded or cut. Passage makes a neighbour's land matter |
| **Simulation readability** | Each deal shows what was agreed, what arrived, what is owed and why it is waiting |
| **Trade-off** | Having no money for now keeps trade physical, but comparing goods is harder. The words *generous*, *fair* and *poor* carry that load |

## Decisions for the operator

1. **Money. Decided 2026-12-23:** goods only for now, with the hidden measuring stick. A currency for each country comes later ([plan](plan_currencies_v1.md)).
2. **Number of levels.** Recommended: the seven above. *Partner* and *Close ally* could be dropped for a simpler ladder of five.
3. **Can an ally's town be lent building work and vehicles in the first version?** Recommended: goods and electricity first, vehicles and building work after TRADE-DEALS has proved itself.
