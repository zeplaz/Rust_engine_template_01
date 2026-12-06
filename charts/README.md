# Review charts (kept copies)

Charts and stills from the 2026-12-04/05 review sessions, copied here so they survive `debug_runs/` cleanup
(`debug_runs/` is git-ignored) and the temporary session-notes folders. Regenerate with the scripts named per
folder; new charts from a review go into the matching subfolder.

| Folder | What | Made by |
|:---|:---|:---|
| `water_lab/r1`…`r5` | Headless water lab runs: `maps_*` (depth, speed, dh/dt, du/dt, Froude, flood envelope cell maps), `series_<river>` (reservoir volume, wet cells, discharge over time), `profiles.png`, `report.md` (hydraulics checks) | `python tools/sim_review/water_lab.py <label>` (source `debug_runs/water_lab/<label>/report/`) |
| `water_lab/game`, `game_pt4` | In-game cell maps vs headless (`--game`) | `python tools/sim_review/water_lab.py --game` |
| `water_visual/` | Water rendering: stills before/after (1–4), sheet rule old vs new on lab cells (5), true-level sheet check (6), numpy look prototype old vs new (`look_*.gif/png`, `strip_zoom.png`), flat-view frames (`flat_compare.png`), live DamFlood river showing the old blotchy look (`live_*.png`); lab GIFs old shader left vs new right for steady flow, reservoir filling and breach (`lab_*_old_left_new_right.gif`), new-look stills (`h_compare.png`, `v3_compare.png`) | `water_visual/scripts/` (`sheet_check.py`, `look_proto.py`, `lab_gif.py`, `damshots.py`; scratch scripts, paths inside may need editing) |
| `logistics/` | Truck legs: map, detail, retries before/after (DamFlood, seed 1234), truck timelines (`*_trucks.png`: actual km/h, leg progress, phase, bridge spans), stuck-truck watchdog rungs per truck over time + totals (`dam_after_trucks_stuck.png`), dam window crops | `tools/sim_review/chart_legs.py`, `chart_trucks.py` (dump sections `logistics_legs`, `road_graph`, `truck_track`, `truck_stuck`) |
| `power/` | Power graph attach before/after (DamFlood, seed, fixture), power lights map (`dam_power_lights*.png`: building / street / entrance lamps by state; `dam_lights_night_still.png`: DamFlood night, street lamps dark with no grid in the scene); sample grid flows by source type and islanding under missile strikes on transformers / substation (`grid_flows_strike_stages.png`, `grid_flows_by_source.png`) | `tools/sim_review/power_graph_chart.py`; `tools/sim_review/power_lights_chart.py` (dump section `power_lights`); `tools/sim_review/power_flow_chart.py` on `RUST_ENGINE_POWER_GRID_OUT=<dir> cargo test --lib power::sample_grid` exports |
| `ecology_flood/` | Flooded stands: counts and state maps over time, history, stills flooded → drowned → after | ecology_flood dump section + session chart script |
| `notes/` | The sessions' write-ups (cause → fix → checks) for water visuals, logistics legs, power attach, power lights, flood trees | — |

Large raw data (`derived.npz`, sim dumps, run logs) is not copied; it stays in `debug_runs/` and the notes folders.
