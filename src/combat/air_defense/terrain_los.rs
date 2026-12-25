//! AD-2 residual / §11.6#1 — terrain line-of-sight over the heightfield.
//!
//! Coarse cache: (radar entity, coarse cell of target) → clear/blocked.
//! Invalidated when the world is regenerated or the ground changes enough to move a sight line
//! (a tile's accumulated change reaches [`LOS_SIGNIFICANT_M`]: a crater, a cleared hill, an
//! earthwork). Debris washing downstream or a graded road bed does not re-trace every radar.

use bevy::prelude::*;
use std::collections::HashMap;

use crate::construction::terrain_conform::sample_height_norm;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::ground_deform::GroundDeltaJournal;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Coarse cell size in world tiles (plan: ≈ 4 tiles).
pub const LOS_COARSE_TILES: i32 = 4;
/// Samples along the radar→target ground segment (excluding endpoints).
const LOS_SAMPLES: u32 = 12;
/// Metres the ray must clear above ground.
const LOS_CLEARANCE_M: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct LosKey {
    radar_bits: u64,
    cell_x: i32,
    cell_z: i32,
    /// Target height step ([`alt_step`]): a low target must not answer for a high one.
    alt_step: u16,
}

/// Height steps for the cache: narrow near the ground, wider with height.
fn alt_step(alt_agl_m: f32) -> u16 {
    (alt_agl_m.max(0.0).sqrt() * 2.0) as u16
}

/// Sole writer: [`invalidate_radar_los_cache_system`] + [`terrain_los_clear`] (detect path).
#[derive(Resource, Debug, Default)]
pub struct RadarLosCache {
    journal_seq: u64,
    journal_epoch: u64,
    /// `true` = clear LOS, `false` = blocked by terrain.
    cells: HashMap<LosKey, bool>,
    /// Per-tile |height change| (m) since the cache was last cleared.
    drift_m: HashMap<IVec2, f32>,
    /// Bumped on every clear, so views built on the same ground know to trace again.
    revision: u64,
}

/// Accumulated height change on one tile (m) that re-traces sight lines: the ray clearance.
pub const LOS_SIGNIFICANT_M: f32 = LOS_CLEARANCE_M;

impl RadarLosCache {
    pub fn clear_all(&mut self) {
        self.cells.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.cells.len()
    }
}

#[must_use]
pub fn coarse_cell(tile_x: f32, tile_z: f32) -> (i32, i32) {
    let c = LOS_COARSE_TILES.max(1) as f32;
    (
        (tile_x / c).floor() as i32,
        (tile_z / c).floor() as i32,
    )
}

#[must_use]
fn ground_m(
    tile_x: f32,
    tile_z: f32,
    params: &WorldGenParams,
    heights: Option<&WorldGenDenseTerrainCache>,
) -> f32 {
    sample_height_norm(tile_x, tile_z, params, heights) * params.elevation_range_m
}

/// Heightfield ray: clear iff every interior sample has ground + clearance below the eye line.
#[must_use]
pub fn terrain_los_clear_raw(
    radar_m: Vec2,
    radar_eye_m: f32,
    target_m: Vec2,
    target_eye_m: f32,
    params: &WorldGenParams,
    heights: Option<&WorldGenDenseTerrainCache>,
) -> bool {
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let radar_t = radar_m / tm;
    let target_t = target_m / tm;
    let delta = target_t - radar_t;
    if delta.length_squared() < 1e-6 {
        return true;
    }
    for i in 1..=LOS_SAMPLES {
        let t = i as f32 / (LOS_SAMPLES as f32 + 1.0);
        let p = radar_t + delta * t;
        let ground = ground_m(p.x, p.y, params, heights);
        let ray_h = radar_eye_m + (target_eye_m - radar_eye_m) * t;
        if ground + LOS_CLEARANCE_M > ray_h {
            return false;
        }
    }
    true
}

/// One sight line from a mast to a point `target_alt_agl_m` above the ground: the rule the
/// tracks and the radar shading share.
#[must_use]
pub fn terrain_sight_clear(
    radar_m: Vec2,
    mast_m: f32,
    target_m: Vec2,
    target_alt_agl_m: f32,
    params: &WorldGenParams,
    heights: Option<&WorldGenDenseTerrainCache>,
) -> bool {
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let radar_t = radar_m / tm;
    let target_t = target_m / tm;
    let radar_eye = ground_m(radar_t.x, radar_t.y, params, heights) + mast_m.max(0.0);
    let target_eye =
        ground_m(target_t.x, target_t.y, params, heights) + target_alt_agl_m.max(0.0);
    terrain_los_clear_raw(radar_m, radar_eye, target_m, target_eye, params, heights)
}

/// Cached LOS lookup for detect; fills [`RadarLosCache`] on miss.
#[must_use]
pub fn terrain_los_clear(
    cache: &mut RadarLosCache,
    radar: Entity,
    radar_m: Vec2,
    mast_m: f32,
    target_m: Vec2,
    target_alt_agl_m: f32,
    params: Option<&WorldGenParams>,
    heights: Option<&WorldGenDenseTerrainCache>,
) -> bool {
    let Some(params) = params else {
        // No world params → fall back to clear (horizon/range still apply).
        return true;
    };
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let target_t = target_m / tm;
    let (cx, cz) = coarse_cell(target_t.x, target_t.y);
    let key = LosKey {
        radar_bits: radar.to_bits(),
        cell_x: cx,
        cell_z: cz,
        alt_step: alt_step(target_alt_agl_m),
    };
    if let Some(v) = cache.cells.get(&key) {
        return *v;
    }
    let clear = terrain_sight_clear(
        radar_m,
        mast_m,
        target_m,
        target_alt_agl_m,
        params,
        heights,
    );
    cache.cells.insert(key, clear);
    clear
}

/// Drop cache when ground deform journal advances.
pub fn invalidate_radar_los_cache_system(
    journal: Option<Res<GroundDeltaJournal>>,
    mut cache: ResMut<RadarLosCache>,
) {
    let Some(j) = journal.as_deref() else {
        return;
    };
    if cache.journal_epoch == j.epoch && cache.journal_seq == j.seq {
        return;
    }
    let significant = cache.journal_epoch != j.epoch
        || match j.since(cache.journal_seq) {
            // The journal no longer reaches back to our cursor: resync from scratch.
            None => true,
            Some(cells) => {
                let mut hit = false;
                for c in cells {
                    let d = cache.drift_m.entry(c.tile).or_insert(0.0);
                    *d += c.delta_m.abs();
                    hit |= *d >= LOS_SIGNIFICANT_M;
                }
                hit
            }
        };
    cache.journal_epoch = j.epoch;
    cache.journal_seq = j.seq;
    if significant {
        cache.clear_all();
        cache.drift_m.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_params() -> WorldGenParams {
        WorldGenParams {
            width: 64,
            height: 64,
            elevation_range_m: 100.0,
            ..Default::default()
        }
    }

    fn flat_cache(p: &WorldGenParams, elev: f32) -> WorldGenDenseTerrainCache {
        let n = (p.width * p.height) as usize;
        WorldGenDenseTerrainCache {
            width: p.width,
            height: p.height,
            elevation: vec![elev; n],
            moisture: vec![0.3; n],
            temperature: vec![0.3; n],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        }
    }

    #[test]
    fn flat_ground_is_clear_for_elevated_eyes() {
        let p = flat_params();
        let cache = flat_cache(&p, 0.1); // 10 m ground with elevation_range_m=100
        assert!(terrain_los_clear_raw(
            Vec2::ZERO,
            80.0,
            Vec2::new(2_000.0, 0.0),
            100.0,
            &p,
            Some(&cache),
        ));
    }

    #[test]
    fn high_ridge_blocks_low_ray() {
        // Force samples over a peak: stub height varies; use a synthetic dense grid with a wall.
        let p = flat_params();
        let n = (p.width * p.height) as usize;
        let mut elevation = vec![0.1; n];
        // Wall of high cells across x mid-band.
        for z in 0..p.height {
            for x in 28..36 {
                elevation[(z * p.width + x) as usize] = 0.95;
            }
        }
        let cache = WorldGenDenseTerrainCache {
            width: p.width,
            height: p.height,
            elevation,
            moisture: vec![0.3; n],
            temperature: vec![0.3; n],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        };
        let tm = TILE_METRES_GAMEPLAY;
        // Radar at tile (10,32), target at (50,32) — ray crosses the wall.
        let radar_m = Vec2::new(10.5 * tm, 32.5 * tm);
        let target_m = Vec2::new(50.5 * tm, 32.5 * tm);
        let blocked = !terrain_los_clear_raw(radar_m, 15.0, target_m, 20.0, &p, Some(&cache));
        assert!(blocked, "ridge should mask low cruise");
        // High-flying target clears the same ridge.
        let clear_high =
            terrain_los_clear_raw(radar_m, 15.0, target_m, 200.0, &p, Some(&cache));
        assert!(clear_high, "high target should clear the ridge");
    }

    #[test]
    fn a_hidden_low_target_does_not_hide_a_high_one_over_the_same_ground() {
        let p = flat_params();
        let mut heights = flat_cache(&p, 0.1);
        for z in 0..p.height {
            for x in 28..36 {
                heights.elevation[(z * p.width + x) as usize] = 0.95;
            }
        }
        let radar_m = Vec2::new(10.5, 32.5) * TILE_METRES_GAMEPLAY;
        let target_m = Vec2::new(50.5, 32.5) * TILE_METRES_GAMEPLAY;
        let mut cache = RadarLosCache::default();
        let mut sees = |alt_m: f32| {
            terrain_los_clear(&mut cache, Entity::from_bits(1), radar_m, 5.0, target_m, alt_m, Some(&p), Some(&heights))
        };
        assert!(!sees(10.0), "low, behind the ridge");
        assert!(sees(400.0), "high, over the same ground");
        assert!(!sees(10.0));
    }

    #[test]
    fn cache_returns_same_answer() {
        let p = flat_params();
        let heights = flat_cache(&p, 0.1);
        let mut cache = RadarLosCache::default();
        let radar = Entity::from_bits(1);
        // Coarse cell = 4 tiles × 16 m = 64 m; both targets in the same cell.
        let a = terrain_los_clear(
            &mut cache,
            radar,
            Vec2::ZERO,
            40.0,
            Vec2::new(1_000.0, 0.0),
            50.0,
            Some(&p),
            Some(&heights),
        );
        let b = terrain_los_clear(
            &mut cache,
            radar,
            Vec2::ZERO,
            40.0,
            Vec2::new(1_010.0, 0.0),
            50.0,
            Some(&p),
            Some(&heights),
        );
        assert_eq!(a, b);
        assert_eq!(cache.len(), 1);
    }

    /// Small ground edits (debris wash, road grading) keep the sight-line cache; a change that
    /// adds up to the ray clearance on one tile (crater, cleared hill) drops it.
    #[test]
    fn los_cache_survives_small_edits_and_drops_on_big_ones() {
        use crate::terrain::ground_deform::GroundDeltaCell;
        let mut app = App::new();
        app.init_resource::<RadarLosCache>()
            .init_resource::<GroundDeltaJournal>()
            .add_systems(Update, invalidate_radar_los_cache_system);
        app.update();
        let key = LosKey { radar_bits: 1, cell_x: 0, cell_z: 0, alt_step: 0 };
        app.world_mut().resource_mut::<RadarLosCache>().cells.insert(key, true);
        let push = |app: &mut App, tile: IVec2, delta_m: f32| {
            let mut j = app.world_mut().resource_mut::<GroundDeltaJournal>();
            j.seq += 1;
            let seq = j.seq;
            j.cells.push(GroundDeltaCell { seq, tile, delta_m });
            app.update();
        };
        for _ in 0..10 {
            push(&mut app, IVec2::new(5, 5), 0.01);
        }
        assert_eq!(app.world().resource::<RadarLosCache>().len(), 1, "debris wash keeps the cache");
        push(&mut app, IVec2::new(9, 9), -3.0);
        assert_eq!(app.world().resource::<RadarLosCache>().len(), 0, "a crater re-traces sight lines");
    }

}
