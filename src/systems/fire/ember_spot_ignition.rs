//! Long-range **ember** spot ignition: [`emit_ember_spot_ignition_events`] samples hot
//! [`ChunkFireOverlay`](super::types::ChunkFireOverlay) cells and enqueues
//! [`SimEffectKind::IgniteCells`](crate::sim::effects::SimEffectKind) via
//! [`SimEffectQueue`](crate::sim::effects::SimEffectQueue) (VSS-T3-001 single funnel).
//! [`apply_ember_spot_ignitions`] applies heat from [`EmberSpotIgnitionEvent`] written **only**
//! by [`drain_sim_effect_queue_system`](crate::sim::effects::drain_sim_effect_queue_system).

use std::collections::HashMap;

use bevy::prelude::*;

use crate::sim::effects::{SimEffectEvent, SimEffectKind, SimEffectQueue, SimEffectSource};
use crate::systems::chunk_environment_persist::{
    ChunkEnvironmentDirty, ChunkEnvironmentPersistHooks,
};
use crate::systems::weather::ChunkWeather;
use crate::terrain::generation::{Chunk, ChunkCellMatrix};
use crate::terrain::ChunkCellKey;

use super::cell_spread::fire_strength_in_rain;
use super::chunk_fire_overlay::FireColdChunks;
use super::chunk_surface_fire::ChunkSurfaceFire;
use super::ecology_metrics::FireEcologyStats;
use super::ember_physics::spot_landing_offset_tiles;
use super::fire_fuel::FireFuelField;
use super::surface_water::SurfaceWaterFireGate;
use super::types::ChunkFireOverlay;

/// Apply heat at a chunk cell. Consumed by [`apply_ember_spot_ignitions`].
/// **Sole production writer:** `drain_sim_effect_queue_system` (VSS-T3-001).
#[derive(Message, Clone, Copy, Debug)]
pub struct EmberSpotIgnitionEvent {
    pub target: ChunkCellKey,
    pub spark: f32,
}

#[inline]
fn hash01(sim: u64, chunk: IVec2, cell: u32, salt: u32) -> f32 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    sim.hash(&mut h);
    chunk.hash(&mut h);
    cell.hash(&mut h);
    salt.hash(&mut h);
    let v = h.finish();
    (v as f64 / u64::MAX as f64) as f32
}

/// Map a local cell offset that may cross chunk boundaries into a [`ChunkCellKey`].
/// Assumes axis-aligned chunk grid with dimensions `sx`×`sy`.
pub fn resolve_spot_ignite_cell(
    origin_chunk: IVec2,
    sx: u32,
    sy: u32,
    local_x: i32,
    local_y: i32,
    ox: i32,
    oy: i32,
) -> Option<ChunkCellKey> {
    let sx = sx as i32;
    let sy = sy as i32;
    if sx <= 0 || sy <= 0 {
        return None;
    }
    let mut x = local_x + ox;
    let mut y = local_y + oy;
    let mut cx = origin_chunk.x;
    let mut cy = origin_chunk.y;
    while x < 0 {
        x += sx;
        cx -= 1;
    }
    while x >= sx {
        x -= sx;
        cx += 1;
    }
    while y < 0 {
        y += sy;
        cy -= 1;
    }
    while y >= sy {
        y -= sy;
        cy += 1;
    }
    if x < 0 || y < 0 || x >= sx || y >= sy {
        return None;
    }
    let idx = (y * sx + x) as u32;
    Some(ChunkCellKey::new(IVec2::new(cx, cy), idx))
}

/// Reads overlay + fuel + weather; enqueues spot jumps through [`SimEffectQueue`] (not a direct
/// [`EmberSpotIgnitionEvent`] writer — VSS-T3-001).
pub fn emit_ember_spot_ignition_events(
    sim_steps: crate::systems::sim_control::FixedSimSteps,
    water_gate: SurfaceWaterFireGate,
    mut queue: ResMut<SimEffectQueue>,
    mut witness: Option<ResMut<FireEcologyStats>>,
    cold: Option<Res<FireColdChunks>>,
    q: Query<(
        Entity,
        &Chunk,
        &ChunkCellMatrix,
        &ChunkWeather,
        Option<&FireFuelField>,
        Ref<ChunkFireOverlay>,
    )>,
) {
    // PH-1: fire advances on whole sim steps (fixed dt), not frame time.
    let Some((step_ix, dt)) = sim_steps.whole_steps() else {
        return;
    };

    const HEAT_MIN: f32 = 0.22;
    const MAX_EMBERS_PER_CHUNK: usize = 96;
    /// Per-second scale — was 0.55 and almost never landed spots under typical dt.
    const EMIT_RATE: f32 = 1.85;
    const SALT_PROB: u32 = 0xE0BE_5700;
    const SALT_D: u32 = 0xE0BE_5701;
    const SALT_ANG: u32 = 0xE0BE_5702;
    const SALT_SIZE: u32 = 0xE0BE_5703;
    const SALT_UP: u32 = 0xE0BE_5704;
    const SALT_WIND: u32 = 0xE0BE_5705;

    let mut cells: Vec<(ChunkCellKey, f32)> = Vec::new();

    for (entity, chunk, matrix, wx, fuel_opt, ovl) in &q {
        // No heat at the overlay tick and no write since this system last ran: nothing to throw.
        // Rolls are hashed per step, chunk and cell, so a skipped chunk shifts no other roll.
        if !ovl.is_changed() && cold.as_ref().is_some_and(|c| c.0.contains(&entity)) {
            continue;
        }
        let sx_u = matrix.size.x as usize;
        let sy_u = matrix.size.y as usize;
        let n = sx_u.saturating_mul(sy_u);
        if n == 0 || ovl.heat.len() != n || ovl.fuel.len() != n {
            continue;
        }
        let ember = fuel_opt.map(|f| f.ember_spread_factor).unwrap_or(0.25);
        let rain = fire_strength_in_rain(wx.rain_mm_h);
        // Prefer continuous wind m/s so spotting tracks WeatherField, not only the 0..1 proxy.
        let wind = 1.0 + wx.wind_mps.length() * 0.08 + wx.wind_speed * 0.35;

        let heat = ovl.heat.as_slice();
        let fuel = ovl.fuel.as_slice();
        let mut sent = 0usize;
        for i in 0..n {
            if sent >= MAX_EMBERS_PER_CHUNK {
                break;
            }
            // Cheap heat test first: almost every cell is cold, and the water probe is a lookup.
            let h = heat[i];
            if h < HEAT_MIN {
                continue;
            }
            if water_gate.cell_has_standing_water(chunk.coord, matrix, i) {
                continue;
            }
            let f = fuel[i];
            let base_p = h * h * f * ember * rain * wind * dt * EMIT_RATE;
            if base_p <= 0.0 {
                continue;
            }
            let r = hash01(step_ix, chunk.coord, i as u32, SALT_PROB);
            if r > base_p.clamp(0.0, 0.85) {
                continue;
            }

            let ly = i / sx_u;
            let lx = i % sx_u;
            // Same ballistic ember model as the visual embers (`ember_physics`): buoyant lofting,
            // drag, wind drift, cooling. An ember that goes dark before landing ignites nothing.
            let size01 = 0.25 + 0.75 * hash01(step_ix, chunk.coord, i as u32, SALT_SIZE);
            let Some(off) = spot_landing_offset_tiles(
                h,
                wx.wind_mps,
                size01,
                hash01(step_ix, chunk.coord, i as u32, SALT_ANG),
                hash01(step_ix, chunk.coord, i as u32, SALT_D),
                hash01(step_ix, chunk.coord, i as u32, SALT_UP),
                hash01(step_ix, chunk.coord, i as u32, SALT_WIND),
            ) else {
                continue;
            };
            let ox = off.x.round() as i32;
            let oy = off.y.round() as i32;
            if ox == 0 && oy == 0 {
                continue; // lands on its own (already burning) cell
            }

            let Some(target) = resolve_spot_ignite_cell(
                chunk.coord,
                matrix.size.x,
                matrix.size.y,
                lx as i32,
                ly as i32,
                ox,
                oy,
            ) else {
                continue;
            };

            let spark = (h * 0.07 * ember * (0.55 + wx.wind_speed * 0.45)).clamp(0.0, 0.3);
            if spark > 1e-4 {
                cells.push((target, spark));
                sent += 1;
            }
        }
    }

    if cells.is_empty() {
        return;
    }
    if let Some(ref mut w) = witness {
        w.ember_spots_emitted = w
            .ember_spots_emitted
            .saturating_add(cells.len() as u64);
    }
    let _ = queue.push(SimEffectEvent {
        source: SimEffectSource::Ecology,
        cause_id: format!("CAUSE-ember-spot-{}", step_ix),
        parent_effect_id: None,
        kind: SimEffectKind::IgniteCells { cells },
    });
}

pub fn apply_ember_spot_ignitions(
    mut reader: MessageReader<EmberSpotIgnitionEvent>,
    water_gate: SurfaceWaterFireGate,
    mut hooks: ResMut<ChunkEnvironmentPersistHooks>,
    mut witness: Option<ResMut<FireEcologyStats>>,
    chunks: Query<(Entity, &Chunk), With<ChunkFireOverlay>>,
    mut q: Query<(
        &ChunkCellMatrix,
        &mut ChunkFireOverlay,
        &mut ChunkSurfaceFire,
        &mut ChunkEnvironmentDirty,
    )>,
) {
    let mut accum: HashMap<IVec2, HashMap<u32, f32>> = HashMap::new();
    for ev in reader.read() {
        if ev.spark <= 1e-6 {
            continue;
        }
        accum
            .entry(ev.target.chunk)
            .or_default()
            .entry(ev.target.cell_index)
            .and_modify(|s| *s += ev.spark)
            .or_insert(ev.spark);
    }
    if accum.is_empty() {
        return;
    }

    let coord_to_entity: HashMap<IVec2, Entity> =
        chunks.iter().map(|(e, c)| (c.coord, e)).collect();

    for (coord, cells) in accum {
        let Some(&entity) = coord_to_entity.get(&coord) else {
            continue;
        };
        let Ok((matrix, mut ovl, mut surf, mut dirty)) = q.get_mut(entity) else {
            continue;
        };

        let n = (matrix.size.x * matrix.size.y) as usize;
        if ovl.heat.len() != n {
            continue;
        }

        let mut any = false;
        let mut applied = 0u64;
        for (idx_u32, spark) in cells {
            let i = idx_u32 as usize;
            if i >= n {
                continue;
            }
            if water_gate.cell_has_standing_water(coord, matrix, i) {
                continue;
            }
            let m = matrix.moisture.get(i).copied().unwrap_or(0.5);
            let damp = (1.0 - m * 0.9).max(0.05);
            let spark = spark * damp;
            if spark <= 1e-6 {
                continue;
            }
            // Warhead / script sparks (≥ ~0.3) can light sparse litter — bump fuel to the
            // spread floor so ember_heat_deposit does not no-op on DEFAULT_CELL_FUEL_SEED.
            let mut fuel = ovl.fuel.get(i).copied().unwrap_or(0.0);
            if spark >= 0.3 && fuel < super::combustion::MIN_CELL_FUEL_FOR_SPREAD {
                fuel = super::combustion::MIN_CELL_FUEL_FOR_SPREAD;
                if i < ovl.fuel.len() {
                    ovl.fuel[i] = fuel;
                }
            }
            let spark = super::cell_spread::ember_heat_deposit(fuel, spark);
            if spark <= 1e-6 {
                continue;
            }
            let nh = (ovl.heat[i] + spark).clamp(0.0, 1.0);
            if nh > ovl.heat[i] + 1e-6 {
                ovl.heat[i] = nh;
                any = true;
                applied = applied.saturating_add(1);
            }
        }

        if let Some(ref mut w) = witness {
            w.ember_spots_applied = w.ember_spots_applied.saturating_add(applied);
        }

        if any {
            let mean_h: f32 = ovl.heat.iter().sum::<f32>() / n as f32;
            let mean_f: f32 = ovl.fuel.iter().sum::<f32>() / n.max(1) as f32;
            surf.heat = mean_h;
            surf.fuel = mean_f;

            dirty.fire_field = true;
            hooks.notify_fire_field_dirty(entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_crosses_chunk_east() {
        let k = resolve_spot_ignite_cell(IVec2::ZERO, 4, 4, 3, 0, 2, 0).expect("key");
        assert_eq!(k.chunk, IVec2::new(1, 0));
        assert_eq!(k.cell_index, 1);
    }

    #[test]
    fn resolve_same_chunk() {
        let k = resolve_spot_ignite_cell(IVec2::new(2, -1), 8, 8, 4, 4, 1, -2).expect("key");
        assert_eq!(k.chunk, IVec2::new(2, -1));
        assert_eq!(k.cell_index, 4 + 1 + (4 - 2) * 8);
    }

    #[test]
    fn emit_does_not_own_ember_message_writer() {
        let src = include_str!("ember_spot_ignition.rs");
        let needle = format!("Message{}<EmberSpotIgnitionEvent>", "Writer");
        assert!(
            !src.contains(&needle),
            "spot diffusion must enqueue SimEffectQueue — sole MessageWriter is drain"
        );
        assert!(src.contains("ResMut<SimEffectQueue>"));
    }

    use crate::systems::fire::chunk_fire_overlay::{chunk_fire_overlay_tick, FireColdChunks};
    use crate::systems::fire::{ChunkSurfaceFire, FireEcologyStats};
    use crate::systems::sim_control::{SimControlState, SimStepClock};

    const SIDE: u32 = 16;

    /// Overlay tick, a test write between tick and emit, then emit. `skip: false` empties the
    /// cold set so that emit scans every chunk; both apps are built the same way.
    fn app(skip: bool, ignite_at_frame: u32) -> App {
        let mut frame = 0u32;
        let poke = move |mut q: Query<(&Chunk, &mut ChunkFireOverlay)>| {
            frame += 1;
            if frame != ignite_at_frame {
                return;
            }
            for (chunk, mut ovl) in &mut q {
                if chunk.coord == IVec2::new(6, 0) {
                    ovl.heat.fill(0.95);
                    ovl.fuel.fill(1.0);
                }
            }
        };
        let forget = move |mut cold: ResMut<FireColdChunks>| {
            if !skip {
                cold.0.clear();
            }
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(SimControlState { paused: false, steps_remaining: 0, speed: 1.0, ..Default::default() })
            .init_resource::<SimStepClock>()
            .init_resource::<ChunkEnvironmentPersistHooks>()
            .init_resource::<FireEcologyStats>()
            .init_resource::<FireColdChunks>()
            .init_resource::<SimEffectQueue>()
            .add_systems(Update, (chunk_fire_overlay_tick, poke, forget, emit_ember_spot_ignition_events).chain());
        app
    }

    fn spawn(app: &mut App, x: i32, heat: f32) -> Entity {
        let n = (SIDE * SIDE) as usize;
        let mut matrix = ChunkCellMatrix::new(UVec2::splat(SIDE));
        matrix.elevation.fill(1.0);
        let mut wx = ChunkWeather::default();
        wx.wind_mps = Vec2::new(10.0, 0.0);
        wx.wind_speed = 0.7;
        app.world_mut()
            .spawn((
                Chunk { coord: IVec2::new(x, 0) },
                matrix,
                wx,
                ChunkFireOverlay {
                    heat: vec![heat; n],
                    fuel: vec![1.0; n],
                    smoke: vec![0.0; n],
                    toxic: vec![0.0; n],
                    burn_hold: vec![0; n],
                },
                ChunkSurfaceFire::default(),
                ChunkEnvironmentDirty::default(),
            ))
            .id()
    }

    /// One sim step; returns the ember cells enqueued in it.
    fn step(app: &mut App) -> Vec<(ChunkCellKey, f32)> {
        {
            let mut clock = app.world_mut().resource_mut::<SimStepClock>();
            clock.due = 1;
            clock.steps += 1;
        }
        app.update();
        let mut queue = app.world_mut().resource_mut::<SimEffectQueue>();
        let mut out = Vec::new();
        for event in std::mem::take(&mut queue.pending) {
            if let SimEffectKind::IgniteCells { cells } = event.kind {
                out.extend(cells);
            }
        }
        out
    }

    #[test]
    fn skipping_cold_chunks_leaves_the_ignitions_of_a_mixed_map_unchanged() {
        let run = |skip: bool| {
            let mut app = app(skip, 4);
            for (x, heat) in [(0, 0.9), (1, 0.0), (3, 0.0), (6, 0.0)] {
                spawn(&mut app, x, heat);
            }
            let steps: Vec<_> = (0..10).map(|_| step(&mut app)).collect();
            let cold = app.world().resource::<FireColdChunks>().0.len();
            (steps, cold)
        };
        let (skipped, cold) = run(true);
        let (scanned, _) = run(false);
        assert!(cold > 0, "the run has chunks to skip");
        assert!(skipped.iter().any(|s| !s.is_empty()), "the fire throws embers");
        assert_eq!(skipped, scanned);
    }

    #[test]
    fn a_chunk_set_alight_after_the_tick_throws_embers_in_the_same_step() {
        let mut app = app(true, 4);
        let e = spawn(&mut app, 6, 0.0);
        for _ in 0..3 {
            assert!(step(&mut app).is_empty());
        }
        let lit = step(&mut app);
        assert!(app.world().resource::<FireColdChunks>().0.contains(&e), "the tick saw it cold");
        assert!(!lit.is_empty(), "the write after the tick is picked up");
    }
}
