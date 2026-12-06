# Chain charts X2 / X3 — note (2026-12-06)

## What was built
- Dump section `chain_history` (`src/dev/sim_run_dump_chain.rs`): one row per dump (every 30 ticks, ring of 400,
  thinned by halving) with power (served / demand / available MW, islands, dark loads, knocked-out yards),
  plants (operational / idle / starved / not on a live grid), logistics (deliveries, trucks busy, starving demands),
  roads (max v/c, busy edges), front (mean formation supply, formations short, territory) and debris-blocked tiles.
  It reads only the sections already written to the dump, so it touches no domain state.
- Dump section `front_supply` (`src/dev/sim_run_dump_front.rs`): formations (slot, kind, tile, supply, strength,
  engaged), front polylines, front supply points with delivered-stock coverage.
- `tools/sim_review/chain_charts.py cascade|supply`, registered as the `chain` domain in `charts_all.py`
  (`playcheck --charts chain`).
- Bench test `sample_grid_strike_cascade_timeline_drops_then_recovers` (production power + repair systems):
  2100 → 1000 MW (two transformers, t=200 s) → 300 MW (east substation, t=400 s) → crew queued t=520 s →
  2100 MW at ~t=700 s (180 s per yard).

## What the seed 1234 war run shows (debug, tick 23678, 395 sim min)
1. **The chain is cut at the first link: no live power grid.** No world builds power lines, so the power lane is empty;
   the one plant counts as *operational* while *not on a live grid* — power does not gate production in play.
2. **Front supply drains and is never refilled.** Mean formation supply falls linearly 1.0 → 0.36; from minute ~280,
   6 of 7 formations are short (< 0.5). Front supply point coverage: player 0 %, AI 25 %.
3. **The player's front has no road.** The supply map shows no road from Player HQ to the front point; truck legs end at
   the construction sites. The AI's one road to its front runs at v/c 0.9 (peak 2.8 earlier).
4. **Construction starves.** 22 draw demands starve for the whole run; player sites hold 0 min of concrete / steel /
   fuel at draws of 12–118 per min. Deliveries arrive in rare spikes while ~30 trucks are busy.

Charts: `charts/chain/bench_sample_grid/cascade.png`, `charts/chain/visual_1234/{cascade,supply_map}.png`.
Not done: X1 Sankey, X5–X10 (plan_review_charts_v1.md). Findings 1–4 are game issues for the board, not fixed here.
