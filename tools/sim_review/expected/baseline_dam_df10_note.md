# DamFlood DF-10 — baseline v1 **LOCKED**

**Scene:** `DamFlood` (`playcheck.py --scene dam`, WORLD_GEN_SEED pinned 77)  
**Locked:** 2026-11-30  
**Artifacts:** `baseline_dam_v1.json` (seed-77 dump) · `baseline_dam_v1_multi.json` (N=3 multi score)

## Accept evidence

- Fire residual cleared: `dam.fire_zone_burnt_cells` **pass** (multi mean≈2324, expect>50).
- Multi-seed N=3 (`--seeds 3 --no-build`): all three runs pass dam S0/S2–S5/S7/S8 + fire + water GPU rows.
- P1–P4 promote scores held (formations=4; s7 still within envelope across seeds).

## Honest residuals (out of DF-10 dam lock)

- `dam.s9_burn_rate_dead_over_live` **skip** (water×fire third zone; planned).
- Debug perf rows fail (debug build; release budgets not claimed).
- Combat fronts/engaged not dam-scoped.

## Re-score

```text
python tools/sim_review/score_dump.py tools/sim_review/expected/baseline_dam_v1.json
python tools/sim_review/playcheck.py --scene dam --seeds 3 --no-build
```
