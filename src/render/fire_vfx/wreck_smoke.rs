//! Smoke over vehicles that burnt out a short while ago. Read only.

use bevy::prelude::*;

use super::pack::{encode_smoke_tint, GpuParticleInstance};
use super::particle_anim::{pack, project, FireAnim};
use crate::economy::logistics::orders::model::Tick;
use crate::economy::logistics::orders::LogisticsOrdersSnapshotRes;
use crate::render::particle_domains::EXHAUST_SOOT_TINT;
use crate::render::pixel_world::motion_still;
use crate::render::{ParticleClass, WorldFireParticleFrame};
use crate::systems::fire::ember_physics::{hash01, FIRE_TILE_METERS};

/// Ticks a wreck smokes.
const SMOKE_TICKS: Tick = 240;
const PUFFS: u32 = 18;

/// Puffs of one wreck at `at_m`; `left` runs from 1 to 0 while it dies down.
fn smoke_rows(at_m: Vec2, seed: u32, left: f32, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    let t = if anim.still { 0.0 } else { anim.time_s };
    for k in 0..PUFFS {
        let life = 3.0 + 2.5 * hash01(seed, k);
        let f = (t / life + hash01(seed, 40 + k)).fract();
        let off = Vec2::from_angle(6.3 * hash01(seed, 80 + k)) * (0.8 + 1.2 * f) + anim.wind_mps * f * life * 0.7;
        let alpha = 0.55 * left.sqrt() * (f / 0.12).min(1.0) * (1.0 - f);
        let puff = encode_smoke_tint(0.6, EXHAUST_SOOT_TINT);
        out.push(pack(project(at_m / FIRE_TILE_METERS, off, 1.2 + 11.0 * f), puff, alpha, ParticleClass::Smoke.as_f32(), (0.7 + 2.6 * f) / FIRE_TILE_METERS));
    }
}

/// Append the smoke of fresh wrecks (after the water jets).
pub fn append_wreck_smoke_particles(
    time: Res<Time>,
    climate: Option<Res<crate::render::ClimateVisualAggregate>>,
    motion: Option<Res<crate::gui::ReducedMotionSettings>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut frame: ResMut<WorldFireParticleFrame>,
) {
    let Some(snapshot) = snapshot else { return };
    let anim = FireAnim {
        time_s: time.elapsed_secs(),
        wind_mps: climate.as_deref().map_or(Vec2::ZERO, |c| c.mean_wind_mps),
        still: motion_still(motion.as_deref()),
    };
    let mut rows = Vec::new();
    for row in &snapshot.0.wrecks {
        let age = snapshot.0.tick.saturating_sub(row.wreck.lost_tick);
        if age < SMOKE_TICKS {
            let left = 1.0 - age as f32 / SMOKE_TICKS as f32;
            smoke_rows(row.wreck.place_m(), row.wreck.id.0.wrapping_mul(2_654_435_761), left, &anim, &mut rows);
        }
    }
    if !rows.is_empty() {
        frame.instances.extend_from_slice(&rows);
        frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
    }
}
