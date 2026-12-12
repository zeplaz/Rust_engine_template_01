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
  (save through `chart_out.save` / `savefig` → `charts/<domain>/<stamp>_<label>/`, pass `facts=` with the headline numbers), register it in `charts_all.py` if it reads a
  dump section, and add a row to `charts/README.md`. Read cell / dump data, not only screenshots.
- Balance: reuse an existing chart when it answers the question; add a new kind when none does.
  Retire a chart kind when its dump section goes away.
- Keep the chart, not the data: pictures and short reports in `charts/<domain>/`, raw dumps in `debug_runs/`.

## Review rounds ("review charts to iterate on chart quality")

Each round, in this order, until a round changes nothing:

1. **Layout first.** `python tools/sim_review/chart_check.py <run folder>`: every chart must be `ok`.
   The check runs on every save (`chart_out.savefig`) and flags text on text, legends / panel text
   over plotted points, axes on axes and text cut off at the edge; the verdict is in the chart's
   sidecar `<name>.json`. Fix the layout (move legends / summaries outside the map, give tick labels
   a gutter, zoom panels for dense clusters) before judging content. `CHART_STRICT=1` makes it fatal.
2. **Look at the PNG** for what the check cannot see: unreadable colours, a label that is clear but
   wrong, a zoom that shows the wrong place.
3. **Does it answer its question?** (Rule above, and "What makes a chart worth keeping" below.)

## Output layout

`charts/<domain>/<YYYY-MM-DD_HHMM>_<label>/` per run (label = `<scene>_<seed>` from playcheck /
`charts_all.py`). One stamp per run (`CHART_RUN_STAMP`), `run.json` in the folder (stamp, label, dump,
commit). Each `<chart>.png` has a sidecar `<chart>.json`: layout verdict, titles, axis labels and ranges,
legend entries, text on the chart, and `facts` (headline numbers the script passes). Agents read the
sidecar first and open the PNG when they need the picture.

## Interactive pages (only the most complex charts)

Busy maps where fixed labels cannot all fit also get a Plotly page next to the PNG (`<chart>.html`):
hover any mark for every field of the dumped object, zoom / pan, toggle layers from the legend.
Shared JS in `charts/_lib/plotly-<version>.min.js` (once per version); pages load it by relative path.
Builder: `tools/sim_review/chart_html.py` (`write_page`). Needs `pip install plotly`; without it the
PNG is still written. View locally with the `charts` entry in `.claude/launch.json`
(`python -m http.server 8765 --directory charts`) or open the file in a browser.

Opt-in list (add a chart here only when its PNG cannot show what a reviewer needs):

| Chart | Page | Status |
|:---|:---|:---|
| power network overview | `power_network_html.py` (written by `power_network_chart.draw`) | have |
| chain supply map (X3) | — | want |
| logistics legs map | — | want |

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
| chain | X2 strike cascade timeline, X3 supply map | `chain_charts.py` (`--charts chain`) | `chain_history`, `front_supply` (+ roads, legs, logistics, power) |
| air defence | AD band scoring (text) | `score_ad_bands.py` | `combat` |

## What makes a chart worth keeping (from the ones the user rated best)

Reference charts: `charts/power/grid_flows_strike_stages.png`, `charts/logistics/*_trucks_trucks.png`,
`charts/logistics/*_legs_detail.png`.

1. **Map + balance side by side.** Geography on the left (where), an accounting bar on the right (how much,
   supply vs demand, served vs dark). Neither alone explains the run.
2. **Stages or phases, not one snapshot.** Intact → hit → hit again; or per-entity phase bands on a time
   axis. Cause and effect are read top to bottom or left to right.
3. **Failures named on the map.** Struck node ×, dark load red, unreachable leg dashed with `×N failed plans`.
   The chart says *why*, not only *that*.
4. **Units and real numbers on the marks** (MW on links, km/h, tile = 16 m). Metric always.
5. **Same colour = same thing across charts**: power source types, logistics phases, faction slots. Put the
   palette in `chart_out.py` so cross-domain charts reuse it.

## Cross-domain charts — the chain (want, 2026-12-05)

The game's strength is the chain **power → production → logistics on roads → front supply → combat**,
with **air defence** protecting the chain and **missiles** cutting it. Single-domain charts cannot show a
break that starts in one domain and is felt in another. Each chart below answers one design question and
names the game element it should improve.

| # | Chart | Question it answers | Improves | Data |
|:---|:---|:---|:---|:---|
| X1 | **Chain Sankey per faction**: MW by source → plants (powered / starved) → units produced by tag → tonnes delivered → tonnes reaching front formations | Where does the chain lose the most? | Balancing plant power draw, truck counts, depot sizes | have: `power_flow`, `economy`; gap: per-formation supply received |
| X2 | **Strike cascade timeline** (extends `grid_flows_strike_stages`): stacked lanes sharing one time axis — MW served by island, plants starved, deliveries/min, front formations under-supplied, territory change — with strike ticks as vertical lines | How long until a transformer hit is felt at the front, and how long to recover? | Value of transformer targets, repair crews, redundancy links, generator backups | gap: `power_flow_history`, `economy_history`, `logistics_history` rings |
| X3 | **Supply map overlay**: road edges by v/c (have) + depots + plants coloured by power state + front segments coloured by supply cover (days of stock) + arrows of truck flow | Is the front starved because of power, road capacity, or distance? | Road placement AI, depot siting, front logistics orders | have: `road_flow`, `road_graph`, `economy`, `combat.front_segments`; gap: stock per formation |
| X4 | **Road demand vs freight purpose**: per busiest edge, veh/h split by cargo (fuel, ammo, construction, food) over time | Does construction traffic choke front supply? Do we need priority lanes or rail? | Order priority, rail vs road choice, junction design | have: `road_flow`; gap: cargo tag per traversal |
| X5 | **AD coverage vs what matters**: radar / launcher range rings over map with power nodes, plants, depots and bridges weighted by "chain value" (MW or tonnes through them); uncovered value in a bar | Does air defence protect what the enemy would hit? | AD placement AI, AD-9 site scoring | have: `combat`, `power_flow`, `road_graph`; gap: radar/launcher positions + ranges |
| X6 | **Missile track ledger**: per missile, launch → detected → engaged → intercept / leak → hit target type, as lanes; plus leak rate vs salvo size and range histogram | Where does AD leak: detection, engagement capacity, or interceptor stock? | Interceptor restock, radar placement, salvo doctrine | gap: per-missile track section (`air_tracks`) — DR-0 unified air vehicles is the natural source |
| X7 | **Power mix resilience**: per source type, MW available vs dispatched over the day (solar curve, wind gusts, hydro vs reservoir stage from DamFlood), with islands' reserve margin | Which mix survives a strike and a calm night? Does a breach take hydro offline? | Plant type balance, storage, dispatch order | have: `power_flow`, `dam_flood_history`; gap: power history ring |
| X8 | **Production bottleneck matrix**: plants × inputs heatmap (power, workforce, input stock, output storage full) per time bucket | Why is a plant idle — power, labour, input, or no outlet? | Production system tuning, storage sizing, truck pickup cadence | have: `economy.plants` snapshot; gap: per-plant starved-reason over time |
| X9 | **Truck time budget per faction**: stacked share of fleet time in to-pickup / loading / hauling / unloading / idle / stuck / detoured-by-closure, beside road v/c peak | Is the fleet short of trucks, or wasting them on bad roads? | Fleet size, road upgrades, unstuck watchdog thresholds | have: `truck_track`, `truck_stuck`, `road_flow` |
| X10 | **Damage-to-recovery map**: voxel damage / rubble / closed edges after strikes and floods, coloured by time to reopen, with the detour trucks took | What does a bridge strike or a flood really cost logistics? | Repair priority, bridge redundancy, flood risk siting | have: `rubble`, `ground_delta`, `logistics_legs`, `dam_flood`; gap: reopen tick per edge |

### Order of work
Status 2026-12-06: steps 1–3 partly done — `chain_history` (one shared row ring read from the collected dump,
instead of three per-domain rings) and `front_supply` sections; X2 + X3 in `tools/sim_review/chain_charts.py`.
1. **Rings first** (one `dump_<domain>_history` system per domain, ≤ 8 params, fixed-size ring at 1 sample / 10 sim s):
   `power_flow_history`, `economy_history`, `logistics_history`. These unlock X2, X7, X8 at once.
2. **X2 strike cascade** on the sample-grid fixture + a DamFlood run with a scripted transformer strike: the chain
   story in one picture, built from the chart the user already likes.
3. **X3 supply map** and **X9 truck budget** (mostly existing data).
4. **Formation supply received** (combat/logistics boundary: logistics publishes deliveries per formation; combat
   only reads) → X1 Sankey.
5. **`air_tracks` section** from the unified air-vehicle table → X6, then X5.
6. X4, X10 when the questions come up in play.

Cross-ref rule: a cross-domain chart **reads** several dump sections; it never needs a cross-domain dump system.
Join on tick (all rings share the 10 s cadence) and on tile coordinates (16 m).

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
