# PLAN-REVIEW-CHARTS-v1 — charts that answer questions

Status: **ACTIVE** (standing practice, 2026-12-05). Owner: whoever reviews a run or lands a feature.

## Rule

- A chart answers a question about the sim (is water conserved? do trucks use roads? does AD leak?).
  Draw the one the question needs; do not render everything after every run.
- **Per-run charts, when necessary:** `python tools/sim_review/playcheck.py ... --charts perf,dam_flood`
  (or `--charts all`), or afterwards `python tools/sim_review/charts_all.py --dump <dump> --label <l> --only <domains>`.
  MCP: `sim_review_charts` / `sim_review_list_charts`. Off by default.
- **New chart kinds:** when a feature lands, a test fails in a way numbers alone don't explain, or a
  review looks at the game from a new angle, add a chart for it: plot function in `tools/sim_review/`
  (save through `chart_out.save` → `charts/<domain>/`), register it in `charts_all.py` if it reads a
  dump section, and add a row to `charts/README.md`. Read cell / dump data, not only screenshots.
- Balance: reuse an existing chart when it answers the question; add a new kind when none does.
  Retire a chart kind when its dump section goes away.
- Keep the chart, not the data: pictures and short reports in `charts/<domain>/`, raw dumps in `debug_runs/`.

## Catalogue (have)

| Domain | Chart | Script | Dump section |
|:---|:---|:---|:---|
| perf | frame time vs 33 ms, ms per frame per system | `charts_all.py` | `perf`, `system_ms` |
| water | DamFlood timeline (stage, storage, wet cells, breach, stands) | `charts_all.py` | `dam_flood_history` |
| water_lab | cell maps, river series, profiles | `water_lab.py` | headless lab |
| logistics | truck legs map / detail / retries, truck timelines, stuck rungs | `chart_legs.py`, `chart_trucks.py` | `logistics_legs`, `truck_track`, `truck_stuck` |
| ecology_flood | flooded stand counts / maps / history | `ecology_flood_chart.py` | `ecology_flood` |
| power | graph attach, lights, grid flows / islanding | `power_graph_chart.py`, `power_lights_chart.py`, `power_flow_chart.py` | `power`, `power_lights`, test exports |
| overview | run timeline: growth, output, battle, fire, frame ms | `chart_run.py` | `history` |
| network | road edges by v/c, works lines, bridges, link intents | `chart_run.py` | `road_graph`, `road_flow`, `corridor_links`, `rail` |
| economy | produced by tag, plant states, AI orders per faction | `chart_run.py` | `economy`, `ai` |
| air defence | AD band scoring (text) | `score_ad_bands.py` | `combat` |

## Backlog (want) — pick when the question comes up

| Domain | Chart idea | Data already in the dump |
|:---|:---|:---|
| connections | corridor link intents over time (map done in `network`) | `corridor_links`, `corridor_works` |
| roads | v/c over time, junction delay (snapshot map done in `network`) | `road_flow`, `road_graph` |
| rail | trains busy, hauls rail vs road, leg times, reverted-to-road | `rail` |
| economy | produced by tag over time, depot fill over time (snapshot done) | `economy` |
| power | supply vs demand by source over a run, islands over time | `power_flow` |
| air / radar | missile tracks: launch → detect → intercept / leak, radar coverage map, intercept range histogram | `combat` (needs per-missile track section) |
| AI | decisions and goal switches per faction over time (snapshot done in `economy`) | `ai` |
| battles | front cells / segments, engaged and fire-exposed formations series, territory per slot | `combat` |
| deployment / growth | sites by phase and archetype over time, HQ slots, damage stages | `construction`, `history` |
| terrain | ground delta / debris map, track wear | `ground_delta`, `track_wear` |
| fire | fire chain spread, fuel moisture | `fire`, `fire_chain` |

Sections without a time series need a `*_history` ring in the dump before a timeline chart is possible
(one `dump_<domain>` system per domain, `AGENTS.md` narrow-systems rule).
