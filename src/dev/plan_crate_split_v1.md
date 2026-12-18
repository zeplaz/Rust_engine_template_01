# PLAN-CRATE-SPLIT-v1 — split `proc_A_dine01` into workspace crates

**State:** PROPOSED 2026-12-03 · **CS-0 DONE** 2026-12-17 ([baseline](#cs-0-baseline-measured-2026-12-17)) · **Owner:** coder (planner for phase cuts) · **Goal:** an edit rebuilds only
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

### CS-0 baseline (measured 2026-12-17)

Fixed setup: Windows 10, 8 cores, 16 GB, `CARGO_BUILD_JOBS=8` (`tools/heavy.ps1`, lock held for the whole run), rustc 1.100.0 stable, `dev` profile with `proc_A_dine01` at opt-level 1 and dependencies at opt-level 3, `rust-lld`, default features, incremental on. 355 k lines in 1,247 files (render 65 k, gui 58 k, construction 46 k, systems 43 k). Dependencies were warm throughout; "crate-cold" means `cargo clean -p proc_A_dine01` first. A fully cold build (all ~700 dependencies) was not measured: it would empty the shared target folder under the other sessions. The edit steps touched a file's modified time (no content change), so the front end reuses most incremental work: treat them as the lower bound of a one-line edit.

| Step | Wall time | Notes |
|:--|--:|:--|
| `cargo check`, nothing to do | 10–12 s | Fingerprint log: nothing dirty. Cargo overhead on this machine |
| `cargo check`, crate-cold | 43 s | Front end only |
| `cargo check` after an edit in `construction/` | 10 s | Same in `render/`: one crate, so the module does not matter |
| `cargo build`, crate-cold | 377 s | Library 346 s (front end 77 s, code generation 269 s), then three binaries link in parallel at about 30 s each |
| `cargo build` after an edit in `construction/` or `render/` | 45–46 s | Build script reruns; library 25 s (front end 16 s, code generation 9 s); three binaries relink at about 18 s each in parallel |
| `cargo build`, "nothing to do" | 48–62 s | **Not a no-op**, see below |
| `cargo test --lib --no-run` after the crate-cold build | 248 s | The test harness is its own full code generation of the crate |

**Finding: every file change in the repository rebuilds the crate.** `build.rs` (the banned-import scan) prints no `cargo:rerun-if-changed`, so Cargo reruns it whenever any non-ignored file in the package changes: a plan or board edit under `src/dev/`, Studio staging under `assets/`, tools, saves. A rerun marks the library dirty ("info of dependency `proc_A_dine01` changed"), costing the 25 s library rebuild plus the binary links (45–60 s) with no Rust change. With several sessions editing docs and assets, this is most "no-op" builds. **Fixed the same day (BUILD-RERUN):** `build.rs` now prints `cargo:rerun-if-changed` for itself and each scanned `.rs` file. A no-op build fell from 48–62 s to 0.8 s, and a build after a doc-only edit from 45–60 s to 0.6 s (library `Fresh`); a `.rs` edit still reruns the scan, and a banned import still fails the build.

**What this says for the split.** After an edit, front end and code generation are similar in size (16 s vs 9 s incremental; 77 s vs 269 s from cold), and the binaries' links add about 18 s. A crate split pays mainly on code generation and on not recompiling the 110 k lines of render and gui for a sim edit; it does not cut the 10 s Cargo overhead. CS-7 re-measures the same steps. PAR-CRATE can now be decided: the `studio_package` leaf is small and Bevy-free, so its cost is mostly the extra link unit.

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
