//! The first seconds of a hit: flash, burst, thrown earth and sparks, and the fireball of fuel
//! that catches as it leaves a broken tank.
//!
//! Read only and stateless: every row is a function of the seconds since the hit. The burst is
//! thick at once, so the damaged model that replaces the whole one appears behind it.

use bevy::prelude::*;

use super::pack::{encode_smoke_tint, GpuParticleInstance, ParticleClass};
use super::particle_anim::{pack, project, FireAnim};
use crate::economy::resource_flow::{Escape, EscapeCause};
use crate::render::particle_domains::{EXHAUST_SOOT_TINT, EXHAUST_STEAM_TINT, FIREBALL_TINT, FLARE_FLAME_CLASS};
use crate::systems::fire::contents_spill::{ContentsSpill, SpillFuel};
use crate::systems::fire::ember_physics::{hash01, FIRE_TILE_METERS, GRAVITY_MPS2};

/// Seconds until the last smoke of a burst is gone.
pub const BLAST_BURST_S: f32 = 8.0;
/// Seconds until the soot of a fuel fireball is gone.
pub const FUEL_FIREBALL_S: f32 = 12.0;
/// Largest radius drawn (m): a huge warhead must not fill the view with one card.
const BURST_RADIUS_MAX_M: f32 = 60.0;
const FLASH_S: f32 = 0.22;
const EARTH_TINT: u8 = 4;
/// Seconds the jet from a split tank lasts when nearly empty, and what a full one adds.
const JET_SECS_MIN: f32 = 4.0;
const JET_SECS_FULL: f32 = 16.0;
const JET_DROPS: u32 = 110;
/// Time a drop is in the air (s).
const JET_FLIGHT_S: f32 = 0.9;
/// Height of the tear over the ground (m).
const JET_HEIGHT_M: f32 = 3.5;
/// Seconds until the vapour of a rupture is gone.
const RUPTURE_S: f32 = 3.5;

/// Fast at first, then settling at 1.
fn ease_out(t: f32, rate: f32) -> f32 {
    1.0 - (-t.max(0.0) * rate).exp()
}

/// 1 until `from`, then smoothly down to 0 at `to`.
fn fade(t: f32, from: f32, to: f32) -> f32 {
    let f = ((t - from) / (to - from)).clamp(0.0, 1.0);
    1.0 - f * f * (3.0 - 2.0 * f)
}

/// An even spread of directions over the upper half of a ball: (ground direction, share up).
fn dome(k: u32, n: u32, seed: u32) -> (Vec2, f32) {
    let up = (k as f32 + 0.5) / n as f32;
    let turn = k as f32 * 2.399_963 + hash01(seed, 1) * std::f32::consts::TAU;
    (Vec2::from_angle(turn) * (1.0 - up * up).sqrt(), up)
}

/// How one burst differs from the next: it leans one way, and is taller or flatter, faster or slower.
struct Shape {
    lean: Vec2,
    tall: f32,
    pace: f32,
}

impl Shape {
    fn of(seed: u32) -> Self {
        Self {
            lean: Vec2::from_angle(hash01(seed, 11) * std::f32::consts::TAU) * 0.55 * hash01(seed, 12),
            tall: 0.75 + 0.6 * hash01(seed, 13),
            pace: 0.8 + 0.45 * hash01(seed, 14),
        }
    }

    /// Uneven reach by direction, 0.7..1.3.
    fn reach(&self, side: Vec2, seed: u32) -> f32 {
        let a = side.to_angle();
        1.0 + 0.18 * (2.0 * a + 6.3 * hash01(seed, 15)).sin() + 0.12 * (3.0 * a + 6.3 * hash01(seed, 16)).sin()
    }
}

fn flame(at: (Vec2, f32), heat: f32, alpha: f32, radius_m: f32) -> GpuParticleInstance {
    pack(at, heat, alpha, FLARE_FLAME_CLASS, radius_m / FIRE_TILE_METERS)
}

fn smoke(at: (Vec2, f32), tint: u8, alpha: f32, radius_m: f32) -> GpuParticleInstance {
    pack(at, encode_smoke_tint(0.55, tint), alpha, ParticleClass::Smoke.as_f32(), radius_m / FIRE_TILE_METERS)
}

/// One opaque puff of burning gas.
fn fire_body(at: (Vec2, f32), heat: f32, alpha: f32, radius_m: f32) -> GpuParticleInstance {
    pack(at, encode_smoke_tint(heat, FIREBALL_TINT), alpha, ParticleClass::Smoke.as_f32(), radius_m / FIRE_TILE_METERS)
}

/// The burst of one detonation `t` seconds ago. Reduced motion keeps only the settled smoke.
pub fn blast_burst_rows(centre: Vec2, radius_m: f32, t: f32, seed: u32, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    if !(0.0..BLAST_BURST_S).contains(&t) || radius_m <= 0.0 {
        return;
    }
    let r = radius_m.clamp(3.0, BURST_RADIUS_MAX_M);
    let first = out.len();
    let shape = Shape::of(seed);
    if !anim.still {
        if t < FLASH_S {
            let k = 1.0 - t / FLASH_S;
            out.push(flame(project(centre, Vec2::ZERO, r * 0.5), 1.0, 0.9 * k, r * (1.2 + 1.2 * ease_out(t, 14.0))));
            out.push(flame(project(centre, Vec2::ZERO, r * 0.5), 1.0, k, r * 0.7));
        }
        let life = (0.55 + 0.02 * r) * shape.pace;
        for k in 0..24 {
            let (side, up) = dome(k, 24, seed);
            let reach = r * 1.05 * ease_out(t, 12.0) * (0.6 + 0.4 * hash01(seed, 100 + k)) * shape.reach(side, seed);
            let ends = life * (0.6 + 0.6 * hash01(seed, 200 + k));
            let alpha = fade(t, ends * 0.2, ends);
            if alpha > 0.01 {
                let at = project(centre, (side + shape.lean * up) * reach, r * 0.25 + up * reach * shape.tall + 2.5 * t);
                let (heat, size) = (0.95 - 0.75 * (t / ends).min(1.0), r * (0.42 + 0.25 * ease_out(t, 6.0)));
                out.push(fire_body(at, heat, 0.9 * alpha, size));
                out.push(flame(at, heat, 0.14 * alpha, size));
            }
        }
        // Hot fragments on true ballistic arcs, each with a short tail.
        for k in 0..16 {
            let speed = (7.0 + 13.0 * hash01(seed, 300 + k)) * (r / 6.0).sqrt();
            let (side, up) = dome(k, 16, seed ^ 0x55);
            let side = side + shape.lean * 0.6;
            let climb = speed * (0.45 + 0.55 * up);
            let lands = 2.0 * climb / GRAVITY_MPS2;
            for tail in 0..2 {
                let s = t - tail as f32 * 0.035;
                if s <= 0.0 || s >= lands {
                    continue;
                }
                let at = project(centre, side * speed * s, 1.0 + climb * s - 0.5 * GRAVITY_MPS2 * s * s);
                let cool = 1.0 - s / lands;
                let row = pack(at, 0.1 + 0.6 * cool, 0.8 * cool * (1.0 - 0.45 * tail as f32), 0.0, 0.012 - 0.003 * tail as f32);
                out.push(row);
            }
        }
    }
    // Smoke boils up through the fire, climbs and thins.
    for k in 0..44 {
        let (side, up) = dome(k, 44, seed ^ 0xA7);
        let reach = r * (1.05 * ease_out(t, 12.0) + 0.12 * t) * shape.reach(side, seed);
        let side = side + shape.lean * up;
        let z = r * 0.2 + up * reach * shape.tall + 1.6 * r * ease_out(t, 0.35) * (0.4 + 0.6 * hash01(seed, 400 + k));
        let ends = BLAST_BURST_S * (0.5 + 0.5 * hash01(seed, 500 + k));
        let tint = if k % 3 == 0 { EARTH_TINT } else { EXHAUST_SOOT_TINT };
        let drift = anim.wind_mps * t * 0.6 * ease_out(t, 0.6);
        let alpha = 0.95 * ease_out(t, 22.0) * fade(t, 0.5, ends);
        out.push(smoke(project(centre, side * reach + drift, z), tint, alpha, r * (0.42 + 0.30 * ease_out(t, 1.2) + 0.03 * t)));
    }
    // Dust driven outward along the ground.
    for k in 0..20 {
        let turn = (k as f32 + hash01(seed, 600 + k)) / 20.0 * std::f32::consts::TAU;
        let reach = r * (0.5 + 1.6 * ease_out(t, 2.6)) * (0.8 + 0.4 * hash01(seed, 620 + k));
        let alpha = 0.95 * ease_out(t, 12.0) * fade(t, 0.5, 4.5);
        let way = Vec2::from_angle(turn);
        let reach = reach * shape.reach(way, seed);
        let at = project(centre, way * reach + anim.wind_mps * t * 0.3, r * 0.1 + 0.5 * t);
        out.push(smoke(at, EARTH_TINT, alpha, r * (0.32 + 0.38 * ease_out(t, 1.5))));
    }
    let start = first.min(out.len());
    let mut kept = out.split_off(start);
    kept.retain(|row| row.ember_class_radius_smoke.x > 0.01);
    out.append(&mut kept);
}

/// Radius (m) of the ball of fire a fuel makes as it catches: gasoline goes up in one great
/// ball, crude hardly flashes.
fn fireball_radius_m(spill: &ContentsSpill) -> f32 {
    let mist = match spill.escape.cause {
        EscapeCause::Struck => 0.7 + 0.6 * spill.escape.force,
        // What boils in a full shell flashes to vapour when it lets go; a nearly empty one only pours.
        EscapeCause::Split => 0.4 + 0.45 * spill.escape.force,
    };
    (spill.pool_radius_m() * (0.22 + 0.42 * spill.fuel.law().flash) * mist).clamp(2.0, 26.0)
}

/// The rolling fireball of a spill that has just caught, and the soot it leaves.
pub fn fuel_fireball_rows(spill: &ContentsSpill, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    let t = spill.fire_secs;
    // Only the first catch has vapour to flash; a pool relit after rain has none.
    if spill.age_secs - t > FUEL_FIREBALL_S {
        return;
    }
    if spill.suppressed || spill.fuel == SpillFuel::Solid || !(0.0..FUEL_FIREBALL_S).contains(&t) {
        return;
    }
    let (law, seed) = (spill.fuel.law(), spill.seed());
    let shape = Shape::of(seed);
    let r = fireball_radius_m(spill) * (0.85 + 0.3 * hash01(seed, 17));
    let origin = spill.tile.as_vec2() + Vec2::splat(0.5) + spill.place_m / FIRE_TILE_METERS;
    let grown = ease_out(t + 0.05, 2.6);
    // It lifts off as it burns, and stalls when it has cooled.
    let centre_z = r * 0.45 + 2.0 * r * ease_out(t, 0.42);
    let n = 40;
    for k in 0..n {
        let up = 2.0 * (k as f32 + 0.5) / n as f32 - 1.0;
        // The ball rolls: hot gas climbs its middle and folds down its side.
        let turn = k as f32 * 2.399_963 + hash01(seed, 2) * std::f32::consts::TAU;
        let shell = 0.45 + 0.5 * hash01(seed, 700 + k);
        let side = Vec2::from_angle(turn) * (1.0 - up * up).sqrt() * r * shell * grown
            + (shape.lean * 0.35 + spill.escape.toward * 0.4 * spill.escape.force) * centre_z;
        let z = (centre_z * shape.tall + up * r * shell * grown).max(0.5);
        let drift = anim.wind_mps * t * 0.6 * ease_out(t, 0.5);
        let at = project(origin, side + drift, z);
        let ends = (1.5 + 0.09 * r) * shape.pace * (0.55 + 0.75 * hash01(seed, 800 + k));
        if !anim.still {
            let alpha = ease_out(t + 0.02, 10.0) * fade(t, ends * 0.35, ends);
            if alpha > 0.01 {
                let (heat, size) = (0.95 - 0.75 * (t / ends).min(1.0), r * (0.32 + 0.12 * grown));
                out.push(fire_body(at, heat, 0.85 * alpha, size));
                out.push(flame(at, heat, 0.08 * alpha, size));
            }
        }
        // Each piece turns to soot where it burned out, never before.
        let soot = (0.5 + 0.5 * law.smoke) * (1.0 - fade(t, ends * 0.3, ends)) * fade(t, ends + 1.0, FUEL_FIREBALL_S * (0.6 + 0.4 * shell));
        if soot > 0.01 {
            out.push(smoke(at, EXHAUST_SOOT_TINT, soot, r * (0.34 + 0.035 * t)));
        }
    }
}

/// The shell letting go: a crack of white vapour out of the tear, plates and sparks after it.
pub fn rupture_rows(spill: &ContentsSpill, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    let (t, seed) = (spill.age_secs, spill.seed());
    let Escape { cause, toward, force } = spill.escape;
    if cause != EscapeCause::Split || anim.still || !(0.0..RUPTURE_S).contains(&t) {
        return;
    }
    let origin = spill.tile.as_vec2() + Vec2::splat(0.5) + spill.place_m / FIRE_TILE_METERS;
    let size = 3.0 + 5.0 * force;
    if t < 0.3 {
        out.push(flame(project(origin, toward * 1.5, JET_HEIGHT_M), 1.0, 1.0 - t / 0.3, size * (0.8 + 2.0 * t)));
    }
    // Vapour bursts out of the tear in a cone, then hangs and thins.
    for k in 0..46 {
        let wide = (hash01(seed, 1_500 + k) - 0.5) * 1.5;
        let reach = size * (0.5 + 2.6 * hash01(seed, 1_550 + k)) * ease_out(t, 3.5);
        let z = JET_HEIGHT_M + reach * (0.15 + 0.7 * hash01(seed, 1_600 + k)) + 1.5 * t;
        let side = Vec2::from_angle(wide).rotate(toward) * reach + anim.wind_mps * t * 0.5;
        let alpha = 0.85 * ease_out(t, 25.0) * fade(t, 0.3, RUPTURE_S * (0.5 + 0.5 * hash01(seed, 1_650 + k)));
        out.push(smoke(project(origin, side, z), EXHAUST_STEAM_TINT, alpha, size * (0.16 + 0.26 * ease_out(t, 1.6))));
    }
    // Torn plate and glowing scale.
    for k in 0..26 {
        let speed = (6.0 + 16.0 * hash01(seed, 1_700 + k)) * (0.6 + 0.6 * force);
        let climb = speed * (0.35 + 0.5 * hash01(seed, 1_750 + k));
        let lands = 2.0 * climb / GRAVITY_MPS2;
        if t >= lands {
            continue;
        }
        let way = Vec2::from_angle((hash01(seed, 1_800 + k) - 0.5) * 2.6).rotate(toward);
        let at = project(origin, way * speed * t, JET_HEIGHT_M + climb * t - 0.5 * GRAVITY_MPS2 * t * t);
        out.push(pack(at, 0.75 - 0.5 * t / lands, 0.9, 0.0, 0.016));
    }
}

/// Burning liquid shooting from the tear of a split tank. The arc sinks as the tank empties.
pub fn split_jet_rows(spill: &ContentsSpill, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    let Escape { cause, toward, force } = spill.escape;
    let lasts = JET_SECS_MIN + JET_SECS_FULL * force;
    let t = spill.age_secs;
    if cause != EscapeCause::Split || anim.still || spill.suppressed || spill.fire_secs <= 0.0 || !(0.0..lasts).contains(&t) {
        return;
    }
    let (seed, press) = (spill.seed(), (1.0 - t / lasts).sqrt());
    let origin = spill.tile.as_vec2() + Vec2::splat(0.5) + spill.place_m / FIRE_TILE_METERS;
    for k in 0..JET_DROPS {
        let flown = t / JET_FLIGHT_S - hash01(seed, 900 + k);
        // The jet grows out of the tear: a drop shows once it has left.
        if flown < 0.0 {
            continue;
        }
        let f = flown.fract();
        let reach = spill.jet_m() * press * (0.8 + 0.4 * hash01(seed, 1_100 + k));
        let side = toward.perp() * (hash01(seed, 1_300 + k) - 0.5) * (0.6 + 3.0 * f);
        let z = JET_HEIGHT_M * (1.0 - f) + 4.0 * JET_HEIGHT_M * force * press * f * (1.0 - f);
        let at = project(origin, toward * reach * f + side + anim.wind_mps * 0.4 * f * f, z.max(0.3));
        out.push(flame(at, 0.9 - 0.35 * f, 0.55 * (f / 0.05).min(1.0) * fade(f, 0.7, 1.0), 0.8 + 1.7 * f));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::resource_flow::IncidentId;
    use crate::render::fire_vfx::particle_anim::particle_ground_and_height_m;

    const MOVING: FireAnim = FireAnim { time_s: 0.0, wind_mps: Vec2::ZERO, still: false };

    fn burst(t: f32, anim: &FireAnim) -> Vec<GpuParticleInstance> {
        let mut out = Vec::new();
        blast_burst_rows(Vec2::splat(20.0), 6.0, t, 9, anim, &mut out);
        out
    }

    fn cover(rows: &[GpuParticleInstance]) -> f32 {
        rows.iter().map(|r| r.ember_class_radius_smoke.x * r.ember_class_radius_smoke.z.powi(2)).sum()
    }

    fn is_flame(row: &&GpuParticleInstance) -> bool {
        row.ember_class_radius_smoke.y < 0.5
    }

    #[test]
    fn a_burst_covers_the_target_at_once_and_thins_without_a_jump() {
        assert!(cover(&burst(0.04, &MOVING)) > 0.3, "thick within one frame or two");
        let mut before = cover(&burst(0.3, &MOVING));
        let peak = before;
        for i in 1..=230 {
            let now = cover(&burst(0.3 + i as f32 / 30.0, &MOVING));
            assert!((now - before).abs() < 0.08 * peak, "step {i}: {before} -> {now}");
            before = now;
        }
        assert!(before < 0.05 * peak);
        assert!(burst(BLAST_BURST_S, &MOVING).is_empty());
    }

    #[test]
    fn fragments_fly_up_and_come_down_inside_the_ground_line() {
        let highest = |t: f32| {
            burst(t, &MOVING).iter().filter(|r| r.ember_class_radius_smoke.y == 0.0)
                .map(|r| particle_ground_and_height_m(r).1).fold(0.0, f32::max)
        };
        assert!(highest(1.0) > highest(0.1));
        assert_eq!(highest(6.0), 0.0, "all landed");
    }

    #[test]
    fn reduced_motion_shows_no_flash_and_no_flying_sparks() {
        let still = FireAnim { still: true, ..MOVING };
        assert_eq!(burst(0.1, &still).iter().filter(is_flame).count(), 0);
        assert!(!burst(0.1, &still).is_empty());
    }

    #[test]
    fn no_two_bursts_have_the_same_shape() {
        let rows = |seed| {
            let mut out = Vec::new();
            blast_burst_rows(Vec2::splat(20.0), 6.0, 0.3, seed, &MOVING, &mut out);
            let (lo, hi) = out.iter().map(|r| particle_ground_and_height_m(r).1).fold((f32::MAX, f32::MIN), |(a, b), z| (a.min(z), b.max(z)));
            hi - lo
        };
        let tall: Vec<f32> = (1..9).map(rows).collect();
        let spread = tall.iter().copied().fold(f32::MIN, f32::max) / tall.iter().copied().fold(f32::MAX, f32::min);
        assert!(spread > 1.15, "{tall:?}");
        assert_eq!(rows(3), rows(3));
    }

    fn caught(fuel: SpillFuel, since: f32) -> Vec<GpuParticleInstance> {
        let id = IncidentId { owner: 3, instance_generation: 1, sequence: 1 };
        let mut s = ContentsSpill::new(id, 3, IVec2::splat(10), fuel, 200.0);
        (s.age_secs, s.fire_secs) = (since, since);
        let mut out = Vec::new();
        fuel_fireball_rows(&s, &MOVING, &mut out);
        out
    }

    #[test]
    fn gasoline_makes_a_far_bigger_fireball_than_crude_and_both_turn_to_soot() {
        let glow = |fuel| caught(fuel, 0.8).iter().filter(is_flame).map(|r| r.ember_class_radius_smoke.z).sum::<f32>();
        assert!(glow(SpillFuel::Gasoline) > 2.5 * glow(SpillFuel::Crude));
        for fuel in [SpillFuel::Gasoline, SpillFuel::Crude] {
            assert_eq!(caught(fuel, 7.0).iter().filter(is_flame).count(), 0);
            assert!(!caught(fuel, 7.0).is_empty());
        }
        assert!(caught(SpillFuel::Solid, 0.5).is_empty(), "coal does not flash");
    }

    #[test]
    fn a_split_tank_shoots_a_jet_and_a_struck_one_goes_up_in_a_bigger_ball() {
        let rows = |cause, secs: f32| {
            let id = IncidentId { owner: 3, instance_generation: 1, sequence: 1 };
            let mut s = ContentsSpill::new(id, 3, IVec2::splat(10), SpillFuel::Gasoline, 200.0);
            s.escape = Escape { cause, toward: Vec2::X, force: 0.8 };
            (s.age_secs, s.fire_secs) = (secs, secs);
            let mut jet = Vec::new();
            split_jet_rows(&s, &MOVING, &mut jet);
            (jet.len(), fireball_radius_m(&s))
        };
        let (struck, split) = (rows(EscapeCause::Struck, 1.0), rows(EscapeCause::Split, 1.0));
        assert!(struck.0 == 0 && split.0 > 0 && struck.1 > 1.4 * split.1);
        assert_eq!(rows(EscapeCause::Split, 60.0).0, 0, "the tank has run empty");
    }
}
