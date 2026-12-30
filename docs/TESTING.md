# Testing

How to run unit tests, scene harnesses, DamFlood playchecks, and the sim-review score path.

**Review model:** the game dumps **counts only** (`sim_run_dump.json`). Verdicts live in the Python matrix (`matrix.json` + `dashboard.html`). No `*_green` predicates in production code.

Package: `proc_A_dine01`. PowerShell examples below; same commands work in bash with env-var syntax adjusted.

## Road Lab

Run the headless worlds from the repository root. Replace `road_lab` with a test name below to isolate a family.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab -- --nocapture *> "$env:TEMP\roadlab.log"
node tools/sim_review/road_lab.mjs "$env:TEMP\roadlab.log"
```

Open `debug_runs/sim_review/road_lab.html` to compare the eight district layouts and trip counts. The map command requires a successful run that includes all eight district cases. For a single grid or backlog test, skip the map command and read the log.

| Test | Cases | What to inspect |
| --- | ---: | --- |
| `road_lab_batch` | 180 | Grids, serpentine roads, a single bridge, a bypass and a severed crossing. Sizes 2, 5, 12 and 32 per side. Fleets 1, 4 and 32. Site priorities 1/15, 8/8 and 15/1 reverse halfway through. |
| `road_lab_reopen_backlog` | 3 | 8, 32 and 128 orders share 16 trucks. All four order priorities compete under two-truck caps. Reopen the crossing after 80 ticks. Check stock, outstanding reservations and time to drain. |
| `road_lab_districts` | 8 | A 128 × 128 tile valley with one depot, two work zones and four yards. Compare 2 × 2 and 16 × 16 footprints with and without dense woodland and a ridge. Each obstacle adds a 24-tile detour to the eastern approach. |

The grid cases check both directions against independent breadth-first distances and verify each edge is connected and open. The valley uses 16 m tiles. A work zone groups two delivery sites. Each site needs an unobstructed staging pad and access track, a driveway ending at the yard without crossing it, and a path to the depot. The river is passable only at the bridge.

The district test applies priority 15 to both sites in one zone and 4 to both in the other. After 2,000 ticks it swaps them without clearing the fleet. Output lists completed trips in west/east order for each interval. Both zones must receive deliveries and the preferred zone must lead. The engine weights individual orders. Adding more orders to one zone can change its aggregate share. There is no zone quota in this fixture.

These tests feed road distances into the production order simulator. The forest is a dense-stand blocking mask. The fixture lays roads through available passes. It does not measure rendered truck motion, ecological growth, live traffic contention or frame time. Use DamFlood for those observations. Backlog elapsed time includes test assertions.

### Scale experiments (opt-in)

See [Road Lab scale](../src/dev/handoff/road_lab_scale_v1.md). One case per Cargo process; use only the specific test filter, never a combined scale log. First run the default regressions. Start with Small, then City, then Region/Soak only if measured tick and memory headroom permit. Graph-only, order-clock, and authoritative motion are distinct evidence; neither graph reachability nor a timer arrival demonstrates physical motion or flood physics.

| Filter | Default / opt-in | Evidence |
| --- | --- | --- |
| `road_lab_scale_small_graph` | Default | 2,000-node weighted and equal-cost oracle, sparse district geometry |
| `road_lab_scale_city_graph` / `road_lab_scale_region_graph` / `road_lab_scale_soak_graph` | Ignored | 16,000 / 100,000 / 250,000-node route-only experiments |
| `road_lab_scale_smoke_orders` / `road_lab_scale_priority_per_order` | Default | Mixed finite stock, reservations, priorities, cancellation and drain |
| `road_lab_scale_small_orders` / `road_lab_scale_city_orders` | Ignored | 256 / 4,096 concurrent orders; no physical trucks inferred |
| `road_lab_scale_bridge_disruption` / `road_lab_scale_stable_motion` | Default | Closure/reopen and 16 projected truck positions in isolated schedule |
| `road_lab_scale_64_motion` / `road_lab_scale_256_motion` | Ignored | Same motion fixture, more vehicles; not City geometry |
| `road_lab_scale_active_closure_motion` | Ignored correctness regression | Loaded trip during route loss; potential known production defect, not part of green defaults |

For example, after the small graph passes:

```powershell
$env:ROAD_LAB_SEED='77'
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_city_graph -- --ignored --nocapture --test-threads=1 *> "$env:TEMP/roadlab-city.log"
$cargoExit=$LASTEXITCODE
```

The new reporter is independent of the eight-map valley report:

```powershell
node --test tools/sim_review/road_lab_scale.test.mjs
node tools/sim_review/road_lab_scale.mjs "$env:TEMP/roadlab-city.log" --exit-code $cargoExit --out-dir debug_runs/sim_review/road_lab_city
```

Pass the actual Cargo exit code (not a constant for failed jobs). The parser also checks the Rust test result, exact manifest window ticks, sufficient actual fixture counts, completion and case identity; it writes JSON/HTML even for failures. Use `--compare other.log` to compare two complete matching-seed/revision logs excluding host timing. On Windows and Linux the isolated test's process peak working set is recorded when supported. Monitor available RAM before escalating; stop on paging or growing tick latency. Do not use a large synthetic order benchmark to claim equivalent physical truck counts.

---

## Quick map

| Goal | Command |
|:---|:---|
| Lib unit tests | `cargo test -p proc_A_dine01 --lib` |
| DamFlood unit tests | `cargo test -p proc_A_dine01 --lib dam_flood` |
| Interactive DamFlood | `cargo run -p proc_A_dine01 -- --test dam --stay-open` |
| One-shot DamFlood score | `python tools/sim_review/playcheck.py --scene dam` |
| Score an existing dump | `python tools/sim_review/score_dump.py` |
| Compile check (agents) | `python -m rust_engine_mcp.cli validate-report cargo --compress 3` (from `tools/mcp/python`) |

**Faster dev builds:** add `--features fast_dev` to `cargo run` / `cargo test` / `cargo build` (Bevy linked as a DLL, so a rebuild relinks only this crate). Use the same features for tests and runs, or Cargo builds Bevy twice. Release builds never take it. Windows links with `rust-lld` (`.cargo/config.toml`). Crate split for compile time: [`plan_crate_split_v1.md`](../src/dev/plan_crate_split_v1.md).

Deeper tooling detail: [`tools/sim_review/README.md`](../tools/sim_review/README.md) · validators: [`tools/validators/README.md`](../tools/validators/README.md).

---

## 1. Unit / lib tests

```powershell
# All lib tests
cargo test -p proc_A_dine01 --lib

# Filter by module / name substring
cargo test -p proc_A_dine01 --lib construction::
cargo test -p proc_A_dine01 --lib dam_flood
cargo test -p proc_A_dine01 --lib playquad
cargo test -p proc_A_dine01 --lib launch_args
```

| Filter | What it covers |
|:---|:---|
| `dam_flood` | Fixture load, valley author helpers, dam placement span |
| `playquad` | Quadrant partition / extent tests |
| `launch_args` | `--test` CLI aliases resolve to the right `TestScene` |
| `construction::` | Construction funnel / guards (example domain filter) |

Ignored tests stay ignored unless you pass `-- --ignored`.

---

## 2. Scene harness (`--test`)

```powershell
cargo run -p proc_A_dine01 -- --test <scene> [--stay-open]
```

`--stay-open` keeps the window after auto-exit scenes (e.g. `visual`). DamFlood / PlayQuad / sandbox already stay open (`DemoOpen`).

### Scenes

| CLI (`--test` / playcheck `--scene`) | Aliases | What it does |
|:---|:---|:---|
| `dam` | `damflood` | **DamFlood benchmark** — authored valley, water ROI, timeline stages S0–S9. World seed pinned to **77**. Scores `dam.*` matrix rows. |
| `playquad` | `quad`, `quadrant` | 512² quadrant world: NW fire · NE build · SW lakes · SE marsh · delayed rain. Scores `playquad.*` rows. |
| `roads` | `roadlab` | 256² road lab: S-bends, hairpins, dense grid, ring, five road kinds, motorway with overpasses, two bridges, live freight. List faults with `python tools/sim_review/road_lab_game.py`. |
| `bigmap` | `big_map` | WS-0 / PH-0 stress: **1408²** (~500 km²). Measure dump + multi-front content residual. |
| `hugemap` | `huge_map` | WS-0 stress: **6272²** (~10,000 km²). Sparse / paging content residual. |
| `visual` | `capture`, `full` | Full-capture visual smoke (fire/weather/GPU). Auto-exits unless `--stay-open`. Default playcheck scene. |
| `demo` | `open` | Same visual stack, stay-open demo. |
| `sandbox` | `fireweather` | Fire + weather + atmosphere; stay-open. |
| `vfx` | — | Fire / fire-VFX only. |
| `subfx` | — | Weather + atmosphere only. |
| `city` | — | Generated towns; no fire/weather seed. |
| `buildread` | `build_readability`, `readability` | Catalog pilots + massing readability. |
| `weather` / `fire` / `atmosphere` | — | Isolation harnesses for those systems. |
| `frame` | `layout`, `framescreen` | Small-world layout / frame screen test. |
| `unittest` | `unit` | Fixture-driven capture path (pass fixture via CLI when needed). |

Scene enum + aliases: [`src/engine/launch_args.rs`](../src/engine/launch_args.rs).

---

## 3. DamFlood (primary playtest)

Plan: [`src/dev/plan_dam_flood_benchmark_v1.md`](../src/dev/plan_dam_flood_benchmark_v1.md) · operator notes: [`src/dev/playtest_dam_flood_notes_v1.md`](../src/dev/playtest_dam_flood_notes_v1.md) · baseline notes under [`tools/sim_review/expected/`](../tools/sim_review/expected/).

**What it is:** scripted example valley that drives the **general** water / dam / cooling / strike / flood stack. Seed **77** is fixed in the harness (topology from fixture; seed = noise only).

### Preferred: playcheck (build → run → capture → score)

```powershell
# Short interactive / DF smoke (defaults bump capture frame ≥600, view=voxel)
python tools/sim_review/playcheck.py --scene dam

# Longer DF-2-style re-score
python tools/sim_review/playcheck.py --scene dam --view voxel --frame 900 --ticks 1200 --min-secs 90

# Release frame times (binary built with `--features sim_dump`)
python tools/sim_review/playcheck.py --scene dam --release --view voxel --frame 900 --ticks 1200 --min-secs 90

# Skip rebuild if you already built
python tools/sim_review/playcheck.py --scene dam --no-build
```

| Flag | Effect |
|:---|:---|
| `--scene dam` | Engine `--test dam` (`TestScene::DamFlood`) |
| `--view voxel` | Capture PixelWorld3D (auto for dam/playquad if omitted) |
| `--frame N` | GPU still capture frame (`VFX_CAPTURE_FRAME`); dam floor is 600 |
| `--ticks N` | Wait until dump sim tick ≥ N before stop |
| `--min-secs N` | Keep process alive at least N seconds (game loops need wall time) |
| `--secs N` | Hard wall-clock kill limit |
| `--seed` / `--seeds N` | Labels / multi-seed; DamFlood still pins engine seed **77** |
| `--release` | Release build + `sim_dump` feature |
| `--no-build` / `--exe PATH` | Reuse an existing binary |

**Outputs**

| Path | Content |
|:---|:---|
| `debug_runs/sim_run_dump.json` | Counts (`dam_flood.*`, perf, …) — no verdicts |
| `debug_runs/captures/*.png` | Window / RTT stills |
| `debug_runs/sim_review/matrix.json` | Pass/fail rows |
| `debug_runs/sim_review/dashboard.html` | Human-readable matrix |
| `debug_runs/sim_review/playcheck_summary.md` | Panics / perf / score tail |

### Manual DamFlood (no playcheck)

```powershell
$env:RUST_ENGINE_SIM_DUMP = "1"
$env:VFX_CAPTURE = "1"
$env:VFX_CAPTURE_FRAME = "900"
$env:VFX_CAPTURE_VIEW = "voxel"
cargo run -p proc_A_dine01 -- --test dam --stay-open
# play until dump tick is high enough, then:
python tools/sim_review/score_dump.py
```

### Forest fire eye harness (production spread dial)

SW plateau has three same-density Forest plots with different moisture (`woodland_fire_plots` in `dam_valley_v1.ron`): dry `(84,84)`, moderate `(220,84)`, moist `(84,220)`. Scenario missiles light them; the world stamp + `moisture_spread_mul` are **production** fire. After unit tests / a dam session, retune `MOISTURE_DRY_REF` / `MOISTURE_BLOCKS_SPREAD` / `moisture_spread_mul` in `src/systems/fire/cell_spread.rs` from what you see (dry may run; moderate should crawl/starve; moist should gutter) — do not chase realism only in scenario RON.

### Dam matrix rows (what “green” means)

Harness / wiring (expect PASS early):

- `dam.harness.seeded`, `dam.extent`, `dam.stage_s0`
- `dam.water_solver_wired`, `dam.water_gpu_field_wired`

Stage envelopes (many still FAIL until DF-10 baseline lock):

- `dam.s0_gauge_balance`, `dam.s2_downstream_ratio`
- `dam.s3_drowned_cells`, `dam.s4_hydro_mw`, `dam.s5_impact_err_m`
- `dam.s7_wave_arrival_g3`, `dam.s8_inundated_tiles`, `dam.s9_burn_rate_dead_over_live`

Status notes: [`baseline_dam_df2_note.md`](../tools/sim_review/expected/baseline_dam_df2_note.md), [`baseline_dam_df10_note.md`](../tools/sim_review/expected/baseline_dam_df10_note.md). **Do not** treat a short debug playcheck as baseline lock.

### DamFlood unit tests only

```powershell
cargo test -p proc_A_dine01 --lib dam_flood
```

---

## 4. PlayQuad

```powershell
$env:VFX_CAPTURE_VIEW = "voxel"
$env:RUST_ENGINE_STUDIO_MASSING = "fixture"
python tools/sim_review/playcheck.py --scene playquad --frame 2400 --ticks 4000 --min-secs 420
```

Capture frame defaults to ≥2000 (past rain delay ~1800). Details: [`tools/sim_review/README.md`](../tools/sim_review/README.md) · plan: [`src/dev/plan_playtest_quadrant_world_v1.md`](../src/dev/plan_playtest_quadrant_world_v1.md).

---

## 5. Sim review (dump → matrix)

```powershell
# After any dump-writing run
python tools/sim_review/score_dump.py
# → debug_runs/sim_review/matrix.json + dashboard.html

# Score a specific dump
python tools/sim_review/score_dump.py path\to\dump.json

# Multi-dump stats
python tools/sim_review/score_dump.py --multi tools/sim_review/fixtures

# Dry-run on checked-in fixture (no game)
python tools/sim_review/score_dump.py tools/sim_review/fixtures/honest_dump.json

# Balance tune helper (T7)
python tools/sim_review/tune.py --dry-run
```

### Manual dump-only launch (default / visual)

```powershell
$env:RUST_ENGINE_SIM_DUMP = "1"
cargo run -p proc_A_dine01
# or:
cargo run -p proc_A_dine01 -- --test visual --stay-open
python tools/sim_review/score_dump.py
```

Shipped release binaries do **not** write dumps unless built with `--features sim_dump` (playcheck `--release` does that).

---

## 5b. Air defence bands (AD-9)

Good vs bad placement kill-rate bands (`tools/sim_review/expected/ad_bands_v1.json`):

```powershell
# Documented capture path (prefer batching with parallel §1 five-check):
python tools/sim_review/capture_ad_bands.py --dry-run
python tools/sim_review/capture_ad_bands.py --seeds 3

# Or one placement via playcheck (auto-runs score_ad_bands when scenario matches):
python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_flood_ad_good.scenario.ron --seeds 3 --frame 600 --ticks 800 --min-secs 60
python tools/sim_review/score_ad_bands.py --placement good --multi debug_runs/sim_review
```

---

## 6. playcheck flags (all scenes)

```powershell
python tools/sim_review/playcheck.py --help
```

| Flag | Default | Meaning |
|:---|:---|:---|
| `--scene` | `visual` | Maps to engine `--test` (see §2) |
| `--seed` | `77` | Base seed label; DamFlood engine seed stays 77 |
| `--seeds` | `1` | Run N seeds → `dump_<seed>.json` (prefer 3 for regressions) |
| `--frame` | `1200` | Capture frame (scene floors may raise it) |
| `--ticks` | `3000` | Minimum sim tick before stop |
| `--secs` | `420` | Hard timeout |
| `--min-secs` | `360` | Minimum wall time |
| `--view` | scene-dependent | `voxel` / `tactical` / `topdown` |
| `--release` | off | Release + `sim_dump` |
| `--no-build` | off | Skip `cargo build` |
| `--exe` | — | Run this binary; implies `--no-build` |

Always sets `RUST_ENGINE_SIM_DUMP=1` and `VFX_CAPTURE=1`.

Multi-seed rule: a change is real only if `|mean_after − mean_before| > 2 × max(stderr_before, stderr_after)`.

### AD-9 bands (good / bad placement)

```powershell
# Preferred: both placements × 3 seeds → score_ad_bands mean vs ad_bands_v1.json
python tools/sim_review/capture_ad_bands.py

# Or one placement via playcheck (auto-scores when scenario path contains dam_flood_ad_good|_bad)
python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_flood_ad_good.scenario.ron --seeds 3 --frame 600 --ticks 800 --min-secs 60
python tools/sim_review/score_ad_bands.py --placement good --multi debug_runs/sim_review
```

Bands live in [`tools/sim_review/expected/ad_bands_v1.json`](../tools/sim_review/expected/ad_bands_v1.json). Batch with other parallel playtests (board §5.0b); do not treat a single debug seed as band lock.

---

## 7. Useful env vars

| Env | Effect |
|:---|:---|
| `RUST_ENGINE_SIM_DUMP=1` | Write `debug_runs/sim_run_dump.json` (debug / `sim_dump` feature) |
| `RUST_ENGINE_SIM_PAUSE=1` | Start sim paused (stills / Studio) |
| `VFX_CAPTURE=1` | Enable GPU capture path |
| `VFX_CAPTURE_FRAME` | Frame index for stills |
| `VFX_CAPTURE_VIEW` | `voxel` / `tactical` / `topdown` |
| `VFX_CAPTURE_SERIES` | `first:step:count[,…]` frames: a run of window stills in `debug_runs/captures/series/`, taken at exactly 30 frames per game second |
| `RUST_ENGINE_REFINERY_ATTACK` | Studio tank farm test, `loaded`, `empty` (hit a tank) or `heat` (keep a full tank hot until it splits). `RUST_ENGINE_REFINERY_ATTACK_FUEL` picks the products, `RUST_ENGINE_REFINERY_ATTACK_SELECT=1` opens the card, `RUST_ENGINE_REFINERY_ATTACK_LOSE=1` destroys two of the engines on their way, `RUST_ENGINE_REFINERY_ATTACK_ENGINES=4` adds a road and a fire station and calls that many engines to the first spill |
| `RUST_ENGINE_STUDIO_MASSING` | `fixture` or `1` — presentation massing override |
| `PERF=1` | Per-frame perf breakdown logs |
| `HITCH_MS` | Override hitch threshold |
| `TERRAIN_GPU_BAKE_SPIKE=0` | Opt out of default GPU terrain bake |

---

## 8. Validate-report (agents / CI-shaped)

Prefer structured JSON over raw cargo walls ([validation-first](../.cursor/skills/validation-first/SKILL.md)):

```powershell
cd tools/mcp/python
python -m rust_engine_mcp.cli validate-report cargo --compress 3
python -m rust_engine_mcp.cli validate-report cargo --cached
python -m rust_engine_mcp.cli validate-report bevy -p proc_A_dine01
```

Also: [`tools/validators/README.md`](../tools/validators/README.md) (`sole_writer_check.py`, `determinism_lint.py`, asset/MCP validators).

---

## 9. Related docs

| Doc | Role |
|:---|:---|
| [`AGENTS.md`](../AGENTS.md) | Agent rules + short review path |
| [`tools/sim_review/README.md`](../tools/sim_review/README.md) | Dump / matrix / PlayQuad detail |
| [`src/dev/plan_dam_flood_benchmark_v1.md`](../src/dev/plan_dam_flood_benchmark_v1.md) | DamFlood stages, Accept rules |
| [`src/dev/playtest_dam_flood_notes_v1.md`](../src/dev/playtest_dam_flood_notes_v1.md) | Operator eye notes |
| [`debug_runs/README.md`](../debug_runs/README.md) | What lives under `debug_runs/` |
| [`src/dev/coder_todos_v1.md`](../src/dev/coder_todos_v1.md) | Open board (incl. DF-10) |

See [production quality rounds and repository sweeps](../tools/quality/README.md) for Rust fuzzing, clone checks and mutation scores.

## Generated rivers

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib river_channels
```

Follows every river tile downhill and runs generated worlds in the water solver for 30 simulated minutes. Also finds the places where the default 12 x 2 dam fits, builds one, fills it and runs its turbines. In a game run, read `water_rivers` in the dump. `WORLD_GEN_TENSORS=1` writes the rasters of a generated world. `WORLD_GEN_GLACIAL=1` turns on the optional ice age.
