//! Sample grid (`assets/scenarios/tests/power_grid_sample_v1.ron`) run through the production
//! power systems: register yards → node HP → blast damage → attach → sync → flow → dumps.
//! Stages: `intact`, then each strike stage applied cumulatively via the blast feed
//! ([`crate::construction::BlastCraterBook::recent`], what `execute_blast_intents_system`
//! writes for every missile / shell detonation).
//!
//! `RUST_ENGINE_POWER_GRID_OUT=<dir>` keeps `grid_<n>_<stage>.json` (the `power` and
//! `power_flow` dump sections) for `tools/sim_review/power_flow_chart.py`.

use std::collections::HashMap;

use bevy::prelude::*;
use serde::Deserialize;

use crate::construction::{default_buildings_dir, load_building_definitions_from_dir, BlastCraterBook};
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::activation::{BuildingDefinitionRef, IndustrialFacilityActivated};
use crate::entities::production::power::{ElectricalComponent, PowerFlowBook, PowerPlant, PowerPlantType};
use crate::infrastructure::utility::graph::{
    hydrate_utility_graph_from_snapshot, UtilityNetworkSnapshotResource,
};
use crate::infrastructure::{
    PowerAttachBook, PowerLine, UtilityConnection, UtilityLink, UtilityNetworkSnapshot,
    VoltageClass,
};
use crate::strategic::{LayerType, SiteFootprint};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const SAMPLE_GRID_RON: &str = "assets/scenarios/tests/power_grid_sample_v1.ron";

#[derive(Deserialize)]
struct SampleGrid {
    plants: Vec<PlantRow>,
    yards: Vec<YardRow>,
    loads: Vec<LoadRow>,
    lines: Vec<LineRow>,
    strikes: Vec<StrikeRow>,
}

#[derive(Deserialize)]
struct PlantRow {
    name: String,
    catalog: String,
    kind: PowerPlantType,
    mw: f32,
    tiles: (i32, i32, i32, i32),
}

#[derive(Deserialize)]
struct YardRow {
    name: String,
    catalog: String,
    tiles: (i32, i32, i32, i32),
}

#[derive(Deserialize)]
struct LoadRow {
    name: String,
    mw: f32,
    tiles: (i32, i32, i32, i32),
}

#[derive(Deserialize)]
struct LineRow {
    from: (i32, i32),
    to: (i32, i32),
    voltage: VoltageClass,
}

#[derive(Deserialize)]
struct StrikeRow {
    stage: String,
    target: String,
    radius_m: f32,
    peak_damage: f32,
}

fn load_grid() -> SampleGrid {
    let text = std::fs::read_to_string(SAMPLE_GRID_RON).expect("sample grid RON");
    ron::from_str(&text).expect("sample grid parses")
}

fn footprint((x0, z0, x1, z1): (i32, i32, i32, i32)) -> (SiteFootprint, Vec3) {
    let tiles = (z0..=z1).flat_map(|z| (x0..=x1).map(move |x| IVec2::new(x, z))).collect();
    let centre = Vec3::new(
        (x0 + x1 + 1) as f32 * 0.5 * TILE_METRES_GAMEPLAY,
        0.0,
        (z0 + z1 + 1) as f32 * 0.5 * TILE_METRES_GAMEPLAY,
    );
    (SiteFootprint { tiles, layer: LayerType::Surface }, centre)
}

fn snapshot(grid: &SampleGrid) -> UtilityNetworkSnapshot {
    let key = |(x, z): (i32, i32)| format!("pwr_{x}_{z}");
    let mut nodes: Vec<String> = Vec::new();
    let mut edges = Vec::new();
    let mut power_lines = Vec::new();
    for (i, l) in grid.lines.iter().enumerate() {
        for k in [key(l.from), key(l.to)] {
            if !nodes.contains(&k) {
                nodes.push(k);
            }
        }
        let id = 1 + i as u64;
        edges.push(UtilityLink { id, head: key(l.from), tail: key(l.to), utility_type: "power".into() });
        power_lines.push(PowerLine { link_id: id, voltage: l.voltage, owner_slot: 0 });
    }
    UtilityNetworkSnapshot {
        schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
        nodes,
        edges,
        power_lines,
        water_pipes: vec![],
    }
}

struct Run {
    app: App,
    names: HashMap<String, Entity>,
    centres: HashMap<String, Vec2>,
}

fn build(grid: &SampleGrid) -> Run {
    let snap = snapshot(grid);
    let mut app = App::new();
    app.insert_resource(hydrate_utility_graph_from_snapshot(&snap))
        .insert_resource(UtilityNetworkSnapshotResource(snap))
        .insert_resource(load_building_definitions_from_dir(default_buildings_dir()))
        .insert_resource(SimDumpArm { due: true, exiting: false, tick: 1 })
        .init_resource::<SimRunDump>()
        .init_resource::<BlastCraterBook>()
        .init_resource::<crate::construction::PowerNodeDamageBook>()
        .init_resource::<PowerAttachBook>()
        .init_resource::<PowerFlowBook>();
    app.add_systems(
        Update,
        (
            crate::construction::register_utility_buildings_on_graph_system,
            crate::construction::register_power_nodes_from_graph_system,
            crate::construction::power_node_blast_damage_system,
            crate::infrastructure::publish_power_attach_book_system,
            crate::infrastructure::sync_utility_connection_power_system,
            crate::entities::production::power::compute_power_flow_system,
            crate::dev::sim_run_dump_power::dump_power_section,
            crate::dev::sim_run_dump_power::dump_power_flow_section,
        )
            .chain(),
    );
    let mut names = HashMap::new();
    let mut centres = HashMap::new();
    let mut spawn = |app: &mut App, name: &str, catalog: &str, tiles| {
        let (fp, c) = footprint(tiles);
        let e = app
            .world_mut()
            .spawn((
                Transform::from_translation(c),
                fp,
                UtilityConnection::power(1, 1.0, false),
                BuildingDefinitionRef { catalog_id: catalog.into() },
                IndustrialFacilityActivated,
            ))
            .id();
        names.insert(name.to_string(), e);
        centres.insert(name.to_string(), Vec2::new(c.x, c.z));
        e
    };
    for p in &grid.plants {
        let e = spawn(&mut app, &p.name, &p.catalog, p.tiles);
        app.world_mut().entity_mut(e).insert(PowerPlant {
            definition_id: String::new(),
            plant_type: p.kind,
            max_output: p.mw,
            current_output: p.mw,
            status: crate::entities::types::OperationalStatus::Operational,
            efficiency: 1.0,
            fuel_cover: 1.0,
        });
    }
    for y in &grid.yards {
        spawn(&mut app, &y.name, &y.catalog, y.tiles);
    }
    for l in &grid.loads {
        let e = spawn(&mut app, &l.name, "", l.tiles);
        app.world_mut().entity_mut(e).insert(ElectricalComponent {
            base_load: l.mw,
            current_load: l.mw,
            max_transfer: l.mw,
            capacity: 0.0,
        });
    }
    app.update();
    app.update();
    Run { app, names, centres }
}

fn strike(run: &mut Run, row: &StrikeRow) {
    let centre = run.centres[&row.target];
    let mut craters = run.app.world_mut().resource_mut::<BlastCraterBook>();
    craters.blasts_applied += 1;
    let seq = craters.blasts_applied;
    craters.recent.push((seq, centre, row.radius_m, row.peak_damage));
}

fn served(run: &Run, name: &str) -> f32 {
    let flow = run.app.world().resource::<PowerFlowBook>();
    flow.building(run.names[name]).map_or(0.0, |b| b.served_ratio())
}

fn export(run: &Run, n: usize, stage: &str) {
    let Ok(dir) = std::env::var("RUST_ENGINE_POWER_GRID_OUT") else {
        return;
    };
    let dump = run.app.world().resource::<SimRunDump>();
    let out = serde_json::json!({
        "stage": stage,
        "power": dump.get("power"),
        "power_flow": dump.get("power_flow"),
    });
    let path = std::path::Path::new(&dir).join(format!("grid_{n}_{stage}.json"));
    std::fs::write(path, serde_json::to_string_pretty(&out).unwrap()).unwrap();
}

#[test]
fn sample_grid_flows_by_source_then_islands_under_strikes() {
    let grid = load_grid();
    let mut run = build(&grid);

    // Intact: one live island pools all six source types and serves every load.
    {
        let flow = run.app.world().resource::<PowerFlowBook>();
        let live: Vec<_> = flow.islands.iter().filter(|i| i.plants > 0).collect();
        assert_eq!(live.len(), 1, "tie line joins both regions");
        assert_eq!(live[0].plants, 6);
        assert_eq!(live[0].supply_mw.len(), 6, "coal, hydro, solar, nuclear, gas, wind");
        assert!((live[0].supply_total_mw() - 2350.0).abs() < 1e-3);
        assert!((live[0].served_mw - 2100.0).abs() < 1e-3);
        assert!(flow.link_mw.values().copied().fold(0.0, f32::max) > 0.0);
    }
    for l in &grid.loads {
        assert_eq!(served(&run, &l.name), 1.0, "{} served intact", l.name);
    }
    export(&run, 0, "intact");

    // Cumulative strike stages, in file order.
    let mut stages: Vec<&str> = Vec::new();
    for s in &grid.strikes {
        if !stages.contains(&s.stage.as_str()) {
            stages.push(&s.stage);
        }
    }
    for (i, stage) in stages.iter().enumerate() {
        for s in grid.strikes.iter().filter(|s| s.stage == *stage) {
            strike(&mut run, s);
        }
        run.app.update();
        run.app.update();
        export(&run, i + 1, stage);
        match *stage {
            "transformers_hit" => {
                for dark in ["town_w1", "factory_w", "industry_e2"] {
                    assert_eq!(served(&run, dark), 0.0, "{dark} behind a struck transformer");
                }
                for lit in ["town_w2", "city_e1"] {
                    assert_eq!(served(&run, lit), 1.0, "{lit} still fed");
                }
            }
            "east_substation_hit" => {
                // East yard gone: nuclear, gas and wind are three islands with no load; the
                // east city goes dark; the west still feeds town_w2 over coal/hydro/solar.
                assert_eq!(served(&run, "city_e1"), 0.0);
                assert_eq!(served(&run, "town_w2"), 1.0);
                let flow = run.app.world().resource::<PowerFlowBook>();
                let live: Vec<_> = flow.islands.iter().filter(|i| i.plants > 0).collect();
                assert_eq!(live.len(), 4, "west island + three stranded east plants");
                let west = flow.island(flow.building(run.names["town_w2"]).unwrap().island.unwrap()).unwrap();
                assert_eq!(west.supply_mw.keys().cloned().collect::<Vec<_>>(), ["Coal", "Hydro", "Solar"]);
            }
            _ => {}
        }
    }
}

/// Strike cascade timeline (chain chart X2): the same grid stepped one sim tick per update, strike
/// stages at fixed ticks, then a repair crew queues every knocked-out yard through the production
/// repair queue. `chain_history` (the dump's chain timeline, reading only dump sections) records it.
/// `RUST_ENGINE_POWER_GRID_OUT=<dir>` keeps `cascade_timeline.json` for
/// `tools/sim_review/chain_charts.py cascade`.
#[test]
fn sample_grid_strike_cascade_timeline_drops_then_recovers() {
    use crate::construction::{PowerLineDamageBook, PowerRepairQueue};
    use crate::dev::sim_run_dump_chain::{dump_chain_history_section, ChainHistory};

    const STRIKE_TICKS: [(u64, &str); 2] = [(200, "transformers_hit"), (400, "east_substation_hit")];
    const CREW_TICK: u64 = 520;
    const END_TICK: u64 = 900;
    const DUMP_EVERY: u64 = 10;

    let grid = load_grid();
    let mut run = build(&grid);
    run.app
        .init_resource::<ChainHistory>()
        .init_resource::<PowerLineDamageBook>()
        .init_resource::<PowerRepairQueue>()
        .init_resource::<crate::systems::sim_control::SimControlState>()
        .add_systems(
            Update,
            (
                crate::construction::tick_power_repair_queue_system
                    .before(crate::construction::power_node_blast_damage_system),
                dump_chain_history_section.after(crate::dev::sim_run_dump_power::dump_power_flow_section),
            ),
        );
    let mut events = Vec::new();
    for tick in 1..=END_TICK {
        for (at, stage) in STRIKE_TICKS {
            if tick == at {
                for s in grid.strikes.iter().filter(|s| s.stage == stage) {
                    strike(&mut run, s);
                }
                events.push(serde_json::json!({ "tick": tick, "kind": "strike", "label": stage }));
            }
        }
        if tick == CREW_TICK {
            let world = run.app.world_mut();
            let knocked: Vec<_> = world
                .resource::<crate::construction::PowerNodeDamageBook>()
                .nodes
                .values()
                .filter(|n| n.circuit_open())
                .cloned()
                .collect();
            let mut queue = world.resource_mut::<PowerRepairQueue>();
            for n in &knocked {
                queue.enqueue_knocked_node(n, 4);
            }
            events.push(serde_json::json!({ "tick": tick, "kind": "repair", "label": format!("crew: {} yards queued", knocked.len()) }));
        }
        {
            let mut arm = run.app.world_mut().resource_mut::<SimDumpArm>();
            arm.tick = tick;
            arm.due = tick % DUMP_EVERY == 0;
        }
        run.app.update();
    }
    let rows = run.app.world().resource::<ChainHistory>().rows.clone();
    let served_at = |t: u64| {
        rows.iter()
            .find(|r| r["tick"] == t)
            .and_then(|r| r["mw_served"].as_f64())
            .unwrap_or(-1.0)
    };
    assert!((served_at(190) - 2100.0).abs() < 1e-3, "intact before the first strike");
    assert!((served_at(300) - 1000.0).abs() < 1e-3, "two transformers out");
    assert!((served_at(500) - 300.0).abs() < 1e-3, "east substation out too");
    assert!((served_at(END_TICK) - 2100.0).abs() < 1e-3, "crew restored every yard");
    let knocked_peak = rows.iter().filter_map(|r| r["nodes_knocked_out"].as_f64()).fold(0.0, f64::max);
    assert!(knocked_peak >= 3.0, "three yards knocked out at the worst point");

    if let Ok(dir) = std::env::var("RUST_ENGINE_POWER_GRID_OUT") {
        let dump = run.app.world().resource::<SimRunDump>();
        let out = serde_json::json!({
            "scene": "power_grid_sample_v1 (bench: power + repair only)",
            "events": events,
            "chain_history": { "rows": rows },
            "power": dump.get("power"),
            "power_flow": dump.get("power_flow"),
        });
        let path = std::path::Path::new(&dir).join("cascade_timeline.json");
        std::fs::write(path, serde_json::to_string_pretty(&out).unwrap()).unwrap();
    }
}

/// Every strike row must name exactly one spawned target, using the same name set `strike()`
/// resolves through (`Run::centres`: plants, yards, loads). Failures carry stage and target.
#[test]
fn sample_grid_every_strike_resolves_to_one_named_target() {
    let grid = load_grid();
    assert!(!grid.strikes.is_empty(), "fixture has strike rows");
    let run = build(&grid);
    let names: Vec<&str> = grid
        .plants
        .iter()
        .map(|p| p.name.as_str())
        .chain(grid.yards.iter().map(|y| y.name.as_str()))
        .chain(grid.loads.iter().map(|l| l.name.as_str()))
        .collect();
    for s in &grid.strikes {
        let matches = names.iter().filter(|n| **n == s.target).count();
        assert_eq!(
            matches, 1,
            "stage `{}` target `{}` must match exactly one named plant/yard/load, found {matches}",
            s.stage, s.target
        );
        assert!(
            run.centres.contains_key(&s.target) && run.names.contains_key(&s.target),
            "stage `{}` target `{}` has no spawned entity/centre",
            s.stage, s.target
        );
        assert!(
            s.radius_m > 0.0 && s.peak_damage > 0.0,
            "stage `{}` target `{}` needs positive radius_m and peak_damage",
            s.stage, s.target
        );
    }
}
