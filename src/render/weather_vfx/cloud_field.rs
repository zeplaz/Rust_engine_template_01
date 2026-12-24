//! CLOUD-1 — the clouds over the voxel map: one population, read by everything that shows them.
//!
//! Each cloud has a kind, a size, a thickness and a life. It forms, drifts with the wind at its own
//! place, and breaks up when it is old or the sky over it dries out. The visible deck
//! (`pixel_world::clouds`) and the sun's shade map ([`super::cloud_shade`]) both draw
//! [`CloudPopulation::lobes_over`], so a shadow always has the outline and strength of its cloud.
//!
//! Presentation only: reads [`AtmosphereFrame`], writes nothing the simulation reads. Placement is
//! a pure function of slot and generation (no RNG).

use bevy::prelude::*;

use super::cloud_sheets::hash01;
use crate::render::pixel_world::{PixelWorldCameraFrame, PixelWorldTerrainField};
use crate::systems::atmosphere::AtmosphereFrame;
use crate::systems::sim_control::SimControlState;
use crate::systems::weather::{WeatherSample, WeatherVisualSettings};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const CLOUD_SLOTS: usize = 72;
/// The population repeats over this square (tiles), wider than the usual view.
pub(crate) const CLOUD_PERIOD_TILES: f32 = 480.0;
/// Clouds move faster than the wind alone would carry them, to suit the shortened game day.
const DRIFT_SCALE: f32 = 4.0;
/// Clear air between the highest ground and the lowest cloud base (display units).
const DECK_CLEARANCE: f32 = 6.0;
/// A forming cloud starts at this share of its full size.
const FORM_START_SIZE: f32 = 0.4;
/// How far a dispersing cloud has spread by the time it is gone.
const DISPERSE_SPREAD: f32 = 1.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CloudKind {
    /// Fair-weather heaps: small, crisp, short-lived.
    Cumulus,
    /// Broad grey layer.
    Stratus,
    /// High thin streaks that barely dim the sun.
    Cirrus,
    /// Tall rain cloud with the darkest shadow.
    Storm,
}

/// What one kind looks like. Lengths in tiles, times in sim seconds.
struct CloudShape {
    radius: (f32, f32),
    /// Width across the wind / length along it.
    aspect: (f32, f32),
    /// Optical depth of one lobe at its centre; light through it falls as `exp(-depth)`.
    depth: (f32, f32),
    lobes: u32,
    base: f32,
    thickness: f32,
    life: (f32, f32),
    drift: f32,
    /// Brightness of the drawn cloud (1 = white).
    tint: f32,
}

impl CloudKind {
    fn shape(self) -> CloudShape {
        match self {
            Self::Cumulus => CloudShape { radius: (7.0, 20.0), aspect: (0.6, 1.0), depth: (0.35, 0.85), lobes: 8, base: 4.0, thickness: 5.0, life: (90.0, 220.0), drift: 1.0, tint: 0.97 },
            Self::Stratus => CloudShape { radius: (32.0, 58.0), aspect: (0.5, 0.9), depth: (0.18, 0.40), lobes: 12, base: 0.0, thickness: 2.0, life: (240.0, 480.0), drift: 0.8, tint: 0.84 },
            Self::Cirrus => CloudShape { radius: (22.0, 46.0), aspect: (0.16, 0.30), depth: (0.05, 0.14), lobes: 7, base: 22.0, thickness: 0.5, life: (160.0, 360.0), drift: 1.6, tint: 1.0 },
            Self::Storm => CloudShape { radius: (20.0, 36.0), aspect: (0.75, 1.0), depth: (1.0, 1.7), lobes: 14, base: 2.0, thickness: 14.0, life: (200.0, 420.0), drift: 0.9, tint: 0.58 },
        }
    }

    /// Kind of cloud that forms in this weather; `roll` in `0..1` picks among the likely ones.
    fn forming_in(w: &WeatherSample, roll: f32) -> Self {
        if (w.rain_mm_h >= 1.0 || w.lightning > 0.25) && roll < 0.45 {
            Self::Storm
        } else if w.cloud > 0.65 {
            if roll < 0.8 { Self::Stratus } else { Self::Cumulus }
        } else if roll < 0.35 - 0.3 * w.cloud {
            Self::Cirrus
        } else if w.cloud > 0.4 && roll > 0.82 {
            Self::Stratus
        } else {
            Self::Cumulus
        }
    }
}

/// Share of cloud slots in use under a cloud cover of `cover`.
fn wanted_share(cover: f32) -> f32 {
    ((cover - 0.05) / 0.6).clamp(0.0, 1.0)
}

#[inline]
fn mix(range: (f32, f32), t: f32) -> f32 {
    range.0 + (range.1 - range.0) * t
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Cloud {
    pub kind: CloudKind,
    slot: u32,
    generation: u32,
    /// Tactical XY, wrapped to `0..CLOUD_PERIOD_TILES`.
    pub pos: Vec2,
    /// Direction the cloud is stretched along (the wind it formed in).
    along: Vec2,
    age: f32,
    life: f32,
    /// 0 = just forming, 1 = full size.
    pub form: f32,
    /// 0 = whole, 1 = gone. Once it starts it does not turn back.
    pub decay: f32,
}

impl Cloud {
    fn salt(&self) -> u32 {
        self.slot.wrapping_add(self.generation.wrapping_mul(7919))
    }

    fn forming(slot: u32, generation: u32, pos: Vec2, w: &WeatherSample) -> Self {
        let salt = slot.wrapping_add(generation.wrapping_mul(7919));
        let kind = CloudKind::forming_in(w, hash01(salt, 23));
        let along = if w.wind_mps.length_squared() > 0.01 { w.wind_mps.normalize() } else { Vec2::X };
        // A little off the wind line, so neighbours are not parallel.
        let along = Vec2::from_angle((hash01(salt, 24) - 0.5) * 0.7).rotate(along);
        Self { kind, slot, generation, pos, along, age: 0.0, life: mix(kind.shape().life, hash01(salt, 25)), form: 0.0, decay: 0.0 }
    }

    /// One step of drift and life. False once the cloud is gone.
    fn step(&mut self, wind_mps: Vec2, wanted: bool, dt: f32) -> bool {
        let shape = self.kind.shape();
        let own = 0.85 + 0.3 * hash01(self.salt(), 26);
        self.pos += wind_mps / TILE_METRES_GAMEPLAY * DRIFT_SCALE * shape.drift * own * dt;
        self.pos = self.pos.rem_euclid(Vec2::splat(CLOUD_PERIOD_TILES));
        self.age += dt;
        let turn = dt / (self.life * 0.25);
        if self.decay > 0.0 || !wanted || self.age > self.life {
            self.decay += turn;
        } else {
            self.form = (self.form + turn).min(1.0);
        }
        self.decay < 1.0
    }

    /// The soft blobs this cloud is made of, with the cloud centred on `centre`.
    fn push_lobes(&self, centre: Vec2, base_h: f32, out: &mut Vec<CloudLobe>) {
        let shape = self.kind.shape();
        let salt = self.salt();
        let r = |i: u32, k: u32| hash01(salt.wrapping_add(i.wrapping_mul(101)), k);
        let grown = self.form * self.form * (3.0 - 2.0 * self.form);
        let spread = 1.0 + (DISPERSE_SPREAD - 1.0) * self.decay;
        let radius = mix(shape.radius, hash01(salt, 27)) * (FORM_START_SIZE + (1.0 - FORM_START_SIZE) * grown);
        let across = radius * mix(shape.aspect, hash01(salt, 28));
        let side = self.along.perp();
        // The same vapour over a wider area: thinner as it spreads, and gone at the end.
        let depth = mix(shape.depth, hash01(salt, 29)) * grown * (1.0 - self.decay) / (spread * spread);
        if depth < 0.004 {
            return;
        }
        for i in 0..shape.lobes {
            let angle = r(i, 31) * std::f32::consts::TAU;
            // sqrt = even over the disc; the first lobe holds the middle.
            let out_from = if i == 0 { 0.0 } else { r(i, 32).sqrt() * 0.75 * spread };
            let size = (0.34 + 0.30 * r(i, 33)) * (1.0 - 0.35 * out_from.min(1.0)) * (1.0 + 0.3 * self.decay);
            let at = self.along * (angle.cos() * out_from * radius) + side * (angle.sin() * out_from * across);
            out.push(CloudLobe {
                centre: centre + at,
                height: base_h + shape.base + shape.thickness * 0.5,
                along: self.along * radius * size,
                side: side * (across * size).max(radius * size * 0.35),
                thickness: shape.thickness * 0.5,
                depth: depth * (0.7 + 0.6 * r(i, 34)),
                tint: shape.tint,
            });
        }
    }
}

/// One soft blob of a cloud: a flat ellipse with a vertical half thickness.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CloudLobe {
    /// Tactical XY, tiles.
    pub centre: Vec2,
    /// Display units.
    pub height: f32,
    pub along: Vec2,
    pub side: Vec2,
    pub thickness: f32,
    /// Optical depth at the centre.
    pub depth: f32,
    pub tint: f32,
}

/// Every cloud over the map. Sole writer: [`advance_cloud_population`].
#[derive(Resource, Debug)]
pub(crate) struct CloudPopulation {
    slots: Vec<Option<Cloud>>,
    generations: Vec<u32>,
    seeded: bool,
    /// Lowest cloud base (display units).
    base_h: f32,
    /// Bumps each time the clouds move or change.
    pub revision: u64,
    /// The voxel view shows weather this frame.
    pub shown: bool,
    /// Average cloud movement in tiles per second of screen time (0 while paused).
    pub mean_drift: Vec2,
}

impl Default for CloudPopulation {
    fn default() -> Self {
        Self { slots: vec![None; CLOUD_SLOTS], generations: vec![0; CLOUD_SLOTS], seeded: false, base_h: DECK_CLEARANCE, revision: 0, shown: false, mean_drift: Vec2::ZERO }
    }
}

/// The copy of a repeating position nearest to `focus`.
fn nearest_copy(pos: Vec2, focus: Vec2) -> Vec2 {
    pos + ((focus - pos) / CLOUD_PERIOD_TILES).round() * CLOUD_PERIOD_TILES
}

impl CloudPopulation {
    #[cfg(test)]
    pub(crate) fn clouds(&self) -> impl Iterator<Item = &Cloud> {
        self.slots.iter().flatten()
    }

    /// Move every cloud on by `dt` sim seconds under the weather at its own place.
    pub(crate) fn advance(&mut self, focus: Vec2, dt: f32, weather: impl Fn(Vec2) -> WeatherSample) {
        let first = !std::mem::replace(&mut self.seeded, true);
        if dt <= 0.0 && !first {
            return;
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let rank = (i as f32 + 0.5) / CLOUD_SLOTS as f32;
            let iu = i as u32;
            if let Some(cloud) = slot {
                let w = weather(nearest_copy(cloud.pos, focus));
                if !cloud.step(w.wind_mps, rank < wanted_share(w.cloud), dt) {
                    *slot = None;
                    self.generations[i] = self.generations[i].wrapping_add(1);
                }
                continue;
            }
            let generation = self.generations[i];
            let salt = iu.wrapping_add(generation.wrapping_mul(7919));
            let pos = Vec2::new(hash01(salt, 21), hash01(salt, 22)) * CLOUD_PERIOD_TILES;
            let w = weather(nearest_copy(pos, focus));
            if rank >= wanted_share(w.cloud) {
                continue;
            }
            let mut cloud = Cloud::forming(iu, generation, pos, &w);
            if first {
                // The sky a game opens on is already in mid-life, each cloud at its own stage.
                cloud.age = cloud.life * hash01(salt, 30);
                cloud.form = (cloud.age / (cloud.life * 0.25)).min(1.0);
            }
            *slot = Some(cloud);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Height of the highest cloud (display units).
    pub(crate) fn top_height(&self) -> f32 {
        self.slots.iter().flatten().map(|c| c.kind.shape()).map(|s| s.base + s.thickness).fold(0.0, f32::max) + self.base_h
    }

    /// Lobes of every cloud whose centre may touch the box `min..max` (tactical XY).
    pub(crate) fn lobes_over(&self, min: Vec2, max: Vec2) -> Vec<CloudLobe> {
        let mut out = Vec::new();
        for cloud in self.slots.iter().flatten() {
            let reach = Vec2::splat(cloud.kind.shape().radius.1 * DISPERSE_SPREAD * 1.4);
            let lo = ((min - reach - cloud.pos) / CLOUD_PERIOD_TILES).ceil().as_ivec2();
            let hi = ((max + reach - cloud.pos) / CLOUD_PERIOD_TILES).floor().as_ivec2();
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    cloud.push_lobes(cloud.pos + IVec2::new(x, y).as_vec2() * CLOUD_PERIOD_TILES, self.base_h, &mut out);
                }
            }
        }
        out
    }
}

/// Sole writer of [`CloudPopulation`]. Clouds hold still while the game is paused and keep pace
/// with its speed.
pub(crate) fn advance_cloud_population(
    time: Res<Time>,
    control: Option<Res<SimControlState>>,
    atmosphere: Option<Res<AtmosphereFrame>>,
    settings: Option<Res<WeatherVisualSettings>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    mut clouds: ResMut<CloudPopulation>,
) {
    let atmosphere = atmosphere.filter(|a| a.is_weather_ready());
    clouds.shown = cam.active && field.is_ready() && settings.is_none_or(|s| s.enabled) && atmosphere.is_some();
    let Some(atmosphere) = atmosphere.filter(|_| clouds.shown) else {
        return;
    };
    clouds.base_h = field.max_h + DECK_CLEARANCE;
    let speed = control.map_or(1.0, |c| if c.paused { 0.0 } else { c.speed.max(0.0) });
    let dt = (time.delta_secs().min(0.1) * speed).min(2.0);
    let wind = atmosphere.weather_at_pos_m(cam.focus * TILE_METRES_GAMEPLAY).unwrap_or_default().wind_mps;
    clouds.mean_drift = wind / TILE_METRES_GAMEPLAY * DRIFT_SCALE * speed;
    clouds.advance(cam.focus, dt, |tile| atmosphere.weather_at_pos_m(tile * TILE_METRES_GAMEPLAY).unwrap_or_default());
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sky(cloud: f32, rain_mm_h: f32) -> WeatherSample {
        WeatherSample { cloud, rain_mm_h, wind_mps: Vec2::new(6.0, 1.0), ..Default::default() }
    }

    pub(crate) fn population(w: WeatherSample) -> CloudPopulation {
        let mut p = CloudPopulation::default();
        p.advance(Vec2::ZERO, 0.0, |_| w);
        p
    }

    fn depth_and_area(c: &Cloud) -> (f32, f32) {
        let mut lobes = Vec::new();
        c.push_lobes(c.pos, 0.0, &mut lobes);
        let peak = lobes.iter().map(|l| l.depth).fold(0.0, f32::max);
        let area = lobes.iter().map(|l| l.along.length() * l.side.length()).sum();
        (peak, area)
    }

    #[test]
    fn clear_sky_has_no_clouds_and_cover_brings_more() {
        assert_eq!(population(sky(0.02, 0.0)).clouds().count(), 0);
        let fair = population(sky(0.25, 0.0)).clouds().count();
        let overcast = population(sky(0.95, 0.0)).clouds().count();
        assert!(fair > 0 && overcast > fair, "{fair} then {overcast}");
    }

    #[test]
    fn weather_decides_the_kinds_and_no_two_clouds_match() {
        let has = |p: &CloudPopulation, k| p.clouds().any(|c| c.kind == k);
        let fair = population(sky(0.45, 0.0));
        assert!(has(&fair, CloudKind::Cumulus) && has(&fair, CloudKind::Cirrus) && !has(&fair, CloudKind::Storm));
        assert!(has(&population(sky(0.95, 6.0)), CloudKind::Storm));
        let mut looks: Vec<_> = fair.clouds().map(depth_and_area).collect();
        let n = looks.len();
        looks.sort_by(|a, b| a.partial_cmp(b).unwrap());
        looks.dedup();
        assert_eq!(looks.len(), n);
    }

    #[test]
    fn a_cloud_grows_then_spreads_thinner_until_it_is_gone() {
        let w = sky(0.5, 0.0);
        let mut c = Cloud::forming(3, 0, Vec2::splat(50.0), &w);
        c.step(w.wind_mps, true, c.life * 0.05);
        let (young_depth, young_area) = depth_and_area(&c);
        c.step(w.wind_mps, true, c.life * 0.3);
        let (full_depth, full_area) = depth_and_area(&c);
        assert!(full_depth > young_depth && full_area > young_area);
        assert!(c.step(w.wind_mps, false, c.life * 0.12));
        let (old_depth, old_area) = depth_and_area(&c);
        assert!(old_depth < full_depth && old_area > full_area);
        assert!(!c.step(w.wind_mps, true, c.life * 0.2), "a dispersing cloud does not come back");
    }

    #[test]
    fn clouds_ride_the_wind_and_stop_when_time_stops() {
        let w = sky(0.5, 0.0);
        let mut p = population(w);
        let before: Vec<_> = p.clouds().map(|c| c.pos).collect();
        p.advance(Vec2::ZERO, 0.0, |_| w);
        assert_eq!(before, p.clouds().map(|c| c.pos).collect::<Vec<_>>());
        p.advance(Vec2::ZERO, 0.5, |_| w);
        let moved = p.clouds().zip(&before).filter(|(c, b)| (c.pos - **b).x > 0.0).count();
        assert!(moved * 10 > before.len() * 8, "{moved} of {}", before.len());
    }

    #[test]
    fn a_drying_sky_clears_over_time() {
        let mut p = population(sky(0.9, 0.0));
        for _ in 0..200 {
            p.advance(Vec2::ZERO, 1.0, |_| sky(0.0, 0.0));
        }
        assert_eq!(p.clouds().count(), 0);
    }
}
