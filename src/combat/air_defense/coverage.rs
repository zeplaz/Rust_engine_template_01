//! AD-11 — coarse altitude-band coverage grid (≈4-tile cells).
//!
//! Rebuilt when sites move / power or [`GroundDeltaJournal`] advances — not every frame.

use bevy::prelude::*;
use std::collections::HashSet;

use super::picture::AirAltitudeBand;
use super::sites::RadarSite;
use super::terrain_los::LOS_COARSE_TILES;
use super::tracks::{detection_range_m, radar_horizon_m};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::ground_deform::GroundDeltaJournal;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// One band's covered coarse-cell count + contributing sites.
#[derive(Clone, Debug, Default)]
pub struct AirCoverageBandRow {
    pub band: AirAltitudeBand,
    pub covered_cells: u32,
    pub sites_contributing: u32,
}

/// Sole writer: [`publish_air_coverage_system`].
#[derive(Resource, Clone, Debug, Default)]
pub struct AirCoverageSnapshot {
    pub bands: Vec<AirCoverageBandRow>,
    pub revision: u64,
    pub(crate) journal_epoch: u64,
    pub(crate) journal_seq: u64,
    pub(crate) site_fp: u64,
}

impl AirCoverageSnapshot {
    #[must_use]
    pub fn row_for(&self, band: AirAltitudeBand) -> Option<&AirCoverageBandRow> {
        self.bands.iter().find(|r| r.band == band)
    }
}

fn site_fingerprint(radars: &Query<(Entity, &RadarSite, &Transform)>) -> u64 {
    let mut h = 0u64;
    for (e, r, xf) in radars.iter() {
        h ^= e.to_bits().wrapping_mul(0x9E37_79B9);
        h = h.rotate_left(7)
            ^ ((r.powered as u64) << 1)
            ^ ((r.mast_height_m.to_bits() as u64) << 3)
            ^ (r.range_m.to_bits() as u64);
        h ^= (xf.translation.x.to_bits() as u64).wrapping_mul(0xC2B2_AE3D);
        h ^= (xf.translation.z.to_bits() as u64).wrapping_mul(0x1656_67B1);
    }
    h
}

/// Coverage = range ∩ radar-horizon at the band altitude (LOS left to detect path).
#[must_use]
pub fn cell_covered_by_radar(
    cell_center_m: Vec2,
    band_alt_m: f32,
    radar_pos_m: Vec2,
    mast_m: f32,
    range_m: f32,
) -> bool {
    let dist = (cell_center_m - radar_pos_m).length();
    let horizon = radar_horizon_m(mast_m, band_alt_m);
    let r_det = detection_range_m(range_m, 1.0);
    dist <= r_det.min(horizon)
}

/// Publish / refresh coverage grids when sites or ground journal change.
pub fn publish_air_coverage_system(
    clock: Res<SimStepClock>,
    radars: Query<(Entity, &RadarSite, &Transform)>,
    journal: Option<Res<GroundDeltaJournal>>,
    mut snap: ResMut<AirCoverageSnapshot>,
) {
    let fp = site_fingerprint(&radars);
    let (j_epoch, j_seq) = journal
        .as_deref()
        .map(|j| (j.epoch, j.seq))
        .unwrap_or((0, 0));
    let dirty = snap.revision == 0
        || snap.site_fp != fp
        || snap.journal_epoch != j_epoch
        || snap.journal_seq != j_seq;
    if !dirty {
        return;
    }
    // Full rebuild can wait for a sim step unless first publish.
    if clock.due == 0 && snap.revision > 0 {
        return;
    }

    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let coarse = LOS_COARSE_TILES.max(1) as f32;
    let bands = [
        AirAltitudeBand::Low50,
        AirAltitudeBand::Mid500,
        AirAltitudeBand::High5k,
        AirAltitudeBand::Strat30k,
    ];
    let mut out = Vec::with_capacity(4);
    for band in bands {
        let alt = band.metres();
        let mut cells: HashSet<(i32, i32)> = HashSet::new();
        let mut sites_n = 0u32;
        for (_, radar, xf) in radars.iter() {
            if !radar.powered {
                continue;
            }
            sites_n = sites_n.saturating_add(1);
            let radar_m = Vec2::new(xf.translation.x, xf.translation.z);
            let reach = radar_horizon_m(radar.mast_height_m, alt)
                .min(detection_range_m(radar.range_m, 1.0));
            let reach_tiles = (reach / tm).ceil() as i32;
            let cx0 = (radar_m.x / tm / coarse).floor() as i32;
            let cz0 = (radar_m.y / tm / coarse).floor() as i32;
            let cell_span = ((reach_tiles as f32 / coarse).ceil() as i32).max(1);
            for dz in -cell_span..=cell_span {
                for dx in -cell_span..=cell_span {
                    let cx = cx0 + dx;
                    let cz = cz0 + dz;
                    let center_m = Vec2::new(
                        (cx as f32 + 0.5) * coarse * tm,
                        (cz as f32 + 0.5) * coarse * tm,
                    );
                    if cell_covered_by_radar(
                        center_m,
                        alt,
                        radar_m,
                        radar.mast_height_m,
                        radar.range_m,
                    ) {
                        cells.insert((cx, cz));
                    }
                }
            }
        }
        out.push(AirCoverageBandRow {
            band,
            covered_cells: cells.len() as u32,
            sites_contributing: sites_n,
        });
    }
    snap.bands = out;
    snap.site_fp = fp;
    snap.journal_epoch = j_epoch;
    snap.journal_seq = j_seq;
    snap.revision = snap.revision.saturating_add(1);
}

#[must_use]
pub fn format_coverage_line(snap: &AirCoverageSnapshot, band: AirAltitudeBand) -> String {
    match snap.row_for(band) {
        Some(r) => format!(
            "coverage @ {} · {} cells · {} radars",
            band.label(),
            r.covered_cells,
            r.sites_contributing
        ),
        None => format!("coverage @ {} · (pending)", band.label()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_cell_covered_far_not() {
        let radar = Vec2::ZERO;
        assert!(cell_covered_by_radar(
            Vec2::new(1_000.0, 0.0),
            50.0,
            radar,
            40.0,
            40_000.0
        ));
        assert!(!cell_covered_by_radar(
            Vec2::new(80_000.0, 0.0),
            50.0,
            radar,
            40.0,
            40_000.0
        ));
    }

    #[test]
    fn format_mentions_band() {
        let snap = AirCoverageSnapshot {
            bands: vec![AirCoverageBandRow {
                band: AirAltitudeBand::Low50,
                covered_cells: 12,
                sites_contributing: 2,
            }],
            revision: 1,
            ..Default::default()
        };
        let line = format_coverage_line(&snap, AirAltitudeBand::Low50);
        assert!(line.contains("50 m"));
        assert!(line.contains("12"));
    }
}
