//! Pool fires: flames and smoke over spilled fuel.
//!
//! Read only. [`ContentsSpill::patches`] says where the liquid lies and which part is alight; the
//! rows are a stateless animation of that, appended to the shared [`WorldFireParticleFrame`].
//! Flames stand only where the fire front has already passed.

use bevy::prelude::*;

use super::blast_burst::{fuel_fireball_rows, rupture_rows, split_jet_rows};
use super::pack::encode_smoke_tint;
use super::particle_anim::{pack, project, FireAnim};
use crate::render::particle_domains::{EXHAUST_SOOT_TINT, FLARE_FLAME_CLASS};
use crate::render::pixel_world::motion_still;
use crate::render::{GpuParticleInstance, ParticleClass, WorldFireParticleFrame};
use crate::systems::fire::contents_spill::{ContentsSpill, ContentsSpillBook, SpillPatch};
use crate::systems::fire::ember_physics::{hash01, FIRE_TILE_METERS};
use crate::systems::sim_control::SimStepClock;

/// Rows all spill fires may add in one frame.
const SPILL_ROWS_MAX: usize = 2200;
const FLASH_SECS: f32 = 4.0;

/// Rows of one burning spill.
pub fn spill_fire_rows(spill: &ContentsSpill, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    if spill.suppressed || spill.fire_secs <= 0.0 {
        return;
    }
    for (i, patch) in spill.patches().iter().enumerate().filter(|(_, p)| p.lit > 0.0) {
        let seed = spill.seed() ^ (i as u32 + 1).wrapping_mul(2_654_435_761);
        patch_rows(spill, patch, seed, anim, out);
    }
}

fn patch_rows(spill: &ContentsSpill, patch: &SpillPatch, seed: u32, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    let law = spill.fuel.law();
    let t = if anim.still { 0.0 } else { anim.time_s };
    let origin = spill.tile.as_vec2() + Vec2::splat(0.5);
    let r = patch.radius_m;
    let flash = 1.0 + law.flash * (1.0 - spill.age_secs / FLASH_SECS).max(0.0);
    let height = (r * law.flame_height * patch.lit.sqrt() * flash).clamp(1.5, 45.0);
    let (ignition, front) = (spill.ignition_m(), spill.front_m());

    let licks = ((r * r * 0.35) as u32).clamp(5, 70);
    for s in 0..licks {
        let rho = hash01(seed, 100 + s).sqrt();
        let base = patch.offset_m + Vec2::from_angle(hash01(seed, 200 + s) * std::f32::consts::TAU) * r * 0.9 * rho;
        if !patch.splash && base.distance(ignition) > front {
            continue;
        }
        let cycle = 0.8 + 0.7 * hash01(seed, 300 + s);
        let f = (t / cycle + hash01(seed, 400 + s)).fract();
        // Tallest over the middle of the pool, and drawn in towards it as the air rushes up.
        let z = height * (1.0 - 0.65 * rho * rho) * f;
        let inward = (patch.offset_m - base) * 0.45 * f;
        let off = base + inward + anim.wind_mps * 0.12 * z.sqrt();
        let radius_m = (0.7 + 0.24 * r) * (1.0 - 0.7 * f) * (0.75 + 0.5 * hash01(seed, 500 + s));
        // Heavy fuel burns a deeper red under its own soot.
        let hot = 0.8 - 0.3 * law.smoke;
        out.push(pack(
            project(origin, off, z + 0.3),
            hot * (1.0 - 0.8 * f),
            0.42 * (f / 0.08).min(1.0) * (1.0 - f).powf(0.6),
            FLARE_FLAME_CLASS,
            radius_m / FIRE_TILE_METERS,
        ));
    }

    let puffs = ((r * 3.0 * law.smoke * patch.lit) as u32).clamp(1, 48);
    let life = 15.0;
    for s in 0..puffs {
        let f = (t / life + (s as f32 + hash01(seed, 600 + s)) / puffs as f32).fract();
        // No smoke may be older than the fire that made it.
        if f * life > spill.fire_secs {
            continue;
        }
        let around = Vec2::from_angle(hash01(seed, 700 + s) * std::f32::consts::TAU) * r * 0.45;
        let z = height * 0.6 + (30.0 + 2.2 * r) * (1.0 - (-2.2 * f).exp());
        let off = patch.offset_m + around * (1.0 + 1.2 * f) + anim.wind_mps * (f * life) * 0.8;
        out.push(pack(
            project(origin, off, z),
            encode_smoke_tint(0.55, EXHAUST_SOOT_TINT),
            law.smoke * (f / 0.06).min(1.0) * (1.0 - f).powf(1.1),
            ParticleClass::Smoke.as_f32(),
            (r * (0.35 + 1.0 * f) + 0.6) / FIRE_TILE_METERS,
        ));
    }
}

/// Append flames and smoke of every burning spill (after the site fires).
pub fn append_spill_fire_particles(
    time: Res<Time>,
    climate: Option<Res<crate::render::ClimateVisualAggregate>>,
    motion: Option<Res<crate::gui::ReducedMotionSettings>>,
    spills: Option<Res<ContentsSpillBook>>,
    clock: Option<Res<SimStepClock>>,
    mut frame: ResMut<WorldFireParticleFrame>,
) {
    let Some(spills) = spills.filter(|book| !book.spills.is_empty()) else {
        return;
    };
    let anim = FireAnim {
        time_s: time.elapsed_secs(),
        wind_mps: climate.as_deref().map_or(Vec2::ZERO, |c| c.mean_wind_mps),
        still: motion_still(motion.as_deref()),
    };
    let part_secs = clock.map_or(0.0, |c| c.part_secs());
    let mut rows = Vec::new();
    for spill in &spills.spills {
        let spill = spill.drawn_ahead(part_secs);
        spill_fire_rows(&spill, &anim, &mut rows);
        fuel_fireball_rows(&spill, &anim, &mut rows);
        rupture_rows(&spill, &anim, &mut rows);
        split_jet_rows(&spill, &anim, &mut rows);
        if rows.len() >= SPILL_ROWS_MAX {
            break;
        }
    }
    rows.truncate(SPILL_ROWS_MAX);
    frame.instances.extend_from_slice(&rows);
    frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::resource_flow::IncidentId;
    use crate::render::fire_vfx::particle_anim::particle_ground_and_height_m;
    use crate::systems::fire::contents_spill::SpillFuel;

    fn burning(fuel: SpillFuel, secs: f32) -> ContentsSpill {
        let id = IncidentId { owner: 3, instance_generation: 1, sequence: 1 };
        let mut s = ContentsSpill::new(id, 3, IVec2::splat(10), fuel, 200.0);
        (s.flow, s.age_secs, s.fire_secs) = (Vec2::X, secs, secs);
        s
    }

    fn rows(s: &ContentsSpill) -> (Vec<GpuParticleInstance>, Vec<GpuParticleInstance>) {
        let mut out = Vec::new();
        spill_fire_rows(s, &FireAnim { time_s: 5.0, wind_mps: Vec2::ZERO, still: false }, &mut out);
        out.into_iter().partition(|r| r.ember_class_radius_smoke.y == FLARE_FLAME_CLASS)
    }

    #[test]
    fn gasoline_burns_taller_and_crude_smokes_more() {
        let top = |rows: &[GpuParticleInstance]| {
            rows.iter().map(|r| particle_ground_and_height_m(r).1).fold(0.0, f32::max)
        };
        let (gasoline, crude) = (rows(&burning(SpillFuel::Gasoline, 60.0)), rows(&burning(SpillFuel::Crude, 60.0)));
        assert!(top(&gasoline.0) > top(&crude.0));
        let density = |rows: &[GpuParticleInstance]| {
            rows.iter().map(|r| r.ember_class_radius_smoke.x).sum::<f32>() / rows.len() as f32
        };
        assert!(density(&crude.1) > density(&gasoline.1));
    }

    #[test]
    fn flames_follow_the_front_and_rain_puts_them_out() {
        let mut s = burning(SpillFuel::Diesel, 4.0);
        let few = rows(&s).0.len();
        s.fire_secs = 60.0;
        s.age_secs = 60.0;
        assert!(rows(&s).0.len() > few);
        s.suppressed = true;
        assert!(rows(&s).0.is_empty() && rows(&s).1.is_empty());
    }
}
