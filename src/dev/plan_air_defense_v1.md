# PLAN-AIR-DEFENSE-v1 — physical missiles, radars and interceptor sites (test bed: DamFlood)

| Field | Value |
|:---|:---|
| **Id** | **PLAN-AIR-DEFENSE-v1** |
| **Status** | **PARTIAL** 12-02 — AD-0…AD-9 + AD-11 core **DONE**; PixelWorld 3D bodies / terrain-LOS shading residual |
| **Couples** | [`plan_fire_mission_control_v1.md`](plan_fire_mission_control_v1.md) (strike side) · [`plan_combat_sustainment_v1.md`](plan_combat_sustainment_v1.md) (magazines / refill) · [`plan_faction_relations_v1.md`](plan_faction_relations_v1.md) R3 engagement rules · [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) PH-1 (one clock) / PH-2 (spatial grid) · [`plan_drone_subsystem_fit_v1.md`](plan_drone_subsystem_fit_v1.md) (C-UAS) · [`plan_power_grid_v2.md`](plan_power_grid_v2.md) (radars need power) · [`plan_3d_units_v1.md`](plan_3d_units_v1.md) (bodies for launchers) |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §3f — program **#45** (ids **AD-***); lanes / pickup order in board §3.0 · sequence wave **W7** ([`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)) |
| **Not this** | an abstract "SAM priority list" manager (the archived ATR-CUT-WRONG-GAME warning). Interception here is **physical**: real tracks, real interceptor flights, geometry decides. |

## 0. Goal

Missiles are physical things in flight (position, altitude, velocity, profile). Players build **radar** and **interceptor sites**
through the normal construction funnel. Sites detect, track, and launch interceptors that fly and guide to the target.
Whether a missile is stopped depends on **placement** (range, radar horizon, terrain masking, engagement geometry), the
**threat** (speed, altitude, manoeuvre, signature, decoys), the **defence** (interceptor speed / agility, channels,
magazine, reaction time) and **saturation** — never certain. The DamFlood valley (dam = a high-value point target, ridges,
a reservoir, an existing strike script) is the test bed.

## 1. What exists (survey 2026-12-01)

- **Flights**: `combat/ballistics.rs` `BallisticFlightBook.flights` — id, origin, target, 2D `pos` (m), constant speed
  (field `speed_tiles_per_step` actually holds **m / step**), kind `Missile | Shell | EmberProxy`. Straight line, **no
  altitude, velocity vector, faction, munition class or launcher**. Stepped once per 1 s sim step with a swept cell walk;
  impact → `BlastIntent` (construction funnel). `simulate_missile_impact` / `refine_missile_aim` give deterministic forward
  prediction. No API to destroy a flight mid-air.
- **Launch paths**: Fire Control missile domain → `StrikeOrderQueue` (hard-coded 180 m/step); air-op sorties → 128 m/step;
  scenario `StrikeOrder` step (best faction-0 TEL, one package at a time). `air_ops_v1.ron` `cruise_mps: 250` is unused.
- **Munitions**: warheads small / medium / large (`warheads_v1.ron`); `MissileClass { GenericCruise, SamShort, SamMedium }`
  (`capability_toe.rs`) — no speed / range / profile; **SAM rounds are currently fired as strike sorties**.
- **"Air defence" today**: `UnitKind::AirDefense` is flavour only; in DamFlood it is the **offensive** cruise TEL
  (`missiles: Some(8)`). No interception, no Pk, no tracking. Drone `CuasScreen` only lowers a scalar `cruise_threat`.
- **Sensors**: `SiteArchetype::RadarSite` / `SensorPost` add `recon_confidence` to the overlay (slot 0 only); no catalog rows,
  no detection model. `sensor_range_mul(Radar)` (weather / smoke) and `ew_denial` exist.
- **Factions**: `FactionRelationBook::hostile_pair`; R3 engagement rules unbuilt. DamFlood has **no enemy attacker**; no faction
  AI orders strikes.
- **Draw**: 2D trail + impact flash (`world_map_front_mesh.rs`), flat drape in PixelWorld — no 3D missile.

## 2. Model

### 2.1 Flights (one domain, one writer)

`combat/ballistics` stays the **sole writer** of flights. A flight gains:
`pos3` (x, z, altitude m), `vel3`, `class` (catalog id), `faction`, `launcher`, `phase` (boost / midcourse / glide /
cruise / terminal), `signature` (RCS m², IR), `manoeuvre` state, `decoy` flag.
Kinematics run in **fixed sub-steps** inside the 1 s sim step (e.g. 20 × 50 ms), so a Mach 6 threat (~2 km/s) moves 100 m
per sub-step — fine enough for intercept geometry. Everything is on `SimStepClock` (deterministic; PH-1).
Other domains never edit flights: they push to **`FlightLaunchQueue`** (new flights) and **`FlightKillQueue`** (destroyed by
intercept, with debris) and the flight system applies both.

### 2.2 Threat catalog — `assets/configs/combat/missiles_v1.ron` (becomes the unified `air_vehicles_v1.ron` with drones + glide munitions — [`plan_drone_families_v1.md`](plan_drone_families_v1.md) DR-0)

| Class | Profile | Speed | Altitude | Manoeuvre | Notes |
|:---|:---|:---|:---|:---|:---|
| `cruise_subsonic` | cruise, terrain-following, waypoints | ~250 m/s | 30–100 m AGL | weave optional | low → hidden by terrain until close; easy to kill once seen |
| `cruise_supersonic` | cruise, sea-skim / terminal pop-up | ~800 m/s | 15–50 m | terminal S-turn | short warning time |
| `srbm_ballistic` | boost → arc (apogee ~ range/4) → terminal dive | Mach 3–6 terminal | to 50–100 km | none | predictable; needs ABM-class interceptor |
| `quasi_ballistic` | depressed arc + terminal pull-up / jink | Mach 5–6 | to 40 km | terminal manoeuvre | spoils predicted intercept points |
| `hypersonic_glide` | boost → glide at 30–40 km → dive | Mach 6–10 | 30–40 km | sustained lateral weave | outruns medium SAMs; few defences work |
| `rocket_artillery` / `shell` | ballistic arc (short) | 300–900 m/s | low arc | none | C-RAM / SHORAD target (later) |
| `drone_oneway` | slow cruise | 50–60 m/s | 50–500 m | loiter | cheap saturation (ties to drone plan) |

Each class: profile params, speeds per phase, range, apogee, manoeuvre (lateral g, period), RCS / IR signature, warhead id,
decoys released, cost. **Hybrid tuning (decision 12-01):** kinematics anchored on public numbers (speeds, apogees, radar
horizon, intercept geometry); pacing knobs — reaction time, salvo spacing, Pk multipliers, reload — are tuning multipliers
in `missiles_v1.ron` and the site configs so fights stay readable. Fidelity is only cut (sub-step count, LOS cache
granularity, simplified arcs) when the large-salvo stress runs in `dam_flood_ad` show frame cost.

**High apogee in v1 is a trajectory shape, not a separate flight regime:** SRBM / quasi-ballistic arcs reach 40–100 km and
come down fast (late detection is punished), but there is no exo-atmospheric state — no thruster-only guidance, no
midcourse decoy discrimination. That is the post-v1 upper tier (§8). Existing launches map to `cruise_subsonic` with today's speed so the DamFlood matrix stays stable.

### 2.3 Sensors

**Radar sites** (catalog buildings, need grid power): search range, update rate, elevation coverage, tracking channels.
Detection of a flight needs **all** of:
- range ≤ R₀ · (RCS / RCS_ref)^¼ · `sensor_range_mul(Radar)` · (1 − `ew_denial`);
- **radar horizon**: d ≤ 4.12 km · (√h_radar + √h_target) (h in m), plus a **terrain line-of-sight** check over the
  heightfield (ridges mask low cruise missiles — placement matters);
- within the elevation fan (ABM radars look high; SHORAD radars look low).
A detected flight becomes a **track** with quality rising over dwell (position / velocity error shrinking); quality
gates engagement. A sole-writer `AirTrackBook` per faction.

**Two radar roles** (the early-warning vs fire-control distinction):

| Role | Building | Range / fan | Track quality | Job |
|:---|:---|:---|:---|:---|
| **Early warning (EW)** | `radar_early_warning_v1` (stand-alone, tall mast, high ground pays) | long (≈ 2–4× fire control), wide elevation fan incl. high apogee | **capped** (coarse: position ± several hundred m, class estimate only) | detect early, estimate class / impact area, **cue** fire-control radars |
| **Fire control (FC)** | part of `shorad_site_v1` / `sam_site_medium_v1` / `abm_site_v1` (each site carries its own) | short, narrow sector, slews to a cue | engagement grade | only an FC track can be engaged |

A cued FC radar acquires faster (search sector narrowed by the EW track). Without EW cover an FC radar still works but
sees threats later — the v1 reason to build EW radars.

**Shared air picture (v1)**: one picture per faction; a site contributes tracks and receives cues only while it is
**powered** and **linked** — linked = on the power grid (`UtilityGraph`) or within a short radio range of another linked
site. An unpowered or cut-off site keeps only its own tracks. (Data links, EW jamming of links: AD-10.)

### 2.4 Interceptor sites and interceptors

| Site (catalog) | Interceptor | Envelope | vs | Channels | Magazine |
|:---|:---|:---|:---|:---|:---|
| `shorad_site_v1` (gun + short missile) | `sam_short` | 0.2–8 km, 0–5 km alt | cruise, drones, rockets | 2 | 8 + gun |
| `sam_site_medium_v1` (launchers + own radar) | `sam_medium` | 3–40 km, 0.1–20 km alt | cruise, aircraft, some SRBM terminal | 4 | 12 |
| `abm_site_v1` (terminal ABM, hit-to-kill) | `abm_terminal` | 15–40 km, 5–25 km alt | SRBM, quasi-ballistic, hypersonic terminal (low Pk) | 3 | 8 |
| *(post-v1, optional — AD-10)* `abm_upper_v1` | `abm_upper` | 50–200 km, 40–150 km alt | SRBM midcourse | 2 | 6 |

`abm_terminal` is the v1 answer to all fast / high threats (SRBM, quasi-ballistic, hypersonic terminal) inside its envelope.

Interceptor class fields: max speed, max lateral g, burn time, seeker (radar / IR), lethal radius (blast-frag vs
hit-to-kill), reaction time, base Pk table by target class, cost. Magazines reuse `MissilePackage` (new classes
`AbmTerminal`, …) and the existing TOE refill / truck resupply; **SAM classes stop being spent as strike sorties**.

### 2.5 Engagement and guidance

1. **Schedule** (per site, per sub-step): for each hostile track (`FactionRelationBook::hostile_pair`) predict the intercept
   point (forward-sim the track like `simulate_missile_impact`); engage if it is inside the envelope with enough time-to-go,
   a free channel and a round. Priority: time-to-impact × value of the defended asset under the predicted impact point.
   Doctrine: **shoot-look-shoot** if time allows, else **salvo of 2**.
2. **Launch**: push an interceptor flight to `FlightLaunchQueue` (it is a flight like any other: drawn, tracked, can miss).
3. **Guidance**: proportional navigation (N ≈ 3–4) with the interceptor's g limit and the track's error; a manoeuvring
   target forces acceleration demand above the limit → miss distance grows. A faster target than the interceptor can only
   be met head-on — geometry and placement decide.
4. **End game**: at closest approach, kill if miss distance ≤ lethal radius, then a **seeded** Pk roll (hash of flight ids +
   tick) for fuze / seeker failure and decoys. Kill → `FlightKillQueue` → **debris (decision 12-01: light-to-moderate)**: a
   reduced fragment `BlastIntent` under the kill point (a fraction of the intact warhead — nicks buildings, utilities and
   fields, never a full detonation); fall-out spread grows with kill altitude; a kill already in terminal dive lands closer
   to the aim point. Intercepting directly over the dam, bridge or town therefore still costs something — siting forward /
   up-valley is rewarded. Miss → interceptor self-destructs; the
   scheduler may re-engage.
5. **Saturation**: channels and magazines are real limits — a big salvo leaks.

### 2.6 Placement (why "placed correctly" matters, by construction)

- Radars on high ground see further (horizon) and over ridges (LOS); in a valley they are blind to low cruise missiles.
- Interceptors placed **forward** of the defended asset get crossing / head-on shots with time-to-go; placed **behind** it
  they chase a faster target and lose.
- ABM sites must be within their envelope of the **predicted terminal path**, not just near the target.
- The build tool shows coverage while placing (radar horizon map, envelope ring, masked sectors) — preview only, never
  mutates the sim.

## 3. Slices

| Id | Slice | Size | Deps | Accept |
|:---|:---|:---|:---|:---|
| **AD-0** | **3D flights**: altitude + velocity + class / faction / launcher on flights; fixed sub-steps; profile kinematics (cruise, ballistic arc, glide, terminal dive); `FlightLaunchQueue` / `FlightKillQueue` (sole writer applies); rename the m/step field; today's launches map to `cruise_subsonic` at today's speed | M | PH-1 helpful | **DONE** 12-02 — unit tests per profile; DF launches still cruise_subsonic @ 180/128 m/step |
| **AD-1** | **Threat catalog + attacker** (scripted waves stay for repeatable A/B tests): `missiles_v1.ron`; scenario `LaunchSalvo { faction, origin, class, count, interval_s, target }`; enemy TEL for faction 1; scenario **`dam_flood_ad.scenario.ron`** (copy of DF with an attacker across the valley and no defence) + dump counters (launched / detected / engaged / intercepted / leaked by class) | M | AD-0 | the AD scenario runs; every class reaches the dam; counters in the dump; DF scenario untouched |
| **AD-2** | **Radar sites + tracks**: `radar_early_warning_v1` catalog building (power-fed) + fire-control radars carried by the interceptor sites; cueing; powered + linked shared picture; detection = range × RCS × weather × EW, radar horizon, terrain LOS; `AirTrackBook` with quality | M | AD-1 | **DONE** 12-02 — horizon/RCS detect + quality; terrain LOS residual |
| **AD-3** | **Interceptor sites + magazines**: `shorad_site_v1`, `sam_site_medium_v1`, `abm_site_v1` catalog rows through the funnel; AD platform role (like `FireCapable`); interceptor classes in `MissilePackage`; stop spending SAMs as strike sorties; truck resupply via TOE refill | M | AD-2 | **DONE** 12-02 — sites + magazines + AbmTerminal TOE; SAMs not strike |
| **AD-4** | **Engagement + guidance + end game**: scheduler, interceptor flights with PN + g limit, closest-approach kill, seeded Pk, debris, shoot-look-shoot / salvo, channels | L | AD-3 | **DONE** 12-02 — PN + Pk + channels; debris residual |
| **AD-1b** | **Minimal salvo-planning AI** (decision 12-01: AI from early, not only AD-10): the attacking faction picks targets (dam, powerhouse, bridge, town terrace) by value, and builds staggered / mixed salvos (cruise + decoys to soak channels, then faster / higher threats) from its magazine; deterministic per seed; scenario flag scripted vs AI | M | AD-1 (fuller with AD-5) | **DONE** 12-02 — `AirAttackPlanner` / `plan_ai_salvo_wave` |
| **AD-5** | **Hard threats**: terminal manoeuvre, sustained weave, hypersonic glide, decoys; ABM terminal vs SRBM / quasi-ballistic | M | AD-4 | **DONE** 12-02 core flags + Pk table; bands → AD-9 |
| **AD-6** | **Presentation**: missiles and interceptors as 3D bodies / trails **with altitude** in PixelWorld; boost plumes; intercept flash + debris; coverage domes; 2D map tracks; event log "intercepted / leaked" with click-to-pan | M | AD-4 | **DONE** 12-02 — 2D map typed trails/coverage/intercept flash + combat log; PixelWorld 3D bodies / click-to-pan residual |
| **AD-7** | **Placement preview**: radar horizon / masked-sector shading and envelope rings while placing a radar or interceptor site | M | AD-2 | **DONE** 12-02 — ghost coverage rings + horizon clamp by mast/tile proxy; masked-sector shading residual |
| **AD-8** | **Site card + controls**: tracks, engagements, magazine, channels, coverage; weapons hold / free; priority asset pick (the dam) | S–M | AD-4 | **DONE** 12-02 — facility-card AD section + hold/free via command queue + leak/skip log; priority-asset picker residual |
| **AD-11** | **Air defence UI on existing surfaces** (design §10): (a) top-strip **AIR pill** + off-screen threat pills; (b) world **lenses** (coverage at an altitude band, arcs + predicted intercepts + debris circles) in PixelWorld and the 2D map via the overlay tray; (c) bottom-tray **Air tab** (tracks table, sites strip, altitude band, leak reasons, elevation profile of the selected track); (d) **minimap air layer** (EW cones, fire-control rings, tracks, defended assets) | M | (a, d) AD-2; (b, c) AD-4 | **DONE** 12-02 — AIR pill + Air tab + `AirPictureSnapshot` + lens flags + minimap air markers; PixelWorld coverage paint / off-screen edge pills residual with AD-6/7 |
| **AD-12** | *(post-v1, with AD-10)* **Theatre air console**: floating window (Fire Control chrome) — wide-area scope beyond the minimap, launch corridors, multi-battery doctrine, auto-cue rules | M | AD-10 | only if theatre-scale maps make the minimap + Air tab too small |
| **AD-9** | **Scoring**: matrix rows for the AD scenario (intercept rate by class, leak count at the dam, rounds per kill), 3-seed bands | S | AD-5 | **DONE** 12-02 — `scoring.rs` + fidelity AD series + matrix `ad.*` rows + `ad_bands_v1.json`; 3-seed good/bad playcheck capture residual |
| **AD-10** | *(later)* faction AI: enemy plans salvos (mixes classes to saturate), player-side AI builds AD around high-value sites; EW jamming of radars; upper-tier ABM; C-RAM vs shells | L | AD-9, relations R3 | — |

Order: AD-0 → AD-1 (baseline: everything leaks) → AD-1b → AD-2 → AD-3 → AD-4 → AD-5 → AD-9; AD-6 / AD-7 / AD-8 / AD-11 in
parallel with AD-2+ (AD-11 coverage part needs only AD-2). Large-salvo stress runs on `dam_flood_ad` gate any fidelity cut.

## 4. DamFlood as the test bed (`dam_flood_ad.scenario.ron`)

- Separate scenario so the DF benchmark matrix (S0–S8, DF-10 baseline) never moves.
- Attacker: faction 1 TEL group beyond the north ridge (outside the valley), Contest with the player.
- Defended asset: the hydro dam (and its powerhouse), the paved bridge, the town terrace.
- Scripted waves: (1) 4 × subsonic cruise along the valley floor (terrain-masked), (2) 2 × SRBM, (3) 2 × quasi-ballistic,
  (4) 2 × hypersonic glide, (5) a saturation wave of 8 cruise + 2 SRBM together.
- Two placements per run family: **good** (radar on the abutment hill, SAM forward up-valley, ABM by the dam) and **bad**
  (radar in the valley floor, SAM behind the dam) — the difference is the acceptance.

## 5. Expected outcome bands (starting targets, tuned in AD-9)

| Threat | Good placement | Bad placement |
|:---|:---|:---|
| Subsonic cruise vs medium SAM + SHORAD | 75–95 % killed | 20–50 % (detected too late) |
| SRBM vs terminal ABM (salvo of 2) | 60–85 % | 10–40 % |
| Quasi-ballistic vs terminal ABM | 30–60 % | < 25 % |
| Hypersonic glide vs anything in v1 | 0–25 % | ~0 % |
| Saturation wave | leaks ≥ 1 by design | most leak |

Never 100 %: seeded end-game Pk, decoys, channels and magazines.

## 6. Rules that apply

- One writer per domain: flights (ballistics), tracks (sensors), engagements (air-defence), damage (construction blast funnel).
  Cross-domain writes go through queues (`FlightLaunchQueue`, `FlightKillQueue`, `BlastIntentQueue`).
- Narrow systems (≤ 8 params); a shared guidance / prediction kernel, not a clone per interceptor class.
- Deterministic: `SimStepClock` sub-steps, seeded rolls; counts in the dump, verdicts in `tools/sim_review/`.
- Buildings only through the construction funnel; the placement preview never mutates the sim.

## 7. Performance

Flights: hundreds at once on big maps → sub-steps only for flights in flight (none idle); sensor checks via a spatial grid
(PH-2) instead of every radar × every flight; terrain LOS cached per (radar, coarse cell) and invalidated by
`GroundDeltaJournal`. Interceptor guidance is O(engagements).

## 8. Parked

| Item | Why / trigger |
|:---|:---|
| Aircraft (manned) as air targets | needs an air-ops body model (drone plan) |
| Exo-atmospheric midcourse (upper-tier ABM `abm_upper_v1`): thruster / divert guidance above ~80–100 km, decoy and booster discrimination, wide high-altitude debris footprints | post-v1 (AD-10); only with multi-hundred-km scenarios, early-warning / OTH cueing and a payoff for intercepting early; data-driven and per scenario / tech tier so DamFlood-scale maps stay fast |
| Cooperative engagement / data links / EW deep model | AD-10 + EW plan |

## 9. Operator decisions (2026-12-01)

1. **Realism vs fun**: hybrid — public numbers anchor kinematics, radar horizon, terrain masking and intercept geometry;
   reaction / salvo spacing / Pk / reload are tuning multipliers; fidelity cuts only when large-salvo stress runs need them.
2. **Attacker**: both — scripted waves (`LaunchSalvo`, AD-1) for repeatable tests and set pieces, plus a minimal AI salvo
   planner early (AD-1b) that mixes threat profiles to stress channels and magazines.
3. **Upper tier**: terminal ABM (`abm_terminal`) is core v1; exo-atmospheric upper tier is optional post-v1 (AD-10 / §8).
   High apogee in v1 is a trajectory shape only.
4. **Debris**: on, light-to-moderate, reduced fragment blast under the kill point; siting forward of defended assets pays.
5. **Added**: sensor coverage + long-range track UI (AD-11, design §10); early-warning vs fire-control radar roles and the
   powered + linked shared picture (§2.3).
6. **Apogee in v1**: a trajectory curve, not a separate exo-atmospheric state (§2.2).

## 10. UI — where air defence lives in the play UI (decided against the real game, 2026-12-01)

Three layouts were proposed (a tabbed tactical drawer, a pop-out strategic console with an elevation profile, a minimal HUD
pill + world lenses). The game already has the surfaces most of them need, so v1 **puts each piece on the surface that
already does that job** rather than adding a new drawer or window. Existing surfaces (DamFlood play review):

| Surface (today) | What it already does | Air defence use |
|:---|:---|:---|
| Top ops strip pills (`FIRE`, `ALERTS`, `WX`, `PWR`, `MAP`) | always-visible status, click opens the matching window | **AIR pill**: `inbound N · tracks N · ready interceptors N`; red pulse while a threat is inbound; click → Air tab + lens on (from option 3) |
| Bottom tray tabs (`Alerts`, `Events`, `Intel`, `Logistics`, `Build`) | the docked inspector | **Air tab** — the tactical drawer (option 1) without a new dock: tracks table (id, class estimate, alt / speed, ETA, assigned site, track quality; click → pan / lock camera, show predicted path + impact / debris area), sites strip (power, channels `3/4`, magazine, hold / free), altitude band picker (50 m · 500 m · 5 km · 30 km+), **leak reasons** (`masked`, `out of fan`, `out of envelope`, `channels full`, `no rounds`, `kinematic miss`, `fuze / Pk`), and a **small elevation profile** of the selected track (terrain ridge cut, radar fan, the arc, the interceptor climb) |
| Overlay tray / map layers | toggled world overlays (ecology, zones…) | **Lenses** (option 3), drawn in world space in PixelWorld and on the 2D map: *Coverage* (radar cones + terrain-masked shadow at the picked band, fire-control envelopes) and *Arcs* (trajectory phases coloured boost / midcourse / terminal, predicted intercept marks, debris circles) |
| Minimap (now with markers + camera rotation) | wide-area picture | **Air layer** replaces option 2's wide scope in v1: EW cones, fire-control rings, live tracks, defended assets, launch-side arrows |
| Site info card (facility card; the dam already has an ops section) | per-site detail + controls | **AD section** (AD-8): channels, magazine, coverage, hold / free, priority asset |
| Events tab / event log | what happened | "intercepted / leaked over X" with the reason; click → pan |
| Fire Control window | offensive packages (floating, drag / resize) | stays offensive; the post-v1 theatre console (AD-12) would reuse its window chrome |
| Placement ghost (build tool) | preview only | AD-7 coverage preview while placing (same lens renderer) |

Why the elevation profile is in v1 (not left with option 2's console): the DamFlood lesson is exactly *"the cruise missile
came down the valley behind the ridge"* — a side cut makes that obvious in one look, and the data (field heights along the
path, radar fan, track altitude) is cheap. The full console (wide scope + doctrine + auto-cue) waits for theatre maps (AD-12).

Off-screen threat pills: small edge-of-screen arrows for inbound tracks outside the view (class, seconds to impact, engaged
or not); click → pan.

Sub-panel data (published by the air-defence domain as one read-only snapshot, `AirPictureSnapshot`; UI never writes back):

| Block | Fields |
|:---|:---|
| per track | id, faction, class estimate + confidence, pos3, vel3, phase, track quality 0–1, source (EW / FC / both), cued-by, predicted impact point + time, predicted intercept point + time, assigned site, interceptors in flight, state (`detected` · `cued` · `tracked` · `engaged` · `killed` · `leaked`), leak reason |
| per site | id, kind, role (EW / FC + launcher), powered, linked, channels used / max, magazine by class, hold / free, priority asset, coverage revision |
| coverage | per altitude band: a coarse visibility grid (cell ≈ 4 tiles, bit per site) rebuilt on site / ground changes (`GroundDeltaJournal`), not per frame |
| summary | inbound, tracked, engaged, killed, leaked (this wave / session), ready interceptors by class |

Play-UI rule: the Air tab, AIR pill, lenses and minimap layer are player panels (AGENTS "Play UI only"); no debug toggles.

## 11. System map (code as of 2026-12-02)

### 11.1 Legend

| Symbol | Meaning |
|:---|:---|
| ✅ | shipped (slice DONE) |
| 🟡 | shipped with a residual (named next to it) |
| ⬜ | open, not started |
| 💤 | parked / post-v1 |
| ⛔ | a **leak reason** — why a threat got through (player sees it in the Air tab / site card / event log) |
| ⚠️ | known gap / risk in the current code |
| ▶ | data flows this way |
| ⇉ | request queue (another domain asks; the owner applies) |
| 🔒 | sole writer of that data |
| 🎲 | seeded roll (deterministic per ids + step) |

### 11.2 End-to-end flow

```text
 ATTACK SIDE                          FLIGHT DOMAIN 🔒 combat/ballistics.rs
 ───────────                          ─────────────────────────────────────
 ✅ Scripted waves                     ┌──────────────────────────────────────────────┐
    LaunchSalvo{faction, origin,       │ BallisticFlightBook  (🔒 only writer)          │
    class, count, interval, target}    │  BallisticFlight: id · pos3 (x,z,alt) · vel3  │
    (dam_flood_ad.scenario.ron)        │   class (FlightClass) · faction · launcher    │
           │                           │   phase (boost/mid/glide/cruise/terminal)     │
 ✅ AI salvo planner (AD-1b)           │   kind: Missile | Shell | Interceptor(kind)   │
    AirAttackPlanner                   │  fixed sub-steps inside the 1 s sim step      │
    mode Scripted | Ai                 │  profiles: cruise · ballistic arc · glide ·   │
    plan_ai_salvo_wave(seed, wave)     │   terminal dive · weave (AD-5) · decoy flag   │
    targets: dam · powerhouse ·        └───────▲──────────────▲─────────────┬─────────┘
    bridge · town (by value)                   │              │             │ pos3 / vel3 each sub-step
                                               │              │             │ (signature: RCS / IR; apogee)
           │                                   │ ⇉ apply      │ ⇉ apply     ▼
           ▼                                   │              │       ┌──────────────────────────┐
   ⇉ FlightLaunchQueue ───────────────────────┘              │       │ SENSORS  tracks.rs        │
     (threat launches)                                        │       │ RadarSite (sites.rs)      │
                                                              │       │  RadarKind::EarlyWarning  │
 THREAT CATALOG ✅ assets/configs/combat/missiles_v1.ron       │       │  RadarKind::FireControl   │
   cruise_subsonic   250 m/s  low   rcs 0.3                   │       │ detect if ALL hold:       │
   cruise_supersonic 800 m/s  low   rcs 0.4                   │       │  range ≤ R0·(RCS/1)^¼     │
   srbm_ballistic   1500 m/s  arc   rcs 0.8                   │       │   × weather × (1 − EW)    │
   quasi_ballistic   arc + terminal jink                      │       │  radar horizon            │
   hypersonic_glide  glide 30–40 km + weave                   │       │   4.12 km·(√h_r + √h_t)   │
   drone_oneway      slow, low                                │       │  ⚠️ terrain LOS: approx   │
   rocket_artillery  short arc                                │       │   (ridge mask w/o full    │
   (→ unified air_vehicles_v1.ron in drone plan DR-0)         │       │    heightfield ray)       │
                                                              │       └────────────┬─────────────┘
                                                              │                    ▼
                                                              │       ┌──────────────────────────┐
                                                              │       │ AirTrackBook 🔒 (per faction)│
                                                              │       │  AirTrack: flight id ·    │
                                                              │       │   est. class · quality    │
                                                              │       │  TrackQuality::Coarse (EW)│
                                                              │       │  TrackQuality::Engage (FC)│
                                                              │       │  lifecycle: Detected ▶    │
                                                              │       │   Cued ▶ Tracked ▶ Engaged│
                                                              │       └────────────┬─────────────┘
                                                              │                    ▼
 DEFENCE SIDE  combat/air_defense/                            │       ┌──────────────────────────────────────┐
 ─────────────────────────────────                            │       │ ENGAGEMENT  engagement.rs             │
 ✅ InterceptorSite (sites.rs)                                 │       │ EngagementBook 🔒 / ActiveEngagement   │
    shorad_site_v1     SamShort                               │       │ per site, per sub-step:               │
    sam_site_medium_v1 SamMedium                              │       │  1 hostile? (FactionRelationBook)     │
    abm_site_v1        AbmTerminal                            │       │  2 track quality = Engage? ── no ─▶ wait / ⛔
    each: FC radar · channels · envelope ─────────────────────┼──────▶│  3 predict_intercept_point()          │
    SiteMagazine (TOE refill by truck)                        │       │  4 in envelope? ───── no ─▶ ⛔ OutOfEnvelope
    built through the construction funnel                     │       │  5 free channel? ──── no ─▶ ⛔ ChannelsFull
 ✅ AirDefenseSiteCommandQueue ⇉                               │       │  6 round in magazine? no ─▶ ⛔ NoRounds
    SetWeaponsHold · ToggleWeaponsHold ·                      │       │  7 weapons free? ──── no ─▶ ⛔ WeaponsHold
    SetPriorityAsset (🟡 picker UI residual)                  │       │  8 launch interceptor ─────────────┐  │
                                                              │       └────────────────────────────────────┼──┘
                                                              │                                            │
                                ⇉ FlightLaunchQueue (interceptor) ◀────────────────────────────────────────┘
                                ⇉ FlightGuideQueue  (PN aim each sub-step: proportional_nav_aim, g-limit)
                                                              │
                                                              ▼
                              ┌────────────────────────────────────────────────────────┐
                              │ END GAME  (closest approach)                            │
                              │  miss = closest_approach_miss_m()                       │
                              │  miss > lethal radius ─────────────▶ ⛔ KinematicMiss   │
                              │  🎲 seeded_pk_roll(interceptor, threat, step) fails ─▶ ⛔ FuzePk
                              │  else KILL ──▶ ⇉ FlightKillQueue{reason: Intercept} ────┼──▶ ballistics removes flight
                              │             └─▶ debris fragment BlastIntent  🟡 residual│
                              │  missed / no re-engage in time ─▶ threat continues      │
                              └────────────────────────────────────────────────────────┘
                                                              │ threat reaches target
                                                              ▼
                              ⛔ ImpactLeak ──▶ BlastIntentQueue ──▶ construction/blast.rs 🔒 (damage funnel)
                                                 dam columns · powerhouse · sites · craters

 DIAGNOSIS  leak_log.rs                         PICTURE  picture.rs                     SCORING  scoring.rs
 ✅ diagnose_unengaged_tracks_system             ✅ publish_air_picture_system           ✅ AirDefenseCounters
    AirLeakEventLog: AirLeakEvent{reason,        AirPictureSnapshot (read-only)          kill rate by class
    track, site, time}                            ├ tracks: AirPictureTrackRow            rounds per kill
    ⛔ NoSite (no site covers the track)          ├ sites:  AirPictureSiteRow             placement Good | Bad
             │                                    ├ summary: inbound/tracked/engaged/     kill_rate_band()
             │                                    │          killed/leaked/ready          ▶ sim_run_dump ad.*
             │                                    └ band: Low50·Mid500·High5k·Strat30k    ▶ matrix ad.* rows
             ▼                                              │                             ▶ ad_bands_v1.json
 PLAYER UI (reads snapshot + log only — never writes sim)  ▼                             🟡 3-seed good/bad capture
 ✅ AIR pill (top strip): inbound · tracks · ready         ✅ minimap air markers
 ✅ Air tray tab: tracks table · sites strip · leak reasons · altitude band
 ✅ site card AD section: channels · magazine · hold/free · leak log
 ✅ 2D map: typed trails + altitude stroke · intercept flash · coverage rings · combat log
 🟡 PixelWorld 3D bodies / coverage paint / off-screen pills / click-to-pan (AD-6 / AD-11 residual)
 ⬜ AD-7 placement preview (radar horizon + envelope while placing)
```

### 11.3 Info types (who owns what)

| Type | Kind | Writer 🔒 | Read by | File |
|:---|:---|:---|:---|:---|
| `BallisticFlightBook` / `BallisticFlight` (id, pos3, vel3, class, faction_slot, launcher_id, phase, signature, apogee, interceptor, is_decoy) | resource / row | ballistics | sensors, engagement, picture, present | `combat/ballistics.rs` |
| `FlightLaunchQueue` | request queue ⇉ | planner, scenario, engagement push | ballistics drains | `combat/ballistics.rs` |
| `FlightGuideQueue` | request queue ⇉ | engagement (PN aim) | ballistics drains | `combat/ballistics.rs` |
| `FlightKillQueue` (`FlightKillReason`: Intercept · SelfDestruct · Cancelled) | request queue ⇉ | engagement | ballistics drains | `combat/ballistics.rs` |
| `missiles_v1.ron` → `FlightClass` (threat classes) | config + enum | data | ballistics, planner, scoring | `assets/configs/combat/`, `combat/missile_catalog.rs` |
| `AirAttackPlanner` (`AirAttackMode` Scripted · Ai) | resource | planner | — | `air_defense/planner.rs` |
| `RadarSite` (`RadarKind` EarlyWarning · FireControl) | component | site bootstrap | sensors, picture | `air_defense/sites.rs` |
| `InterceptorSite` + `SiteMagazine` | component | site bootstrap / TOE refill | engagement, picture | `air_defense/sites.rs` |
| `AirDefenseSiteCommandQueue` | request queue ⇉ | UI (site card) | sites drain | `air_defense/sites.rs` |
| `AirTrackBook` / `AirTrack` (`TrackQuality` Coarse · Engage) | resource | sensors | engagement, picture, leak log | `air_defense/tracks.rs` |
| `EngagementBook` / `ActiveEngagement` | resource | engagement | picture, scoring | `air_defense/engagement.rs` |
| `AirLeakEventLog` (`AirLeakReason`) | resource | leak diagnosis | Air tab, site card, event log | `air_defense/leak_log.rs` |
| `AirPictureSnapshot` | resource (read-only snapshot) | picture | all UI | `air_defense/picture.rs` |
| `AirDefenseCounters` | resource | engagement / ballistics | scoring, dump | `combat/missile_catalog.rs` |
| `BlastIntentQueue` | request queue ⇉ | ballistics (impact), engagement (debris 🟡) | construction blast funnel | `construction/blast.rs` |

### 11.4 Leak reasons ⛔ (`AirLeakReason`)

| Reason | What happened | Player fix |
|:---|:---|:---|
| ⛔ `NoSite` | no interceptor site covers the track's path | build a site under the threat corridor |
| ⛔ `OutOfEnvelope` | predicted intercept outside range / altitude envelope | move the site forward / pick a site class that reaches that altitude (ABM for high arcs) |
| ⛔ `ChannelsFull` | every fire channel busy (saturation) | more sites / channels; EW radar so cueing starts earlier |
| ⛔ `NoRounds` | magazine empty | resupply route (trucks), larger magazine site |
| ⛔ `WeaponsHold` | site set to hold | set weapons free on the site card |
| ⛔ `KinematicMiss` | interceptor could not turn / catch it (weave, hypersonic, tail chase) | site placed head-on to the threat path, faster interceptor class |
| ⛔ `FuzePk` | 🎲 end-game roll failed (seeker / fuze / decoy) | salvo of 2 or shoot-look-shoot (needs time-to-go) |
| ⛔ `ImpactLeak` | threat reached its target | any of the above |

### 11.5 Slice status

| Slice | | Notes |
|:---|:---|:---|
| AD-0 3D flights, sub-steps, queues | ✅ | DF launches still `cruise_subsonic` at legacy 180 / 128 m/step |
| AD-1 catalog, `LaunchSalvo`, `dam_flood_ad` | ✅ | |
| AD-1b AI salvo planner | ✅ | |
| AD-2 radars + tracks | 🟡 | terrain LOS approximate |
| AD-3 sites + magazines | ✅ | SAMs no longer spent as strike sorties |
| AD-4 engagement, PN, Pk, channels | 🟡 | intercept debris |
| AD-5 hard threats | ✅ | weave, decoy flag, class Pk table |
| AD-6 presentation | 🟡 | 2D done; PixelWorld 3D bodies, click-to-pan |
| AD-7 placement preview | ⬜ | radar horizon + envelope while placing |
| AD-8 site card | 🟡 | priority-asset picker |
| AD-9 scoring | 🟡 | 3-seed good / bad playcheck capture |
| AD-11 Air UI | 🟡 | PixelWorld coverage paint, off-screen pills |
| AD-10 AI defence building, EW jamming, upper-tier ABM | 💤 | post-v1 |
| AD-12 theatre air console | 💤 | post-v1 |

### 11.6 Known gaps ⚠️

1. **Terrain line of sight** is approximated; low cruise missiles masked by real ridges (DamFlood's lesson) need a heightfield ray (cache per radar × coarse cell, invalidated by `GroundDeltaJournal`).
2. **Intercept debris** (decision 12-01: light-to-moderate fragment blast under the kill point) is not applied yet.
3. **3D view** has no missile / interceptor bodies yet — the 2D map carries the read.
4. **Drones** are still counts, not flights (drone plan DR-1), so radars cannot see them.
