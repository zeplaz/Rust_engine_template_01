# PLAN-FACTION-RELATIONS-v1 — fuzzy political web instead of Ally / Enemy / Neutral

| Field | Value |
|:---|:---|
| **Id** | **PLAN-FACTION-RELATIONS-v1** |
| **Status** | **R0 ADOPTED** 2026-11-30 · R1–R5 OPEN |
| **Replaces** | `FactionStanceBook` + `FactionPairStance` (`strategic/settlement/faction_step.rs`), `hostility_from_stances` and the `Hostility::legacy_pair` "slots 0/1 at war" fallback (`combat/front.rs`) |
| **Owners** | `@planner` (this doc) → `@coder` (sim, gates) → `@designer` (diplomacy card, overlays) |
| **Sequence** | [`plan_program_sequence_v1.md`](plan_program_sequence_v1.md): **R0 = #33 in W3** (after placement #10, before growth #9 and save #8's faction slice) · **R1–R5 = #33b–d in W5** |

## 0. Problem

Today a pair of factions is Ally, Enemy or Neutral, nothing writes the book in play, and combat falls back to "slot 0 and slot 1
are at war". Real politics is not one switch:

- A supplies C with chips and trucks while C fights B, yet A and B are not at war.
- A trades fuel with B but embargoes munitions and electronics.
- A lets B's convoys cross its land but not its airspace.
- A tolerates B's patrols near the border until they go too deep, or until B's drones cross A's airspace too many times; then A protests, then shoots down drones, then strikes.

## 1. Model — one directed relation per ordered pair (A → B)

A relation is how **A treats B**. A → B and B → A differ (asymmetric by design). Each relation has independent channels:

| Channel | What it holds | Example |
|:---|:---|:---|
| **Engagement posture** | what A's forces may do to B's: `Ignore` · `Shadow` (track, no fire) · `Warn` · `ReturnFire` · `DefendZone` (fire inside A's declared zones) · `Contest` (fight on fronts) · `TotalWar` — plus **target limits** (no strikes on towns / power / dams / civil logistics) | A → B = `DefendZone`, no strikes on towns |
| **Red lines** | rules A has declared about B, each with a trigger, a tolerance, a decaying counter and a response ladder | "B ground forces > 6 tiles into ally C's land", "B air sorties over A > 3 per 24 h", "B strikes a protected class" |
| **Transfer permissions** | per **transfer class**: `Allow` · `Licensed { quota, price_mul }` · `Embargo`, for A → B sales/shipments | civilian bulk Allow, fuel Licensed, chips Embargo, munitions Embargo |
| **Access rights** | B's convoy transit over A's land, overflight of A's airspace, basing, port use; each Allow / Licensed / Deny | transit Allow, overflight Deny |
| **Mood scalars** | `tension` 0..1, `trust` 0..1, `dependency` 0..1 (how much A relies on B's goods) — fuzzy state the ladders and AI read | tension 0.42 after two airspace incidents |

**Transfer classes** (data, mapped from cargo tags in `CargoKindRegistry`): civilian bulk · food · fuel · construction materials ·
electronics/chips · dual-use machinery · military non-lethal (trucks, comms, armour plate, medical) · munitions · heavy weapons /
missiles · personnel. A cargo kind carries one class tag; scenarios can add classes.

**Blocs** (optional): a named group that proposes default channels for its members ("Northern Pact: mutual DefendZone, no
munitions to outsiders"). Members can deviate; the bloc is a template, not a second authority.

**Third-party rules** fall out of red lines, not special cases: B can hold a red line "anyone supplying munitions to my enemy C
beyond X t/week" with response "seize their convoys in my zone"; A then decides whether to keep shipping.

**Alliance levels, payment, gifts and loans:** proposed 2026-12-22 in [trade and deals](plan_trade_deals_v1.md). Levels fill in the channels above.

## 2. Red lines and escalation

```
event (from owning domain) ──► counter += weight ──► decay per sim hour
counter ≥ warn      → Protest   (event log + tension ↑)
counter ≥ act       → posture step up (e.g. Warn → ReturnFire, or revoke overflight / transit / a transfer class)
counter ≥ retaliate → limited response (shoot down intruders, seize convoys, one proportional strike)
counter ≥ break     → posture Contest / TotalWar; transfers Embargo
quiet period        → step back down one rung (de-escalation is automatic but slow)
```

Thresholds, weights and decay are RON per red-line template, with deterministic noise from the faction seed so two factions with
the same template still differ a little (fuzzy, reproducible). Events: incursion depth, airspace violation, strike on an asset
class, convoy attacked/seized, casualties caused, aid delivered (lowers tension), trade volume (raises dependency).

## 3. Authority and surfaces (AGENTS rules)

- **One writer:** a new `relations` domain owns `FactionRelationBook` (all pairs, all channels, counters, mood). Nothing else writes it.
- **In:** owning domains emit `RelationEvent` messages (combat, air ops, logistics, fire missions, settlement); AI and the player send `RelationChangeRequest` (set a channel, declare/drop a red line, propose a bloc). The relations domain drains both.
- **Out — small read surfaces, each published by its own narrow system:**

| Surface | Read by | Replaces |
|:---|:---|:---|
| `Hostility` (pairs at `Contest`+) | fronts, `resolve`, `relax`, `frontline` | `hostility_from_stances`, `legacy_pair` |
| `EngagementRules` lookup: may A fire on B's unit of kind K at tile T? | fire missions, air defence, formations, drones | implicit "enemy = slot 1" |
| `TransferGate`: may class C move A → B? quota left? price mul? | logistics orders + solver, trade | nothing (everything allowed) |
| `AccessGate`: may B's convoy / sortie cross A's land / air at T? | logistics routing, air ops, town entry | foreign-faction check in `town_allows_entry` (town policy stays, it asks the gate for foreigners) |
| `RelationView` (posture, red lines with counter %, mood) | AI perception, diplomacy card, event log, minimap | — |

## 4. Phases

| Phase | Scope | Accept |
|:---|:---|:---|
| **R0 model + seed + save** | `FactionRelationBook`, RON templates, faction start config + scenario file seed the web; save/load; `Hostility` derived from it; delete `FactionStanceBook`, `hostility_from_stances`, `legacy_pair` | **ADOPTED** 11-30 — 3-faction web + overlay round-trip tests green; callers on fronts/relax/resolve/growth |
| **R1 transfer + access gates** | cargo transfer-class tags; logistics refuses / licenses / prices shipments by class; convoy routing honours land transit; quota counters | test: A ships trucks to C, refuses munitions; B's convoy reroutes around A when transit is Deny |
| **R2 events + red lines** | `RelationEvent` from combat, air ops, logistics; counters, decay, ladder; protests in the player event log | test: 4 airspace violations in a day → Protest → overflight revoked → shoot-down posture; quiet week steps back |
| **R3 engagement rules** | fire missions, air defence, formations, drones ask `EngagementRules` (posture + target limits + zone) | test: `DefendZone` fires only inside the zone; "no strikes on towns" blocks a town target |
| **R4 AI diplomacy** | AI perceives `RelationView`, sets channels, declares red lines, escalates or backs down by doctrine (`ai/faction/decide.rs`) | dam/sandbox playcheck: an AI faction supplies one side without joining the war; dump section `relations` |
| **R5 player diplomacy** | play-UI card per faction (posture, red lines with counters, transfer matrix toggles, access toggles); minimap layer for zones / airspace / red-line limits | operator eye check |

## 4a. Couplings with other open work

| Other item | How it connects |
|:---|:---|
| DamFlood promote P3 (`ScenarioMapV1`) | the map section carries the relation seed next to `faction_start`; R0 reads it |
| Town growth (#9, `plan_town_growth_v1.md`) | "help ally / defend" reads `RelationView` instead of `FactionStanceBook`; answers that plan's open question |
| Save/Load (#8) | R0 adds a relations save overlay; #8's faction slice includes it |
| Recon / FoW (#12) | R2 airspace + incursion events need the recon/visibility field to know a violation happened |
| Transformer strikes (#14), fire missions | R3 target limits ("no strikes on power / towns / dams") gate them |
| Blocked-haul UI (#18) | R1 embargo / transit denial is a new block reason to show |

## 5. Open questions

1. Opinion / population: does home-front opinion push posture (war weariness)? Proposed: later, as one more mood scalar.
2. Covert supply / deniability (shipments through a third party): later; needs logistics provenance.
3. How many slots carry full relations — all 16, or only active factions (sparse map)? Proposed: sparse, default template for unknown pairs.
4. Does a player declare red lines explicitly, or do they come from doctrine presets the player picks? Proposed: presets first, editing later.
