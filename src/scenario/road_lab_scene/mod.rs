//! In-game road lab (`--test roads`): hard road shapes driven by real trucks.
//!
//! One 256² map with a hill, a long lake and open ground. The scenario
//! (`assets/scenarios/tests/road_lab.scenario.ron`) draws every road with the player's corridor tool
//! and orders freight from one depot to eight yards, so works, junctions, bridges, overpasses, route
//! planning, traffic and drawing all run as in play. Roads open and buildings rise while trucks are
//! already driving. `tools/sim_review/road_lab_game.py` lists what went wrong.
//!
//! Scene data only: this module stamps ground, starts the script and saves stills. It never moves
//! a truck and never edits a road.

use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};

use crate::engine::test_harness::ActiveTestScene;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::generation::water_class::WaterClass;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::stamp::{TerrainEdited, TerrainStampBuffers, TerrainStampRequest};

/// Map side in 16 m tiles (4.1 km).
pub const ROAD_LAB_SIDE: u32 = 256;
/// Ground above the world water line, so no dry tile reads as sea.
const PAD_ABOVE_WATER_LINE_M: f32 = 30.0;
/// Hill: centre tile, foot radius (tiles) and height (m). Steepest near 12%, so a straight road
/// needs works and the drawn hairpins do not.
const HILL: (Vec2, f32, f32) = (Vec2::new(52.0, 52.0), 36.0, 45.0);
/// The lake crosses the whole map: the south yard is only reachable over a bridge.
const LAKE_ROWS: std::ops::RangeInclusive<u32> = 204..=210;
const LAKE_DEPTH_M: f32 = 3.0;
/// Sim steps at which a still of the window is saved.
const STILLS_AT: [u64; 6] = [600, 2_000, 4_000, 7_000, 11_000, 16_000];
const STILLS_DIR: &str = "debug_runs/road_lab/game";

/// Scene progress.
#[derive(Resource, Debug, Default)]
pub struct RoadLabScene {
    requested: bool,
    stamp: u64,
    script_loaded: bool,
    next_still: usize,
}

pub fn road_lab_active(scene: Option<Res<ActiveTestScene>>) -> bool {
    scene.is_some_and(|s| matches!(s.0, crate::engine::TestScene::RoadLab))
}

/// Ground height above the pad (m).
#[must_use]
pub fn road_lab_rise_m(x: u32, z: u32) -> f32 {
    let (centre, radius, height) = HILL;
    let d = Vec2::new(x as f32, z as f32).distance(centre) / radius;
    if d < 1.0 {
        height * 0.5 * (1.0 + (std::f32::consts::PI * d).cos())
    } else if LAKE_ROWS.contains(&z) {
        -LAKE_DEPTH_M
    } else {
        0.0
    }
}

fn request_ground_system(
    mut lab: ResMut<RoadLabScene>,
    params: Res<WorldGenParams>,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    chunks: Query<(), (With<Chunk>, With<ChunkCellMatrix>)>,
    mut stamp: MessageWriter<TerrainStampRequest>,
) {
    if lab.requested {
        return;
    }
    let Some(dense) = dense.filter(|d| d.is_live_height_grid()) else { return };
    let side = ROAD_LAB_SIDE;
    let n = (side * side) as usize;
    if chunks.is_empty() || dense.width != side || dense.height != side || dense.family.len() < n {
        return;
    }
    let range_m = params.elevation_range_m.max(1.0);
    let pad_m = params.biome_tuning.shallow_water_height_max * range_m + PAD_ABOVE_WATER_LINE_M;
    let at = |i: usize| (i as u32 % side, i as u32 / side);
    let lake = |i: usize| LAKE_ROWS.contains(&at(i).1);
    stamp.write(TerrainStampRequest {
        buffers: TerrainStampBuffers {
            width: side,
            height: side,
            elevation: (0..n)
                .map(|i| ((pad_m + road_lab_rise_m(at(i).0, at(i).1)) / range_m).clamp(0.02, 0.98))
                .collect(),
            moisture: (0..n).map(|i| if lake(i) { 0.95 } else { 0.45 }).collect(),
            family: dense.family[..n].to_vec(),
            water_class: (0..n).map(|i| if lake(i) { WaterClass::Lake } else { WaterClass::Dry }).collect(),
            static_depth_m: Some((0..n).map(|i| if lake(i) { LAKE_DEPTH_M } else { 0.0 }).collect()),
            // The bed as authored: the generic lake carving would dig it 50 m deep.
            restore_channel_beds: Some(
                (0..n).filter(|i| lake(*i)).map(|i| (at(i).0, at(i).1, pad_m - LAKE_DEPTH_M)).collect(),
            ),
        },
        sync_chunks: true,
        reset_hydration: true,
        apply_water_grid: true,
    });
    lab.requested = true;
}

/// Ground landed: clear the trees (forest is a wall to trucks and would hide the roads).
fn note_ground_system(
    mut lab: ResMut<RoadLabScene>,
    mut edited: MessageReader<TerrainEdited>,
    mut commands: Commands,
) {
    for e in edited.read() {
        if lab.requested && lab.stamp == 0 {
            lab.stamp = e.stamp;
            let side = ROAD_LAB_SIDE as i32;
            let tiles = (0..side).flat_map(|z| (0..side).map(move |x| IVec2::new(x, z))).collect();
            commands.spawn(crate::systems::ecology::stand_works::StandClearArea { tiles });
            info!(target: "road_lab", "ground landed, stamp={}", e.stamp);
        }
    }
}

fn load_script_system(
    mut lab: ResMut<RoadLabScene>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut host: ResMut<crate::scenario::script_host::EngineScriptHost>,
    mut commands: Commands,
    mut commit: MessageWriter<crate::strategic::CommitConstructionSiteEvent>,
) {
    if lab.script_loaded || lab.stamp == 0 {
        return;
    }
    lab.script_loaded = true;
    let Some(path) = launch.and_then(|l| l.scenario_path.clone()) else { return };
    let file = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| ron::from_str::<crate::scenario::ScenarioFileV1>(&t).map_err(|e| e.to_string()));
    match file {
        Ok(file) => {
            if let Some(map) = file.map.as_ref().filter(|m| !m.initial_sites.is_empty()) {
                crate::scenario::apply_scenario_map_initial_sites(map, &mut commands, &mut commit);
            }
            host.load_script(file);
            info!(target: "road_lab", "loaded {path}");
        }
        Err(e) => warn!(target: "road_lab", "scenario {path}: {e}"),
    }
}

fn stills_system(mut lab: ResMut<RoadLabScene>, clock: Res<SimStepClock>, mut commands: Commands) {
    let Some(at) = STILLS_AT.get(lab.next_still).copied().filter(|at| clock.steps >= *at) else { return };
    if lab.stamp == 0 {
        return;
    }
    lab.next_still += 1;
    if std::fs::create_dir_all(STILLS_DIR).is_ok() {
        let path = std::path::Path::new(STILLS_DIR).join(format!("step_{at:05}.png"));
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
}

pub struct RoadLabScenePlugin;

impl Plugin for RoadLabScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RoadLabScene>().add_systems(
            Update,
            (request_ground_system, note_ground_system, load_script_system, stills_system)
                .chain()
                .run_if(road_lab_active),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::corridor_tool::{check_corridor_path, StretchVerdict};
    use crate::construction::CorridorNetwork;
    use crate::scenario::place_corridor::corridor_kind_from_name;
    use crate::scenario::scenario_steps::ScenarioStep;

    const SCRIPT: &str = include_str!("../../../assets/scenarios/tests/road_lab.scenario.ron");

    /// Every road in the script is one the player's tool accepts on this ground, except the one
    /// drawn to be refused; otherwise a "bug" in the lab would only be a road never built.
    #[test]
    fn the_player_tool_accepts_every_lab_road() {
        let file: crate::scenario::ScenarioFileV1 = ron::from_str(SCRIPT).expect("scenario");
        let network = CorridorNetwork::default();
        let ground = |p: Vec2| road_lab_rise_m(p.x.max(0.0) as u32, p.y.max(0.0) as u32);
        let water = |t: IVec2| if LAKE_ROWS.contains(&(t.y.max(0) as u32)) { LAKE_DEPTH_M } else { 0.0 };
        let (mut kinds, mut bridged) = (std::collections::BTreeSet::new(), 0);
        for step in &file.steps {
            let ScenarioStep::PlaceCorridor { kind, points, .. } = step else { continue };
            kinds.insert(kind.clone());
            let path: Vec<Vec2> =
                points.iter().map(|p| Vec2::new(p.tile_x as f32 + 0.5, p.tile_z as f32 + 0.5)).collect();
            let tool = corridor_kind_from_name(kind).expect("known kind");
            for c in check_corridor_path(&path, tool, &ground, &water, &network, UVec2::splat(ROAD_LAB_SIDE)) {
                assert!(!matches!(c.verdict, StretchVerdict::Blocked(_)), "{kind} {:?}->{:?}: {:?}", c.a, c.b, c.verdict);
                bridged += usize::from(c.bridge.is_some());
            }
        }
        for kind in ["dirt", "gravel", "paved", "concrete", "motorway"] {
            assert!(kinds.contains(kind), "no {kind} road in the lab");
        }
        assert!(bridged >= 2, "two separate lake crossings");
    }
}
