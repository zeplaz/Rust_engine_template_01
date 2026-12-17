# PLAN-CRATE-SPLIT-v1 — split `proc_A_dine01` into workspace crates

**State:** PROPOSED 2026-12-03 · **CS-0 OPEN** 2026-12-17 (operator, unblocks parity PAR-CRATE) · **Owner:** coder (planner for phase cuts) · **Goal:** an edit rebuilds only
the crate it lives in, not 314 k lines.

## Why

`proc_A_dine01` is one crate: ~1,175 files, ~314 k lines. Cargo's unit of reuse is the crate, so any edit
re-typechecks and re-codegens the whole crate (~90 s at opt-level 1 per `Cargo.toml`), and the lib-test
binary and the game binary each pay it. `rust-lld` + Bevy `dynamic_linking` (`.cargo/config.toml`,
`--features dev`) cut link time only; this plan cuts compile time.

## Where the crate is today

Lines per top-level module (2026-12-03):

| module | lines | | module | lines |
|:--|--:|:--|:--|--:|
| render | 55.4 k | | io | 10.5 k |
| gui | 54.2 k | | engine | 5.7 k |
| systems | 39.4 k | | ai | 5.5 k |
| construction | 38.4 k | | dev | 5.4 k |
| strategic | 22.4 k | | entities | 4.8 k |
| economy | 18.4 k | | scenario | 4.7 k |
| combat | 18.2 k | | substrate | 4.0 k |
| terrain | 13.3 k | | (rest) | ~11 k |

Cross-module references (`crate::<to>::` count, from → to; abridged). Rows are the importer:

| from \ to | render | gui | systems | construction | strategic | economy | terrain | engine |
|:--|--:|--:|--:|--:|--:|--:|--:|--:|
| render | – | 378 | 164 | 72 | 43 | 7 | 117 | 44 |
| gui | 220 | – | 54 | 121 | 49 | 33 | 121 | 93 |
| systems | 65 | 24 | – | 12 | 26 | 41 | 160 | 11 |
| construction | 43 | **113** | 90 | – | 181 | 47 | 60 | 7 |
| strategic | 7 | 9 | 91 | 32 | – | 20 | 42 | 5 |
| economy | 3 | 9 | 118 | 42 | 64 | – | 27 | 24 |
| combat | 4 | 0 | 70 | 13 | 35 | 16 | 38 | 0 |
| terrain | 5 | 9 | 6 | 0 | 5 | 0 | – | 8 |

Reading: simulation modules (`systems`, `strategic`, `construction`, `economy`, `combat`, `ai`) form one
strongly-connected block — they cannot be separate crates without a lot of untangling, and don't need to be
at first. The cut that pays is **simulation vs presentation**: render + gui are ~110 k lines that every sim
edit currently recompiles, and vice versa. The blockers are the **sim → presentation back-edges**
(`construction → gui` 113, `construction → render` 43, `systems → render` 65, `systems → gui` 24, …) —
which are also violations of the AGENTS.md rule "render/UI read snapshots and never write back".

## Target layout

### Registration inventory for CS-1 through CS-6 (review only)

Use `src/main.rs` and `src/engine/engine_with_worldgen.rs::EnginePlugin::build` as the runnable baseline. The feature-gated `src/engine/engine.rs` is a legacy stub. Keep CS-0 measurements and adoption ahead of any moves.

| Boundary | Existing dependency to check | Proof before moving on |
|---|---|---|
| Core | `src/terrain/world_scale_contract.rs` and serde-backed `src/terrain/world_map_scale.rs` | One definition per shared type. Old and new imports interoperate without conversion. |
| Terrain | World generation startup, UI preview, raster invalidation and water/fire registration | A windowless generation fixture produces identical seeded terrain without client dependencies. |
| Simulation | `src/systems/sim_attention.rs`, `src/systems/weather/overlay_bake.rs`, `src/construction/structural_cascade.rs` | Separate test-only imports from runtime calls. Check simulation without view plugins. |
| Client | EnginePlugin registration, `src/gui/view_authority.rs`, extraction | Preserve plugin order, message initialization and SyncViewManager before fire extraction. Compare first-frame camera and HUD state. |
| Harness | `src/engine/test_harness.rs`, `docs/TESTING.md`, `tools/sim_review/playcheck.py` | Keep scenario names, binary and dump locations stable. Reset DamFlood twice and compare discovered test counts before timing CS-7. |

```
crates/
  engine_core/     ids, world_scale_contract, math, shared plain types, sim clock types   (leaf)
  engine_terrain/  terrain gen + fields                                         → core
  engine_sim/      systems, strategic, construction, economy, combat, ai,
                   infrastructure, substrate, entities, research, sim, scenario → core, terrain
  engine_client/   render, gui, presentation, audio, compute, preview           → sim, terrain, core
  proc_A_dine01/   engine plugin assembly, io/save glue, bins                    → all
```

Dependency direction is one-way downward. Phase cuts later (sim → `sim_world` / `sim_military`;
client → `render` / `ui`) only once each block is acyclic inside.

## Pilot leaf from the parity plan (added 2026-12-17)

[PLAN-ENGINE-STUDIO-PARITY-v1](plan_engine_studio_parity_v1.md#crate-reorganization-along-the-way) creates the first workspace crate, `crates/studio_package/`. It is a Bevy-free leaf with package DTOs, limits, verdicts, manifest and SHA-256, plus a `studio_package_check` binary for the Studio. PAR-CRATE (after CS-0) decides it and PAR-PKG builds it. It proves the workspace layout, `tools/heavy.ps1`, test discovery and CI on a small crate before CS-1. It is a sibling of `engine_core`, not part of it. Sim → presentation edges found on the Studio seam are handed to CS-3 as named items.

## Phases

Each phase lands green on its own (`cargo check --workspace`, `cargo test --workspace --lib`, DamFlood
playcheck) and is a single commit series on `master`.

- **CS-0 Measure.** `cargo build --timings` and `-Z time-passes` (nightly, local only) for a one-line edit in
  `construction/` and in `render/`. Record typecheck vs codegen vs link split here; this is the baseline the
  later phases are judged against.
- **CS-1 Find the leaf types.** List items every module imports that depend on nothing in-crate
  (`world_scale_contract`, id newtypes, `idgen`, `utils`, `traits`, `events`, grid/tile structs). Move them to
  `engine_core`; leave `pub use` shims in the old paths so call sites need no edit in the same step.
- **CS-2 Terrain.** Remove `terrain`'s 22 back-edges (gui 9, engine 8, render 5): move the referenced items
  into `engine_core` or invert (terrain publishes, gui reads). Extract `engine_terrain`.
- **CS-3 Cut sim → presentation back-edges.** For each `construction|systems|economy|strategic|combat →
  render|gui` reference: move shared data types down into sim (a type gui defines but sim reads belongs to
  sim), or turn the call into a message / resource the client drains. Track the count to zero with
  `grep -rhoE "crate::(render|gui|presentation)::" src/{systems,strategic,construction,economy,combat,ai,scenario}`.
  This is the big phase; split by module (construction first — 156 edges).
- **CS-4 Extract `engine_sim`.** Move the sim block; fix `pub(crate)` → `pub` at the boundary (keep it
  narrow: re-export from a `prelude`). Plugins stay where they are; the root crate assembles them.
- **CS-5 Extract `engine_client`.** Move render/gui/presentation/audio/compute/preview.
- **CS-6 Tests and tools.** Unit tests move with their modules; `tools/sim_review/playcheck.py`, `docs/TESTING.md`
  filters (`cargo test -p proc_A_dine01 --lib -- construction::`) updated to `-p engine_sim` etc.
- **CS-7 Re-measure** against CS-0 and record.

## Rules while it runs

- No behaviour change in any phase; moves and inversions only.
- No new param-bundle `SystemParam`s to cross the boundary (AGENTS.md narrow-systems rule applies).
- Don't run in parallel with large feature work in the same modules — moves conflict with everything.
  Schedule between waves on `coder_todos_v1.md`.

## Risks

- `pub(crate)` items used across the new boundary become `pub` — keep them behind one prelude per crate.
- Orphan rule: trait impls for foreign types must live in the crate that owns the trait or the type.
- Generic-heavy code (Bevy systems) is codegen'd in the crate that instantiates it; win comes mostly from
  skipped typecheck/borrowck — CS-0/CS-7 numbers decide whether further splits are worth it.
