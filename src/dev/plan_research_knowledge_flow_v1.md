# PLAN-RESEARCH-KNOWLEDGE-FLOW-v1 — knowledge is fluid

| Field | Value |
|:---|:---|
| **Id** | **PLAN-RESEARCH-KNOWLEDGE-FLOW-v1** |
| **Status** | **ADOPTED** 12-02 — ledger retention + capacity + shocks (`src/research/mod.rs`) |
| **Parents** | [`plan_drone_families_v1.md`](plan_drone_families_v1.md) DR-2 · [`plan_scenario_vs_systems_and_research_v1.md`](plan_scenario_vs_systems_and_research_v1.md) |
| **Owner** | coder (research domain sole writer) |

## Stance

Research is not a permanent checkbox. Capabilities are **held knowledge** that can be gained (labs, funding, staff, time) and **lost** (destroyed institutes, underfunding, attrition, staff deaths). Plants and drones read `unlocked_for` which requires retention above threshold.

## Model

| Surface | Meaning |
|:---|:---|
| `mastery` 0..1 | How well the faction still holds the capability |
| `unlocked` | `mastery >= RETAIN_UNLOCK` (0.85); dropping below `RETAIN_LOST` (0.45) strips the unlock |
| `ResearchCapacity` | labs (operational research sites) × funding_01 × staff_01 → research rate + decay rate |
| Shocks | institute lost / funding cut / staff deaths enqueue into `ResearchCommandQueue` |

## Accept

- Unlock still works; passive decay with zero capacity loses knowledge over time
- Institute-destroyed shock drops mastery
- Re-research after loss is allowed (prereqs still apply)
- Tests in `research::` cover decay + shock

## Non-goals (this cut)

- Full university site archetype catalog
- Per-scientist entities

## Child

Design points / doctrine / batches / Engineering UI → [`plan_engineering_quality_flows_v1.md`](plan_engineering_quality_flows_v1.md) (**ADOPTED**).
