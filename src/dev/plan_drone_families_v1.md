# PLAN-DRONE-FAMILIES-v1 — drone & munition families, generations, faction variants, research

| Field | Value |
|:---|:---|
| **Id** | **PLAN-DRONE-FAMILIES-v1** |
| **Status** | **PROPOSED** 2026-12-01 — operator questions §8 |
| **Builds on** | [`plan_drone_subsystem_fit_v1.md`](plan_drone_subsystem_fit_v1.md) (D0–D8 shipped: roles, weather × link, production ladder, "no direct control") · [`plan_air_defense_v1.md`](plan_air_defense_v1.md) (physical flights AD-0, threat catalog, radars, interceptors) · [`plan_combat_sustainment_v1.md`](plan_combat_sustainment_v1.md) (TOE refill) · [`plan_scenario_vs_systems_and_research_v1.md`](plan_scenario_vs_systems_and_research_v1.md) (one research ledger) · [`plan_3d_units_v1.md`](plan_3d_units_v1.md) (bodies) |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §3g — program **#46** (ids **DR-***); lanes / pickup order in board §3.0 · sequence wave **W7** ([`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)) |

## 0. Goal

Drones and guided munitions as **families that evolve**: each family has generations (e.g. a prop one-way attack drone →
an improved-navigation version → a jet-powered version), factions field **their own variants** of a family (an original
design and a licensed / locally built derivative with different trade-offs), and every type is a **physical flight** that
radars see and interceptors can shoot at. Upgrades come from research + production retooling, and each side's choices
answer the other's (an arms race: jet one-way drones outrun gun / short-range defences → the defender fields faster
interceptor drones or SAMs).

Names in data are generic family / generation ids (`owa_prop_g1`, `owa_jet_g1`, …); real-world systems are only design
reference for plausible numbers (same hybrid tuning rule as the air-defence plan: public anchors for speed / range /
altitude, tuning multipliers for pacing).

## 1. What exists (survey 2026-12-01)

- **Drones are counts, not flights.** `DronePackage` on a formation holds `counts[6]` by a closed `DroneRole` enum
  (`FpvStrike`, `ReconLoiter`, `AttritCruise`, `MedAttack`, `Interceptor`, `SwarmMember`); a weather-gated pulse every 5 s
  spends one and adds scalar combat modifiers (`combat/drone_missions.rs`). Nothing enters `BallisticFlightBook`, so air
  defence cannot see drones.
- **Dead effects**: `cruise_threat` and `cuas_intercepts` are computed but no sim system reads them (dump only).
- **One airframe for every role** (`drone_supply.rs` `airframe_tag` → `drone_airframe`); package-wide link and sensor.
  Role-specific cargo tags already declared but unused: `drone_airframe_fpv / _recon / _cruise / _interceptor`.
- **Research**: one global `ResearchCapabilityBook` of 11 flags (`capabilities_v1.ron`) — no prerequisites, cost, time,
  per-faction state or UI; **no production code ever calls `unlock()`**, so `manuf.cruise_line` stays locked in play and
  `missile_body_plant` never activates (bug).
- **No glide / air-launched munitions**, no aircraft body; `FireDomain::Air` fires ground missile magazines.
- **Per faction**: only a drone doctrine scalar and AI personality knobs; no per-faction catalog or variants.
- **No game start creates a `DronePackage`** (scenarios only have `missiles: Option<u32>`).
- **Air-defence plan** already defines physical flights (AD-0), a threat catalog with `drone_oneway`, radars, interceptors.

## 2. One catalog for everything that flies

The air-defence threat catalog (`missiles_v1.ron`, AD-1) becomes **`assets/configs/combat/air_vehicles_v1.ron`** — one data
catalog for missiles, drones and glide munitions (no second catalog). Each entry:

`id`, `family`, `generation`, `faction_variant_of` (optional base id + deltas), `role` (strike / loiter / recon / fpv /
interceptor / decoy / glide), `profile` (cruise, loiter-orbit, ballistic, glide, hover-quad, intercept), propulsion
(`piston` / `electric` / `turbojet` / `rocket` / `unpowered`), cruise / dash speed, range or endurance, altitude band,
manoeuvre, signature (RCS, IR — a jet is hotter and louder), warhead id, navigation (`ins`, `gnss`, `gnss_antijam`,
`terrain_ref`, `visual_terminal`), link (`radio`, `fibre`, `sat`, `none`), autonomy level, weather profile
(`AirOpsProfileId`), cost + bill of materials (cargo tags), required research ids.

`DroneRole` / `MissileClass` closed enums become **catalog ids** (packages and magazines count by id); roles stay as a
property for doctrine, Fire Control and UI.

## 3. Families and generations (starting catalog)

| Family | G1 | G2 | G3 | Trade-off as it evolves |
|:---|:---|:---|:---|:---|
| **Long-range one-way attack (OWA)** | `owa_prop_g1` — piston pusher, ~50 m/s, long range, light warhead, cheap, loud, low | `owa_prop_g2` — anti-jam nav, terminal camera, small decoy option | `owa_jet_g1` — turbojet, ~150–200 m/s, shorter range, higher cost, hot IR signature | prop = cheap mass, easy for guns / SHORAD but saturates; jet = outruns gun and drone interceptors, needs SAMs |
| **Decoy** | `decoy_prop_g1` — OWA look-alike, no warhead | `decoy_jet_g1` | — | soaks channels and magazines (AD saturation) |
| **Loitering munition** | `loiter_g1` — electric, 30 m/s, tens of km, EO seeker, operator-guided | `loiter_g2` — IR + autonomous target recognition (`uas.autonomy_l2`) | `loiter_g3` — longer endurance, swarm-cooperative (`l3`) | autonomy removes link dependence (jam-resistant) at research cost |
| **FPV strike** | `fpv_radio_g1` — cheap, short, jammable | `fpv_fibre_g1` — fibre-optic link, immune to RF jamming, tether-limited range (`comms.fiber_ops`) | `fpv_relay_g1` — relay-extended range | jamming drives fibre adoption |
| **Recon** | `recon_quad_g1` | `recon_fixed_g1` (tactical fixed-wing) | `recon_male_g1` (long endurance, high altitude, sat link) | higher / longer sees more but is a SAM target |
| **Interceptor drone (C-UAS)** | `intercept_quad_g1` — vs prop OWA / loiter | `intercept_fixed_g1` — faster | `intercept_jet_g1` — vs jet OWA | the answer to each OWA generation |
| **Glide munition (air-launched)** | `glide_kit_g1` — wing + GNSS kit on a dumb bomb, ~40 km stand-off | `glide_kit_g2` — anti-jam nav, longer range | `glide_powered_g1` — small engine, ~100 km+ | released from aircraft at altitude; small RCS, fast glide, hard for short-range SAMs (needs DR-6 aircraft) |

**Faction variants**: a faction can field a derivative of another family entry (`faction_variant_of`) with deltas — e.g.
faction B's local-production `owa_prop_g1` variant: cheaper and mass-produced, heavier warhead, slightly worse accuracy,
different label / look; a later jet derivative that is unique to that faction. Variants are data only.

## 4. How upgrades happen

1. **Research** (per faction): a small tree of capability ids with prerequisites, cost and time; a research driver (labs
   or a research budget from the economy); scenario `UnlockResearch` step; AI picks research by doctrine. The existing
   flat ids become nodes (no second ledger).
2. **Production retooling**: plants build a specific catalog id (`uas_final_assembly` → `owa_prop_g2` …); switching to a
   new generation takes retool time; old stock stays in service. Bills use the role-specific cargo tags.
3. **Field kits** (some upgrades apply to stock): anti-jam nav kit, fibre conversion for FPV — consume a kit cargo at a depot.
4. **Arms race loop**: AI doctrine reads what hurts it (leak / kill stats by class from the air-defence dump) and shifts
   research / production (more decoys, jet OWA, or faster interceptors).

## 5. Physics and interplay

- Every type launches a **physical flight** through the AD-0 `FlightLaunchQueue` with its profile (loiter = orbit, recon =
  patrol path, FPV = short low dash, glide = unpowered from a release point). Radars detect them (RCS / IR / altitude), the
  air-defence engagement treats them like any threat; interceptor drones are interceptor flights.
- **EW**: `ew_denial` degrades GNSS (navigation drift → CEP grows) and radio links (link loss → behaviour by autonomy:
  return / continue on INS / terminal lock); anti-jam nav, fibre and autonomy are the counters.
- **Weather**: per-family `AirOpsProfileId` envelopes (props hate wind / icing more than jets).
- Fix on the way: `cruise_threat` / `cuas_intercepts` scalars retire once drones are flights (real intercepts replace them).

## 6. Slices

| Id | Slice | Size | Deps | Accept |
|:---|:---|:---|:---|:---|
| **DR-0** | **Unified `air_vehicles_v1.ron` catalog** + catalog ids replace `DroneRole` / `MissileClass` arrays (packages / magazines count by id); per-type BOM on the role cargo tags; AD plan reads the same catalog | M | — (lands before / with AD-1) | ✅ DONE 12-05 — `air_vehicles_v1.ron` + `combat/air_vehicle_catalog.rs` (one `flight_stats` kernel, `AirVehicleSlot` adapters); sorties / salvos / planner read ids; packages still count per role/class slot (→ DR-3); variant deltas → DR-4 |
| **DR-1** | **Drones as flights**: OWA, loiter, recon, FPV, decoy, interceptor launch real flights via `FlightLaunchQueue` with their profiles | M | AD-0, DR-0 | ✅ DONE 12-02 — `DroneSortieLaunchQueue` → `FlightClass::DroneOneway` (stats from DR-0 catalog ids); loiter orbits still residual |
| **DR-2** | **Research v2**: per-faction book, prerequisites, cost / time, driver, `UnlockResearch` scenario step, AI picks; fix "nothing ever unlocks" (`manuf.cruise_line`) | M | — | ✅ DONE — `uas.owa_jet` via driver; plants gate per faction (`activation/bridge.rs`) |
| **DR-3** | **Production lines + retooling**: plants build a catalog id, retool time, generation switch; starts / scenarios can give drone stock (`drones:` field like `missiles:`) | M | DR-0, DR-2 | **CODE READY** 12-09 — `UasAssemblyLine` + `owa_prop_g2` + plant mix + scenario `drones:` + TOE catalog stamp; front-pool generation pick residual |
| **DR-4** | **Faction variants** (`faction_variant_of` + deltas) and per-faction catalogs / doctrine preferences | S | DR-0 | **CODE READY** 12-09 — `owa_prop_mass_f1` + `preferred_drone_id`; `apply_drone_sortie_launches_system` flies the faction variant |
| **DR-5** | **EW interplay**: GNSS jam → nav drift, link loss behaviour by autonomy, anti-jam / fibre / autonomy counters, field kits | M | DR-1 | jamming widens OWA misses; fibre FPV unaffected |
| **DR-6** | **Glide munitions + aircraft release**: aircraft sortie as a flight (release point, altitude), glide profile, kit tiers | L | DR-1, AD-0 | a glide kit released at altitude reaches stand-off targets; short-range SAMs struggle (AD bands) |
| **DR-7** | **Counters as flights**: interceptor drones engage via the AD engagement kernel (shared, not a clone); retire `cruise_threat` / `cuas_intercepts` scalars | M | DR-1, AD-4 | prop OWA wave: interceptor drones kill most; jet OWA: they mostly fail (by speed) |
| **DR-8** | **Presentation**: drone / munition bodies from vehicle recipes (U-1), prop vs jet look + sound, trails, Fire Control picker by family / generation | M | U-1, DR-1 | each family reads at play zoom; FC lists available generations |
| **DR-9** | **AI arms race + scoring**: doctrine shifts research / production / salvo mix from leak / kill stats; `dam_flood_ad` rows by family and generation | M | DR-2, DR-7, AD-9 | over a long run the attacker moves to jets / decoys after losses; rows within bands |

Order: DR-0 (with AD-1) → DR-2 (independent; fixes the unlock bug) → DR-1 (after AD-0) → DR-3 → DR-4 → DR-7 (after AD-4)
→ DR-5 → DR-8 → DR-6 → DR-9.

## 7. Rules

One catalog, one flight book, one engagement kernel, one research ledger (now per faction) — no parallel drone-only
copies. Sole writers: flights (ballistics), research (research domain), production (manufacturing), packages
(sustainment). Deterministic on `SimStepClock`; counts in the dump, verdicts in `tools/sim_review/`.

## 8. Questions for the operator

1. **Research pace**: a real tree the player manages (labs, budget, time), or mostly scenario / era unlocks with a light tree?
2. **Field kits vs new production only**: may some upgrades (anti-jam nav, fibre) be retrofitted to stock?
3. **Faction variants**: purely data deltas on a shared family (recommended), or distinct designs per faction from the start?
4. **Aircraft**: glide munitions need an aircraft sortie body (DR-6) — in scope now, or after the drone / AD loop works?
