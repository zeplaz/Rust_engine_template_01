//! Behaviour: on a generated map, rain puts out a fire that keeps burning when the weather stays dry.

use bevy::prelude::*;

use super::cell_spread::{RAIN_BLOCKS_SPREAD_MM_H, SPREAD_HEAT_MIN};
use super::chunk_fire_overlay::{chunk_fire_edge_spread, chunk_fire_overlay_tick, spawn_chunk_fire_overlay_on_matrix};
use super::combustion::MIN_CELL_FUEL_FOR_SPREAD;
use super::{ChunkFireOverlay, ChunkSurfaceFire, FireEcologyStats};
use crate::systems::ecology::water_vegetation_tests::chunks_of_generated_world;
use crate::systems::sim_control::{SimControlState, SimStepClock};
use crate::systems::weather::{ChunkWeather, CHUNK_RAIN_FULL_SCALE_MM_H};
use crate::terrain::generation::world_generator_enhanced::generated_world_for_tests;
use crate::terrain::generation::{Chunk, ChunkCellMatrix};
use crate::terrain::world_map_scale::TileExtentPreset;
use crate::systems::chunk_environment_persist::ChunkEnvironmentPersistHooks;

/// Chunks each way round the fire that take part.
const REACH: i32 = 2;
/// Fuel of a forested cell. The map's ground starts bare; its trees are grown by other systems.
const FOREST_FUEL: f32 = 0.9;
/// Sim seconds before and after the weather turns.
const DRY_STEPS: u32 = 20;
const RAIN_STEPS: u32 = 20;

/// The driest-footed inland chunk of a generated map with its neighbours, as `(fire chunk, chunks)`.
fn burn_ground() -> (IVec2, Vec<(IVec2, ChunkCellMatrix)>) {
    let (params, _, _, cache) = generated_world_for_tests(77, TileExtentPreset::MediumSmall);
    let chunks = chunks_of_generated_world(&params, cache);
    let near = |c: IVec2, at: IVec2| (c - at).abs().max_element() <= REACH;
    let dry = |m: &ChunkCellMatrix| m.water.iter().filter(|w| !w.is_open_water()).count();
    let at = chunks
        .iter()
        .map(|(c, _)| *c)
        .max_by_key(|at| {
            let land: usize = chunks.iter().filter(|(c, _)| near(*c, *at)).map(|(_, m)| dry(m)).sum();
            (land, at.x, at.y)
        })
        .expect("a generated map has chunks");
    (at, chunks.into_iter().filter(|(c, _)| near(*c, at)).collect())
}

fn burning(app: &mut App) -> usize {
    let mut q = app.world_mut().query::<&ChunkFireOverlay>();
    q.iter(app.world())
        .flat_map(|o| o.heat.iter().zip(&o.fuel))
        .filter(|(h, f)| **h >= SPREAD_HEAT_MIN && **f >= MIN_CELL_FUEL_FOR_SPREAD)
        .count()
}

fn step(app: &mut App, steps: u32) {
    for _ in 0..steps {
        let mut clock = app.world_mut().resource_mut::<SimStepClock>();
        clock.due = 1;
        clock.steps += 1;
        app.update();
    }
}

/// Forest on every chunk (open water still cannot burn). Lights nine cells, lets them burn dry, then gives the same fire `rain_mm_h`. Cells burning
/// `(once lit, before the rain, at the end)`.
fn burn(at: IVec2, chunks: &[(IVec2, ChunkCellMatrix)], rain_mm_h: f32) -> (usize, usize, usize) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(SimControlState { paused: false, steps_remaining: 0, speed: 1.0, ..Default::default() })
        .init_resource::<SimStepClock>()
        .init_resource::<ChunkEnvironmentPersistHooks>()
        .init_resource::<FireEcologyStats>()
        .add_systems(
            Update,
            (spawn_chunk_fire_overlay_on_matrix, chunk_fire_overlay_tick, chunk_fire_edge_spread).chain(),
        );
    for (coord, matrix) in chunks {
        let wx = ChunkWeather { wind_mps: Vec2::new(4.0, 0.0), wind_speed: 0.3, ..Default::default() };
        app.world_mut().spawn((Chunk { coord: *coord }, matrix.clone(), wx, ChunkSurfaceFire::default()));
    }
    app.update();
    let mut q = app.world_mut().query::<&mut ChunkFireOverlay>();
    for mut fire in q.iter_mut(app.world_mut()) {
        fire.fuel.fill(FOREST_FUEL);
    }
    let mut q = app.world_mut().query::<(&Chunk, &ChunkCellMatrix, &mut ChunkFireOverlay)>();
    let (_, matrix, mut fire) =
        q.iter_mut(app.world_mut()).find(|(c, ..)| c.coord == at).expect("the fire's chunk");
    let (w, mid) = (matrix.size.x as usize, matrix.size.x as usize / 2);
    for y in mid - 1..=mid + 1 {
        for x in mid - 1..=mid + 1 {
            fire.heat[y * w + x] = 0.85;
        }
    }
    let lit = burning(&mut app);
    step(&mut app, DRY_STEPS);
    let before = burning(&mut app);
    let mut q = app.world_mut().query::<&mut ChunkWeather>();
    for mut wx in q.iter_mut(app.world_mut()) {
        wx.rain_mm_h = rain_mm_h;
        wx.rain_intensity = (rain_mm_h / CHUNK_RAIN_FULL_SCALE_MM_H).clamp(0.0, 1.0);
    }
    step(&mut app, RAIN_STEPS);
    (lit, before, burning(&mut app))
}

#[test]
fn rain_puts_out_a_fire_that_keeps_burning_when_dry() {
    let (at, chunks) = burn_ground();
    let (lit, before, dry_end) = burn(at, &chunks, 0.0);
    let (_, before_rain, rain_end) = burn(at, &chunks, RAIN_BLOCKS_SPREAD_MM_H);
    println!("lit {lit}, before {before}, dry end {dry_end}, rain end {rain_end}");
    assert!(before > lit, "the fire spreads while it is dry: {lit} lit, {before} burning");
    assert_eq!(before, before_rain, "both runs are the same fire until the rain");
    assert!(dry_end > 0, "left dry it still burns, so only the rain can put it out");
    assert_eq!(rain_end, 0, "heavy rain puts it out");
}
