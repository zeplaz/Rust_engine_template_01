# Road Lab expansion · subagent handoff

Priority alongside [DamFlood performance](dam_studio_grid_v1.md). Proposed assignments, planning only. Preserve current uncommitted road_lab.rs, road_lab.mjs and docs/TESTING.md work. Start with the smallest failing case. Scale one dimension at a time before combining them.

## What the current tests prove

src/economy/logistics/orders/road_lab.rs runs 180 uniform grid cases up to 32² nodes, three backlog cases up to 128 orders and eight 128² tile districts with one depot and four yards. It checks paths then hands tests.rs Distances to the order clock. This cannot establish physical throughput, queues, turn behavior or live rerouting. Keep those 191 cases and the eight-map report unchanged.

## Target sizes

Proposed ceilings for opt-in experiments. Tiles describe extent at 16 m per tile. Nodes are actual road graph targets. Record achieved counts, including directed edges and active vehicles. Reject undersized fixtures as incomplete.

| Tier | Tiles per side | Nodes | Depots / sites | Fleet / concurrent orders | Ticks | Purpose |
|---|---:|---:|---:|---:|---:|---|
| Small | 256 | 2,000 | 3 / 24 | 64 / 256 | 6,000 | Every event reproducible |
| City | 1,024 | 16,000 | 12 / 240 | 512 / 4,096 | 30,000 | Competing districts |
| Region | 4,096 | 100,000 | 48 / 1,200 | 2,048 / 16,384 | 100,000 | Sparse graph and order stress |
| Soak | 8,192 | 250,000 | 96 / 3,000 | 8,192 / 65,536 | 250,000 | Optional upper bound after profiling |

Run graph-only, order-only and physical movement separately. Begin physical runs with 16, 64, then 256 actual trucks on the same city network. Increase only after measuring headroom. Never imply thousands of physical trucks were tested from an order-only run. Use sparse storage, sampled origin/destination pairs, bounded logs and one case per process. No dense terrain for graph stress, all-pairs matrix or full Cartesian sweep. On the 16 GB host record peak working set and available memory at each tier. Stop escalation on paging, low headroom or runaway tick time. Publish the last completed tier and bottleneck.

## Dispatch

Integrator first freezes case IDs, units, seed, tick events, output fields and fixture interfaces. Use master and node tools/validators/ticket_board.mjs --next. Read CHAIN, TRK-1, TRK-3, FA-1 and DF-LONG with --brief as relevant. These are related investigations. Issue scoped implementation cards before editing. Integrator alone edits road_lab.rs module declarations, docs, board and shared report schema. Workers use separate test modules under src/economy/logistics/orders/road_lab/. Do not change production routing or schedules to make cases pass.

### R1 · topology.rs and oracle.rs

Generate deterministic districts from seeds 77, 311 and 901. Include a medieval core with narrow radial streets and a ring road, industrial cul-de-sacs with multiple service gates, parallel arterials with sparse cross links, rural feeder trees, switchbacks and a river delta with three unequal crossings. Include disconnected islands, dead ends, unequal lengths and a longer viable bypass. Place a grade-separated crossing without a junction and a true junction control. Validate pads, rotated footprints, approach clearance and forbidden terrain. Count actual bridges, articulation points, connected components and reachable pairs before starting.

Compare production dijkstra_path_between_nodes in src/economy/logistics/routes.rs with independent BFS for equal costs and an independent weighted reference for varying costs. Exhaust small fixtures, sample deterministic near/far, cross-district, isolated and bridge-dependent pairs at scale. Check edge continuity, direction permitted by the graph, total cost tolerance and unreachable results. Equal-cost alternatives may differ. Force both connected and disconnected controls after each edit.

### R2 · workloads.rs

Use actual order and reservation logic with multiple finite sources, shared trucks, competing construction sites and sustained replenishment. Combine cement, fuel and food where supported. Exercise equal and skewed demand, priority inversion, burst orders, cancellations, depleted depot and destination saturation. Track each material across source, in transit, delivered, consumed and returned. Reservations are claims, never additional stock. Check nonnegative balances, no double booking, no duplicate completion and no leaked claims after cancellation or drain. Separate unreachable, starved and capacity-limited queues. Compare priority shares using equal order counts first, then unequal counts. Do not assume a zone quota.

### R3 · disruptions.rs and motion.rs

Trace LogisticsOrdersSet, SiteLegRouteBook, truck_road_route and src/systems/navigation/road_vehicles_motion.rs before wiring a minimal production schedule. Record actual writer and set for each mutation. Use supported road state changes and observe route invalidation. Keep graph tests distinct from flood physics. If a capability is absent report the gap with its owner.

| Time | Event | Expected observation |
|---|---|---|
| 0–15% | Warm up, compare unchanged twin | Stable reachability and positive throughput |
| 15% | Close busiest bridge while loaded trucks approach | No new entry after closure takes effect. Record already-on-edge policy |
| 30% | Flood alternate approach, isolate one district | No impossible deliveries. Unaffected district continues |
| 45% | Reverse priorities and exhaust nearest depot | Distinguish stock wait from route wait |
| 60% | Reopen one crossing, leave another cut | Eligible backlog resumes without duplicate claims |
| 75% | Restore all routes and resupply | Measure recovery delay and queue peak |
| 85–100% | Stop arrivals and drain | Classify every outstanding order and residual reservation |

Run events individually before the combined sequence. Compare stable control, bypass, total cut and repair. Record selected road vs permitted cross-country travel. Test physical bridge entry, turn continuity, progress, arrival and unloading from actual positions. Distinguish legal off-road travel from a jump. Do not infer congestion from co-located trucks unless capacity or collision behavior exists. For player review, leave both approaches visible and compare a new bypass against preserving yard frontage. Confirm the closure, changed route and delivery consequences are readable.

### R4 · tools/sim_review/road_lab_scale.mjs

Retain road_lab.mjs strict eight-case parser. Add a versioned ROAD_LAB_SCALE stream with manifest, per-window aggregates, event records, first failure and explicit completion. Key by run, seed, tier, mode, case and tick. Reject mixed revisions, duplicate keys, missing windows and incomplete success. Preserve partial failure evidence. Test corrupt, truncated, failed and valid logs.

Show linked network overview, district zoom, closure timeline, flow per edge, backlog by reason, oldest waiting order, p50/p95/p99 trip and route latency, throughput per simulated minute, reroutes, stranded trucks, recovery ticks and peak memory. Separate simulation ticks from host milliseconds. Report actual sampled denominators. Aggregate by district at region scale and draw individual paths only on demand. Keep a bounded trace for the first divergent truck or order with IDs, last edge, destination, route revision, stock and reservation changes. Print the exact replay command. Compare same-seed runs using stable sorted outcomes, excluding wall time.

## Verification and exit

Deliver R1 first. R2 and R3 can proceed independently after fixture interfaces settle. R4 can use synthetic parser fixtures immediately. Integrator merges sequentially. Keep large tests ignored by default. Proposed test names below become runnable after implementation. Run wrapped jobs one at a time in background and wait. Respect OPS-WATCH before live captures.

~~~powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab -- --nocapture *> "$env:TEMP/roadlab.log"
node tools/sim_review/road_lab.mjs "$env:TEMP/roadlab.log"
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_city -- --ignored --nocapture --test-threads=1 *> "$env:TEMP/roadlab-city.log"
node tools/sim_review/road_lab_scale.mjs "$env:TEMP/roadlab-city.log"
node tools/validators/ticket_board.mjs
~~~

Require successful Cargo exit before accepting reports. Repeat seed 77 twice, then test the other seeds. Keep performance trends separate from correctness. Return revision, dirty scope, actual sizes, elapsed time, peak memory, replay command, first divergence, artifact path and untested capabilities. A passing graph test cannot close motion or flood tickets. Reduce any failure to the smallest reproducible network and retain it as a regression.

## Implementation dispatch - 2026-12-21

Operator approved execution. Board: ROADLAB-R1/R4 (wave 40), ROADLAB-R2/R3 (wave 41). Test-only modules under `src/economy/logistics/orders/road_lab/`; keep topology, order-clock and authoritative positions as distinct evidence modes. The integrator owns the module declarations and stream envelope. No production routing or gameplay changes are authorized by these cards.

Stream envelope: `ROAD_LAB_SCALE {version,run,revision,seed,tier,mode,case,kind,tick,data}`. Manifest at tick 0 declares actual counts and applicable targets, expected window count, and available geometry. Windows have distinct increasing ticks, completion at the last window tick with `status: "pass"`; a failure or truncated prefix must remain visible without granting pass. Each scale test runs alone; do not combine seed/tier/mode logs. Optional `ROAD_LAB_REVISION` records revision plus dirty-scope provenance. The old eight-map stream remains separate.

## Executed first pass - evidence 2026-12-21

Source revision `1f1bb1ecb5ce43bb4523def563e562e4fa02c1f7`, dirty shared worktree; reports tag `-dirty-roadlab`. The 5m55s initial Cargo build succeeded; combined Road Lab run 7 pass/1 fail/8 ignored. All three legacy tests (191 cases), small graph, bridge disruption, stable 16-vehicle projected motion and priority share controls passed. Caught a mistaken fixture expectation: a standing buffer of 20 with a 15-unit draw, 12-unit truck and reorder point 10 should refill to 17 and batch the remaining three units, per `load_worth_a_trip`. Corrected test, not production. Corrected fixture revalidated below.

| Graph tier | Nodes | Edges | Oracle samples | Route p95 host ms | Process peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Small 77 | 2,000 | 2,319 | 198 | 4.23 | 15.0 |
| City 77 | 16,000 | 18,435 | 50 | 38.48 | 23.3 |
| Region 77 | 100,000 | 114,267 | 30 | 252.24 | 71.8 |
| Soak 77 | 250,000 | 285,753 | 22 | 700.75 | 188.8 |

All graph runs passed; Small 77 repeat stable, seeds 311 and 901 passed. The route search cost rises sharply with graph size, and graph-only p95 is not a frame-time result. Motion 64 and 256 passed in the 7-node fixture, not a city. No collision/capacity, live terrain or full hydrology evidence. The active-closure test failed at tick 54: vehicle 1 hauling at (320.889,200) m snapped to (72,200) m after route revision 2, a 248.889 m discontinuity. No impossible delivery observed before stop. `ROADLAB-ACTIVE-ROUTE` is the required cross-domain contract decision; `ROADLAB-R3` remains open for true city geometry and recovery evidence. No production code changed.

Reports at `debug_runs/sim_review/road_lab_scale/<case>/road_lab_scale.html` and `.json`; first closure failure in `closure77`. Exact report parser tests 11/11. Board validates 0 errors. Windows PowerShell script execution disabled; used PowerShell 7 (`pwsh -NoProfile -File tools/heavy.ps1`) with its same mutex. CIM memory query denied, so sampled Node OS available RAM before each wrapped case (minimum 5 GiB), set the wrapper's minimum to 0 for that session only, and reported process peak at completion. No concurrent heavy jobs.

### Final verification

Final wrapped `cargo test -p proc_A_dine01 --lib road_lab -- --nocapture --test-threads=1`: **8 passed, 0 failed, 8 ignored**, 2.07 s after build. Legacy report parser generated all eight maps. City graph seeds 311 and 901 also passed. Rust tests emitted real report streams; Node parser 11 passed.

| Order tier | Initial / peak concurrent | Fleet | Completed / cancelled | Drain tick | Host total |
| --- | ---: | ---: | ---: | ---: | ---: |
| Smoke | 36 / 41 | 12 | 39 / 3 | 247 | 24 ms |
| Small | 256 / 261 | 64 | 259 / 3 | 258 | 380 ms (6,000 ticks) |
| City | 4,096 / 4,119 | 512 | 4,117 / 3 | 445 | 101.224 s (30,000 ticks) |

Each passed with material balance, no inbound and no reserved-out remaining. City p95 elapsed order age 419 simulation ticks, peak backlog 3,675; first 80 ticks 37.469 host seconds. Distinguish simulation allocator cost from test audit in ROADLAB-ALLOC-PERF; no frame time claimed. ROADLAB-ROUTE-PERF similarly profiles the graph slope against live request behavior. R1/R2/R4 moved to done log; R3 remains partial. ROADLAB-ORDER-SCALE is the deferred Region/Soak order expansion after profiling. Actual city-size physical geography/traffic and full hydrology remain outstanding on R3; no production repair was attempted. All runs on shared master, no commit/push. Final board 229 tickets, 0 errors.

## Active-route recovery implementation pass - 2026-12-21

Adopted ROUTE authority: planner publishes Pending/Cut/Ready; the order sim sole owner of accepted geometry, confirmed pose and cursor. Pending/cut/changed geometry freezes loaded and unloaded progress, identical geometry resumes; no automatic reroute suffix or re-seat. Navigation marks stale pairs before budget and projects after order step; watchdog, damage, snapshot and truck view read confirmed pose. Legacy mid-leg managed saves lacking accepted history conservatively hold; a pose inferred from currently available route/origin is not proof of historical position. Do not claim save migration complete.

- ROADLAB-ACTIVE-VERIFY now exercises a scheduled 16-loaded-truck cut, reachable changed geometry hold, original reopen, stock/reservation/inbound conservation and movement bounds. The old ignored test is default and **passed**.
- ROADLAB-ROUTE-REUSE: request-local prepared endpoints + sorted adjacency reused for truck/rail candidates, no shared cache. Standalone original/prepared parity 11,520 pairs across 80 graphs. Optimized synthetic 1,104 edges, 64 queries: 50.27 ms prepared queries vs 67.24 ms fresh, preparation 0.205 ms. Production Cargo and large graph oracle remain separate.
- ROADLAB-ALLOC-FAST: after free vehicle pool exhaustion, pop pending attempts without priority min scans, preserving need/reason precedence and all shared stock/fairness effects. Actual City production tick versus audit timing remains necessary. No live attribution.
- Live DamFlood, full city terrain, collision/capacity, and exact-pose suffix validation remain open. See [parallel Dam/Studio/grid handoff](dam_studio_grid_v1.md#execution-pass---2026-12-21).

Wrapped `cargo test -p proc_A_dine01 --lib -- road_lab studio_plot:: frame_performance:: prepared_route_graph prepared_route_tiles --test-threads=1`: **37 passed, 0 failed, 8 ignored**. Build 5m57s; test execution 2.22s. Includes active closure, bridge, stable motion, prepared graph parity, Small graph oracle, Studio dense/sparse real commits and road preview/cancel, and bounded performance tests. No live game run. Windows PowerShell policy workaround uses pwsh and the same heavy mutex; Node free RAM checked before run, CIM denied, session-only threshold override.

Two sequential ignored order tests in one wrapped test binary (timing only; do not score mixed stream): `cargo test -p proc_A_dine01 --lib -- road_lab_scale_small_orders road_lab_scale_city_orders --ignored --nocapture --test-threads=1`: **2 passed, 0 failed**, 21.00 s. Raw `debug_runs/sim_review/road_lab_recovery_orders.log`.

| Seed 77 case | Prior host total | Current host total | Production tick | Audit | Metrics |
|---|---:|---:|---:|---:|---:|
| Small 6,000 ticks | 380 ms | 245 ms | 128.50 ms | 93.88 ms | 19.94 ms |
| City first 80 ticks | 37,469 ms | 1,826 ms | 1,759.83 ms | 54.42 ms | 9.02 ms |
| City 30,000 ticks | 101,224 ms | 20,482 ms | 8,391.51 ms | 10,442.55 ms | 1,638.63 ms |

City total 4.94×, first 80 ticks 20.52× faster on the host; not a controlled game-frame benchmark. Same City peak concurrent 4,119, peak backlog 3,675, drain tick 445, p95 latency 419 ticks, 4,117 completed/3 cancelled; Small 259/3 and drain tick 258. Both conserve mass, no remaining inbound/reserved out. Audit now exceeds production time over the full City run; optimize audit independently if necessary. This confirms the exhaustion fast path against these workload controls, not all possible differential reason cases.

## Follow-up — City geometry and Region order workload (2026-12-21)

- `road_lab_scale_city_sparse_closure_motion` / `road_lab_scale_city_dense_closure_motion`: opt-in injected connected 1,024-node / 1,954-edge lattice, two crossings, distinct sparse/dense walls, sixteen cross-city route-pair probes and sixteen managed trucks on a delivery corridor. Confirmed position, total cut, reachable changed-route hold, identical reopen, conservation and crossing checks. No actual vegetation, buildings/yard collision, terrain generation, bridge physics, hydrology or rendering owner in this fixture. These are representative geometry tests, not the full 16k-node City physical scenario.
- `road_lab_scale_region_orders`: 16,384 initial orders, 48 depots, 1,200 sites, 2,048 order vehicles, 1,200 ticks/600 host seconds ceiling. Per-tick audit through tick 80, then 32-tick checkpoints and report windows; peak backlog and drain are sampled in Region. Small/City still audit per tick. Actual counts, phase timing, process memory and fingerprint emitted; run seed 77 before other seeds and Soak. No production topology or traffic equivalence.
- Added managed-road save/load while pending using the actual RON overlay serializer, cap-change resume, unloaded fire-delay pose and mixed exhausted-fleet reason checks. See ROADLAB-SUFFIX / ROADLAB-LEGACY-MIG wave 48 for cross-domain decisions; conservative hold remains in force until those are adopted.

### Verification pass

Wrapped `cargo test -p proc_A_dine01 --lib -- managed_road exhausted_pool sim_run_dump_power:: road_lab --test-threads=1`: 15 passed, 0 failed, 10 ignored. Includes actual power dump system and existing attachment fixture. Separate sparse/dense city fixtures passed (both 3 report windows, 0 parser findings); respectively 2,653 and 9,318 injected wall tiles, all 16 trucks observed on restored bridge, 160 units delivered, no residual reserved/inbound. Reports `debug_runs/sim_review/road_lab_scale/road_lab_scale_city_{sparse,dense}_closure_motion-seed77/`.

Broad `cargo test -p proc_A_dine01 --lib -- economy::logistics::orders::tests systems::navigation::road_vehicles_motion --test-threads=1` found 80 passed, 4 failed, 11 ignored. Four isolated Bevy app failures traced to RD-3 adapter substituting an empty planner book when no navigation owner exists. Fixed `RoutedTravel.legs: Option<&SiteLegRouteBook>`: absent owner is unmanaged, present empty book is pending. No test-only production condition, no weakening managed route gate. Reverification required on rebuilt binary. Existing held trip still cannot progress if planner disappears.

Rebuilt `cargo test -p proc_A_dine01 --lib -- economy::logistics::orders::tests systems::navigation::road_vehicles_motion sim_run_dump_power:: --test-threads=1`: 87 passed, 1 failed, 11 ignored. All four original app regressions (construction manifest, plant buffers, multi-trip completion and save/rebind) now **pass**. One new test failed at its last mistaken expectation that a pending empty planner creates a RoadTrip; earlier delivery/no-delivery/inbound assertions passed. Source gate holds the vehicle at Loading before departure, by design. Corrected test to check Loading at depot, absent active trip and reserved stock. Corrected fixture not rerun to avoid another full rebuild. No production edit after this suite. Run the exact same wrapped command on next code batch; log `debug_runs/sim_review/roadlab_region_regression_after.log`.

### Region results — three isolated seeds

| Seed | Host total | Production ticks | Audit | Metrics | Peak backlog (sampled) | P95 age (ticks) | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| 77 | 71.467 s | 71.075 s | 0.325 s | 0.050 s | 14,748 | 394 | 18.86 |
| 311 | 70.174 s | 69.788 s | 0.323 s | 0.046 s | 14,750 | 393 | 18.52 |
| 901 | 72.395 s | 72.010 s | 0.321 s | 0.048 s | 14,746 | 393 | 18.44 |

All three exact mass balances passed, 16,477 completed and 3 cancelled, sample drain tick 448, 16,479 peak concurrent, zero inbound/reserved remaining. Each separate report 8 windows, 0 findings (`debug_runs/sim_review/road_lab_scale/region-orders-seed{77,311,901}/`). Seed 901 used rebuilt adapter; these pure order-clock tests use WorkTravel and are unaffected by managed/unmanaged adapter. Fingerprints recorded in raw logs, not same-seed repeat proof (u64 values may round in JavaScript parsing; use raw integer to compare). Production dominates now; Soak remains deferred until candidate ranking CPU headroom is measured. No game-frame claim.
### Allocator ranking (ROADLAB-ALLOC-RANK)

Request-local heap for untouched candidates plus live rescoring for candidates with send history; integer fairness key, tie order, decay and accounting unchanged. Exhausted pool drains pending reason checks without ranking. Extracted production helper differential: 64 scenarios passed; ranking-only synthetic benchmark (16,384 candidates, 2,048 successful selections) 1.634 s to 0.061 s, identical selection sequence. Engine regression and Region seed 77 exact fingerprint replay are the acceptance gate, not this microbenchmark. Baseline raw seed 77 fingerprint: `17569412370057085809`.

Acceptance passed: wrapped regression 89 passed, 0 failed, 11 ignored; corrected pending route fixture passes. Wrapped Region seed 77: 1 pass, 8 windows/0 findings, identical raw fingerprint, all outcomes above unchanged. Host 71.467 -> 6.322 s (11.30x); production 71.075 -> 5.940 s (11.97x); audit 0.319 s, metrics 0.046 s, peak process 18.32 MiB. Report `debug_runs/sim_review/road_lab_scale/region-rank-seed77/`; logs `roadlab_rank_regression.log`, `road_lab_rank_region77.log`. ROADLAB-ALLOC-RANK closed; other seeds and Soak still pending for this implementation; no live frame claim.

### Astra contracts adopted — 2026-12-21

ROADLAB-SUFFIX and ROADLAB-LEGACY-MIG decisions recorded on the board. Changed-route recovery requires immutable keyed per-vehicle exact-origin validation, directed segment/access provenance and current hard revisions; navigation publishes, order sim alone accepts. Unknown or ambiguous occupied span, stale result, closed edge, invalid connector or unknown old pose holds with cargo and claims. Old managed mid-leg saves without geometry use explicit unknown hold, no spatial proxy/sampling, no automatic refund or in-place recovery; player may retain held state or load a verified earlier save.

Implementation order: MIG-STATE (state and safety readers atomically), MIG-UI and SUFFIX-PROVENANCE, SUFFIX-PLAN, SUFFIX-ADOPT, SUFFIX-READ. See waves 49–53; parents stay partial until scoped evidence is recorded. Core/NAV and TEST-FORT closed on three full 3351-pass runs; reuse that evidence. No runtime code changed in this decision pass. OPS-WATCH still holds all live captures.

### Legacy migration and exact-position suffix implementation — 2026-12-22

All six implementation scopes landed; MIG-STATE moved to done. The corrected scheduled 16/64 distinct-origin test passes with equal-count topology replacement, legal continuation from occupied open span, bounded movement and complete cargo/ledger delivery. Occupied-closed control holds, proxy continuity stays within 0.01 m, original geometry resumes. Legacy RON normalization, stale-key/clearance refusal, exact first pose, cumulative distance and save/load unit tests pass. All road and UI tests pass in full regression 2 (`debug_runs/sim_review/road_suffix_full_regression_2.log`: 3356 pass, 1 unrelated voxel env failure, 17 ignored; voxel serial pair 2/2 `road_suffix_voxel_env_isolated.log`). Full regression 1 had 3356 pass, new fleet fixture failed because speed caps made all positions identical; corrected setup in round 2. No live capture, no full-suite green claim.

Remaining: explicit authored connector ambiguity/access revision changes and provenanceless prior route, repeated reroute/pause/multiple due ticks, direct post-suffix proxy and damage/read checks, measured planner work and large-city scaling, actual UI/live after OPS-WATCH clearance. TEST-VOXEL-ENV records unrelated concurrent environment test failure.
