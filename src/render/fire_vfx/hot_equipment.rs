//! A tank that overheats, before it fails and as it fails.
//!
//! The hotter the shell, the redder it glows. Near its weak point it boils off its contents
//! through the relief valve, in puffs that come faster as it weakens, and the last of them burn.
//! Read only: temperatures come from [`EquipmentHeatBook`]; every row is a function of them and time.

use bevy::prelude::*;

use super::pack::{encode_smoke_tint, GpuParticleInstance};
use super::particle_anim::{pack, project, FireAnim};
use crate::construction::studio_equipment_fire::{EquipmentHeatBook, HotUnit};
use crate::render::particle_domains::{EXHAUST_STEAM_TINT, FLARE_FLAME_CLASS};
use crate::render::pixel_world::motion_still;
use crate::render::{ParticleClass, WorldFireParticleFrame};
use crate::systems::fire::ember_physics::{hash01, FIRE_TILE_METERS};

/// Rows all hot units may add in one frame.
const HOT_ROWS_MAX: usize = 900;
/// Steel shows its first dull red here (C).
const RED_FROM_C: f32 = 320.0;
const RED_FULL_C: f32 = 850.0;
/// The valve opens this far (C) below the weak point.
const VENT_BEFORE_C: f32 = 170.0;
/// Farther above the weak point (C) than this the vapour burns as it leaves.
const VENT_BURNS_C: f32 = 60.0;

/// How hard the valve blows, 0 (shut) to 1.
fn venting(unit: &HotUnit) -> f32 {
    ((unit.temp_c - unit.weak_from_c + VENT_BEFORE_C) / (2.0 * VENT_BEFORE_C)).clamp(0.0, 1.0)
}

/// Rows of one hot unit. `seed` keeps two units apart.
pub fn hot_unit_rows(unit: &HotUnit, seed: u32, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    let t = if anim.still { 0.0 } else { anim.time_s };
    let origin = unit.centre_m / FIRE_TILE_METERS;
    let half = unit.half_m;
    let tall = (half.min_element() * 1.5).clamp(2.0, 12.0);
    let red = ((unit.temp_c - RED_FROM_C) / (RED_FULL_C - RED_FROM_C)).clamp(0.0, 1.0);
    if red > 0.0 {
        for k in 0..10 {
            let side = Vec2::new(hash01(seed, 10 + k) - 0.5, hash01(seed, 30 + k) - 0.5) * 1.7 * half;
            let z = tall * (0.15 + 0.85 * hash01(seed, 50 + k));
            let breath = 0.85 + 0.15 * (t * (1.1 + hash01(seed, 70 + k)) + 6.3 * hash01(seed, 90 + k)).sin();
            let size = half.min_element() * (0.55 + 0.35 * hash01(seed, 110 + k));
            // The round sprite: heat below 0.4 is a glow, not a flame.
            out.push(pack(
                project(origin, side, z),
                0.05 + 0.3 * red,
                0.42 * red * breath,
                ParticleClass::Ember.as_f32(),
                size / FIRE_TILE_METERS,
            ));
        }
    }
    let blow = venting(unit);
    if blow <= 0.0 || anim.still {
        return;
    }
    let burns = unit.temp_c > unit.weak_from_c + VENT_BURNS_C;
    let puffs = 6 + (22.0 * blow) as u32;
    let life = 2.6 - 1.2 * blow;
    let valve = Vec2::new(hash01(seed, 3) - 0.5, hash01(seed, 4) - 0.5) * half;
    for k in 0..puffs {
        let f = (t / life + (k as f32 + 0.4 * hash01(seed, 200 + k)) / puffs as f32).fract();
        let climb = (7.0 + 20.0 * blow) * (1.0 - (-2.4 * f).exp());
        let shake = Vec2::from_angle(6.3 * hash01(seed, 300 + k)) * (0.3 + 2.2 * f);
        let off = valve + shake + anim.wind_mps * f * life * 0.7;
        let at = project(origin, off, tall + climb);
        let size = (0.5 + 3.4 * f) * (0.7 + 0.5 * blow);
        let steam = encode_smoke_tint(0.85, EXHAUST_STEAM_TINT);
        let alpha = (0.35 + 0.55 * blow) * (f / 0.05).min(1.0) * (1.0 - f).powf(1.3);
        out.push(pack(at, steam, alpha, ParticleClass::Smoke.as_f32(), size / FIRE_TILE_METERS));
        if burns && f < 0.55 {
            let hot = 0.75 - 0.9 * f;
            out.push(pack(at, hot, 0.7 * blow * (1.0 - f / 0.55), FLARE_FLAME_CLASS, 0.75 * size / FIRE_TILE_METERS));
        }
    }
}

/// Append the glow and vapour of every hot unit (after the spill fires).
pub fn append_hot_equipment_particles(
    time: Res<Time>,
    climate: Option<Res<crate::render::ClimateVisualAggregate>>,
    motion: Option<Res<crate::gui::ReducedMotionSettings>>,
    book: Option<Res<EquipmentHeatBook>>,
    failed: Query<(&crate::strategic::ConstructionSite, &crate::construction::studio_equipment_state::StudioEquipmentState)>,
    mut frame: ResMut<WorldFireParticleFrame>,
) {
    let Some(book) = book.filter(|b| !b.units.is_empty()) else { return };
    let anim = FireAnim {
        time_s: time.elapsed_secs(),
        wind_mps: climate.as_deref().map_or(Vec2::ZERO, |c| c.mean_wind_mps),
        still: motion_still(motion.as_deref()),
    };
    let mut rows = Vec::new();
    for ((site, id), unit) in &book.units {
        // A torn shell holds no pressure.
        let torn = failed.iter().any(|(s, state)| s.site_id == *site && state.containment_breached(id));
        let shown = if torn { HotUnit { weak_from_c: f32::MAX, ..unit.clone() } } else { unit.clone() };
        let seed = id.bytes().fold(*site as u32, |h, b| h.wrapping_mul(16_777_619) ^ u32::from(b));
        hot_unit_rows(&shown, seed, &anim, &mut rows);
        if rows.len() >= HOT_ROWS_MAX {
            break;
        }
    }
    rows.truncate(HOT_ROWS_MAX);
    frame.instances.extend_from_slice(&rows);
    frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(temp_c: f32) -> (usize, usize, usize) {
        let unit = HotUnit {
            piece_id: "tank".into(),
            centre_m: Vec2::splat(100.0),
            half_m: Vec2::splat(4.0),
            temp_c,
            exposure: 1.0,
            weak_from_c: 450.0,
        };
        let mut out = Vec::new();
        hot_unit_rows(&unit, 7, &FireAnim { time_s: 3.0, wind_mps: Vec2::ZERO, still: false }, &mut out);
        let of = |class: f32| out.iter().filter(|r| r.ember_class_radius_smoke.y == class).count();
        (of(ParticleClass::Ember.as_f32()), of(ParticleClass::Smoke.as_f32()), of(FLARE_FLAME_CLASS))
    }

    #[test]
    fn a_tank_glows_then_vents_harder_then_its_vapour_burns() {
        assert_eq!(rows(120.0), (0, 0, 0), "warm: nothing to see");
        let (_, early, flames) = rows(340.0);
        assert!(early > 0 && flames == 0);
        let (glow, late, flames) = rows(600.0);
        assert!(glow > 0 && late > early && flames > 0);
    }
}
