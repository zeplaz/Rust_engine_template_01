# SPEC-PICK: modules that could be commissioned from a contract

Review only. No code was changed. Method: [commissioned subsystem](../rule_deep_review_v1.md#5-commissioned-subsystem). Twelve modules judged, the bound.

## How the candidates were found

The three on the card, then nine from a filter for files with no `Res`, `Query`, `Commands`, `World`, `Plugin` or `std::fs` outside tests, 120 to 800 lines and two or more tests (128 files; a short Python pass, about one minute), checked with `node tools/quality/clones.mjs find "solve|plan_|profile_|layout"` and the [module map](../codebase_index_v1.md).

Counts:

```
rg -c "#\[test\]" <file>
rg -l "\bSTEM::" src
```

Common to all twelve: **no fuzz target** in `tools/quality/targets.json`, and the local sweep index (`debug_runs/quality/sweep/index.json`) reads `fuzz: missing`, `mutation: pending`. So **no module has a mutation result, and none passes the rule's "harness first" test today.** None is marked ready.

## Table

| Module (`src/`) | Narrow surface | Written contract | Harness (tests; fuzz; mutation) | Single entry point | Mark |
|---|---|---|---|---|---|
| `combat/flight_kinematics.rs` | Yes: `Vec2`, enum, `f32` | [AD-0](../plan_air_defense_v1.md) names the profiles; no ranges or failure behaviour | 4 here, more through `combat/ballistics.rs`; none; none | No: `path_fraction`, `profile_altitude_m`, `profile_phase` (one production caller, `ballistics`), plus `profile_apogee_m`, `profile_tof_s` | needs harness |
| `gui/viewport_layout_solver.rs` | Partly: plain rects, but the calls emit viewport-authority traces and one type is a `Resource` | missing (module header only) | 3; none; none | No: five public functions | needs contract |
| `economy/logistics/routes.rs` | No: 2311 lines with systems (`Res` arguments), two `SystemParam`s and many route functions | missing for the file as a whole | 15 here plus the order tests; none; none | No | not suitable |
| `terrain/valley_axis.rs` | Yes: tiles and a height closure in, unit `IVec2` out | Module and function doc; no plan section | 4; none; none | One job: `downstream_by_ground`, with `downstream_across` and `span_normal` around it | needs harness |
| `systems/atmosphere/storm_class.rs` | Yes: `WeatherSample` and thresholds in, enum out | [Weather plan section 3 and W3](../plan_shared_atmosphere_weather_fire_v1.md) | 7; none; none | Yes: `classify_storm_with_context` (one production caller, `atmosphere/frame.rs`) | needs harness |
| `presentation/vehicle_grammar/chamfer.rs` | Yes: slices and arrays | One-line header; limits only in code | 2; none; none | Two: `chamfer_problem`, `chamfer_keeps` (one caller file, the voxel mesher) | needs harness |
| `economy/logistics/orders/road_queue.rs` | Partly: takes order-model `RoadTrip` and `Vehicle` | Module header | 3; none; none | `RoadQueue` and `following_speed`; one caller, `sim.rs` | needs harness |
| `terrain/generation/hydrology/erosion.rs` | Yes: slice, size, params | Header cites the book section; mass rule stated | 3; none; none | Yes: `erode_dem` | needs harness |
| `infrastructure/transport/spline.rs` | Yes: points and radius | missing beyond "turn-radius gate" | 2; none; none | No: three subdivide functions | needs contract |
| `construction/site_stage_transitions.rs` | Yes: enums and `f32` | Header: pure transition table | 7; none; none | Three small functions; one caller, `site_stage_tick.rs` | needs harness |
| `construction/dam_site_plan.rs` | Yes: tiles and ground closures in, plan out | Module header, four numbered rules | 9; none; none | Yes: `plan_dam_site` | needs harness |
| `strategic/frontline.rs` | No: the main entry is a system with `Res` arguments | missing here | 6; none; none | No | not suitable |

## The three commissions

Picked for a small surface, a contract that can be finished in one card, and a player-visible result. All three start by writing the harness, because none exists. Adoption needs no separate card: the callers and signatures stay.

Common to all three:

- One file changes, plus its own tests and one row in `tools/quality/targets.json`.
- Fuzz harness is a lib test with a fixed seed and a bounded case count, checking the invariants below, not the function against itself.
- **Done:** harness command passes; the fuzz target passes `tools/quality/production.py` through `tools/heavy.ps1`; mutation survivors (`tools/quality/sweep.mjs mutate 1 <file>`) are asserted or written off as equivalent with a reason; signatures unchanged; nothing outside the file and `targets.json` changed.

### 1. `terrain/valley_axis.rs`: which way the river runs through a footprint

- **Inputs:** `tiles`: 0 to 4096 tiles, coordinates within -100 000 to 100 000, duplicates allowed, one tile is 16 m. `ground_m(tile)`: `None` off the map, else -500 to 9000 m.
- **Outputs:** `span_normal`: `None` for no tiles; `+Y` when the x extent is at least the z extent, else `+X`. `downstream_by_ground`: `None`, `+normal` or `-normal`. `downstream_across`: the same, with a fallback.
- **Rules:** both sides are read along the lowest ground, rows 6 to 12 tiles out, then 6 to 24 if the mean differs by 0.01 m or less. Downstream is the lower side. The result does not depend on tile order. Adding one constant height changes nothing. Mirroring ground and footprint mirrors the answer when no two columns tie for lowest. The height closure is called a bounded number of times.
- **Decide on the card:** the fallback is `-Y` even when the span normal is `X`, so on flat ground a footprint long in z gets a "downstream" that runs along the dam (Traced; callers `construction/dam_barrier.rs` and `construction/rubble.rs`). Either keep it and say so, or fall back to `-span_normal`. The second changes behaviour and needs its own play check.
- **Failure:** no tiles or no samples gives `None`; no panic for any input; a non-finite height counts as no sample (new: today the code does not filter them).
- **Harness command:** `powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib valley_axis`
- **Fuzz filter:** `quality_fuzz_valley_axis`

### 2. `systems/atmosphere/storm_class.rs`: storm class of one weather column

- **Inputs:** `WeatherSample`: cloud, humidity, lightning 0 to 1; rain 0 to 500 mm/h; wind 0 to 100 m/s; pressure 850 to 1085 hPa. Thresholds from `WeatherTuning`, all finite and at least 0. `in_firestorm_plume`: bool. `vortex_influence`: 0 to 1.
- **Output:** one `StormClass`.
- **Rules:** priority is HurricaneClass, Thunderstorm, FirestormPlume, Developing, Clear. Depth is `max(0, 1013.25 - pressure)` hPa. Each threshold is inclusive (`>=`, and `<=` for the developing rain maximum). Raising lightning, cloud or rain never turns a Thunderstorm into Clear.
- **Failure:** non-finite cloud, humidity or lightning gives Clear, even with the plume bit set (today's behaviour). The card states what non-finite wind, rain or pressure do; today they only fail their comparisons. No panic.
- **Harness command:** `powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib storm_class`
- **Fuzz filter:** `quality_fuzz_storm_class`

### 3. `combat/flight_kinematics.rs`: altitude and phase along a flight

- **Inputs:** `class`: the eight `FlightClass` values. `u`: path fraction, clamped to 0 to 1. `range_m`: clamped to at least 1; test up to 2 000 000 m. `origin`, `target`, `pos`: within 100 km of the map origin. Speed 0 to 3000 m per step, step 0 to 60 s.
- **Outputs:** altitude in m, phase, apogee in m, time of flight in s.
- **Rules:** altitude is finite, at least 0 and at most `profile_apogee_m`. It is 0 at `u = 1` for every class and 0 at `u = 0` for the non-cruise classes. It is continuous in `u`. From the dive start the phase is Terminal. Phases never go backwards as `u` rises. `path_fraction` is 1 for a range under 0.001 m and always within 0 to 1; it measures straight distance from the origin, so a point behind the origin also reads positive.
- **Failure:** the card states the result for a non-finite `u` or position. Today `HypersonicGlide` returns its full 35 000 m for a NaN `u` while the ballistic classes return NaN (Traced; no caller known to pass NaN). Speed below 0.01 is treated as 0.01. No panic.
- **Harness command:** `powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib flight_kinematics`
- **Fuzz filter:** `quality_fuzz_flight_profiles`

Next in line: `construction/dam_site_plan.rs` (best harness and entry point, but a larger contract) and `vehicle_grammar/chamfer.rs`.

## Confirmed defects and hypotheses

- **Confirmed (Shown):** none; nothing was run.
- **Hypotheses (Traced):** the flat-ground fallback in `valley_axis::downstream_across`, and the NaN split in `profile_altitude_m`. Smallest tests: `downstream_across` on a z-long footprint with constant ground; `profile_altitude_m(HypersonicGlide, f32::NAN, 1000.0)`.
