//! AD-11 — terrain ridge cut + track altitude for the Air tab elevation profile.

use bevy::prelude::*;

use super::sites::RadarSite;
use super::tracks::{radar_horizon_m, AirTrackBook};
use crate::combat::ballistics::BallisticFlightBook;
use crate::construction::terrain_conform::sample_height_norm;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const PROFILE_SAMPLES: usize = 24;
const PROFILE_MAX_TRACKS: usize = 8;

#[derive(Clone, Debug)]
pub struct AirElevationProfile {
    pub track_id: u64,
    pub flight_id: u64,
    /// Compact ground sparkline (`._-=#`), length [`PROFILE_SAMPLES`].
    pub ground_spark: String,
    /// Track altitude spark (same length); `*` marks current alt vs ground scale.
    pub track_spark: String,
    pub track_alt_m: f32,
    pub ground_min_m: f32,
    pub ground_max_m: f32,
    /// Nearest powered radar horizon at track altitude (m).
    pub radar_fan_m: f32,
}

/// Sole writer: [`publish_air_elevation_profiles_system`].
#[derive(Resource, Debug, Default)]
pub struct AirElevationProfileBook {
    pub profiles: Vec<AirElevationProfile>,
    pub revision: u64,
}

impl AirElevationProfileBook {
    #[must_use]
    pub fn for_track(&self, track_id: u64) -> Option<&AirElevationProfile> {
        self.profiles.iter().find(|p| p.track_id == track_id)
    }
}

fn ground_m(
    tile_x: f32,
    tile_z: f32,
    params: &WorldGenParams,
    heights: Option<&WorldGenDenseTerrainCache>,
) -> f32 {
    sample_height_norm(tile_x, tile_z, params, heights) * params.elevation_range_m
}

/// Sample ground along origin→target; build dual sparklines (ground + track alt).
#[must_use]
pub fn build_elevation_profile(
    track_id: u64,
    flight_id: u64,
    origin_m: Vec2,
    target_m: Vec2,
    track_alt_m: f32,
    radar_fan_m: f32,
    params: Option<&WorldGenParams>,
    heights: Option<&WorldGenDenseTerrainCache>,
) -> AirElevationProfile {
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let mut grounds = Vec::with_capacity(PROFILE_SAMPLES);
    for i in 0..PROFILE_SAMPLES {
        let t = i as f32 / (PROFILE_SAMPLES.saturating_sub(1) as f32).max(1.0);
        let p = origin_m.lerp(target_m, t);
        let g = match params {
            Some(params) => ground_m(p.x / tm, p.y / tm, params, heights),
            None => 0.0,
        };
        grounds.push(g);
    }
    let g_min = grounds.iter().copied().fold(f32::INFINITY, f32::min);
    let g_max = grounds
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max)
        .max(g_min + 1.0);
    let top = g_max.max(track_alt_m).max(1.0);
    let chars = ['.', '_', '-', '=', '#'];
    let mut ground_spark = String::with_capacity(PROFILE_SAMPLES);
    let mut track_spark = String::with_capacity(PROFILE_SAMPLES);
    for g in &grounds {
        let u = ((*g - g_min) / (g_max - g_min)).clamp(0.0, 1.0);
        let idx = (u * (chars.len() - 1) as f32).round() as usize;
        ground_spark.push(chars[idx.min(chars.len() - 1)]);
        let track_u = (track_alt_m / top).clamp(0.0, 1.0);
        let t_idx = (track_u * (chars.len() - 1) as f32).round() as usize;
        track_spark.push(chars[t_idx.min(chars.len() - 1)]);
    }
    AirElevationProfile {
        track_id,
        flight_id,
        ground_spark,
        track_spark,
        track_alt_m,
        ground_min_m: if g_min.is_finite() { g_min } else { 0.0 },
        ground_max_m: if g_max.is_finite() { g_max } else { 0.0 },
        radar_fan_m,
    }
}

#[must_use]
pub fn format_elevation_profile_block(p: &AirElevationProfile) -> String {
    format!(
        "— profile T{} —\ngnd {}  [{:.0}…{:.0} m]\nalt {}  ({:.0} m) · fan {:.0} km",
        p.track_id,
        p.ground_spark,
        p.ground_min_m,
        p.ground_max_m,
        p.track_spark,
        p.track_alt_m,
        p.radar_fan_m / 1000.0,
    )
}

pub fn publish_air_elevation_profiles_system(
    clock: Res<SimStepClock>,
    tracks: Res<AirTrackBook>,
    flights: Res<BallisticFlightBook>,
    radars: Query<(&RadarSite, &Transform)>,
    params: Option<Res<WorldGenParams>>,
    heights: Option<Res<WorldGenDenseTerrainCache>>,
    mut book: ResMut<AirElevationProfileBook>,
) {
    if clock.due == 0 && book.revision > 0 && !tracks.is_changed() {
        return;
    }
    let params_ref = params.as_deref();
    let heights_ref = heights.as_deref();
    let mut out = Vec::new();
    for t in tracks.tracks.iter().take(PROFILE_MAX_TRACKS) {
        let (origin, target) = flights
            .flights
            .iter()
            .find(|f| f.id == t.flight_id)
            .map(|f| (f.origin, f.target))
            .unwrap_or((t.pos_m, t.pos_m));
        let mut fan = 0.0_f32;
        for (radar, _xf) in radars.iter() {
            if !radar.powered {
                continue;
            }
            let h = radar_horizon_m(radar.mast_height_m, t.alt_m.max(1.0));
            fan = fan.max(h.min(radar.range_m));
        }
        out.push(build_elevation_profile(
            t.id,
            t.flight_id,
            origin,
            target,
            t.alt_m,
            fan,
            params_ref,
            heights_ref,
        ));
    }
    book.profiles = out;
    book.revision = book.revision.saturating_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spark_has_fixed_length() {
        let p = build_elevation_profile(
            1,
            1,
            Vec2::ZERO,
            Vec2::new(2_000.0, 0.0),
            80.0,
            10_000.0,
            None,
            None,
        );
        assert_eq!(p.ground_spark.len(), PROFILE_SAMPLES);
        assert_eq!(p.track_spark.len(), PROFILE_SAMPLES);
        let block = format_elevation_profile_block(&p);
        assert!(block.contains("profile T1"));
        assert!(block.contains("fan"));
    }
}
