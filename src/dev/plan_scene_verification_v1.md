# Studio and DamFlood verification handoff

Planning only • 2026-12-19 • master 1f1bb1ec. Use node tools/validators/ticket_board.mjs ART-AUTHOR --brief for the active card. For the other 12 use the [December done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md). V1/D1/S1/V2 are proposed assignments.

## V1 • Evidence audit • C, read-only

Twelve cards closed at 1f1bb1ec. Only ART-AUTHOR remains PARTIAL in this batch. Counts are recorded suite results, overlap across filters and were not rerun in this review. The package and extent cards share playcheck evidence. Do not infer visual acceptance from it. For each row trace the production caller, match named assertions to acceptance criteria and recover exact revision, filters, passed/failed/skipped and logs. Rerun missing evidence after changes. Return one line per gap with path, expected/actual, smallest repro and parent ID. Distinguish missing evidence from a reproduced defect.

| Parent | Lead commit(s) | Reported Rust / Python | Follow-up check |
|---|---|---|---|
| ART-TILE-LIMIT / PAR-PKG | 4582c152 | 40 / yes | Trace every reader to shared limits. Round-trip 7×3 and >24 bays with an occupied far corner and empty interior. Rotate, place and reload. Over-budget input must fail visibly without truncation. |
| ART-KIT-EDITOR | 1fe14cb6 | — / 12 | On disposable kit edit, undo, verify in-place overwrite stays disabled, publish under a new ID and reopen. Failed write leaves original intact. |
| ACCESS-PROX | 62610102, 3973360d | 19 / — | Compare nearby disconnected road with valid tie. Preview and commit agree after rotation. |
| GLB-SPAWN | 28361d23 | 30 / — | Verify loaded mesh, scale, facing and single instance after reload. Compare missing asset fallback. |
| ACCESS-ROAD-WRITE | 62522fb9 | 185 / — | Attempt crossing a private approach and a legal adjacent line. Rejection leaves topology and costs unchanged. |
| PK-1 → PK-2 → PK-3 | e904cb44, b7236b04 | PK-5 Rust coverage / 20, 12, 15 | The 20 is Python for PK-1. PK-2 broader Studio run recorded 178 passed and 1 skipped. Identify the skip before claiming coverage. Compare authored, exported, reimported and game connector positions and unsupported reasons. Decorative ports imply no flow. |
| AI-MASK-PLACE | 0ba25ee4 | 187 / — | Same rotated sparse plan for player, AI and settlement. Compare occupied cells and usable gap against valid controls. |
| CAT-9-SIBLING | 31da810b | 16 / yes | Compare bill preview, cancel, funded replacement and insufficient stock. Check single debit and retained identity per contract. |
| ART-SIGN | a5cb7b39 | 50 / 34 | Compare baked sign on rotated walls at near/far zoom. Check mirrored text, duplicate draws and missing reference. |
| ART-AUTHOR | active board | — / 51 gate, 282 workstream | Headless Tk recorded green. Check all 15 destinations, DPI, keyboard and pointer at 1280×720 at 150%, contrast and far zoom. Human follows plan_artist_parity_followups_v1.md P1 checklist including draft return, focus and selection. Record observer, revision and captures. |

RD-LINE signature drift resolved at board refresh. Validator reported 223 tickets across 36 waves with zero errors.

## D1 • DamFlood extended playthrough • B

Own src/scenario/dam_flood/{fixture,scene_seed,mod}.rs. Preserve default seed 77, stage timing, benchmark and AD band runs. Add an opt-in extended fixture using existing scenario selection. Resolve sites relative to valley geometry, record actual coordinates and reject unsuitable sites explicitly. Keep all sites active together. Use normal construction and simulation requests.

| Site | Player action and stage | Observe locally |
|---|---|---|
| Upstream shore | S0–S2 inspect elevation and place low and high plots before filling | Compare wet extent and service loss at S3 with high control |
| Bank near dam | S1–S4 reserve entrance, attempt crossing, then connect legal road | Rejected preview and commit agree, legal route reaches network |
| Downstream crossing | Before S5 establish delivery and elevated alternative. After S6–S7 inspect disruption and choose detour | Record link state, route, deliveries and inventory before and after. Distinguish delayed from blocked |
| Far high ground | S4–S8 keep an independent served site running | Track local water and service to detect unrelated global changes |
| Floodplain | S8 inspect receded land before attempting repair | Separate dry ground, remaining damage and restored service |

Compare default and extended runs at matching stages. Keep the original hydrograph checks. Report missing coupling separately if water never affects a link. Never script the expected outage. Give the human tester coordinates and stage cues to pan between sites, pause and reconsider routing. Keep frontage and alternative corridors usable. Repeatable scripted actions cover branch comparisons while manual play verifies readable feedback.

## S1 • Studio comparison plot • B

Own src/scenario/studio_plot.rs. Trace Studio producer of studio_plot.json before changing inputs. Preserve the default small dry plot, massing slot, catalog state copies and optional strike. Add opt-in cases using existing request fields where possible. Agree any shared schema change with integrator first.

1. Load a disposable real Studio export and linked catalog control. Log package identity, rotation, slot and asset readiness. Distinguish fallback from successful ingest.
2. Size and space slots from rotated extents plus approach clearance. Compare sparse and dense plans at four turns in separate small runs. Check far bay, free courtyard, GLB, connector and sign alignment against the export. Report pad overflow explicitly.
3. Add adjacent legal and disconnected roads for the same design. Exercise preview, cancel, commit and blocked crossing through production tools. Compare sibling bill and replacement on a built copy. Preserve untouched control for comparison. Keep AI parity in focused tests if the plot lacks settlement systems.
4. Manual pass from Studio launch through return to draft. Check selection, camera framing, entrances and readable signs without obscuring the work area. Separate staged brownout/idle examples from live service evidence. Keep the fast default for iteration.

## V2 • Integration and verification • C then human

D1 and S1 can proceed independently after V1. One integrator owns shared harness selection, tools/sim_review/playcheck.py, scoring, docs and board. Trace existing dump sections including src/dev/sim_run_dump_dam_flood.rs. Reuse counts, add only missing observations through domain owners. Score by site/slot and stage in Python. Missing samples are evidence gaps. Never infer a pass from aggregate activity. Record exact opt-in commands when selectors are implemented.

Future commands from root, one heavy job at a time in background. Resolve working Python first (WindowsApps alias failed during review). Run ticket Python filters and wrapped Rust filters from the done log and active brief, then default and extended cases after code changes. Baselines follow.

~~~powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib dam_flood
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio_plot
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --view voxel --frame 600 --ticks 800 --min-secs 60
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene studio --ticks 200 --min-secs 20
node tools/validators/ticket_board.mjs
~~~

Check nonzero test selection and actual S8/asset readiness before accepting timing. Save each matrix and relevant captures before next run. Record revision, seed, case, command, stage, location, expected/actual and missing evidence. Limit to three rounds per row. File distinct reproducible defects as new tickets referencing closed IDs and leave P1 open for human sign-off. Roll back expanded cases by disabling opt-in selection.
