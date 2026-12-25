# Review charts (kept copies)

Charts and stills from the 2026-12-04/05 review sessions, copied here so they survive `debug_runs/` cleanup
(`debug_runs/` is git-ignored) and the temporary session-notes folders. Regenerate with the scripts named per
folder; new charts from a review go into the matching subfolder.

**Workflow.** Every review chart script saves through `tools/sim_review/chart_out.py` straight into
`charts/<domain>/<YYYY-MM-DD_HHMM>_<label>/` (one stamp per run, `run.json` says which dump and commit), so
nothing needs copying by hand. Each PNG gets a sidecar `<name>.json` (layout check verdict, titles, axes,
legend, text, headline `facts`) for agents. Review rounds start with the layout check:
`python tools/sim_review/chart_check.py` (newest run per domain). Folders without a stamp predate this layout. The most complex charts (opt-in list in `src/dev/plan_review_charts_v1.md`)
also get an interactive `<name>.html` (Plotly; shared JS in `charts/_lib/`). One entry point renders everything a dump supports:

```powershell
python tools/sim_review/charts_all.py                                   # latest dump -> charts/<domain>/<stamp>_<scene>_<seed>/
python tools/sim_review/charts_all.py --dump debug_runs/sim_review/dump_1234.json --label seed1234
```

Not every run: pass `playcheck.py --charts perf,dam_flood` (or `all`) when a run needs charts (label `<scene>_<seed>[_release]`). New chart kinds and the backlog: `src/dev/plan_review_charts_v1.md`. Agents use the MCP tools
`sim_review_charts` (render) and `sim_review_list_charts` (list) on the `rust-engine-art` server.

| Folder | What | Made by |
|:---|:---|:---|
| `water_lab/r1`…`r5` | Headless water lab runs: `maps_*` (depth, speed, dh/dt, du/dt, Froude, flood envelope cell maps), `series_<river>` (reservoir volume, wet cells, discharge over time), `profiles.png`, `report.md` (hydraulics checks) | `python tools/sim_review/water_lab.py <label>` (source `debug_runs/water_lab/<label>/report/`) |
| `water_lab/game`, `game_pt4` | In-game cell maps vs headless (`--game`) | `python tools/sim_review/water_lab.py --game` |
| `water_visual/` | Water rendering: stills before/after (1–4), sheet rule old vs new on lab cells (5), true-level sheet check (6), numpy look prototype old vs new (`look_*.gif/png`, `strip_zoom.png`), flat-view frames (`flat_compare.png`), live DamFlood river showing the old blotchy look (`live_*.png`); lab GIFs old shader left vs new right for steady flow, reservoir filling and breach (`lab_*_old_left_new_right.gif`), new-look stills (`h_compare.png`, `v3_compare.png`) | `water_visual/scripts/` (`sheet_check.py`, `look_proto.py`, `lab_gif.py`, `damshots.py`; scratch scripts, paths inside may need editing) |
| `logistics/` | Truck legs: map, detail, retries before/after (DamFlood, seed 1234), truck timelines (`*_trucks.png`: actual km/h, leg progress, phase, bridge spans), stuck-truck watchdog rungs per truck over time + totals (`dam_after_trucks_stuck.png`), dam window crops | `tools/sim_review/chart_legs.py`, `chart_trucks.py` (dump sections `logistics_legs`, `road_graph`, `truck_track`, `truck_stuck`) |
| `power/` | Power graph attach before/after (DamFlood, seed, fixture), power lights map (`dam_power_lights*.png`: building / street / entrance lamps by state; `dam_lights_night_still.png`: DamFlood night, street lamps dark with no grid in the scene); sample grid flows by source type and islanding under missile strikes on transformers / substation (`grid_flows_strike_stages.png`, `grid_flows_by_source.png`) | `tools/sim_review/power_graph_chart.py`; `tools/sim_review/power_lights_chart.py` (dump section `power_lights`); `tools/sim_review/power_flow_chart.py` on `RUST_ENGINE_POWER_GRID_OUT=<dir> cargo test --lib power::sample_grid` exports |
| `ecology_flood/` | Flooded stands: counts and state maps over time, history, stills flooded → drowned → after | ecology_flood dump section + session chart script |
| `perf/` | Frame time per sample window against the 33.3 ms (30 fps) line, and ms per frame per system (top 18, with the unattributed rest of p50) | `charts_all.py` (`perf`, `system_ms` dump sections) |
| `repair/` | Dam cells whole, hurt and broken over time; repair material billed against delivered; tiles given back | `chart_dam_recovery.py` (dump sections of the dam line and `site_repairs`) |
| `trucks_held/` | Trucks driving, held, loading and in the shed over time; why orders and trucks wait; trucks lost to the flood | `chart_dam_recovery.py` |
| `water/` | DamFlood timeline: pool stage vs crest, upstream/downstream storage, inundated / floodplain-wet cells, dam integrity, live / drowned / dead stands, stage markers | `charts_all.py` (`dam_flood_history` dump section) |
| `overview/` | Run timeline from the dump `history` rows: sites operational, deliveries, produced units, engaged formations, fire cells, frame ms vs 30 fps | `chart_run.py` via `charts_all.py --only overview` |
| `network/` | Road graph edges coloured by v/c (busiest), works lines, bridges, corridor link intents (connected / open / failed), network counters | `chart_run.py` via `charts_all.py --only network` |
| `economy/` | Produced by tag, plant states, depot stock, AI orders per faction | `chart_run.py` via `charts_all.py --only economy` |
| `chain/` | Cross-domain chain charts: strike cascade timeline (power → damage → plants → logistics → roads → front on one time axis, strikes/repairs marked, "felt after / recovered after" box) and supply map (roads by v/c, truck legs, sites by stock cover, front lines, formations by supply, front supply points by coverage). `bench_sample_grid/` = power test bench (strikes + repair crew), `visual_1234/` = seed 1234 war run | `tools/sim_review/chain_charts.py cascade\|supply` (dump sections `chain_history`, `front_supply`, `road_graph`, `road_flow`, `logistics_legs`, `logistics`, `power`); `playcheck --charts chain` |
| `notes/` | The sessions' write-ups (cause → fix → checks) for water visuals, logistics legs, power attach, power lights, flood trees | — |

Large raw data (`derived.npz`, sim dumps, run logs) is not copied; it stays in `debug_runs/` and the notes folders.
