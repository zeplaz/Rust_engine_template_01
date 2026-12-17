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

**FB-1 · Contract review.** In `src/presentation/mod.rs`, `sync_plant_visual_from_mfg` already maps `ManufacturingNode.current_throughput > 0.05` to `Work`, otherwise `Idle`. The existing threshold is a display rule. Do not use it to change production. Check whether a plant also carries `SiteFireState`. Both that system and `sync_site_visual_from_fire` can then write `VisualActionState`. Specify a single presentation owner for the combined result. Damage and destruction take visual priority. On recovery, re-read current activity. Missing data cannot establish a blockage or its cause.

**FB-2 · Informational animation.** Use the confirmed work phase for a small steady exhaust plume at a working factory with a stack. Show machine movement or a work light for facilities without one. Stop new emissions when work stops. Let existing wisps dissipate. Distinguish irregular incident smoke and the hazard marker from routine exhaust. A stopped animation alone cannot explain whether the cause is a full yard, missing input or loss of power. Use the facility card for confirmed reasons.

Use truck loading and unloading as short-cycle cues. Use deliveries, output and queue history for longer [feedback cycles](plan_program_sequence_v1.md#increasing-feedback-cycles). At distant zoom or with motion reduced, retain a static activity symbol and status text. Game pause freezes work progression. UI focus remains responsive.

**Review.** Compare idle, working, interrupted, damaged, recovered and destroyed cases against the same facility's published state. Confirm no false restart, no residual emission source after removal and no extra burst when unpausing. Include a non-emitting site and muted audio. Record mismatches separately from missing coverage.

### Operating effects

**Goal.** A building in operation looks it. Stacks smoke, pipes and vents steam, cooling towers carry vapour and machinery moves. When the building stops, emission stops and the last wisps drift away. Players read "running", "running hard", "stopped" and "damaged" at a glance, with the facility card giving the confirmed reason.

**FB-3 · Operating state and emitter contract (A).** Extend the FB-1 owner beyond `ManufacturingNode`. Power plants read dispatched MW, dam powerhouses read turbine flow, and refineries, kilns and mills read throughput. Publish one operating level per site (0 stopped, 0–1 load share) in the presentation snapshot. Define an emitter table per catalog row: kind (stack smoke, pipe steam, cooling-tower vapour, vent heat, flare), anchor in local metres, base rate and colour. Rate scales with the operating level and drift follows the weather wind. Add an exhaust domain to `ParticleDomainId` on the shared instanced-quad backend. Never feed exhaust into fire, fuel or atmosphere simulation.

**FB-4 · Particles and steam (B).** Implement the emitters on the exhaust domain. Steam is white, fast-fading and wind-bent. Stack smoke is grey, rises and lingers. Cooling-tower vapour is a slow, broad plume. Stop new particles on shutdown and let live ones fade. Freeze on game pause. Respect the zoom and visibility budgets and keep a static operating symbol at far zoom or with motion reduced. Damage swaps routine exhaust for ES-4 incident smoke and does not stack both.

**FB-5 · Studio emitter anchors (C, promote down).** Painted Smokestack, Vent, Tank and Transformer features already carry a bay and storey. Export them as emitter anchors in the Studio package and preview an operating plume in Lighting. A building drawn in the Studio then smokes from the stack the artist placed.

**Play check.** Put a working coal plant, an idle factory, a shut-down plant and a burning site side by side at near and far zoom, then raise and lower the load. Check plume strength follows load, steam stops within seconds of shutdown, pause freezes everything and the burning site reads as an incident, not as production.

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
