//! AD-2 — radar detection → [`AirTrackBook`].

use bevy::prelude::*;

use super::sites::{RadarKind, RadarSite};
use super::terrain_los::{terrain_los_clear, RadarLosCache};
use crate::combat::ballistics::BallisticFlightBook;
use crate::combat::missile_catalog::AirDefenseCounters;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;

/// Reference RCS (m²) for range scaling.
pub const RCS_REF_M2: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrackQuality {
    /// EW coarse — cue only.
    Coarse,
    /// Fire-control grade — can engage.
    Engage,
}

#[derive(Clone, Debug)]
pub struct AirTrack {
    pub id: u64,
    pub flight_id: u64,
    pub faction_slot: u8,
    /// Detecting / owning picture faction.
    pub owner_faction: u8,
    pub pos_m: Vec2,
    pub alt_m: f32,
    pub vel_xz: Vec2,
    pub class_guess: crate::combat::flight_kinematics::FlightClass,
    pub quality: TrackQuality,
    pub last_update_step: u64,
    pub dwell: u32,
    pub from_ew: bool,
    pub from_fc: bool,
    pub is_decoy_suspect: bool,
}

#[derive(Resource, Default, Debug)]
pub struct AirTrackBook {
    pub tracks: Vec<AirTrack>,
    next_id: u64,
}

impl AirTrackBook {
    pub fn clear_stale(&mut self, now: u64, max_age: u64) {
        self.tracks
            .retain(|t| now.saturating_sub(t.last_update_step) <= max_age);
    }

    pub fn upsert(
        &mut self,
        flight_id: u64,
        owner_faction: u8,
        faction_slot: u8,
        pos_m: Vec2,
        alt_m: f32,
        vel_xz: Vec2,
        class: crate::combat::flight_kinematics::FlightClass,
        quality: TrackQuality,
        now: u64,
        from_ew: bool,
        from_fc: bool,
        is_decoy_suspect: bool,
    ) {
        if let Some(t) = self.tracks.iter_mut().find(|t| {
            t.flight_id == flight_id && t.owner_faction == owner_faction
        }) {
            t.pos_m = pos_m;
            t.alt_m = alt_m;
            t.vel_xz = vel_xz;
            t.class_guess = class;
            if quality > t.quality {
                t.quality = quality;
            }
            t.last_update_step = now;
            t.dwell = t.dwell.saturating_add(1);
            t.from_ew |= from_ew;
            t.from_fc |= from_fc;
            t.is_decoy_suspect = is_decoy_suspect;
            return;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.tracks.push(AirTrack {
            id,
            flight_id,
            faction_slot,
            owner_faction,
            pos_m,
            alt_m,
            vel_xz,
            class_guess: class,
            quality,
            last_update_step: now,
            dwell: 1,
            from_ew,
            from_fc,
            is_decoy_suspect,
        });
    }
}

/// Radar horizon distance (m): d ≤ 4120 · (√h_r + √h_t), h in metres.
#[must_use]
pub fn radar_horizon_m(h_radar_m: f32, h_target_m: f32) -> f32 {
    4_120.0 * (h_radar_m.max(0.0).sqrt() + h_target_m.max(0.0).sqrt())
}

#[must_use]
pub fn detection_range_m(r0: f32, rcs_m2: f32) -> f32 {
    let ratio = (rcs_m2.max(1e-6) / RCS_REF_M2).powf(0.25);
    r0 * ratio
}

/// Detect hostile flights into the shared air picture (one book, tagged by owner faction).
pub fn detect_tracks_system(
    clock: Res<SimStepClock>,
    flights: Res<BallisticFlightBook>,
    radars: Query<(Entity, &RadarSite, &Transform)>,
    mut tracks: ResMut<AirTrackBook>,
    mut counters: ResMut<AirDefenseCounters>,
    params: Option<Res<WorldGenParams>>,
    heights: Option<Res<WorldGenDenseTerrainCache>>,
    mut los_cache: ResMut<RadarLosCache>,
) {
    if clock.due == 0 {
        return;
    }
    let now = clock.steps;
    tracks.clear_stale(now, 30);
    let params_ref = params.as_deref();
    let heights_ref = heights.as_deref();

    let mut detected_new = 0u64;
    for (radar_e, radar, xf) in radars.iter() {
        if !radar.powered {
            continue;
        }
        // Unlinked sites still detect locally (v1: linked only gates shared cue — always upsert).
        let radar_pos = Vec2::new(xf.translation.x, xf.translation.z);
        let h_r = radar.mast_height_m;
        for f in &flights.flights {
            if f.interceptor.is_some() {
                continue;
            }
            if f.faction_slot == radar.faction_slot {
                continue;
            }
            let dist = (f.pos - radar_pos).length();
            let h_t = f.pos3.y.max(1.0);
            let horizon = radar_horizon_m(h_r, h_t);
            let r_det = detection_range_m(radar.range_m, f.signature.rcs_m2);
            if dist > r_det.min(horizon) {
                continue;
            }
            // Heightfield LOS (cached coarse cell). Falls back to clear when no world params.
            let los_ok = terrain_los_clear(
                &mut los_cache,
                radar_e,
                radar_pos,
                h_r,
                f.pos,
                f.pos3.y,
                params_ref,
                heights_ref,
            );
            if !los_ok {
                continue;
            }
            let (quality, from_ew, from_fc) = match radar.kind {
                RadarKind::EarlyWarning => (TrackQuality::Coarse, true, false),
                RadarKind::FireControl => (TrackQuality::Engage, false, true),
            };
            let before = tracks.tracks.len();
            tracks.upsert(
                f.id,
                radar.faction_slot,
                f.faction_slot,
                f.pos,
                f.pos3.y,
                Vec2::new(f.vel3.x, f.vel3.z),
                f.class,
                quality,
                now,
                from_ew,
                from_fc,
                f.is_decoy || f.signature.rcs_m2 > 1.5,
            );
            if tracks.tracks.len() > before {
                detected_new = detected_new.saturating_add(1);
            }
        }
    }
    if detected_new > 0 {
        counters.detected = counters.detected.saturating_add(detected_new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizon_grows_with_mast_and_target_alt() {
        let low = radar_horizon_m(10.0, 50.0);
        let high = radar_horizon_m(40.0, 20_000.0);
        assert!(high > low * 5.0);
    }

    #[test]
    fn rcs_scales_range_quarter_power() {
        let r1 = detection_range_m(10_000.0, 1.0);
        let r16 = detection_range_m(10_000.0, 16.0);
        assert!((r16 - r1 * 2.0).abs() < 1.0);
    }
}
