# PLAN-SLICE-C-SENSORY-v1 — audio · sprite ASM · ballistics/blast

| Field | Value |
|:---|:---|
| **Id** | PLAN-SLICE-C-SENSORY-v1 |
| **Parent** | [`plan_ref_books_upgrade_use_v1.md`](plan_ref_books_upgrade_use_v1.md) Ranking **C** / Slice C |
| **Status** | **CHARTER + SCAFFOLD** (2026-11-14) |
| **Cites** | gea_v2_e4 p442–522 (audio) · p253/p314 (anim/ASM) · p423/p440 (physics) |

## Authority

| Resource / surface | Sole writer | Layer | Must not |
|:---|:---|:---|:---|
| `SimAttentionFrame` | `build_sim_attention_frame` (`AttentionSet::Build`) | Sim | Dual writers; UI mut |
| `AudioMixFrame` | `build_audio_mix_frame` (`AudioMixSet::Build`) | Presentation | Write sim / MissionBook |
| `AudioOneShotQueue` | UI / combat **emitters** enqueue; mix drains | Ingress → mix | Direct `bevy_audio` from sim systems |
| `VisualActionState` | Presentation systems only | View/Presentation | Sim tick owning phase |
| Ballistic / blast truth | Combat / construction execute (TBD named systems) | Sim | Rapier world for every truck |

## C1 Audio event classes

| Class | Examples | Drive |
|:---|:---|:---|
| UI | click, confirm, deny | `AudioOneShotQueue::push_ui` |
| Ambient | rain, wind | weather aggregate in mix builder |
| Spatial continuum | near-field when zoomed (truck/plant later) | listener zoom × attention |
| Combat one-shot | shot, explosion, missile launch | `push_combat` from resolve dumps |
| Warning | launch warning, weather alert | `push_warning` → HUD + mix |

**Next code:** bind `bevy_audio` playback to `AudioMixFrame.requests`; MCP/SFX asset catalog; wire missile sortie dump → `MissileLaunch` / `LaunchWarning`.

## C2 Sprite / building / truck ASM

- Types: `presentation::visual_asm::{VisualActionPhase, VisualActionState}`
- Maps onto existing `tile_visual_state::VisualState` (variant × facing × frame)
- Phases: Idle / Work / Move / Damaged / Destroyed / Launch / Alert
- **Reject:** skeleton skinning / motion-matching until hero 3D units

### Factory activity

**FB-1 · Architecture review, 2026-12-16.** Catalog activation (`src/economy/activation/bridge.rs`) inserts `ManufacturingNode` on eligible facilities. Fire exposure (`ensure_site_fire_state`) stamps planned construction sites. Both can target the same entity. In `PresentationAsmPlugin` the two site stampers can queue duplicate defaults and the two phase writers have no relative order in `Update`. Work can overwrite damage or repeatedly reset phase age. Clear and Threatened currently skip recovery on fire-only sites.

**Decision.** Give one site resolver in the existing presentation update sole responsibility for initializing and setting the site phase. Read optional production and fire data together. Resolve once per entity, calling `set_phase` once. Collapsing maps to Destroyed, Deteriorating to Damaged and Disrupted to Alert. Otherwise (Clear, Threatened or absent fire), use Work only for finite `current_throughput > 0.05`. Use Idle for missing or lower activity, without inferring input shortage. Recompute on recovery and component loss, including fire-only sites. Retire the source on site removal. Freeze phase, age and emission during simulation pause and resume from current values without catch-up. The shared `tick_visual_action_age` reads `Time` and has no explicit pause guard. Keep production, fire and global scheduling unchanged.

**FB-2 blocked.** `PlannedSite` publishes site ID, origin, footprint and optional catalog ID. These locate a facility. Neither a grammar chimney tag nor the painted Smokestack preview in Artist Studio (`design_study.py`) establishes a runtime stack outlet. Resume once the sole writer is adopted and a site-linked emitter contract distinguishes a known stack with a local metre anchor and height from a confirmed stackless facility and unknown coverage. FB-3 defines the table and FB-5 covers Studio export. Suppress guessed roof plumes to keep entrances visible. Check that pausing and recovering a damaged working plant restores exhaust only at its own stack if throughput still qualifies.

**FB-2 · Informational animation.** Use the confirmed work phase for a small steady exhaust plume at a working factory with a stack. Show machine movement or a work light for facilities without one. Stop new emissions when work stops. Let existing wisps dissipate. Distinguish irregular incident smoke and the hazard marker from routine exhaust. A stopped animation alone cannot explain whether the cause is a full yard, missing input or loss of power. Use the facility card for confirmed reasons.

Use truck loading and unloading as short-cycle cues. Use deliveries, output and queue history for longer [feedback cycles](plan_program_sequence_v1.md#increasing-feedback-cycles). At distant zoom or with motion reduced, retain a static activity symbol and status text. Game pause freezes work progression. UI focus remains responsive.

**Review.** Compare idle, working, interrupted, damaged, recovered and destroyed cases against the same facility's published state. Confirm no false restart, no residual emission source after removal and no extra burst when unpausing. Include a non-emitting site and muted audio. Record mismatches separately from missing coverage.

### Operating effects

**Goal.** A building in operation looks it. Stacks smoke, pipes and vents steam, cooling towers carry vapour and machinery moves. When the building stops, emission stops and the last wisps drift away. Players read "running", "running hard", "stopped" and "damaged" at a glance, with the facility card giving the confirmed reason.

**FB-3 · Operating state and emitter contract (A).** Extend the FB-1 owner beyond `ManufacturingNode`. Power plants read dispatched MW, dam powerhouses read turbine flow, and refineries, kilns and mills read throughput. Publish one operating level per site (0 stopped, 0–1 load share) in the presentation snapshot. Define an emitter table per catalog row: kind (stack smoke, pipe steam, cooling-tower vapour, vent heat, flare), anchor in local metres, base rate and colour. Rate scales with the operating level and drift follows the weather wind. Add an exhaust domain to `ParticleDomainId` on the shared instanced-quad backend. Never feed exhaust into fire, fuel or atmosphere simulation.

**Proposed resolution.** In the existing presentation update, the FB-1 resolver publishes one site ID, phase and load together. Choose one source by site role, with powerhouse before generator before manufacturing when roles overlap. Never fall back when the chosen source is silent. Clamp finite actual / positive finite rating to [0, 1]. Zero activity means stopped. Missing or invalid data means unknown and suppresses emission. Apply FB-1 phase overrides before emitting and emit only during Work.

| Role | Actual | Rating |
|---|---|---|
| Powerhouse | `dam_flows_of(owner)?.turbine_m3s` from `src/systems/water/dam_faces.rs` | Rated turbine m³/s for that owner. Confirm the site mapping and rating before enabling. Field totals mix dams. |
| Generator | `PowerFlowBook::building(entity)?.dispatched_mw` | `PowerPlant.max_output` in MW. Available output alone cannot establish dispatch. |
| Manufacturing | `ManufacturingNode.current_throughput` above the FB-1 threshold, otherwise zero | Blueprint `throughput_target` via `blueprint_id` |

**Emitter rows.** Key by catalog ID. An absent row means unknown coverage. An explicit empty list confirms no emitters. Each outlet records a stable local ID, one of the five kinds above, a building-local XYZ position in metres including outlet height, particles per simulation second at full load and sRGBA colour. FB-5 must agree on the model origin and axes with the renderer. Transform once with the placed building. Skip invalid outlets. FB-4 consumes the snapshot on proposed `ParticleDomainId::Exhaust`, accumulating fractional births at base rate × load and applying horizontal weather wind to drift. Cap density to preserve entrance and road visibility while players compare loads or adjust operations. Verify two dams with only one flowing show independent activity and both approaches remain visible.

**FB-3 design decision (2026-12-17, adopted).** Use the shared backend with a separate presentation-only Exhaust domain. Store outlet coordinates in mesh-local metres with Y up and the mesh pivot. Apply the placed mesh transform once. Studio bay geometry uses a different origin. Convert the exported upper-left origin and streetward depth into mesh coordinates before runtime placement. A facade lamp or lit bay alone never creates an outlet. The FB-1 resolver in `presentation::site_operating` publishes phase and load together. Missing rating or coverage suppresses emission. FB-5 exports explicit Studio anchors; packages without that table still use `prop_hint` Smokestack, Vent and AC. Catalog thermal and nuclear looks use the drawn stack and cooling tower; hydro uses the powerhouse tiles.

**FB-4 · Particles and steam (B).** Implement the emitters on the exhaust domain. Steam is white, fast-fading and wind-bent. Stack smoke is grey, rises and lingers. Cooling-tower vapour is a slow, broad plume. Stop new particles on shutdown and let live ones fade. Freeze on game pause. Respect the zoom and visibility budgets and keep a static operating symbol at far zoom or with motion reduced. Damage swaps routine exhaust for ES-4 incident smoke and does not stack both.

**FB-5 · Studio emitter anchors (C, promote down).** Painted Smokestack, Vent, Tank and Transformer features already carry a bay and storey. Export writes those anchors in the Studio package and Lighting previews an operating plume at the chosen load. A building drawn in the Studio then smokes from the stack the artist placed. In code; play check shares the next Studio comparison round with FB-4.

**Play check.** Put a working coal plant, an idle factory, a shut-down plant and a burning site side by side at near and far zoom, then raise and lower the load. Check plume strength follows load, steam stops within seconds of shutdown, pause freezes everything and the burning site reads as an incident, not as production.

### The terrarium effect

**First visual priorities.** Make the chimney, vent or pipe visibly responsible for its own effect. Keep the plume attached through building rotation, camera movement and zoom changes. Show a short pressure release only when a real event is available. Use ongoing work motion for steady activity. Distinguish a quiet powered building from an active one and both from a fire. Review a moving conveyor, turning fan or cycling hoist only where the asset and published work phase support it. Let activity stop between jobs. Pair this with [truck continuity](plan_roads_v1.md#truck-continuity-and-surface-contact).

**FB-6 through FB-9 · Proposed.** Let players watch a small, understandable sequence of work in a much larger economy. A few figures at a loading bay can represent a shift. The actual workforce, vehicle and cargo totals come from simulation records. Never infer a headcount, production rate or delivery from the number of people, sprites or particles on screen.

**First scene.** One factory, its loading bay, one truck and a receiving yard. Follow one real order. Keep the same site and vehicle identities as the camera moves.

| Observable beat | What moves | What the player can verify |
|---|---|---|
| Work begins | Equipment starts and a representative worker attends the station | Current throughput, its unit and rated capacity when available |
| Loading starts | A figure crosses the apron while a real truck occupies the bay | The truck is loading. Stock changes only when the owning simulation updates it. |
| Dispatch | The truck leaves with its published load state. Other trucks can continue on unrelated trips. | Vehicles out on the road, bays in use and trucks waiting |
| Receipt | Show unloading, then the receiving activity settles | Delivered quantity and receiving stock at the observation time. A passing truck cannot count as a delivery. |
| Interruption and recovery | Queue movement slows, work stops or the bay clears | Show the confirmed constraint. Compare completed deliveries over equal simulation intervals before claiming recovery. |

**Representation budget.** Reuse `TruckPresentationIndex` for actual trucks. Additional figures are presentation-only, anchored to a visible doorway, work station or bay. They have no inventories, orders, collision, pathfinding, save records or simulation ticks. Prefer a short authored path within the site. Skip a figure if its path would cross a wall, road or inaccessible bay. Keep selection and labels on the real site or vehicle.

At close zoom, show distinct poses and short movements. At street scale, keep the handoff and direction readable. At district scale, show the flow, bottleneck and exact aggregate on selection. Choose a stable, bounded sample by site and activity. Stagger cosmetic phases without changing event order or inventing demand. Pause, reduced motion, hidden sites and accelerated time must never produce phantom trips. Do not replay missed animations in a burst.

**Numbers and consequences.** Use `truck_yard_lines` in `src/gui/hud/yard_card_section.rs` for existing bay, wait, road and storage figures. A worked example of six parked trucks and four bays reads **4/4 occupied · 2 waiting**, even if overflow is hidden in the shed. Keep supply, actual production and completed deliveries separate. A lit factory may be idle. Show a missing denominator as unavailable. Never derive a percentage from a display threshold.

**Prove the small sequence before scaling.** Compare the same seeded order at normal and accelerated speed, then with many unrelated active sites. Record peak visible figures, frame time, stock, deliveries and queue counts. Compare representative motion enabled and suppressed with identical inputs and simulation ticks. Only presentation cost and appearance may differ. Follow the [Studio handoff](../../docs/artist_studio_task_reviews.md#representative-activity) and [urban rooms](plan_town_growth_v1.md#urban-rooms) for safe entrances, open circulation and camera framing.

## C3 Ballistics / blast / destruction

| Concern | Pattern | Reject |
|:---|:---|:---|
| Missile / drone flight | Deterministic sim integrate (extend ember-ballistic spirit) → presentation reads | Per-airframe physics bodies |
| Blast / crater | Construction execute / env damage sole funnel | Overlay writing HP |
| Collision queries | Footprint / radius vs graphs | Full rigid middleware by default |

**Next code:** `combat` ballistic step resource + blast apply through construction invariants; visual FX + audio one-shots as consumers.

## Schedule

```text
AdvanceSimTick → AttentionSet::Build → ChunkEnvironmentSet::Lod …
ViewAuthoritySystemSet::SyncViewManager → AudioMixSet::Build
```

## Exit (scaffold)

- [x] `SimAttentionFrame` + plugin wired (+ AO/fire foci)
- [x] `AudioMixFrame` + queue + plugin wired
- [x] `VisualActionState` types + unit test
- [x] This charter + authority map rows
- [x] Playback binder + `SfxCatalog` + Startup load of `assets/sfx/*.wav`
- [x] Formation / plant ASM stamp + posture sync
- [x] `BallisticFlightBook` step + impact audio enqueue
- [x] SFX placeholder WAVs registered under catalog tags
- [x] Blast damage through construction funnel (`BlastIntentQueue` → demolish + crater)
- [x] Logistics truck presentation entities + `VisualActionState`
