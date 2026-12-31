# AUDIT-ORDER: system order that bypasses named sets

Review only. No code was changed. Method: [coupling audit](../rule_deep_review_v1.md#1-coupling-audit), Order.
Scope: all of `src`, one pass. Test files and `#[cfg(test)]` code are left out. Line numbers are from the shared checkout on the day of the run; other people are editing `construction`, `gui/hud`, `render/pixel_world` and `economy/logistics/orders`, so check the symbol name if a line has moved.

## Commands

```
python tools/validators/sole_writer_check.py --fail
python order.py      # edge parser, listed at the end of this file
```

The writer counts come from a second short script: every `add_systems` call in a per-tick schedule, each system whose tuple chain has no `.in_set(`, and whose own parameters hold `ResMut<_>` or `&mut Component`.

## Totals

`.after(` / `.before(`: 992 calls in 170 files (1059 lines with test code). Each call is expanded to one edge per (subject, target) pair: 1664 edges.

| Edge kind | Count |
|---|---|
| Ends on a `SystemSet` (correct, counted only) | 627 |
| Set ordered against one system | 8 |
| System to system, same top-level folder | 851 |
| System to system, across folders | 156 (128 distinct pairs after folding generic copies) |
| Ends on a Bevy engine system (`camera_driver`, `main_*_pass_3d`) | 16 |
| Target not resolved by the parser: name is a re-export; five are `render` to `gui`, one `gui` to `gui` | 6 |

Per folder of the ordered system:

| Folder | to set | same folder | cross folder | other |
|---|---|---|---|---|
| ai | 10 | 7 | 5 | 0 |
| audio | 4 | 0 | 0 | 0 |
| combat | 52 | 76 | 4 | 0 |
| compute | 1 | 1 | 0 | 0 |
| construction | 99 | 122 | 20 | 0 |
| dev | 1 | 91 | 7 | 0 |
| economy | 30 | 98 | 51 | 3 |
| engine | 19 | 8 | 4 | 0 |
| entities | 3 | 21 | 4 | 0 |
| gui | 119 | 106 | 10 | 1 |
| infrastructure | 0 | 1 | 1 | 0 |
| io | 28 | 84 | 9 | 1 |
| presentation | 0 | 6 | 0 | 0 |
| preview | 0 | 1 | 0 | 0 |
| render | 133 | 104 | 20 | 21 |
| research | 2 | 3 | 0 | 0 |
| scenario | 6 | 10 | 9 | 0 |
| sim | 2 | 0 | 0 | 1 |
| strategic | 48 | 23 | 6 | 3 |
| substrate | 18 | 0 | 0 | 0 |
| systems | 52 | 88 | 4 | 0 |
| terrain | 0 | 1 | 2 | 0 |

Domain pairs with more than five distinct rows (for the A cards): construction and io 9, gui and render 9, economy and io 8, economy and systems 8, construction and economy 7, combat and io 6, construction and gui 6, construction and render 6, economy and entities 6.

Writers in no named set: 936 of 1537 distinct (system, registering file) writers in per-tick schedules; 785 of them hold a `ResMut`. 25 per-tick registrations could not be resolved. Writes made inside a `SystemParam` struct are not seen.

| Folder | no set / writers | Folder | no set / writers |
|---|---|---|---|
| ai | 6/15 | infrastructure | 3/3 |
| audio | 3/4 | io | 57/60 |
| bevysubengines | 3/3 | presentation | 10/10 |
| combat | 24/69 | preview | 2/2 |
| construction | 179/197 | render | 112/235 |
| dev | 41/112 | research | 0/6 |
| economy | 20/99 | scenario | 28/51 |
| engine | 19/20 | sim | 0/3 |
| entities | 32/32 | strategic | 23/90 |
| gui | 291/364 | substrate | 18/18 |
| systems | 50/152 | terrain | 15/16 |

## sole_writer_check

5 resources, 6 violations, all 6 in the baseline: **0 writers outside the baseline**, 0 fixed since. The known six are `MissionBook` in `io/save/formations_overlay.rs` (2) and `ViewManager` in `render/view_runtime/bridge.rs` (2) and `render/view_runtime/phase_d_parity_stress.rs` (2).

## Findings that need attention first

| ID | Where | Claim | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| F1 | `io/save/pipeline.rs:736`, registration of `clear_street_lamp_books_on_hydrate_reset` | It is ordered `.before(apply_play_hydrate_reset_b_system)` but never `.after(drain_play_load_pending_system)`, which raises the flag it reads. Nothing promises the clear sees the flag; if it runs first, a load keeps the old lamp paint and `StreetLampsHydrateState`. | Load a save from the menu while a game with painted lamps is running. | Traced (missing edge). That the wrong order actually happens is Suspected: no run. | Schedule with drain, clear and reset_b and the same edges; arm a load, run one update, assert `StreetLampPaintBook` is empty, with the clear registered first. | io |
| F2 | `gui/gpu_tile_debug.rs:43-44`, `sync_tile_debug_draw_globals` | Both `.after` edges name systems in `Update` while this system is in `PostUpdate`. An edge across schedules orders nothing. The result is still right because `PostUpdate` runs after `Update`. | Every frame in the simulation or map editor. | Traced | Remove both lines; schedule ambiguity report is unchanged. | gui |
| F3 | `construction/mod.rs:753`, `push_footprint_tile_instances.after(build_tile_debug_instances)` | The two systems share no resource: one reads strip, ghost and visual requests and writes `FootprintTileStats`; the other writes `TileDebugInstanceMap`. The edge protects nothing. `FootprintTileStats` also has no `Res` reader. | Every frame in build mode. | Traced | Remove the edge; `cargo test --lib footprint` and the ambiguity report stay unchanged. | construction |
| F4 | `gui/view_representation.rs:532` and `construction/mod.rs:875` | Same as F2: a `PostUpdate` system ordered `.after` an `Update` system (`merge_domain_projection_into_representation`, `sync_footprint_visual_requests`). | Every frame. | Traced | Remove the line; ambiguity report unchanged. | gui, construction |

F1 is inside one folder, so it is not a row in the table below. It was found by checking every reader of the play-load flag behind rows 1 to 17.

## Row table (40 rows)

The bound is 40 rows. Edge rows are ranked by dependants (other source files that name either system; highest 7, lowest 3). Writer rows are ranked by dependants of the written resource (highest 97), a different measure, so the two are listed apart: 28 edge rows and 12 writer rows. `reset_demand_book_on_play_load` is one row for all its generic copies (3 in `economy`, 9 in `combat/mod.rs:291-307`).

Every row was read at its registration and, for data claims, at the parameters of the systems. No row was run. Smallest test = the ordering test that fails if the edge goes.

### Edges

Test kinds used in the table:

- **W (load window):** build the owning plugin's schedule with `drain_play_load_pending_system` and `apply_play_hydrate_reset_b_system`, arm a load, run one update, assert the row's book or state was reset or restored.
- **S (same frame):** run one update with both systems and assert the second sees the first one's result in that frame, with the pair registered in the opposite order.

| # | Where | Claim (subject, order, target) | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| 1 | `io/save/pipeline.rs:639` | `clear_site_repairs_on_play_load` after `drain_play_load_pending_system`: it only acts while the flag is up | Load a save | Traced | W: `SiteRepairBook` empty | io, construction |
| 2 | `combat/fire_mission/mod.rs:96` | `reset_strike_package_hydrate_on_play_load` after drain | Load a save | Traced | W: `StrikePackageHydrateState` default | combat, io |
| 3 | `dev/sim_run_dump_save.rs:204` | `arm_dump_play_load` before drain, so the armed load is taken the same frame; without it, one frame later | Sim dump load env switch only | Traced | S: one update drains `PlayLoadPending` | dev |
| 4 | `economy/logistics/orders/plugin.rs:713` | `reset_logistics_orders_hydrate_on_play_load` after drain | Load a save | Traced | W: hydrate state has `drop_queued_requests` | economy, io |
| 5 | `economy/logistics/orders/plugin.rs:724, combat/mod.rs:305` | `reset_demand_book_on_play_load<B>` after drain (12 books) | Load a save | Traced | W: each book is default | economy, combat, io |
| 6 | `entities/production/power/systems.rs:53` | `compute_power_flow_system` after `publish_power_attach_book_system`: flow reads `PowerAttachBook` | Every power tick | Traced | S: a new plant has flow on its first frame | entities, infrastructure |
| 7 | `gui/splash.rs:117` | `cover_play_load` after drain: covers the screen in the load frame | Load a save in play | Traced | W: `LoadingCoverState` is set | gui, io |
| 8 | `io/save/pipeline.rs:639` | `clear_corridor_works_sites_on_play_load` after drain | Load a save | Traced | W: no `CorridorWorksSite` entity left | io, construction |
| 9 | `combat/fire_mission/mod.rs:97` | `reset_strike_package_hydrate_on_play_load` before reset_b, which clears the flag | Load a save | Traced | W: state default | combat, io |
| 10 | `economy/activation/bridge.rs:60` | `seed_ind_e02_default_play_once` before `commit_construction_site_system`: the request is committed the same frame | Start of a default play session | Traced | S: one update gives the sites | economy, strategic |
| 11 | `economy/activation/bridge.rs:67` | `fast_forward_portland_chain_sites_to_operational` after commit: it edits sites commit has just spawned | Play with the instant-construction switch | Traced | S: sites operational in the commit frame | economy, strategic |
| 12 | `economy/activation/bridge.rs:70` | `activate_industrial_facilities_system` after `site_provisioning_system`, which sets `Operational` | A site finishes construction | Traced | S: activated in the frame it turns operational | economy, strategic |
| 13 | `economy/activation/bridge.rs:76` | `publish_power_attach_book_system` after `register_utility_buildings_on_graph_system`, which writes `UtilityGraph` | A powered building comes into service | Traced | S: the building is in the book that frame | economy, infrastructure |
| 14 | `economy/logistics/orders/plugin.rs:714` | `reset_logistics_orders_hydrate_on_play_load` before reset_b | Load a save | Traced | W: as row 4 | economy, io |
| 15 | `economy/logistics/orders/plugin.rs:725, combat/mod.rs:306` | `reset_demand_book_on_play_load<B>` before reset_b | Load a save | Traced | W: as row 5 | economy, combat, io |
| 16 | `gui/splash.rs:118` | `cover_play_load` before reset_b | Load a save in play | Traced | W: as row 7 | gui, io |
| 17 | `io/save/pipeline.rs:589` | `restore_corridor_network_on_play_load` before reset_b | Load a save | Traced | W: network equals the saved one | io, construction |
| 18 | `scenario/studio_plot.rs:1585` | `seed_studio_plot_sites_system` before commit | Studio plot test run | Traced | S: plot sites exist after one update | scenario, strategic |
| 19 | `terrain/generation/world_generator_enhanced.rs:1665` | `hydrate_chunk_matrices_from_dense_terrain` before `materialize_chunks`, which builds from the chunk cells | Generate or open a world | Traced | S: first built chunk has the generated height | terrain, systems |
| 20 | `economy/activation/bridge.rs:62` | `seed_rowhouse_victorian_production_demo_once` after commit | Start of a default play session | Traced | S: demo spawns after the chain sites exist | economy, strategic |
| 21 | `economy/activation/bridge.rs:72` | `register_utility_buildings_on_graph_system` after activate: it queries `IndustrialFacilityActivated`; without the edge it is one frame late | A site becomes operational | Traced | S: node present in the activation frame | economy, construction |
| 22 | `entities/production/power/systems.rs:47` | `apply_power_switch_requests_system` before publish: publish reads `PowerSwitchBook` | Player or scenario flips a switch | Traced | S: opened line leaves the book that frame | entities, infrastructure |
| 23 | `entities/production/power/systems.rs:50` | `prepare_governors` after publish: it reads `PowerAttachBook` | Every power tick | Traced | S: a new plant gets governor inputs on its first frame | entities, infrastructure |
| 24 | `render/weather_vfx/extract.rs:310` | `fill_weather_precip_frame_from_climate` after `publish_camera_local_weather_sample`: it reads that sample | Every frame with weather | Traced | S: frame matches the sample after a camera jump | render, systems |
| 25 | `scenario/studio_plot.rs:1596` | `observe_studio_plot_placements_system` after commit: it reads `SiteCommitRefusals` and the new sites | Studio plot test run | Traced | S: outcome leaves "waiting" in the request frame | scenario, strategic |
| 26 | `terrain/generation/world_generator_enhanced.rs:1667` | `hydrate_chunk_matrices_from_dense_terrain` before `seed_surface_water_system`: water takes its bed from the chunks | Generate or open a world | Traced | S: seeded bed equals generated height | terrain, systems |
| 27 | `construction/mod.rs:753` | `push_footprint_tile_instances` after `build_tile_debug_instances`: no shared data (F3) | Build mode | Traced | None can fail; remove the edge | construction, gui |
| 28 | `economy/resource_flow.rs:1317` | `update_backup_power_system` after `compute_power_flow_system`: it reads `PowerFlowBook` | Every economy tick with a backup plant | Traced | S: backup starts in the tick the supply drops | economy, entities |

Rows 1 to 17 (except 3, 6, 10 to 13) are one hand-made ordering window: the load flag is up only between `drain_play_load_pending_system` and `apply_play_hydrate_reset_b_system`. Recommendation for the A cards: one set, `PlayLoadWindow`, configured once between the two, and every reader of `PlayHydrateResetRequested` put `.in_set` on it. That removes the edges in the `combat`, `economy`, `gui` and `construction` pairs with `io` and closes F1.

### Writers in no named set

Claim for each row: the listed systems write the resource in a per-tick schedule and no registration of them has `.in_set(`, so another domain cannot order against "the writers of this resource". `Assets<T>` (30 writers, many different `T`) is left out as one engine name for many types. Writers that exist only in dev or headless harnesses (`LogisticsOrderSimRes`, `SimTick`) are left out.

| # | Resource (dependants) | Writers in no set (where registered) | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| 29 | `WorldGenParams` (97) | `apply_generate_world_request`, `apply_open_premade_map`, `apply_play_edited_ground`, `world_gen_pipeline_tick` (`terrain/generation/world_generator_enhanced.rs:1655`), `handle_load_world_event` (`bevysubengines/world_generator_plugin.rs:34`), `map_editor_map_snapshot_io` (`gui/editor/map_editor/mod.rs:712`), `open_generated_world_in_editor` (`gui/editor/map_editor/play.rs:46`), `test_world_bootstrap` (`engine/test_harness.rs:262`) | Generate, open or edit a world | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | terrain |
| 30 | `BuildingDefinitionRegistry` (76) | `register_plot_draft_system` (`scenario/studio_plot.rs:1578`) | Studio plot run with a draft | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | scenario |
| 31 | `CorridorNetwork` (65) | `publish_corridor_works_caps_system`, `settle_stopped_jobs_system`, `rearm_corridor_links_on_loss_system` (`construction/mod.rs:545`), `restore_corridor_network_on_play_load` (`io/save/pipeline.rs:581`) | Road works, stopped job, lost link, load | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | construction |
| 32 | `ButtonInput` (59) | `machine_card_keyboard_system`, `machine_pick_keys_system`, `machine_send_pick_system`, `pick_yard_line_system`, `orders_panel_keyboard` and 2 more (after `InputSystems`) | Keys while a card is open | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | gui |
| 33 | `TransportEdgeDirectory` (47) | `map_editor_bake_transport`, `map_editor_dev_load_hybrid_world` (`gui/editor/map_editor/mod.rs:712`), `seed_default_industrial_logistics_once` (`engine/play_scenario.rs:327`), `transport_network_persistence_on_load` (`systems/transport/persistence.rs:215`), `try_hydrate_transport_overlay_on_bundle_dir` (`io/save/pipeline.rs:581`) | Editor bake, new play, load | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | systems |
| 34 | `ActiveBuildTool` (45) | 14 systems, for example `apply_construction_queue_intents` (`construction/mod.rs:832`), `build_cancel_ghost_system` (`:857`), `sync_active_build_tool_from_strip` (`:699`), `apply_sim_library_request` (`gui/hud/sim_build_picker_panel.rs:2210`), `build_rail_tool_click_system` (`gui/hud/build_rail.rs:16`) | Any build tool pick or cancel | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | construction |
| 35 | `WorldPresentationMode` (44) | `arm_studio_plot_view_system` (`scenario/studio_plot.rs:1578`), three harness seeders (`engine/test_harness.rs`) | Studio plot and test scenes | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | gui |
| 36 | `SimControlState` (43) | `day_length_option_clicks` (`gui/options_day_length_ui.rs:31`), `ops_strip_time_action_click_system` (`gui/hud/ops_strip.rs:26`), `start_studio_plot_feeds_system` (`scenario/studio_plot.rs:1604`), `apply_air_event_capture_system` (dev) | Pause, speed and day length clicks | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | systems |
| 37 | `WorldGenDenseTerrainCache` (43) | `apply_terrain_stamp_requests_system` (`terrain/stamp.rs:242`), `author_dam_flood_valley_system` (`scenario/dam_flood/mod.rs:265`), `author_water_lab_system` (`scenario/water_lab/scene.rs:316`), `world_gen_pipeline_tick` | Earthworks, scene authoring, generation | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | terrain |
| 38 | `SurfaceWaterField` (40) | 11 systems, for example `seed_surface_water_system`, `step_surface_water_system` (`systems/water/solver_tick.rs:517`), four `apply_barrier_*` / `apply_water_obstacle_request_system` (`systems/water/mod.rs:348`), `follow_ground_deform_bed_system` (`:340`), `pin_water_lab_sources_system` | Any water on the map | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | systems |
| 39 | `ViewProjectionAuthority` (38) | `apply_ops_strip_intel_focus_system`, `minimap_bevy_pointer_system`, `commit_deferred_map_view_poses_to_authority` (`gui/map_view/plugin.rs:57`), and capture or test cameras | Minimap drag, intel focus | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | gui |
| 40 | `UtilityGraph` (34) | `apply_power_line_requests_system`, `drain_power_service_drops_system`, `register_utility_buildings_on_graph_system`, `sim_power_sheet_actions`, `try_hydrate_utility_overlay_on_bundle_dir` | Build a line, finish a building, load | Traced | Schedule test with ambiguity detection on: no unordered pair on this resource | infrastructure |

## Confirmed defects and hypotheses

- **Confirmed defects (Shown):** none. Nothing was run.
- **Hypotheses:** F1 is the only one with a player-visible failure. F2 to F4 are edges that do nothing (harmless, but they read as guarantees). Rows 1 to 40 are Traced descriptions of coupling, not faults.

## Not covered

- Edges outside the top 28 (100 distinct cross-folder pairs) were counted, not read.
- `engine_with_worldgen.rs` itself only orders sets; it has no system-to-system edge.
- The parser matches systems by name; 6 targets stayed unresolved and re-exports may move a few edges between "same" and "cross".

## Parser (`order.py`)

Save outside the repository and run from the repository root; it takes under a minute. It prints totals, then one `ROW dependants|file:line|edge` per cross-folder edge.

```python
import re,sys,collections,pathlib
R=pathlib.Path('src')
def clean(t):
    def rep(m): return re.sub(r'[^\n]',' ',m.group(0))
    t=re.sub(r'//[^\n]*|/\*.*?\*/|r#+".*?"#+|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])\'',rep,t,flags=re.S)
    while True:
        m=re.search(r'#\[cfg\((?:all\()?test\b[^\]]*\]',t)
        if not m: return t
        i=m.end(); d=0
        while i<len(t) and t[i] not in '{;': i+=1
        if i<len(t) and t[i]=='{':
            while i<len(t):
                d+=(t[i]=='{')-(t[i]=='}'); i+=1
                if d==0: break
        else: i+=1
        t=t[:m.start()]+re.sub(r'[^\n]',' ',t[m.start():i])+t[i:]
files={}
for p in R.rglob('*.rs'):
    r=p.as_posix()
    if r.endswith('tests.rs') or '/tests/' in r or r.endswith('_test.rs') or r.endswith('_tests.rs'): continue
    files[r]=clean(p.read_text(encoding='utf-8'))
testmods=set()
for f,t in files.items():
    raw=pathlib.Path(f).read_text(encoding='utf-8')
    for m in re.finditer(r'#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;',raw):
        d=f.rsplit('/',1)[0] if f.endswith(('mod.rs','lib.rs')) else f[:-3]
        testmods.add(d+'/'+m.group(1))
for f in list(files):
    if any(f==x+'.rs' or f.startswith(x+'/') for x in testmods): print('TESTMOD',f); del files[f]
sets=set()
for t in files.values():
    for m in re.finditer(r'derive\([^)]*\bSystemSet\b[^)]*\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:enum|struct)\s+(\w+)',t): sets.add(m.group(1))
fns=collections.defaultdict(list)
for f,t in files.items():
    for m in re.finditer(r'\bfn\s+(\w+)',t): fns[m.group(1)].append(f)
def top(f):
    p=f.split('/'); return p[1] if len(p)>2 else p[1]
def resolve(path,f):
    segs=[s for s in re.sub(r'::<.*>','',path).split('::') if s]
    if not segs: return None
    n=segs[-1]
    al=re.search(r'\buse\s+[\w:]*?::(\w+)\s+as\s+'+n+r'\b',files[f])
    if al: n=al.group(1)
    c=fns.get(n,[])
    if len(set(c))==1: return c[0]
    if not c: return None
    pre=[s for s in segs[:-1] if s not in('crate','super','self')]
    if not pre:
        if f in c: return f
        # use imports
        for u in re.finditer(r'\buse\s+([^;]*?\b'+n+r'\b[^;]*);',files[f],re.S):
            pre=[s for s in re.findall(r'\w+',u.group(1).split('{')[0]) if s not in('crate','super','self','use',n)]
            break
    best=None;bs=0
    for d in set(c):
        parts=d[4:-3].split('/')
        s=sum(1 for x in pre if x in parts)
        if d.startswith(f.rsplit('/',1)[0]+'/'): s+=0.5
        if s>bs: best,bs=d,s
        elif s==bs: best=None
    return best
def match_back(t,i):
    d=0
    while i>=0:
        if t[i] in ')]}': d+=1
        elif t[i] in '([{':
            d-=1
            if d==0: return i
        i-=1
    return 0
def base_back(t,i):
    """t[i] is the '.' of a method; return base expr text"""
    j=i-1
    while True:
        while j>=0 and t[j].isspace(): j-=1
        if t[j]==')':
            o=match_back(t,j)
            k=o-1
            while k>=0 and t[k].isspace(): k-=1
            if t[k]=='>':  # turbofish
                d=0
                while k>=0:
                    d+=(t[k]=='>')-(t[k]=='<'); 
                    if d==0: break
                    k-=1
                k-=1
                while t[k]==':': k-=1
            e=k+1
            while k>=0 and (t[k].isalnum() or t[k] in '_:'): k-=1
            name=t[k+1:e]
            m=k
            while m>=0 and t[m].isspace(): m-=1
            if name and t[m]=='.': j=m-1; continue
            if name: return t[k+1:j+1]
            return t[o:j+1]
        e=j+1
        k=j
        while k>=0 and (t[k].isalnum() or t[k] in '_:<>'): k-=1
        return t[k+1:e]
def split_top(s):
    out=[];d=0;c=''
    for ch in s:
        if ch in '([{': d+=1
        if ch in ')]}': d-=1
        if ch==',' and d==0: out.append(c);c=''
        else: c+=ch
    out.append(c)
    return [x.strip() for x in out if x.strip()]
def leaves(expr):
    expr=expr.strip()
    if expr.startswith('('):
        d=0
        for i,ch in enumerate(expr):
            d+=(ch=='(')-(ch==')')
            if d==0: break
        out=[]
        for e in split_top(expr[1:i]): out+=leaves(e)
        return out
    m=re.match(r'[\w:]+(?:::<[^>]*>)?',expr)
    return [m.group(0)] if m else []
def is_set(p): return any(s in sets or (s[:1].isupper() and len(s)>1) for s in p.split('::') if s)
edges=[]
for f,t in files.items():
    for m in re.finditer(r'\.(after|before)\(',t):
        o=m.end()-1;d=0;i=o
        while i<len(t):
            d+=(t[i]=='(')-(t[i]==')')
            if d==0: break
            i+=1
        arg=re.sub(r'::<[^<>()]*(?:<[^<>]*>)?[^<>()]*>','',t[o+1:i])
        tg=[]
        for a in split_top(arg): tg+=leaves(a) if a.startswith('(') else [re.sub(r'\s','',a)]
        base=re.sub(r'::<[^<>()]*(?:<[^<>]*>)?[^<>()]*>','',base_back(t,m.start()))
        subs=leaves(base)
        line=t[:m.start()].count('\n')+1
        for s in subs or ['?']:
            for g in tg:
                edges.append((f,line,m.group(1),s,g))
kind=collections.Counter();per=collections.defaultdict(collections.Counter);cross=[];other=[]
for f,l,d,s,g in edges:
    if is_set(g):
        k='set-target'; dom=top(f)
    elif g.startswith('bevy::') or g.startswith('main_'):
        k='engine-system'; dom=top(f)
    else:
        gf=resolve(g,f)
        if gf is None: k='unresolved';dom=top(f);other.append((f,l,d,s,g))
        elif is_set(s):
            k='set-to-system';dom=top(f);other.append((f,l,d,s,g))
        else:
            sf=resolve(s,f)
            if sf is None: k='unresolved';dom=top(f);other.append((f,l,d,s,g))
            else:
                if top(sf)==top(gf): k='same';dom=top(sf)
                else: k='cross';dom=top(sf);cross.append((f,l,d,s,g,sf,gf))
    kind[k]+=1;per[dom][k]+=1
occ=sum(len(re.findall(r'\.(?:after|before)\(',t)) for t in files.values())
print('occurrences',occ,'files',sum(1 for t in files.values() if re.search(r'\.(?:after|before)\(',t)),'edges',len(edges),dict(kind),'setTypes',len(sets))
cols=['set-target','same','cross','set-to-system','engine-system','unresolved']
print('folder',cols)
for k in sorted(per): print(k,[per[k][c] for c in cols])
words={}
for f,t in files.items(): words[f]=set(re.findall(r'\w+',t))
def dependants(r):
    f,l,d,s,g,sf,gf=r
    sn,gn=s.split('::')[-1],g.split('::')[-1]
    return sum(1 for x,w in words.items() if x not in(f,sf,gf) and (sn in w or gn in w))
rows=sorted(((dependants(r),r) for r in cross),key=lambda x:(-x[0],x[1][0],x[1][1]))
pairs=collections.Counter(tuple(sorted((top(r[5]),top(r[6])))) for r in cross)
print('pairs',pairs.most_common())
print('unique cross pairs',len({(r[3].split('::')[-1],r[2],r[4].split('::')[-1]) for r in cross}))
for n,(f,l,d,s,g,sf,gf) in rows:
    print(f'ROW {n}|{f}:{l}|{s.split("::")[-1]}({sf}) .{d} {g.split("::")[-1]}({gf})')
```

## Writer counter (`writers.py`)

Run from the same folder as `order.py`, from the repository root.

```python
import re,collections,pathlib
exec(open('order.py').read().split("edges=[]")[0].replace("print('TESTMOD',f); ",""))
def split_top(s):
    out=[];d=0;c=''
    for ch in s:
        if ch in '([{': d+=1
        if ch in ')]}': d-=1
        if ch==',' and d==0: out.append(c);c=''
        else: c+=ch
    out.append(c)
    return [x.strip() for x in out if x.strip()]
def close(t,o):
    d=0
    for i in range(o,len(t)):
        d+=(t[i] in '([{')-(t[i] in ')]}')
        if d==0: return i
    return len(t)-1
def walk(e,inset,out):
    e=re.sub(r'::<[^<>()]*(?:<[^<>]*>)?[^<>()]*>','',e.strip())
    if e.startswith('('):
        c=close(e,0); inner=e[1:c]; rest=e[c+1:]
    else:
        m=re.match(r'[\w:]+',e)
        if not m: return
        inner=None; name=m.group(0); rest=e[m.end():]
        if rest.startswith('('): return
    # top-level methods of rest
    has=inset; i=0
    while i<len(rest):
        mm=re.match(r'\s*\.\s*(\w+)\s*\(',rest[i:])
        if not mm: break
        o=i+mm.end()-1; c=close(rest,o)
        if mm.group(1)=='in_set': has=True
        i=c+1
    if inner is None: out.append((name,has))
    else:
        for x in split_top(inner): walk(x,has,out)
regs=[];unsched=collections.Counter()
for f,t in files.items():
    for m in re.finditer(r'\badd_systems\s*\(',t):
        o=m.end()-1; c=close(t,o)
        a=split_top(t[o+1:c])
        if len(a)<2: continue
        sched=a[0]
        out=[]
        for x in a[1:]: walk(x,False,out)
        for n,h in out:
            regs.append((f,t[:m.start()].count('\n')+1,sched,n,h))
def params(fname,f):
    t=files[f]
    m=re.search(r'\bfn\s+'+fname+r'\b',t)
    i=t.index('(',m.end()); c=close(t,i)
    return t[i+1:c]
tick=[r for r in regs if re.match(r'(Update|FixedUpdate|PreUpdate|PostUpdate|First|Last|FixedPreUpdate|FixedPostUpdate)$',r[2].split('::')[-1])]
res=[];unr=0
writers=[]
for f,l,s,n,h in tick:
    d=resolve(n,f)
    al=re.search(r'\buse\s+[\w:]*?::(\w+)\s+as\s+'+n.split('::')[-1]+r'\b',files[f])
    if al: n=al.group(1)
    if d is None: unr+=1; continue
    p=params(n.split('::')[-1],d)
    w=re.findall(r'ResMut\s*<\s*(?:\'\w+\s*,\s*)?([\w:]+)',p)
    comp=re.findall(r'&(?:\'\w+\s+)?mut\s+([A-Z]\w*)',p)
    if w or comp: writers.append((f,l,s,n.split('::')[-1],d,h,w,comp))
withset={(x[3],x[4]) for x in writers if x[5]}
nofn={}
for x in writers:
    if not x[5] and (x[3],x[4]) not in withset and 'road_lab' not in x[0]: nofn.setdefault((x[3],x[4]),x)
no=list(nofn.values())
print('tick registrations',len(tick),'unresolved',unr,'writer regs',len(writers),'distinct writers',len({(x[3],x[4]) for x in writers}),'no set',len(no),'no set with ResMut',sum(1 for x in no if x[6]))
per=collections.Counter(top(x[4]) for x in no); tot=collections.Counter(top(x[4]) for x in writers)
for k in sorted(tot): print(k,per[k],'/',tot[k])
words={f:set(re.findall(r'\w+',t)) for f,t in files.items()}
# dependants of a written resource: other files naming it
rc=collections.defaultdict(set)
for x in no:
    for w in x[6]: rc[w.split('::')[-1]].add((x[3],x[4],x[1],x[0]))
dep={r:sum(1 for w in words.values() if r in w) for r in rc}
skip={'Assets','Time'}
for r in sorted(rc,key=lambda r:(-dep[r],r))[:40]:
    print('RES',r,dep[r],len(rc[r]),'; '.join(f'{n} [{d[4:]}]' for n,d,l,f in sorted(rc[r])[:5]))
```
