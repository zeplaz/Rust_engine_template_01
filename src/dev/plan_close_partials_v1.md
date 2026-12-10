# PLAN-CLOSE-PARTIALS-v1 — finish every PARTIAL / CODE READY row, then move on

**Written:** 2026-12-09 · **Owner:** whichever agent holds the lane (board §0 = power chat, §1 = parallel chat).
**Board:** [`coder_todos_v1.md`](coder_todos_v1.md) — this plan only orders and bounds the work; status lives on the board.

Goal: no row sits at PARTIAL / CODE READY for more than **3 rounds**. Each one ends DONE (numbers prove it),
or PARKED with an honest residual and a named reason. Then the lane moves to the next OPEN slice.

---

## 1. The round loop (the one way to work a lane)

```text
          ┌──────────────────────────── round N (one lane) ────────────────────────────┐
 pick ──► │ 1 CODE   ≤5 code changes, each with a filtered lib test (heavy.ps1)        │
 rows     │ 2 PLAY   exactly ONE playcheck for the lane's batch (heavy.ps1, background)│
          │ 3 SCORE  score_dump + only the charts the open checks name (--charts X)    │
          │ 4 READ   fill the batch table: pass / fail+number / skipped+why             │
          │ 5 DECIDE per row → DONE | FIX (next round) | CHART GAP | PARK               │
          └──────────────────────────────────────────────────────────────────────────────┘
                     │ all rows DONE or PARKED → next slice from the board (§3 below)
                     └ any FIX → round N+1 (only if N < 3)
```

### Rules that stop endless playtests

1. **No code change, no playtest.** A second playcheck with nothing changed is never allowed.
   Suspected flake → rerun **once** with `--seeds 3` and judge mean ± 2·stderr (TESTING.md multi-seed rule).
2. **One playcheck per round per lane.** Batch every row the lane has open into that one run (the §0 power
   table, or the §1 parallel five-check). Waiting rows ride along; they don't get their own run.
3. **≤5 code changes between playchecks**, but also **≥1**. A one-line tune is a change; a chart fix is a change.
4. **Lib test before playcheck.** If the behaviour can be asserted in a filtered lib test, it is — the playcheck
   then only confirms it in the real scene. A row that fails in the lib test does not go to a playcheck.
5. **Cap: 3 rounds per row.** After the 3rd failed round the row is **PARKED** on the board with: the last
   number, what was tried, the suspected cause, and what would unblock it. The lane moves on.
6. **Eye-only checks never loop.** Anything the dump cannot measure (night look, UI readability, "looks right")
   is split: the measurable part closes on numbers; the eye part goes to the **operator list** (§4) once, and
   the row is DONE for code.
7. **Chart gap ≠ extra playtest.** If a chart can't answer the check, fix the chart (it counts as one of the ≤5
   changes) and re-render from the **same dump** (`charts_all.py` / `score_dump.py` on the saved run). Only a
   missing *dump field* needs new code + the next round's playcheck.
8. **Charts are opt-in.** Render only the domains the open checks name (`--charts power`, `--charts chain` …).
   Copy kept charts to `charts/<domain>/<label>/`. New chart kinds are welcome when a check needs them
   ([`plan_review_charts_v1.md`](plan_review_charts_v1.md)); blanket rendering is not.
9. **Write the result before the next code.** Step 4 is filling the board table (batch id + numbers). No new
   code starts until the table for the last run is filled.
10. **Commit per round** by path on master, message names the round and rows.

### Decide (step 5) — one outcome per row

| Outcome | When | Board change |
|:---|:---|:---|
| **DONE** | Pass condition met in the playcheck numbers (close rule) | Row → done log with batch id |
| **FIX** | Fails, and the dump points at a cause | Stays PARTIAL; round counter +1; fix goes in next round's ≤5 |
| **CHART GAP** | Numbers exist but the chart hides them | Fix chart, re-render same dump, re-decide — no new playcheck |
| **PARK** | 3rd failed round, or needs operator/outside input | PARKED + residual + unblock condition |

---

## 2. Meta plan — close the partials (in order)

Two chats at most (board 2-agent rule): **Power** owns §0; **Parallel** owns everything else. No shared files.

### Phase A — code-only closures (no playtest needed; lib tests close them)

| Row | Lane | What closes it |
|:---|:---|:---|
| **DR-4** faction variants | Parallel | Code ✅ 12-09 (close on X-1 dump): sortie launches fly `preferred_drone_id(faction, role)`; test `dr4_sortie_launch_uses_faction_preferred_variant`. Doctrine-preference weighting (if wanted) → DR-9 |
| **DR-3** front-pool generation pick | Parallel | Pool draw picks the newest generation in stock (lib test) → DONE |
| Power attach e2e tests radius-era (§2) | Power | Port `game_loop_e2e`, `activation::bridge`, `spatial_district` to build a real graph → DONE |
| **AD-6/8** click-to-pan + priority picker | Parallel | UI wiring + input regression test; look → operator list |
| Compile fix 12-09 | — | ✅ `sim_run_dump_power` `json!` block hoisted |

### Phase B — Power + dam batch (one playcheck)

**Scenario:** `assets/scenarios/tests/dam_valley_full.scenario.ron` (12-09) — towns + prebuilt grids + the DF-1
dam built by logistics, impounded, operated, its hydro tied in (`HookupGrid`), then tie / overload / coal cut /
crest strike + flood / AI yard strike / town strike / AI recovery. One run checks power **and** dam together.
`dam_valley_power_town` stays for a quick power-only round.

```powershell
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam --scenario assets/scenarios/tests/dam_valley_full.scenario.ron --ticks 99999 --secs 1000 --min-secs 960 --charts power,dam_flood --frame 1800
python tools/sim_review/power_town_table.py debug_runs/rounds/<id>_debug_dump.json   # the batch table, same every round
```

Playcheck now logs memory every poll to `debug_runs/game_mem.log` (fsync'd) and stops **its own** game below
1.5 GB free / above 8 GB game commit (`PLAYCHECK_MIN_FREE_GB`, `PLAYCHECK_MAX_GAME_GB`) — the PC hard-froze
5 min into the 12-09 town run (Kernel-Power 41, no resource-exhaustion event; dump zero-filled).

#### Round 1 — batch `20261209_182041` (town scenario, before this round's fixes)

| Row | Result | Number | Decide |
|:---|:---|:---|:---|
| PG-11 | FAIL | P0 grids=1, 258 MW over the "open" tie, AI coal idle on its own island | **FIX** — tie switch landed on the AI plant feeder (fixed: `operate_switch::tie_link`) |
| PG-11b | FAIL | 4 loads / 32 MW stranded: 15 MW mills on 10 MVA xfmrs tripped at P0 | **FIX** — `drop_voltage_for_load`: loads > xfmr room take an MV drop |
| PG-13 | pass* | one grid at P1 — but only because the tie conducted from P0 | re-check |
| PG-14 | pass | owners [0,1] in dump; ring = eye | DONE on next run's chart |
| PG-16 | pass | dry coal 1, gas 60→89 MW | **DONE** (confirm in round 2) |
| PG-17 | pass | lights dump present | code DONE; night look → operator |
| PG-18 | pass | trips_total 40, xfmr rating 10 | **DONE** (confirm trips still come from town load, not mills) |
| PG-19 | FAIL | P3 share 0.56 vs 0.55 before | re-check with the tie fix (AI was repairing the player town) |
| PG-20 | skip | run ended before P4 | **FIX** — AI repaired / reclosed **other factions'** yards and switches (fixed: owner filter); longer run |

Round 2 code (≤5): tie switch pick · MV drop for big loads · AI owner filter · `HookupGrid` + full scenario ·
ops-strip zone widths (UI jank). Round 2 run: **not yet** (user: code first; PC froze on the attempt).

#### Round 2 — batch `20261209_212732` (dam_valley_full, no freeze, memory stable)

| Seen | Cause | Round 3 code (12-09) |
|:---|:---|:---|
| Dam never left S1Build | dam crew out of fuel, gravel ran out | `faction_start_dam_valley_full_v1.ron` (gravel 5000, 8 tankers); `WaitUntilSiteOperational max_ticks` so a stall times out into the dump |
| Pontoon washed out | floating margin too thin | `FLOATING_CURRENT_MARGIN = 0.2` + test |
| MV "comb" of parallel feeders; odd wire lumps | one feeder per transformer; 1 m staircase A* | radial MV trunk with taps, new feeder only when the trunk is full; turn cost in A*; 4 m route clearance |
| 10 MVA yards at 11–33 MW (P0) | LV drops of different yards shared 1 m cells; taps on yard edges | separate LV circuits; taps clear of footprints; voltage-matched tees only |
| PG-11 grids=2 but 126 MW interconnect | — | re-check on round 3 |
| Lines not clickable | — | power line card (voltage, owner, island, flow/rating, switch, condition) |
| Top bar text under the border | wrap + y overflow | fixed-width chips, no-wrap, y clip; Power / Weather cards; Intel zone dropped (tray tab) |

Round 3 run: the Phase B command above.

### Phase C — Parallel batch X-1 (one playcheck + the AD capture, parallel chat)

The §1 five-check plus the dam-scene rows that only need a run:

| Check | Row |
|:---|:---|
| AD-9 bands | `capture_ad_bands.py --seeds 3` (this *is* the AD run; counts as the round's playcheck for AD) |
| AD-11 coverage | stills from the same AD run → operator list for the look; code DONE |
| RD-8/9/10, congestion/grading | dam dump fields non-empty, else FIX (dump field) |
| Chain supply | `front_mean_supply` vs stall baseline |
| RL-10 | commit `charts/rail/dam/` from this dam dump → RL-10 DONE → RL-2 next |
| DamFlood river fill / breach / drain | `dam_flood` section of the same dump |
| Air stills intercept | `air_event_capture` stills from the AD run |

Rows that fail go to round X-2 / X-3, each ≤5 changes, then PARK.

### Phase D — partials with no batch yet (one round each, then decide)

| Row | First step |
|:---|:---|
| PH-1 (1x vs 10x) | two dumps at speed 1 / 10 from **one** build; compare in `score_dump --multi` |
| Water lab lake fill + moats | lab scenario run (per water-lab memory: lab first, then dam) |
| Power sample grid playable | scene wiring + repair → rides Power batch P-2 |
| Road mesh v2, APS S1/S2, V1 family sheets | look-only → code to DONE, look to operator list |
| EXEC-05 (ref books) | locked — leave PARKED |

### Phase E — then OPEN work

Power chat: back to board §0 order after PG-20 closes/parks (J-3 junctions, PG-6 residual).
Parallel chat: §5.0 order — DR-7 → RL-2 → chain residuals → DX-3/4 → U-3/5 → WS-1 (after PH-1).

---

## 3. Batch table template (paste into the board per run)

```text
Batch <lane>-<n>  run=<debug_runs/... id>  round=<1|2|3>  changes=<count>
| Row | Check | Result | Number | Decide |
```

## 4. Operator list (eye-only; handed over once, never looped)

PG-17 night town · AD-11 coverage look · AD-6/8 feel · UI-7 eye pass · road mesh v2 look · bridge/powerhouse
at dam toe · plant LOD / selection halo · VD-1 · shore ramp · APS S1/S2 Studio look.
