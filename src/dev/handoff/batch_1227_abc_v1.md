# 2026-12-27 A/B/C pickup and quality evidence

Master, one heavy job at a time. No promotion or additional live capture in
this code-only round. Evidence under debug_runs is local, not checked-in proof.

## Track A — contracts (no production edits)

- PG-20: PowerFlowBook.buildings owns eligible demand including disconnected
  loads; building_attach.rs owns attachment, ai/faction/power.rs consumes
  flow, short_island and NoRoad. Old Dam samples had 9/26.5 MW including
  disconnected terminal (17.5 MW, no nodes), not 9/9 MW. Preserve current
  MV and road contract. New Studio captures do not prove Dam P4 recovery;
  await fresh terminal node, margin, road and P4 evidence.
- PK-CHEM: Chemicals consumed by alumina/concrete; imports available, no
  domestic role. Existing kit stages reaction/separation/storage; require
  pipe rack under adopted design. Recommend abstract existing Oil, Water,
  Labour and Electricity inputs and generic Chemicals output for the game,
  rather than a new traded feedstock. Economy owner must adopt rates and
  kit activation. Player compares import/domestic, reserves space for
  yard/expansion and can see unmet inputs in operation. No rates adopted.
- TRADE-LEVELS: DirectedRelation/ FactionRelationBook::set_relation own
  existing state, site_access reads it, save overlay hydrates once. Recommend
  optional explicit per-directed-transfer-class permissions, legacy absence
  retains R0; treaty signing applies bilateral presets once; later manual
  channel changes persist. No separate alliance-level authority.

## Track B — code/evidence

BLD-HEADLESS: 12 Python tests, including checker unavailable, failed checks,
and promotion refusal; real checker rebuilt. Eight large facilities plus
two warehouses passed Studio and game draft checks twice with seed 1.
19.983 s first run, 20.259 s second; byte-identical, 40.93 MB; timing and
review sheet in debug_runs/studio_game_test/bld_headless_1227. Promotion
remains a separate sign-off. Checker missing fails closed; staging paths
must be direct validated children.

SCALE-LIMIT: 28 Python passed, 1 skipped, package boundary tests. Existing
grown-pad captures (frame timing, not mesh build timing):

| Plant | Bays | Equipment | Avg ms | P95 ms | samples |
|---|---:|---:|---:|---:|---:|
| Smelter | 213x113 | 23 | 11.14 | 15.58 | 886 |
| Fuel refinery | 250x160 | 32 | 14.31 | 18.88 | 962 |
| Steel | 300x140 | 30 | 17.38 | 23.20 | 1049 |
| Alumina | 140x90 | 15 | 9.06 | 11.91 | 1318 |
| Coal | 160x110 | 15 | 10.04 | 13.29 | 1175 |
| Gas | 72x48 | 4 | 7.81 | 9.97 | 1462 |
| Nuclear | 150x110 | 7 | 8.46 | 11.34 | 1330 |
| Cement | 90x60 | 8 | 8.02 | 10.68 | 1508 |

Source: grown_pad_queue_results.json and linked dumps. Save/reload, real
mesh time and 256/512/1024 m x 0/50/200 unit matrix remain missing.
PLOT-LOD-HEIGHT: followup exit 0, 5/5 placements, 23/23 equipment, 69
pre-LOD columns, max two storeys, sum 91; presentation max one at
5.3 px/tile. Two focused Rust tests pass. Independent package-rendered
height still not measured, so visual gate stays partial.

QUALITY-DIM-OVERFLOW: actual CLI accepted width 4294967300 as 4 before
repair. Checked u32 narrowing rejects it; checker exit 1 for overflow
and 65537x4, exit 0 for valid 4x4. Package tests 11 + 3 deterministic
harnesses pass. Bounds and manifest tests registered separately.

## Track C — observed plant feed evidence

Source: grown_pad_queue_results.json and linked power_flow snapshots.
Served consumer was connected; a near-zero wind offer is not a designed
brownout. MW shown as served/requested.

| Facility | Served MW | Brownout MW | Brownout observation |
|---|---:|---:|---|
| Smelter | 50/50 | 0/50 | wind .001223 available, 1 shed |
| Fuel refinery | 10/10 | 0/10 | zero output, startup timeout, no shed |
| Steel | 15/15 | .005130/15 | partial supply, no shed |
| Alumina | 21.25/21.25 | 0/21.25 | zero output, timeout, no shed |
| Cement | 18/18 | 0/18 | wind .000007983 available, 1 shed |
| Coal | n/a | n/a | producer, no consumer lamp; startup timeout |
| Gas | n/a | n/a | producer, no consumer lamp; startup timeout |
| Nuclear | n/a | n/a | producer, no consumer lamp; startup timeout; no nuclear source row in this dump |

Feed origins (served/brownout, metres): smelter (320,1848)/(1216,1824);
refinery (352,2376)/(1392,2352); steel (560,2248)/(1792,2224);
alumina (240,1448)/(832,1424); coal (464,1832)/(1136,1808);
gas (312,944)/(624,912); nuclear (448,1832)/(1088,1808);
cement (1448,736)/(1424,1008).
start_studio_plot_feeds_system waits for positive PowerPlant.current_output
even for variable wind and consumer-free producers. PowerPlant systems own
output; PowerFlowBook owns shed/served state. Scope followup to scenario
readiness and actual connected consumer for producer proof; never force grid
output or lamp. No rerun after correction yet.

PLOT-VARIANT-ASSETS: historic twin-hydrocracker root checks valid 24x20,
one built cell and ten units; rev_1 has only sim_profile (39 MW, 24
workers) and fails package checker exit 2. Existing outage study 24x11,
22 cells, nine units is not its same layout. Operator directs preservation
of historical fixture and a separate new test building inspired by it.
Do not invent a historical manifest or overwrite the fixture.
Successor draft now exists: `assets/staging/building_batch/pk7_twin_hc_successor`.
The Studio batch command reads the historical layout/profile, records their
SHA256 and moves the ten original kit instances by two bays to make room
for a new street hall. New 28x24 bay lot, 112x96 m; 39 MW equipment and
24 workers exactly match the numeric reference (79 MW including role power).
Both real checks pass, two draft runs 1.42/1.09 s and all hashes identical.
13 Python batch tests pass with a writable basetemp; no historical edits
or promotion. Visual review and pinned runtime placement remain.

## PQI and risk-ranked contract candidates

Baseline 3/1356 registered, 1353 missing, 1356 pending mutation,
931 missing files with local test markers, 422 without. These are counts
of registration, not coverage. Pilot export measured 202/429 region entries
(47.1%) in six Studio crate files. Followup 292/429 (68.1%); five registered
harnesses passing, 1351 unregistered, zero full-file mutation checkpoints.
No workspace coverage or composite index claimed. Isolated role probe
6/6 separate; cargo-mutants not available. Zero new clone blockers, five
existing Python parse skips in snapshot.

| Priority | Module | Independent assertion or gap / next adversarial case |
|---|---|---|
| 1 | studio_package/manifest.rs | Known SHA, sorted nested files, 64 byte mutations, wrong ID/revision and duplicate records (new); truncated manifest |
| 2 | studio_package/check.rs | Exact budget and checked integer boundary including >u32 input (new) |
| 3 | studio_package/limits.rs | limits_file_fixture_loads_in_rust; malformed versus absent limits |
| 4 | studio_package/bin/studio_package_check.rs | CLI exit 0/1/2 reproduction; add deterministic process test |
| 5 | io/save/construction_sites_overlay.rs | footprint_hollow_asymmetric_mask_and_revision_survive_save_reload; malformed save rejection |
| 6 | io/save/corridor_network_overlay.rs | a_road_built_after_a_load_keeps_the_saved_ones_in_the_graph; duplicate edge |
| 7 | construction/site_upgrade.rs | blocked_refit_rejects_atomically_leaving_the_site_intact; denied refit with reservations |
| 8 | infrastructure/utility/building_attach.rs | a_load_does_not_bridge_two_lines; ambiguous/disconnected load |
| 9 | entities/production/power/flow.rs | cutting_a_line_islands_the_wind_spur_and_rations_it; zero offer and reconnection |
| 10 | strategic/site/tile_occupation.rs | tile_occupation_book_rejects_sum_over_one; property across occupancy sequences |

Only the package pilot was measured here, not the engine candidates.
Bounds filter runs one test with fixed valid/invalid case table; manifest
filter one test with fixed 0..63 byte sequence and separately computed hash.
Wrapped sweep three package files passed, approximately one second total.
The coverage lane is now automated in production.py and CI using the
installed toolchain's LLVM tools, separate Cargo target, fresh profiles and
current export; no manual coverage ingestion required. Cargo-llvm-cov is an
optional maintained frontend, not a second score source. Scope the engine lane
separately before paying for an instrumented Bevy rebuild.
The automatic cold collector was 11 s, and its six per-file uncovered
region lists exactly matched the manual followup. LLVM's own summary for
those six files improved from 220/464 to 319/464 regions (47.41% to
68.75%), 177/346 to 253/346 lines (51.16% to 73.12%), and 23/55 to 34/55
functions (41.82% to 61.82%); no branch evidence. PQI keeps canonical summaries
separate from segment locations. 19 Node and 5 Python quality-tool tests
passed; CI uses the automated package lane.
Full wrapped production round subsequently exited 0 in 9m23s, including
the engine Cargo test build at 9m07s, one matched engine harness passing
in 0.03s, all five registered harnesses passing, zero clone blockers,
and automated coverage-guided selection of studio_package_check.rs
(no executed regions). PQI was generated at the end of this same round.
QUALITY-HARNESS-SCOPE is queued to measure narrower Cargo targets and
reduce unnecessary compilation overhead; not yet implemented.
