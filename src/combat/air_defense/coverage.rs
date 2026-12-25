//! AD-11 — coarse altitude-band coverage grid (≈4-tile cells).
//!
//! Rebuilt when sites move / power or the world is regenerated — not every frame. Coverage is
//! range ∩ radar horizon only (terrain LOS is the detect path's), so ground edits do not rebuild
//! it: a river washing debris bumped the ground journal every sim step and re-ran this full build
//! (over 1 s in debug) on each one.
//!
//! [`RadarMaskView`] is the other half: what hills hide from a radar, for the map shading.

use bevy::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::picture::AirAltitudeBand;
use super::placement_preview::AirDefensePlacementPreview;
use super::sites::RadarSite;
use super::terrain_los::{terrain_sight_clear, RadarLosCache, LOS_COARSE_TILES};
use super::tracks::{detection_range_m, radar_horizon_m};
use crate::gui::hud::AirLensState;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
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

/// Publish / refresh coverage grids when sites change or the world is regenerated.
pub fn publish_air_coverage_system(
    clock: Res<SimStepClock>,
    radars: Query<(Entity, &RadarSite, &Transform)>,
    journal: Option<Res<GroundDeltaJournal>>,
    params: Option<Res<crate::terrain::generation::world_generator_enhanced::WorldGenParams>>,
    mut snap: ResMut<AirCoverageSnapshot>,
) {
    let fp = site_fingerprint(&radars);
    // Epoch only (a regenerated world); per-edit `seq` does not change range or horizon.
    let (j_epoch, j_seq) = journal
        .as_deref()
        .map(|j| (j.epoch, j.seq))
        .unwrap_or((0, 0));
    let dirty = snap.revision == 0 || snap.site_fp != fp || snap.journal_epoch != j_epoch;
    if !dirty {
        return;
    }
    // Full rebuild can wait for a sim step unless first publish.
    if clock.due == 0 && snap.revision > 0 {
        return;
    }

    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let coarse = LOS_COARSE_TILES.max(1) as f32;
    // Cells on the map only: long-range radars at the high bands reach far past the world edge,
    // and walking that square cost seconds for cells nothing can stand in.
    let map_cells = params.as_deref().map(|p| {
        let c = LOS_COARSE_TILES.max(1) as u32;
        (p.width.div_ceil(c) as i32, p.height.div_ceil(c) as i32)
    });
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
            let (x_lo, x_hi, z_lo, z_hi) = match map_cells {
                Some((mw, mh)) => (
                    (cx0 - cell_span).max(0),
                    (cx0 + cell_span).min(mw - 1),
                    (cz0 - cell_span).max(0),
                    (cz0 + cell_span).min(mh - 1),
                ),
                None => (cx0 - cell_span, cx0 + cell_span, cz0 - cell_span, cz0 + cell_span),
            };
            for cz in z_lo..=z_hi {
                for cx in x_lo..=x_hi {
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

/// Line-of-sight tests per frame. One radar needs at most one per coarse cell of the map
/// (16 384 on a 512 × 512 tile map, so eight frames).
const MASK_TESTS_PER_FRAME: usize = 2_048;
/// Traced radar positions kept before the unused ones are dropped.
const MASK_CACHE_MAX: usize = 32;
const CELL_UNTESTED: u8 = 0;
const CELL_SEEN: u8 = 1;
const CELL_HIDDEN: u8 = 2;

/// What a radar's sight lines depend on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadarEye {
    pub pos_m: Vec2,
    pub mast_m: f32,
    pub range_m: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MaskKey {
    eye: [u32; 4],
    band: AirAltitudeBand,
}

/// One radar's trace, row-major over the coarse cells of the map.
#[derive(Debug)]
struct RadarShadow {
    next: usize,
    cells: Vec<u8>,
}

/// Coarse cells that are in reach of a shown radar but hidden by hills from all of them.
/// View only; sole writer: [`publish_radar_mask_system`].
#[derive(Resource, Debug, Default)]
pub struct RadarMaskView {
    /// Coarse cell coordinates, sorted by (y, x).
    pub hidden: Arc<Vec<IVec2>>,
    pub revision: u64,
    shadows: HashMap<MaskKey, RadarShadow>,
    /// Radars and band that `hidden` was composed for.
    shown: Vec<MaskKey>,
    /// Ground the shadows were traced on: sight-cache revision, map size, live height grid.
    ground: (u64, u32, u32, bool),
}

impl RadarMaskView {
    fn publish(&mut self, cells: Vec<IVec2>) {
        if *self.hidden != cells {
            self.hidden = Arc::new(cells);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Trace up to [`MASK_TESTS_PER_FRAME`] more lines; publish once every radar is done.
    fn advance(
        &mut self,
        radars: &[RadarEye],
        band: AirAltitudeBand,
        params: &WorldGenParams,
        heights: Option<&WorldGenDenseTerrainCache>,
        sight_revision: u64,
    ) {
        let live = heights.is_some_and(WorldGenDenseTerrainCache::is_live_height_grid);
        let ground = (sight_revision, params.width, params.height, live);
        if ground != self.ground {
            self.ground = ground;
            self.shadows.clear();
            self.shown.clear();
            self.publish(Vec::new());
        }
        let mut wanted: Vec<(MaskKey, RadarEye)> = radars
            .iter()
            .map(|r| {
                let eye = [r.pos_m.x, r.pos_m.y, r.mast_m, r.range_m].map(f32::to_bits);
                (MaskKey { eye, band }, *r)
            })
            .collect();
        wanted.sort_unstable_by_key(|w| w.0.eye);
        wanted.dedup_by_key(|w| w.0);
        if wanted.iter().map(|w| &w.0).eq(self.shown.iter()) {
            return;
        }
        // Shading for other radars must not linger while the new one is traced.
        self.shown.clear();
        self.publish(Vec::new());

        let coarse = LOS_COARSE_TILES.max(1) as u32;
        let width = params.width.div_ceil(coarse) as usize;
        let total = width * params.height.div_ceil(coarse) as usize;
        let cell_m = coarse as f32 * TILE_METRES_GAMEPLAY;
        let alt = band.metres();
        let mut budget = MASK_TESTS_PER_FRAME;
        for (key, radar) in &wanted {
            let shadow = self.shadows.entry(*key).or_insert_with(|| RadarShadow {
                next: 0,
                cells: vec![CELL_UNTESTED; total],
            });
            while shadow.next < total && budget > 0 {
                let i = shadow.next;
                shadow.next += 1;
                let centre =
                    (Vec2::new((i % width) as f32, (i / width) as f32) + Vec2::splat(0.5)) * cell_m;
                // Out of range or under the horizon is the ring's business, not the hills'.
                if !cell_covered_by_radar(centre, alt, radar.pos_m, radar.mast_m, radar.range_m) {
                    continue;
                }
                budget -= 1;
                let clear = terrain_sight_clear(
                    radar.pos_m,
                    radar.mast_m,
                    centre,
                    alt,
                    params,
                    heights,
                );
                shadow.cells[i] = if clear { CELL_SEEN } else { CELL_HIDDEN };
            }
            if shadow.next < total {
                return;
            }
        }

        let mut hidden = Vec::new();
        for i in 0..total {
            let mut blocked = false;
            let mut seen = false;
            for (key, _) in &wanted {
                let state = self.shadows[key].cells[i];
                blocked |= state == CELL_HIDDEN;
                seen |= state == CELL_SEEN;
            }
            if blocked && !seen {
                hidden.push(IVec2::new((i % width) as i32, (i / width) as i32));
            }
        }
        self.shown = wanted.iter().map(|w| w.0).collect();
        self.publish(hidden);
        if self.shadows.len() > MASK_CACHE_MAX {
            let shown = &self.shown;
            self.shadows.retain(|k, _| shown.contains(k));
        }
    }
}

/// Shade for the radar being placed, or for all powered radars while the coverage lens is on.
pub fn publish_radar_mask_system(
    lens: Option<Res<AirLensState>>,
    preview: Res<AirDefensePlacementPreview>,
    radars: Query<(&RadarSite, &Transform)>,
    params: Option<Res<WorldGenParams>>,
    heights: Option<Res<WorldGenDenseTerrainCache>>,
    sight: Res<RadarLosCache>,
    mut view: ResMut<RadarMaskView>,
) {
    // Without a world the tracks treat every line as clear.
    let Some(params) = params.as_deref() else {
        return;
    };
    let eyes: Vec<RadarEye> = match preview.radar {
        Some(ghost) => vec![ghost],
        None if lens.as_deref().is_some_and(|l| l.coverage) => radars
            .iter()
            .filter(|(r, _)| r.powered)
            .map(|(r, xf)| RadarEye {
                pos_m: Vec2::new(xf.translation.x, xf.translation.z),
                mast_m: r.mast_height_m,
                range_m: r.range_m,
            })
            .collect(),
        None => Vec::new(),
    };
    let band = lens.as_deref().map(|l| l.altitude_band).unwrap_or_default();
    view.advance(&eyes, band, params, heights.as_deref(), sight.revision());
}

/// Hatching and outline of the hidden cells, so the shade does not rest on colour alone:
/// (from, to, is_outline) in tile units. `cells` must be sorted by (y, x).
#[must_use]
pub fn hidden_area_strokes(cells: &[IVec2]) -> Vec<(Vec2, Vec2, bool)> {
    let side = LOS_COARSE_TILES.max(1) as f32;
    let hidden = |c: IVec2| cells.binary_search_by_key(&(c.y, c.x), |h| (h.y, h.x)).is_ok();
    let mut out = Vec::with_capacity(cells.len() * 2);
    for &cell in cells {
        let lo = cell.as_vec2() * side;
        let (x, y, hi) = (Vec2::X * side, Vec2::Y * side, lo + Vec2::splat(side));
        out.push((lo, hi, false));
        for (step, a, b) in [
            (IVec2::NEG_X, lo, lo + y),
            (IVec2::X, lo + x, hi),
            (IVec2::NEG_Y, lo, lo + x),
            (IVec2::Y, lo + y, hi),
        ] {
            if !hidden(cell + step) {
                out.push((a, b, true));
            }
        }
    }
    out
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

    /// 64 × 64 tiles at 10 m, with a north-south ridge on tiles x 28..36.
    fn ridge_world(ridge: f32) -> (WorldGenParams, WorldGenDenseTerrainCache) {
        let p = WorldGenParams {
            width: 64,
            height: 64,
            elevation_range_m: 100.0,
            ..Default::default()
        };
        let n = (p.width * p.height) as usize;
        let elevation = (0..n)
            .map(|i| if (28..36).contains(&(i % 64)) { ridge } else { 0.1 })
            .collect();
        let heights = WorldGenDenseTerrainCache {
            width: p.width,
            height: p.height,
            elevation,
            moisture: vec![0.3; n],
            temperature: vec![0.3; n],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        };
        (p, heights)
    }

    fn radar_at(tile_x: f32) -> RadarEye {
        RadarEye {
            pos_m: Vec2::new(tile_x, 32.5) * TILE_METRES_GAMEPLAY,
            mast_m: 12.0,
            range_m: 25_000.0,
        }
    }

    fn traced(radar: RadarEye, ridge: f32) -> RadarMaskView {
        let (p, h) = ridge_world(ridge);
        let mut view = RadarMaskView::default();
        view.advance(&[radar], AirAltitudeBand::Low50, &p, Some(&h), 0);
        view
    }

    #[test]
    fn ridge_hides_what_is_behind_it() {
        let view = traced(radar_at(10.5), 0.95);
        assert!(view.hidden.contains(&IVec2::new(12, 8)), "behind the ridge");
        assert!(!view.hidden.contains(&IVec2::new(3, 8)), "beside the radar");
    }

    #[test]
    fn radar_on_the_ridge_has_nothing_hidden() {
        assert!(!traced(radar_at(10.5), 0.5).hidden.is_empty());
        assert!(traced(radar_at(31.5), 0.5).hidden.is_empty());
    }

    #[test]
    fn shading_agrees_with_the_track_sight_rule() {
        use super::super::terrain_los::terrain_los_clear;
        let (p, h) = ridge_world(0.95);
        let radar = radar_at(10.5);
        let view = traced(radar, 0.95);
        for cell in [IVec2::new(3, 8), IVec2::new(6, 2), IVec2::new(12, 8), IVec2::new(15, 15)] {
            let centre = (cell.as_vec2() + Vec2::splat(0.5))
                * (LOS_COARSE_TILES as f32 * TILE_METRES_GAMEPLAY);
            let tracked = terrain_los_clear(
                &mut RadarLosCache::default(),
                Entity::from_bits(1),
                radar.pos_m,
                radar.mast_m,
                centre,
                AirAltitudeBand::Low50.metres(),
                Some(&p),
                Some(&h),
            );
            assert_eq!(view.hidden.contains(&cell), !tracked, "cell {cell}");
        }
    }

    #[test]
    fn no_retrace_until_the_ground_or_the_radar_changes() {
        let (p, high) = ridge_world(0.95);
        let (_, flat) = ridge_world(0.1);
        let radar = [radar_at(10.5)];
        let mut view = RadarMaskView::default();
        view.advance(&radar, AirAltitudeBand::Low50, &p, Some(&high), 0);
        let (before, revision) = (view.hidden.clone(), view.revision);
        // Other heights under the same sight revision must not be read.
        view.advance(&radar, AirAltitudeBand::Low50, &p, Some(&flat), 0);
        assert!(Arc::ptr_eq(&before, &view.hidden));
        assert_eq!(view.revision, revision);
        view.advance(&radar, AirAltitudeBand::Low50, &p, Some(&flat), 1);
        assert!(view.hidden.is_empty());
    }

    #[test]
    fn hidden_cells_are_hatched_and_outlined_once() {
        let strokes = hidden_area_strokes(&[IVec2::new(0, 0), IVec2::new(1, 0)]);
        assert_eq!(strokes.iter().filter(|s| !s.2).count(), 2);
        assert_eq!(strokes.iter().filter(|s| s.2).count(), 6, "no line between the two cells");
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
