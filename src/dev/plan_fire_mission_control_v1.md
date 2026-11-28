# PLAN-FIRE-MISSION-CONTROL-v1 — Strike Package planner (aligned domains)

| Field | Value |
|:---|:---|
| **Id** | **PLAN-FIRE-MISSION-CONTROL-v1** |
| **Status** | **PHASE 0–6 DONE** · **OPEN Phase 7+ residual** (parallel lanes below) |
| **Cursor plan** | `.cursor/plans/fire_mission_control_4e440ee5.plan.md` (v1 charter; do not edit) |
| **Owners** | `@coder` (sim/adapters/save), `@designer` (panel/map/override UX), `@planner` (lane sequencing) |

## Locked decisions (v1)

- Authoring `StrikePackageBook` (RON save) ≠ ECS runtime (`FireCapable`, `ActiveMissionTask`, …).
- No kind stubs: ARTILLERY, MISSILE, DRONE, AIR.
- Mobile first-class: Fixed / MobileEmplaced / MobileShootAndScoot.
- Template feeds **per-asset** queues; Focus vs Distribute.
- UI enqueues intents only.

### Locked (Phase 7 — weather)

- Bad weather **defaults to pause / hold** for weather-sensitive domains (drone, air, optionally missile cruise); artillery may degrade instead of hard-stop.
- Player may **override weather hold** per package (or per domain policy).
- Override is **never free**: consequences scale with how bad the envelope is (CEP inflate, link attention spike for drones, abort risk, SAM/spotting exposure). UI must show the cost before confirm (honest consent).

## Unify vs keep

| Topic | Decision |
|:---|:---|
| Ballistics | **Unify** → `BallisticFlightBook` → blast |
| Magazines | **Shared** TOE + artillery magazine |
| `MissionBook` AO/drone pulse | **Keep**; link by package/AO id |
| Lanchester + Zone{Fire} | **Keep** |
| Weather grounding (`evaluate_grounding`) | **Reuse** AirOps profiles; fire-control owns package hold/override flags |

## Shipped (Phases 0–6)

Authoring book + intents · FireCapable platforms · dispatcher (Focus/Distribute, OOR, scoot, preemption) · adapters (arty/missile/drone/air) · CEP on StrikeOrder · RON overlay · F7/F8 UI · acceptance tests.

Hotfixes already in tree: no Armor-as-arty · Radar/Sensor → airbase seed · move_goal crawl · calm weather stamp stub.

## Authority (extended)

| Resource / field | Sole writer |
|:---|:---|
| `StrikePackageBook` (+ weather hold / override flags) | fire-control intent apply + lifecycle step |
| `StrikePackageIntentQueue` | UI / AI / scenario |
| `FireCapable` queue + timers + `move_goal_xz` | dispatcher / mobility |
| Weather sample | existing weather owners (read-only from fire-control) |
| Attention / spotting mul from override | publish a small dump or modifier resource; combat/AI readers only |
| Ballistics / blast / TOE / MissionBook | existing owners |

---

## Phase 7+ — parallel lanes (finish residual)

Run **A ∥ B ∥ C** first; **D** after A’s weather contract exists; **E** anytime for roads; **F** when A–D green.

```text
        ┌── A Weather hold + override + consequences ──┐
        │                                              │
  DONE ─┼── B Runtime fidelity (drone/air/arty)  ──────┼─→ F Playcheck / DamFlood
  0–6   │                                              │
        ├── C Platforms + save polish ─────────────────┘
        │
        └── E Roads (overpass/B-3 residual)     [parallel, other program]
```

### Lane A — Weather hold + player override (P7-WX) · `@coder` + `@designer`

**Default behaviour**

| Domain | Bad weather | Default |
|:---|:---|:---|
| DRONE | grounding / wind / link | Package → `WeatherHold` (paused-like); no new launches |
| AIR | grounding / wind / ceiling | Same |
| MISSILE | extreme wind / envelope | Hold cruise/ballistic sorties; SAMs may still be exception later |
| ARTILLERY | wind / fog / rain | **Degrade** (CEP↑, radius mul) rather than hard hold unless envelope is extreme |

**Override**

- Intent: `OverrideWeatherHold { package_id, enabled }` (and optional `OverrideWeatherPolicy` on create).
- Panel: amber **WEATHER HOLD** chip + **Override** confirm that lists consequences (read-only snapshot).
- While override on: package may return to ACTIVE; adapters pass an `WeatherOverrideContext` into launch/pulse.

**Consequences (data-driven; tune in RON later)**

| Penalty | Effect |
|:---|:---|
| CEP / drift | `cep_mul` and wind-drift coef ↑ (missiles, shells, bombs) |
| Drone attention | raise detection / C-UAS attention on that faction’s drones (enemy AI + sensors notice more) |
| Link fragility | higher abort chance / shorter bingo on reusable UAVs |
| Air exposure | longer taxi? or higher SAM react weight while override (stub → real later) |
| Artillery | larger stamp radius + CEP; optional longer reload under mud |

**Exit:** unit tests: hold blocks launch; override allows launch with `cep_mul > 1` and attention dump non-zero; panel intent roundtrip.

### Lane B — Runtime fidelity (P7-RT) · `@coder`

Parallel to A (different files: `adapters`, `capable`, drone/air ECS).

| Item | Work |
|:---|:---|
| B1 | Spawn/use `DroneLoiter` on pulse (battery, filter, bingo RTB); continuous hub relaunch |
| B2 | Spawn/use `AirSortie` (taxi timer, TOT, pause→hold outside threat, abort→RTB) |
| B3 | Live `WeatherPollingStations` sample into arty stamp + missile wind (not calm default) |
| B4 | Honest TOE reload mid-mission for missile/arty magazines |

**Exit:** domain adapter tests without requiring full UI.

### Lane C — Platforms + persistence polish (P7-PLAT) · `@coder`

| Item | Work |
|:---|:---|
| C1 | Real `SiteArchetype::Airbase` (or keep marker + catalog building) — stop RadarSite proxy |
| C2 | MobileEmplaced distinct from ShootAndScoot (setup times, no auto-scoot) |
| C3 | Persist ActiveMissionTask / override flags / weather-hold in RON overlay |
| C4 | Panel: domain column editors write `UpdateTarget` (shell/arc/filter/role), not display-only |

**Exit:** RON roundtrip with Active + WeatherHold + Override.

### Lane D — Override UX + map chrome (P7-UI) · `@designer` then `@coder`

Depends on A’s flags/snapshot fields.

- Status colour for `WeatherHold` (distinct from PAUSED).
- Override confirm modal / inline cost strip.
- Map: weather rings or badge on package pins when held; override icon when forcing.

### Lane E — Roads residual (parallel program) · `@coder`

Not fire-control, but same board push:

- Overpass deck **shipped** (`is_overpass`); residual: interchange look.
- B-3 **PARTIAL** (`BridgeRepairQueue`); residual: materials/labour gate when D-7 opens; AI/UI enqueue on rebuild.

### Lane F — Acceptance (P7-ACC) · `@coder` + operator

After A–D:

- All domains under clear / storm / override.
- Mid-mission save with weather hold + override.
- DamFlood still on shared StrikeOrder path; no quality loss vs prior drone/Lanchester.
- Operator F7/F8 playcheck.

---

## Suggested session picks (one primary)

| Priority | Pick | Why |
|:---|:---|:---|
| 1 | **A Weather hold + override** | Product ask; unlocks D; uses existing `evaluate_grounding` |
| 2 | **B1–B3** in parallel if second owner | Fills review gaps without blocking A |
| 3 | **C1/C3** | Airbase honesty + save |
| 4 | **F** only when A green | |

## Non-goals (still)

- UI as sim authority
- Mid-flight tube micro beyond Pause/Abort/RTB/override
- Merging strategic MissionIntent into StrikePackageBook
- Full D-7 economy for bridge repair inside this plan
