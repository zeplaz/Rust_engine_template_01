# PLAN-FIRE-MISSION-CONTROL-v1 — Strike Package planner (aligned domains)

| Field | Value |
|:---|:---|
| **Id** | **PLAN-FIRE-MISSION-CONTROL-v1** |
| **Status** | **IMPLEMENTED** — Phases 0–6 in tree (`src/combat/fire_mission/`, `src/gui/fire_control/`) |
| **Cursor plan** | `.cursor/plans/fire_mission_control_4e440ee5.plan.md` |
| **Owners** | `@planner` (charter), `@coder` (sim/save/adapters), `@designer` (panel/map) |

## Locked decisions

- Authoring `StrikePackageBook` (RON save) ≠ ECS runtime (`FireCapable`, `ActiveMissionTask`, …).
- No kind stubs: ARTILLERY, MISSILE, DRONE, AIR.
- Mobile first-class: Fixed / MobileEmplaced / MobileShootAndScoot.
- Template feeds **per-asset** queues; Focus vs Distribute.
- UI enqueues intents only.

## Unify vs keep

| Topic | Decision |
|:---|:---|
| Ballistics | **Unify** Missile/Shell/Rocket/Bomb → `BallisticFlightBook` → blast |
| Magazines | **Shared** TOE package kernel (+ artillery magazine component) |
| `MissionBook` AO/drone pulse | **Keep**; link by package/AO id |
| Lanchester + Zone{Fire} | **Keep** (meetings + influence); fire missions add deliberate fires |
| Strategic `MissionIntent` | **Docs rename only** — not combat fire control |

## Inventory gaps (Phase 1 targets)

- AirOpZone centroid aim + default warhead → aimpoint + warhead_id + CEP
- StrikeOrder magazine bypass → debit
- Artillery influence-only → fire orders + shell ballistic
- No fixed/mobile platform split → `FireCapable` mobility
- MilitaryBase-as-launcher → typed battery / TEL; Airbase archetype
- Combat not saved → fire-mission RON overlay

## Authority

| Resource | Sole writer |
|:---|:---|
| `StrikePackageBook` | `step_fire_control_system` |
| `StrikePackageIntentQueue` | UI / AI / scenario |
| `FireCapable` local queue + timers | fire-control mobility / dispatcher |
| Ballistics / blast / TOE | existing owners |

## Phases

0 Audit (this doc) · 1 Align sim · 2 Schema+save · 3 Map · 4 UI · 5 Resolver · 6 Playcheck
