//! In-game water lab (`--test waterlab`): stamp the lab layout into the world, feed each river its
//! own inflow, and place / breach the embankments through the game's ground-edit queue on the sim
//! clock. The headless recorder runs the same layout on the bare solver; this scene shows how the
//! game renders it. Water truth stays in [`crate::systems::water`]: the scene only authors ground
//! and pins sources (scene data), it never writes depths.

use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};

use super::{author_water_lab, barrier_cells, water_lab_layout, LabCell, LabRiver, WaterLabAuthored};
use crate::engine::test_harness::ActiveTestScene;
use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::{SurfaceWaterField, WorldStaticWaterDepth};
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::generation::water_class::{WaterClass, WorldWaterGrid};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::{DenseTerrainHydrationGate, WorldGenDenseTerrainCache};
use crate::terrain::ground_deform::{GroundDeformOp, GroundDeformQueue};
use crate::terrain::stamp::{apply_terrain_stamp, TerrainEdited, TerrainStampBuffers};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Lab ground sits this far above the world water line, so no lab cell reads as sea or lake.
const LIFT_ABOVE_WATER_LINE_M: f32 = 30.0;

/// The stamped lab and its barrier timeline.
#[derive(Resource, Debug, Default)]
pub struct WaterLabScene {
    pub rivers: Vec<LabRiver>,
    pub lab: Option<WaterLabAuthored>,
    /// Stamp of the world edit the lab made (`0` = not stamped yet).
    pub stamp: u64,
    /// Events done so far, in time order: (sim s, river, breach?).
    pub events: Vec<(f32, usize, bool)>,
    pub next_event: usize,
}

/// Run condition: this launch is the water lab.
pub fn water_lab_active(scene: Option<Res<ActiveTestScene>>) -> bool {
    scene.is_some_and(|s| matches!(s.0, crate::engine::TestScene::WaterLab))
}

/// Ground deltas (m) of one embankment event: raise to crest, or cut the notch back to the ground.
#[must_use]
pub fn barrier_event_cells(lab: &WaterLabAuthored, rivers: &[LabRiver], ri: usize, breach: bool) -> Vec<(IVec2, f32)> {
    let Some(b) = rivers[ri].barrier.as_ref() else { return Vec::new() };
    let cells = barrier_cells(lab, rivers, ri);
    let crest = cells.iter().map(|&i| lab.bed_m[i]).fold(f32::NEG_INFINITY, f32::max) + b.height_m;
    let side = lab.side;
    cells
        .into_iter()
        .filter_map(|i| {
            let (x, z) = (i as u32 % side, i as u32 / side);
            let rise = crest - lab.bed_m[i];
            if !breach {
                return Some((IVec2::new(x as i32, z as i32), rise));
            }
            let (d, _, _) = super::course_metrics(&rivers[ri].course, Vec2::new(x as f32, z as f32));
            (d <= b.breach_half_cells + 0.5).then_some((IVec2::new(x as i32, z as i32), -rise))
        })
        .filter(|(_, d)| d.abs() > 1e-3)
        .collect()
}

/// Stamp the lab bed, river class and normal-depth water once the world exists.
pub fn author_water_lab_system(
    mut state: ResMut<WaterLabScene>,
    params: Res<WorldGenParams>,
    mut grid: Option<ResMut<WorldWaterGrid>>,
    mut dense: Option<ResMut<WorldGenDenseTerrainCache>>,
    mut static_depth: Option<ResMut<WorldStaticWaterDepth>>,
    mut chunks: Query<(&Chunk, &mut ChunkCellMatrix)>,
    mut gate: Option<ResMut<DenseTerrainHydrationGate>>,
    mut edited: MessageWriter<TerrainEdited>,
) {
    if state.stamp != 0 {
        return;
    }
    let (Some(grid), Some(dense)) = (grid.as_mut(), dense.as_mut()) else { return };
    if !dense.is_live_height_grid() || chunks.is_empty() {
        return;
    }
    let side = super::LAB_SIDE;
    if grid.width != side || grid.height != side || dense.width != side || dense.height != side {
        warn_once!("water lab: world is {}x{}, lab needs {side}x{side}", grid.width, grid.height);
        return;
    }
    let rivers = water_lab_layout();
    let lab = author_water_lab(&rivers, TILE_METRES_GAMEPLAY);
    let range_m = params.elevation_range_m.max(1.0);
    let lift = (params.biome_tuning.shallow_water_height_max * range_m + LIFT_ABOVE_WATER_LINE_M - super::LAB_BASE_M).max(0.0);

    let n = lab.bed_m.len();
    let mut elevation = vec![0.0_f32; n];
    let mut moisture = dense.moisture[..n].to_vec();
    let mut water_class = vec![WaterClass::Dry; n];
    let mut static_depth_m = vec![0.0_f32; n];
    let mut restore_beds = Vec::new();
    for i in 0..n {
        let bed = lab.bed_m[i] + lift;
        elevation[i] = (bed / range_m).clamp(0.02, 0.98);
        if lab.role[i] == LabCell::Channel as u8 {
            water_class[i] = WaterClass::River;
            static_depth_m[i] = lab.normal_depth_m[lab.river[i] as usize];
            moisture[i] = 0.95;
            restore_beds.push((i as u32 % side, i as u32 / side, bed));
        } else if lab.role[i] == LabCell::Floodplain as u8 {
            moisture[i] = moisture[i].max(0.6);
        }
    }
    let buffers = TerrainStampBuffers {
        width: side,
        height: side,
        elevation,
        moisture,
        family: dense.family[..n].to_vec(),
        water_class,
        static_depth_m: Some(static_depth_m),
        restore_channel_beds: Some(restore_beds),
    };
    let Some(stamp) = apply_terrain_stamp(
        &buffers,
        true,
        true,
        true,
        params.as_ref(),
        dense,
        grid,
        static_depth.as_deref_mut(),
        &mut chunks,
        gate.as_deref_mut(),
    ) else {
        return;
    };
    edited.write(TerrainEdited { stamp, width: side, height: side });

    let mut events = Vec::new();
    for (ri, r) in rivers.iter().enumerate() {
        if let Some(b) = &r.barrier {
            events.push((b.place_s, ri, false));
            if let Some(t) = b.breach_s {
                events.push((t, ri, true));
            }
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    info!(
        target: "water_lab",
        "stamped {} rivers, {} sources, lift {lift:.0} m, {} barrier events, stamp={stamp}",
        rivers.len(),
        lab.sources.len(),
        events.len()
    );
    state.rivers = rivers;
    state.lab = Some(lab);
    state.stamp = stamp;
    state.events = events;
    state.next_event = 0;
}

/// Each lab river gets its own inflow at its head (scene data, like DamFlood's pinned baseflow);
/// re-applied whenever the field re-derives its sources from the world.
pub fn pin_water_lab_sources_system(state: Res<WaterLabScene>, mut field: ResMut<SurfaceWaterField>) {
    let Some(lab) = state.lab.as_ref() else { return };
    if !field.wired || field.width != lab.side || field.height != lab.side {
        return;
    }
    let same = field.river_sources().len() == lab.sources.len()
        && field
            .river_sources()
            .iter()
            .zip(&lab.sources)
            .all(|(s, (c, q))| s.cell == *c && (s.derived_m3s - q).abs() < 1e-3);
    if !same {
        field.set_river_sources(&lab.sources);
        info!(target: "water_lab", "pinned {} lab sources, inflow {:.0} m3/s", lab.sources.len(), field.inflow_m3s);
    }
}

/// Place and breach embankments on the sim clock through the ground-edit queue (terrain, render
/// and the water bed all follow from there).
pub fn water_lab_barrier_timeline_system(
    mut state: ResMut<WaterLabScene>,
    sim_time: Res<SimTimeMicros>,
    mut queue: ResMut<GroundDeformQueue>,
) {
    let t = sim_time.0 as f32 / 1_000_000.0;
    while state.next_event < state.events.len() && state.events[state.next_event].0 <= t {
        let (et, ri, breach) = state.events[state.next_event];
        state.next_event += 1;
        let Some(lab) = state.lab.as_ref() else { return };
        let cells = barrier_event_cells(lab, &state.rivers, ri, breach);
        info!(
            target: "water_lab",
            "t={t:.0} s (event {et:.0} s): {} barrier on {} ({} cells)",
            if breach { "breach" } else { "place" },
            state.rivers[ri].name,
            cells.len()
        );
        if !cells.is_empty() {
            queue.push(GroundDeformOp::Grade { cells });
        }
    }
}

/// Capture runs only (`VFX_CAPTURE=1`): window stills at steady state and 2 / 15 min after every
/// barrier event, to `debug_runs/water_lab/game/`, so one playtest shows how the game renders
/// each moment the headless recorder scores.
pub fn water_lab_stills_system(
    state: Res<WaterLabScene>,
    sim_time: Res<SimTimeMicros>,
    field: Res<SurfaceWaterField>,
    params: Res<WorldGenParams>,
    mut next: Local<usize>,
    mut commands: Commands,
) {
    if state.lab.is_none() || !crate::render::probes::vfx_capture_env::vfx_capture_enabled() {
        return;
    }
    let mut moments: Vec<(f32, String)> = vec![(1700.0, "steady".into())];
    for &(t, ri, breach) in &state.events {
        let what = format!("{}_{}", if breach { "breach" } else { "place" }, state.rivers[ri].name);
        moments.push((t + 120.0, format!("{what}_+2min")));
        moments.push((t + 900.0, format!("{what}_+15min")));
    }
    moments.sort_by(|a, b| a.0.total_cmp(&b.0));
    moments.dedup_by(|a, b| (a.0 - b.0).abs() < 30.0);
    let t = sim_time.0 as f32 / 1_000_000.0;
    let mut shot = None;
    while *next < moments.len() && moments[*next].0 <= t {
        shot = Some(moments[*next].clone());
        *next += 1;
    }
    let Some((at, name)) = shot else { return };
    let dir = std::path::Path::new("debug_runs/water_lab/game");
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let stem = format!("{:05}s_{name}", at as u32);
    let path = dir.join(format!("{stem}.png"));
    info!(target: "water_lab", "still at t={t:.0} s -> {}", path.display());
    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    if let Some(lab) = state.lab.as_ref() {
        write_cell_map(dir, &stem, t, lab, &field, &params);
    }
}

/// The field's cells at a still, for `tools/sim_review/water_lab.py --game`: little-endian f32
/// layers `bed_m, depth_m, qx_m3s, qy_m3s, ref_depth_m, lab_bed_m` (`side * side` each; the last
/// is the bed the lab meant to stamp, lifted like the stamp) + a JSON sidecar.
fn write_cell_map(dir: &std::path::Path, stem: &str, t: f32, lab: &WaterLabAuthored, field: &SurfaceWaterField, params: &WorldGenParams) {
    let n = (lab.side * lab.side) as usize;
    if !field.wired || field.width != lab.side || field.height != lab.side || field.depth_m.len() != n {
        warn!(target: "water_lab", "cell map {stem}: field {}x{} does not match the lab", field.width, field.height);
        return;
    }
    let range_m = params.elevation_range_m.max(1.0);
    let lift = (params.biome_tuning.shallow_water_height_max * range_m + LIFT_ABOVE_WATER_LINE_M - super::LAB_BASE_M).max(0.0);
    let zeros = vec![0.0_f32; n];
    let lab_bed: Vec<f32> = lab.bed_m.iter().map(|b| b + lift).collect();
    let layers: [(&str, &[f32]); 6] = [
        ("bed_m", &field.bed_m),
        ("depth_m", &field.depth_m),
        ("qx_m3s", if field.qx_m3s.len() == n { &field.qx_m3s } else { &zeros }),
        ("qy_m3s", if field.qy_m3s.len() == n { &field.qy_m3s } else { &zeros }),
        ("ref_depth_m", if field.ref_depth_m.len() == n { &field.ref_depth_m } else { &zeros }),
        ("lab_bed_m", &lab_bed),
    ];
    let mut bytes = Vec::with_capacity(n * 4 * layers.len());
    for (_, l) in &layers {
        for v in l.iter() {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    let meta = serde_json::json!({
        "t": t, "side": lab.side, "dx_m": field.dx_m, "lift_m": lift,
        "layers": layers.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        "inflow_m3s": field.inflow_m3s, "mass_m3": field.mass_m3,
        "sources": field.river_sources().iter().map(|s| [s.cell as f32, s.derived_m3s]).collect::<Vec<_>>(),
    });
    let ok = std::fs::write(dir.join(format!("{stem}.cells.f32")), bytes).is_ok()
        && std::fs::write(dir.join(format!("{stem}.cells.json")), meta.to_string()).is_ok();
    if !ok {
        warn!(target: "water_lab", "cell map {stem}: write failed");
    }
}

/// Once the lab is stamped, start the launch's scenario script (`--test waterlab` names
/// `water_lab.scenario.ron`: sim speed and log lines; the barrier timeline is scene data above).
pub fn load_water_lab_script_system(
    state: Res<WaterLabScene>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut host: ResMut<crate::scenario::script_host::EngineScriptHost>,
    mut done: Local<bool>,
) {
    if *done || state.stamp == 0 {
        return;
    }
    *done = true;
    let Some(path) = launch.as_ref().and_then(|l| l.scenario_path.clone()) else { return };
    match std::fs::read_to_string(&path).map(|t| ron::from_str::<crate::scenario::ScenarioFileV1>(&t)) {
        Ok(Ok(file)) => {
            host.load_script(file);
            info!(target: "water_lab", "loaded {path}");
        }
        Ok(Err(err)) => warn!(target: "water_lab", "scenario {path} parse failed: {err}"),
        Err(err) => warn!(target: "water_lab", "scenario {path} unreadable: {err}"),
    }
}

/// Registers the in-game water lab scene.
pub struct WaterLabPlugin;

impl Plugin for WaterLabPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WaterLabScene>().add_systems(
            Update,
            (
                author_water_lab_system,
                pin_water_lab_sources_system
                    .after(author_water_lab_system)
                    .after(crate::systems::water::seed_surface_water_system)
                    .before(crate::systems::water::step_surface_water_system),
                water_lab_barrier_timeline_system.after(author_water_lab_system),
                water_lab_stills_system.after(water_lab_barrier_timeline_system),
                load_water_lab_script_system.after(author_water_lab_system),
            )
                .run_if(water_lab_active),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breach_cuts_back_exactly_what_placing_raised_in_the_notch() {
        let rivers = water_lab_layout();
        let lab = author_water_lab(&rivers, TILE_METRES_GAMEPLAY);
        for (ri, r) in rivers.iter().enumerate() {
            let Some(b) = &r.barrier else { continue };
            let place = barrier_event_cells(&lab, &rivers, ri, false);
            assert!(!place.is_empty(), "{}", r.name);
            assert!(place.iter().all(|(_, d)| *d > 0.0 && *d <= b.height_m + 30.0), "{}", r.name);
            let breach = barrier_event_cells(&lab, &rivers, ri, true);
            for (c, d) in &breach {
                let up = place.iter().find(|(p, _)| p == c).expect("notch cell is a barrier cell").1;
                assert!((up + d).abs() < 1e-4);
            }
            if b.breach_s.is_some() {
                assert!(!breach.is_empty(), "{}: a scheduled breach cuts some cells", r.name);
            }
        }
    }
}
