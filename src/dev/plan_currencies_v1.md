# PLAN-CURRENCIES-v1: a currency for each country

**Status 2026-12-23:** Later. Operator direction: every country should have its own currency one day. Until then trade is barter, goods only ([trade and deals](plan_trade_deals_v1.md)). Nothing here is built before barter works in play.

## Decided by the operator (2026-12-23)

1. **Money is used only for trade between countries for now.** No wages, taxes or citizen prices.
2. **The simulation sets the exchange rate.**
3. **A country sets its own interest rate**, and can lend money to other countries and factions.
4. **Gold can be mined and traded, but nothing is a safe currency.** Gold and every currency move with supply, demand and other market conditions, and every currency can suffer inflation.

The operator also approved the design below for inflation, interest rates, loans, unpaid loans and gold (2026-12-23). The remaining sections are a proposal.

## What it adds to the game

Barter needs both sides to want what the other has. A currency lets a country sell today and buy later, from someone else. It also gives each country a reputation that can be seen in one number: what others will give for its money.

## The idea

The economy runs on real goods, so money must rest on them too. **A currency is a promise by the country that issues it: we take this back for our goods and power.** It is worth something abroad only because that country has things to sell and is trusted to sell them.

| Rule | What it means |
|:--|:--|
| One issuer | Each country issues its own currency. Nobody else can |
| Always taken at home | The issuer accepts its own currency for whatever it sells |
| Others may refuse | A seller chooses each time: goods, its own currency, the buyer's, or a third country's |
| Goods still travel | Paying moves no cargo. Trucks, trains and lines deliver as before |
| Barter stays | Gifts, barter and loans in goods remain, and may be mixed with money in one deal |

## What a currency is worth

Start from the reference value of goods in the trade plan. Each currency then has a rate against that measuring stick:

```text
rate = goods and power the country can sell
       ÷ its money held by others
       × trust in the country
```

The rate moves slowly, about once per game day, and within a limit per day.

| Event | Effect |
|:--|:--|
| New mill or power plant with output to spare | Stronger |
| Issues much money without more to sell | Weaker, so imports cost more |
| Breaks deals, or stops taking its own money | Falls fast |
| War, blockade, flooded industry | Weaker while the output is lost |
| Defeated | Its money is worth little unless the successor honours it |

**Inflation** is this same fall seen from inside trade: the same money buys fewer goods from the issuer and from everyone who takes it. It hits those who hold the money, so a hoard loses value while it sits.

A country that issues too much is not stopped by a rule. Others ask for more of it, or for goods instead.

## Interest rates

Each country sets one rate for its own currency: what it pays, per game day, to those who hold its money, and the floor for new loans in it.

| Rate | Helps | Costs |
|:--|:--|:--|
| **High** | Others hold the money instead of spending it at once, so it is stronger and imports are cheaper | The country owes more each day, and borrowers go elsewhere |
| **Low** | Cheap loans win friends and customers | Holders spend or swap the money, so it weakens |

Interest is paid in the country's own money. A high rate with nothing more to sell therefore only delays a fall and makes it larger. A change takes effect over days, and a country may change its rate at most once per game day.

## Loans in money

- **Who:** any country or faction may lend to any other that its relations allow. The lender chooses the amount, rate, length and currency.
- **Rate:** the currency's own rate, plus something for the risk: low trust, war nearby or much debt already.
- **Which currency matters.** Debt in your own money can always be paid by issuing more, at the price of inflation. Debt in another country's money must be earned by selling something.
- **Fixed or moving:** the rate is agreed at the start. A *moving* loan follows the lender's rate, so raising it squeezes every borrower.
- **Unpaid:** the same steps as goods loans in the [trade plan](plan_trade_deals_v1.md): reminder, extension, then the lender chooses. One difference: money loans grow with interest, goods loans do not.
- **Shown before signing:** total to repay, amount per day, and what happens if the exchange rate moves by a quarter.

## Gold

Gold is a good like steel: mined, stored, hauled, stolen and lost. It is compact and does not spoil, so countries may choose to keep some. It is **not** a fixed measure:

- Its value follows how much is mined and how many want it. A rich new mine makes everyone's gold worth less.
- Nobody has to accept it, and a starving country may prefer food.
- A country may promise gold for its money. That supports trust only while the gold is really in its stores.

## Choices it gives the player

- Issue money to buy in an emergency, and accept a weaker currency later.
- Hold a strong neighbour's currency as a reserve, and depend on that neighbour.
- Raise interest to defend the currency, or lower it to win borrowers.
- Lend to a weak faction to gain influence, and risk not being repaid.
- Refuse an enemy's money, or freeze what they hold of yours.
- Join a **shared currency** with close allies: easier trade, but one member's trouble hurts all.

## Order

| Step | Delivers | Smallest proof |
|:--|:--|:--|
| 0 | Barter, credit and loans in goods (trade plan). **Now** | An AI town pays for power with goods |
| 1 | Currency as one more thing a deal can contain, a balance per holder, save data | Country A sells steel for B's currency and later buys power from B with it |
| 2 | Rates that follow output, issue and trust | Losing a power plant weakens the currency over days, not at once |
| 3 | Interest rates, and loans in money between countries and factions | Raising the rate strengthens the currency over days and raises what is owed |
| 4 | AI chooses what to accept, hold and lend, its rate, and when to issue | A trader refuses the money of a country that broke a deal |
| 5 | Player view: own balance, debts, rates, and the reason for each change | A player can say why their currency fell |
| 6 | Shared currencies, gold promises, freezing and peace settlements | Freezing a hoard has a visible effect on both sides |

## What to do now so it fits later

- TRADE-DEALS keeps *what is given* as an open list of kinds. Currency is added as a kind, with no change to how deals work.
- What is owed is recorded per lender and borrower. Old loans in goods stay in goods.
- The reference value stays a hidden measuring stick for comparing goods. Nobody can hold it or pay with it, so it is not a safe currency by another name.
- No feature charges money before step 1. Building still costs materials and labour.

## Design check

| Question | Answer |
|:--|:--|
| **Player agency** | Issue, hold, lend, set interest, accept or refuse. Each has a cost that comes later |
| **Room in the world** | Money rests on plants, mills and roads that take up land and can be lost |
| **Simulation readability** | Every rate change names its cause, such as *lost 40 MW to sell* |
| **Trade-off** | Easier trade and a new lever, against one more number to follow. Barter stays for those who want it |

**Play check:** after losing a plant, a player finds the weaker rate and its cause within 30 seconds.

## Open for later

- Money at home (wages, taxes, citizen prices). Not planned until the operator asks for it.
- First values for interest, daily limits and risk. Set them from runs once step 2 works.
