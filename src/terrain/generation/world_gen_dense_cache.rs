//! Dense terrain field storage — authoritative when [`TerrainFieldStorage::ChunkCellMatrixAuthoritative`].
//!
//! Replaces one-ECS-entity-per-tile for full world generation. Chunk [`ChunkCellMatrix`] components
//! are hydrated from this cache; raster / preview read chunks or this resource instead of iterating
//! 100k+ [`TileMarker`] entities.

use bevy::prelude::*;

use crate::terrain::family::{default_terrain_families, TerrainFamilyId, DEFAULT_TERRAIN_FAMILY_ID};
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::generation::water_class::{WaterClass, WorldWaterGrid};
use crate::terrain::generation::world_generator_enhanced::{TileSpawnData, WorldGenParams};
use crate::terrain::world_map_scale::TerrainFieldStorage;
use crate::render::TileWorldFallbackRasterDirty;

/// Prevents re-copying dense terrain into chunks every frame.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub struct DenseTerrainHydrationGate {
    stamped: Option<(u32, u32, u64)>,
}

impl DenseTerrainHydrationGate {
    pub fn reset(&mut self) {
        self.stamped = None;
    }
}

/// Row-major `width × height` terrain fields (same layout as world-gen height grid).
#[derive(Resource, Clone, Debug)]
pub struct WorldGenDenseTerrainCache {
    pub width: u32,
    pub height: u32,
    pub elevation: Vec<f32>,
    pub moisture: Vec<f32>,
    pub temperature: Vec<f32>,
    pub family: Vec<TerrainFamilyId>,
    pub region_index: Vec<u32>,
}

impl WorldGenDenseTerrainCache {
    #[must_use]
    pub fn tile_count(&self) -> u32 {
        self.width.saturating_mul(self.height)
    }

    /// True when elevation is a dense `width × height` height grid (PHASE2-BUILD-20 live path).
    #[must_use]
    pub fn is_live_height_grid(&self) -> bool {
        let n = (self.width as usize).saturating_mul(self.height as usize);
        self.width > 0 && self.height > 0 && !self.elevation.is_empty() && self.elevation.len() == n
    }

    /// Sample normalized elevation at world XZ (tile units). `None` if empty / OOB.
    #[must_use]
    pub fn sample_elevation_norm(&self, world_x: f32, world_z: f32) -> Option<f32> {
        if !self.is_live_height_grid() {
            return None;
        }
        let x = world_x.floor() as i32;
        let z = world_z.floor() as i32;
        if x < 0 || z < 0 {
            return None;
        }
        let idx = self.idx_xy(x as u32, z as u32)?;
        self.elevation.get(idx).copied().map(|h| h.clamp(0.0, 1.0))
    }

    #[inline]
    fn idx_xy(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some((y * self.width + x) as usize)
    }

    #[must_use]
    pub(crate) fn from_world_gen_raster(
        width: u32,
        height: u32,
        elevation: Vec<f32>,
        moisture: Vec<f32>,
        cells: &[TileSpawnData],
        region_index: Vec<u32>,
    ) -> Self {
        let n = (width as usize).saturating_mul(height as usize);
        let mut family = vec![DEFAULT_TERRAIN_FAMILY_ID; n];
        for (i, cell) in cells.iter().enumerate().take(n) {
            family[i] = cell.terrain_family;
        }
        Self {
            width,
            height,
            elevation,
            moisture,
            temperature: cells.iter().map(|c| c.temperature).collect(),
            family,
            region_index,
        }
    }

    /// Carve the world water grid into the dense terrain so bed + banks follow local DEM.
    ///
    /// Old path clamped every river/lake cell to a global water-line shelf (`water_line * 0.92`),
    /// which yanked channels through hills and left dry neighbours as cliffs. Now:
    /// 1. **Local incision** — cut a shallow trough under the existing DEM (rivers keep altitude).
    /// 2. **Bank ramp** — dry cells near open water are pulled down onto a short slope so shores
    ///    fall off smoothly and channels sit in visible holes.
    /// Wetland only raises moisture. Ocean still seats edge water under the sea line.
    pub fn apply_water_grid(&mut self, params: &WorldGenParams, grid: &WorldWaterGrid) {
        self.apply_water_grid_with_beds(params, grid, None);
    }

    /// [`Self::apply_water_grid`] with authored channel beds `(x, z, bed_m)` (a terrain stamp):
    /// those cells take their authored bed instead of the generic incision **before** the bank
    /// ramp runs, so the banks are measured from the real bed. Restoring the beds afterwards left
    /// every first bank cell ramped off a bed 42 m lower (the incision) — a moat metres below
    /// the channel that drained the river sideways and left its centre dry.
    pub fn apply_water_grid_with_beds(
        &mut self,
        params: &WorldGenParams,
        grid: &WorldWaterGrid,
        authored_beds: Option<&[(u32, u32, f32)]>,
    ) {
        if grid.width != self.width || grid.height != self.height {
            return;
        }
        let n = self.elevation.len().min(grid.classes.len());
        if n == 0 {
            return;
        }
        let shallow = default_terrain_families()
            .id("ShallowWater")
            .expect("terrain family registry must define ShallowWater");
        let water_line = params.biome_tuning.shallow_water_height_max;
        // Soft floor near the sea line for coastal / lowland water — never a global shelf for all rivers.
        let coastal_shelf = (water_line * 0.92).clamp(0.02, 0.98);
        let lake_shelf = ((params.biome_tuning.deep_water_height_max + water_line) * 0.5)
            .clamp(0.02, 0.98);

        // Pass 1 — open-water beds: local carve, not a flat world-wide trench.
        for i in 0..n {
            match grid.classes[i] {
                WaterClass::River => {
                    let carved = (self.elevation[i] - CHANNEL_INCISION_NORM).max(0.02);
                    // Lowland channels still seat under the water line; highland ones keep altitude.
                    self.elevation[i] = if self.elevation[i] <= water_line + CHANNEL_INCISION_NORM * 2.0
                    {
                        carved.min(coastal_shelf)
                    } else {
                        carved
                    };
                    self.moisture[i] = 0.95;
                    self.family[i] = shallow;
                }
                WaterClass::Lake => {
                    let carved = (self.elevation[i] - LAKE_INCISION_NORM).max(0.02);
                    self.elevation[i] = if self.elevation[i] <= water_line + 0.08 {
                        carved.min(lake_shelf)
                    } else {
                        carved
                    };
                    self.moisture[i] = 0.98;
                    self.family[i] = shallow;
                }
                WaterClass::Wetland => {
                    self.moisture[i] = self.moisture[i].max(0.78);
                }
                WaterClass::Ocean => {
                    if self.elevation[i] > water_line {
                        self.elevation[i] = lake_shelf;
                        self.moisture[i] = 0.98;
                        self.family[i] = shallow;
                    }
                }
                WaterClass::Dry => {}
            }
        }

        // Authored beds replace the generic incision (stamped scenes own their channel shape).
        if let Some(beds) = authored_beds {
            let range_m = params.elevation_range_m.max(1.0);
            let (w, h) = (self.width, self.height);
            for &(x, z, bed_m) in beds {
                if x < w && z < h {
                    let i = (z as usize) * (w as usize) + (x as usize);
                    if i < n {
                        self.elevation[i] = (bed_m / range_m).clamp(0.02, 0.98);
                    }
                }
            }
        }

        // Pass 2 — soft bank ramps so dry land falls into channels / lakes instead of cliffing.
        soften_water_banks(
            &mut self.elevation,
            &grid.classes,
            self.width as usize,
            self.height as usize,
        );
    }
}

/// Normalised elevation cut for a river cell relative to its pre-carve DEM.
const CHANNEL_INCISION_NORM: f32 = 0.035;
/// Lakes cut a touch deeper than channels.
const LAKE_INCISION_NORM: f32 = 0.05;
/// Dry cells within this Chebyshev distance get pulled onto a bank ramp.
const BANK_RAMP_TILES: i32 = 3;
/// Freeboard of the first dry tile above the wet bed (normalised).
const BANK_FREEBOARD_NORM: f32 = 0.006;
/// Extra rise per tile away from water along the ramp.
const BANK_RISE_PER_TILE_NORM: f32 = 0.022;

fn is_open_water(c: WaterClass) -> bool {
    matches!(
        c,
        WaterClass::River | WaterClass::Lake | WaterClass::Ocean
    )
}

/// Pull dry elevations down onto a short ramp from neighbouring open-water beds.
fn soften_water_banks(elevation: &mut [f32], classes: &[WaterClass], w: usize, h: usize) {
    let n = elevation.len().min(classes.len());
    if w == 0 || h == 0 || n < w * h {
        return;
    }
    let mut ceilings = vec![f32::INFINITY; n];
    for i in 0..n {
        if !is_open_water(classes[i]) {
            continue;
        }
        let wet = elevation[i];
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for dy in -BANK_RAMP_TILES..=BANK_RAMP_TILES {
            for dx in -BANK_RAMP_TILES..=BANK_RAMP_TILES {
                let dist = dx.abs().max(dy.abs());
                if dist == 0 || dist > BANK_RAMP_TILES {
                    continue;
                }
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if is_open_water(classes[j]) {
                    continue;
                }
                let ceiling =
                    wet + BANK_FREEBOARD_NORM + dist as f32 * BANK_RISE_PER_TILE_NORM;
                if ceiling < ceilings[j] {
                    ceilings[j] = ceiling;
                }
            }
        }
    }
    for i in 0..n {
        if ceilings[i].is_finite() && elevation[i] > ceilings[i] {
            // Keep a little of the original relief so banks are not perfectly planar.
            let excess = elevation[i] - ceilings[i];
            elevation[i] = ceilings[i] + excess * 0.25;
        }
    }
}

/// How far (normalised elevation) live chunk matrices have drifted from the dense cache that
/// hydrated them: `(max |chunk - dense|, cells over `tol`)`. Zero on a healthy world; anything
/// else is a second writer of chunk elevation that the dense cache (and its readers) never saw.
#[must_use]
pub fn chunk_dense_elevation_gap<'a>(
    cache: &WorldGenDenseTerrainCache,
    chunks: impl Iterator<Item = (&'a Chunk, &'a ChunkCellMatrix)>,
    tol: f32,
) -> (f32, u32) {
    let (mut max, mut over) = (0.0_f32, 0_u32);
    for (chunk, m) in chunks {
        let (sx, sy) = (m.size.x as i32, m.size.y as i32);
        for y in 0..sy {
            for x in 0..sx {
                let (wx, wy) = (chunk.coord.x * sx + x, chunk.coord.y * sy + y);
                if wx < 0 || wy < 0 {
                    continue;
                }
                let Some(src) = cache.idx_xy(wx as u32, wy as u32) else { continue };
                let gap = (m.elevation[m.idx(x as u32, y as u32)] - cache.elevation[src]).abs();
                max = max.max(gap);
                if gap > tol {
                    over += 1;
                }
            }
        }
    }
    (max, over)
}

/// Copy dense cache into live chunk matrices (sim / fire / materialize path).
pub fn hydrate_chunk_matrices_from_dense_terrain(
    params: Res<WorldGenParams>,
    cache: Option<Res<WorldGenDenseTerrainCache>>,
    mut chunks: Query<(&Chunk, &mut ChunkCellMatrix)>,
    gate: Option<ResMut<DenseTerrainHydrationGate>>,
    mut raster_dirty: Option<ResMut<TileWorldFallbackRasterDirty>>,
) {
    if params.field_storage != TerrainFieldStorage::ChunkCellMatrixAuthoritative {
        return;
    }
    let Some(cache) = cache else {
        return;
    };
    if cache.width == 0 || cache.height == 0 {
        return;
    }
    let Some(mut gate) = gate else {
        return;
    };
    let key = (cache.width, cache.height, params.seed);
    if gate.stamped == Some(key) {
        return;
    }
    if chunks.is_empty() {
        return;
    }

    for (chunk, mut matrix) in chunks.iter_mut() {
        let sx = matrix.size.x;
        let sy = matrix.size.y;
        if sx == 0 || sy == 0 {
            continue;
        }
        for y in 0..sy {
            for x in 0..sx {
                let wx = chunk.coord.x * sx as i32 + x as i32;
                let wy = chunk.coord.y * sy as i32 + y as i32;
                if wx < 0 || wy < 0 {
                    continue;
                }
                let ux = wx as u32;
                let uy = wy as u32;
                let Some(src) = cache.idx_xy(ux, uy) else {
                    continue;
                };
                let dst = matrix.idx(x, y);
                matrix.elevation[dst] = cache.elevation[src];
                matrix.moisture[dst] = cache.moisture[src];
                matrix.temperature[dst] = cache.temperature[src];
                matrix.family[dst] = cache.family[src];
            }
        }
    }

    gate.stamped = Some(key);

    if let Some(dirty) = raster_dirty.as_mut() {
        dirty.bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::generation::water_class::WaterClass;

    fn params() -> WorldGenParams {
        WorldGenParams::default()
    }

    #[test]
    fn river_carve_keeps_highland_channel_near_local_dem() {
        let mut cache = WorldGenDenseTerrainCache {
            width: 5,
            height: 1,
            elevation: vec![0.70, 0.72, 0.74, 0.72, 0.70],
            moisture: vec![0.4; 5],
            temperature: vec![0.5; 5],
            family: vec![DEFAULT_TERRAIN_FAMILY_ID; 5],
            region_index: vec![0; 5],
        };
        let grid = WorldWaterGrid {
            width: 5,
            height: 1,
            classes: vec![
                WaterClass::Dry,
                WaterClass::Dry,
                WaterClass::River,
                WaterClass::Dry,
                WaterClass::Dry,
            ],
            stamp: 1,
        };
        let before = cache.elevation[2];
        cache.apply_water_grid(&params(), &grid);
        let river = cache.elevation[2];
        assert!(
            river > before - CHANNEL_INCISION_NORM - 0.01 && river < before,
            "highland river should be a local trough, not a sea-shelf yank (before={before} after={river})"
        );
        let bank = cache.elevation[1];
        let cliff = bank - river;
        assert!(
            cliff < 0.12,
            "bank next to river should not cliff (delta={cliff})"
        );
        assert!(bank > river, "bank stays above channel");
    }

    #[test]
    fn authored_channel_beds_keep_their_banks_above_the_channel() {
        // A stamped 3-cell channel (bed 500 m) with 2.5 m banks: the bank ramp must be measured
        // from the authored bed, never from the generic incision 42 m below it.
        let p = params();
        let range = p.elevation_range_m;
        let w = 9_usize;
        let bed_m = 500.0_f32;
        let bank_m = bed_m + 2.5;
        let mut elevation = vec![bank_m / range; w];
        let mut classes = vec![WaterClass::Dry; w];
        let mut beds = Vec::new();
        for x in 3..6 {
            elevation[x] = bed_m / range;
            classes[x] = WaterClass::River;
            beds.push((x as u32, 0_u32, bed_m));
        }
        let mut cache = WorldGenDenseTerrainCache {
            width: w as u32,
            height: 1,
            elevation,
            moisture: vec![0.4; w],
            temperature: vec![0.5; w],
            family: vec![DEFAULT_TERRAIN_FAMILY_ID; w],
            region_index: vec![0; w],
        };
        let grid = WorldWaterGrid { width: w as u32, height: 1, classes, stamp: 1 };
        cache.apply_water_grid_with_beds(&p, &grid, Some(&beds));
        let m = |x: usize| cache.elevation[x] * range;
        for x in 3..6 {
            assert!((m(x) - bed_m).abs() < 0.01, "channel keeps its authored bed: {}", m(x));
        }
        for x in [0, 1, 2, 6, 7, 8] {
            assert!(m(x) >= bed_m + 2.0, "bank {x} at {:.2} m sank below the channel bed {bed_m}", m(x));
        }
    }

    #[test]
    fn lowland_river_still_seats_under_water_line() {
        let water_line = params().biome_tuning.shallow_water_height_max;
        let mut cache = WorldGenDenseTerrainCache {
            width: 3,
            height: 1,
            elevation: vec![water_line + 0.02, water_line + 0.01, water_line + 0.02],
            moisture: vec![0.4; 3],
            temperature: vec![0.5; 3],
            family: vec![DEFAULT_TERRAIN_FAMILY_ID; 3],
            region_index: vec![0; 3],
        };
        let grid = WorldWaterGrid {
            width: 3,
            height: 1,
            classes: vec![WaterClass::Dry, WaterClass::River, WaterClass::Dry],
            stamp: 1,
        };
        cache.apply_water_grid(&params(), &grid);
        assert!(
            cache.elevation[1] <= water_line,
            "lowland river bed should sit at/under the water line"
        );
    }
}
